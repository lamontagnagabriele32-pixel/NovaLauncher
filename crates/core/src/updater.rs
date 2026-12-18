use super::*;
use reqwest::{Client, Url};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
pub const FEED: Option<&str> = option_env!("NOVA_UPDATE_URL");
const KEY: Option<&str> = option_env!("NOVA_UPDATE_KEY");
pub fn configured() -> bool {
    FEED.is_some() && KEY.is_some()
}
/// The release channel is either a public https address or a local folder
/// that holds the signed feed and the installer.
fn feed_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).context("Invalid release channel")?;
    ensure!(
        matches!(url.scheme(), "https" | "file"),
        "The release channel requires HTTPS or a local folder"
    );
    Ok(url)
}
/// Reads the small feed file, either over https or from a local folder.
async fn read_small(c: &Client, url: &Url) -> Result<Vec<u8>> {
    if url.scheme() == "file" {
        let path = url
            .to_file_path()
            .map_err(|_| anyhow::anyhow!("Invalid release folder"))?;
        ensure!(
            fs::metadata(&path)?.len() <= 65536,
            "Update metadata too large"
        );
        return Ok(fs::read(path)?);
    }
    let mut response = c.get(url.clone()).send().await?.error_for_status()?;
    let mut body = vec![];
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            body.len() + chunk.len() <= 65536,
            "Update metadata too large"
        );
        body.extend_from_slice(&chunk)
    }
    Ok(body)
}
/// The installer has to sit next to the feed, so a swapped feed cannot send
/// the update somewhere else.
fn same_place(feed: &Url, package: &Url) -> bool {
    let folder = |u: &Url| {
        u.to_file_path()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_owned()))
    };
    if feed.scheme() == "file" {
        package.scheme() == "file" && folder(package) == folder(feed)
    } else {
        package.origin() == feed.origin()
    }
}
pub async fn check(c: &Client) -> Result<V> {
    check_at(
        c,
        FEED.context("No release channel configured")?,
        KEY.context("Missing release public key")?,
    )
    .await
}
/// Reads the feed and proves that it was signed by the release key.
pub async fn check_at(c: &Client, raw_feed: &str, raw_key: &str) -> Result<V> {
    let url = feed_url(raw_feed)?;
    let key = hex::decode(raw_key).context("Invalid release public key")?;
    let body = read_small(c, &url).await?;
    let envelope: V = serde_json::from_slice(&body)?;
    let manifest = catalog::update(
        required(&envelope, "manifest")?.as_bytes(),
        &hex::decode(required(&envelope, "signature")?)?,
        key.try_into().map_err(|_| anyhow::anyhow!("Invalid key"))?,
    )?;
    let package = Url::parse(required(&manifest, "url")?)?;
    ensure!(
        package.path().ends_with(".exe") && same_place(&url, &package),
        "Unexpected installer source"
    );
    if semver::Version::parse(required(&manifest, "version")?)?
        <= semver::Version::parse(env!("CARGO_PKG_VERSION"))?
    {
        return Ok(V::Null);
    }
    Ok(manifest)
}
pub async fn install(db: &Store, c: &Client, ctrl: &net::Control, expected: &V) -> Result<()> {
    install_at(
        db,
        c,
        ctrl,
        expected,
        FEED.context("No release channel configured")?,
        KEY.context("Missing release public key")?,
    )
    .await
}
/// The install path with an explicit channel, so the whole download can be
/// tested without a compiled in feed.
pub async fn install_at(
    db: &Store,
    c: &Client,
    ctrl: &net::Control,
    expected: &V,
    raw_feed: &str,
    raw_key: &str,
) -> Result<()> {
    let manifest = check_at(c, raw_feed, raw_key).await?;
    ensure!(
        expected == &manifest && !manifest.is_null(),
        "Release changed. Check again."
    );
    let dir = db.root.join("updates");
    fs::create_dir_all(&dir)?;
    let mut f = tempfile::Builder::new().suffix(".exe").tempfile_in(&dir)?;
    let mut sha = Sha256::new();
    let mut size = 0u64;
    let package = Url::parse(required(&manifest, "url")?)?;
    if package.scheme() == "file" {
        let path = package
            .to_file_path()
            .map_err(|_| anyhow::anyhow!("Invalid release folder"))?;
        let mut r = fs::File::open(&path)?;
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            ensure!(size <= 256 << 20, "Installer too large");
            sha.update(&buf[..n]);
            f.write_all(&buf[..n])?;
        }
    } else {
        let mut r = c
            .get(package.clone())
            .send()
            .await?
            .error_for_status()?;
        while let Some(bytes) = r.chunk().await? {
            ctrl.check().await?;
            size += bytes.len() as u64;
            ensure!(size <= 256 << 20, "Installer too large");
            sha.update(&bytes);
            f.write_all(&bytes)?;
            ctrl.status(format!(
                "Installer   •   {:.1} MB received",
                size as f64 / 1e6
            ))
        }
    }
    ensure!(
        hex::encode(sha.finalize()) == required(&manifest, "sha256")?,
        "Update hash mismatch"
    );
    f.flush()?;
    ctrl.check().await?;
    let (_, path) = f.keep()?;
    std::process::Command::new(path).spawn()?;
    Ok(())
}
#[test]
fn signature() {
    use ed25519_dalek::{Signer, SigningKey};
    let key = SigningKey::from_bytes(&[42; 32]);
    let payload = json!({"version":"2.1.0","sha256":"0".repeat(64)}).to_string();
    let sig = key.sign(payload.as_bytes());
    assert!(
        catalog::update(
            payload.as_bytes(),
            &sig.to_bytes(),
            key.verifying_key().to_bytes()
        )
        .is_ok()
    );
    assert!(catalog::update(b"changed", &sig.to_bytes(), key.verifying_key().to_bytes()).is_err())
}
#[tokio::test]
async fn signed_local_release() -> Result<()> {
    use ed25519_dalek::{Signer, SigningKey};
    let key = SigningKey::from_bytes(&[7; 32]);
    let public = hex::encode(key.verifying_key().to_bytes());
    let tmp = tempfile::tempdir()?;
    let exe = tmp.path().join("Nova-Setup-x64.exe");
    fs::write(&exe, b"installer bytes")?;
    let digest = hex::encode(sha2::Sha256::digest(fs::read(&exe)?));
    let base = Url::from_file_path(tmp.path()).map_err(|_| anyhow::anyhow!("Invalid folder"))?;
    let package = base.join("Nova-Setup-x64.exe")?;
    let feed = base.join("nova-update.json")?;
    let manifest = json!({
        "version": "99.0.0",
        "url": package.to_string(),
        "sha256": digest,
    });
    let payload = manifest.to_string();
    let sig = key.sign(payload.as_bytes());
    fs::write(
        feed.to_file_path().map_err(|_| anyhow::anyhow!("Invalid feed path"))?,
        json!({"manifest":payload,"signature":hex::encode(sig.to_bytes())}).to_string(),
    )?;
    let c = net::client()?;
    let found = check_at(&c, &feed.to_string(), &public).await?;
    ensure!(found["version"] == "99.0.0", "Manifest not read");
    // A feed that was changed after signing is refused.
    let tampered = json!({"manifest":payload.replace("99.0.0","98.0.0"),"signature":hex::encode(sig.to_bytes())});
    fs::write(
        feed.to_file_path().map_err(|_| anyhow::anyhow!("Invalid feed path"))?,
        tampered.to_string(),
    )?;
    ensure!(
        check_at(&c, &feed.to_string(), &public).await.is_err(),
        "Tampered feed accepted"
    );
    // A feed signed by another key is refused.
    fs::write(
        feed.to_file_path().map_err(|_| anyhow::anyhow!("Invalid feed path"))?,
        json!({"manifest":payload,"signature":hex::encode(sig.to_bytes())}).to_string(),
    )?;
    let other = SigningKey::from_bytes(&[8; 32]);
    ensure!(
        check_at(&c, &feed.to_string(), &hex::encode(other.verifying_key().to_bytes()))
            .await
            .is_err(),
        "Foreign signature accepted"
    );
    // An installer from another folder is refused, even when it is signed.
    let other_key = SigningKey::from_bytes(&[9; 32]);
    let outside = Url::from_file_path(tmp.path().join("other"))
        .map_err(|_| anyhow::anyhow!("Invalid folder"))?
        .join("Nova-Setup-x64.exe")?;
    let payload = json!({
        "version": "99.0.0",
        "url": outside.to_string(),
        "sha256": digest,
    })
    .to_string();
    let sig = other_key.sign(payload.as_bytes());
    fs::write(
        feed.to_file_path().map_err(|_| anyhow::anyhow!("Invalid feed path"))?,
        json!({"manifest":payload,"signature":hex::encode(sig.to_bytes())}).to_string(),
    )?;
    ensure!(
        check_at(&c, &feed.to_string(), &hex::encode(other_key.verifying_key().to_bytes()))
            .await
            .is_err(),
        "Installer outside the release folder accepted"
    );
    Ok(())
}
/// Downloads a signed release and runs it, the way the launcher does.
#[tokio::test]
#[ignore]
async fn live_update_install() -> Result<()> {
    use ed25519_dalek::{Signer, SigningKey};
    let key = SigningKey::from_bytes(&[3; 32]);
    let public = hex::encode(key.verifying_key().to_bytes());
    let tmp = tempfile::tempdir()?;
    // A small program that does nothing, standing in for the installer.
    let source = std::env::current_exe()?;
    let exe = tmp.path().join("Nova-Setup-x64.exe");
    fs::copy(&source, &exe)?;
    // The copy keeps the name of the test binary, so running it would start
    // the tests again. A different name keeps it harmless.
    fs::rename(&exe, tmp.path().join("nova-update-stub.exe"))?;
    let digest = hex::encode(sha2::Sha256::digest(fs::read(
        tmp.path().join("nova-update-stub.exe"),
    )?));
    let base = Url::from_file_path(tmp.path()).map_err(|_| anyhow::anyhow!("Invalid folder"))?;
    let package = base.join("Nova-Setup-x64.exe")?;
    let feed = base.join("nova-update.json")?;
    let manifest = json!({
        "version": "99.0.0",
        "url": package.to_string(),
        "sha256": digest,
    });
    let payload = manifest.to_string();
    let sig = key.sign(payload.as_bytes());
    fs::write(
        feed.to_file_path().map_err(|_| anyhow::anyhow!("Invalid feed path"))?,
        json!({"manifest":payload,"signature":hex::encode(sig.to_bytes())}).to_string(),
    )?;
    let c = net::client()?;
    let ctrl = net::Control::default();
    let found = check_at(&c, &feed.to_string(), &public).await?;
    ensure!(found["version"] == "99.0.0", "Manifest not read");
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path().into())?;
    install_at(&db, &c, &ctrl, &found, &feed.to_string(), &public).await?;
    let updates = db.root.join("updates");
    ensure!(updates.is_dir(), "The installer was not downloaded");
    let files: Vec<_> = fs::read_dir(&updates)?.filter_map(|e| e.ok()).collect();
    ensure!(!files.is_empty(), "The installer was not written");
    Ok(())
}
