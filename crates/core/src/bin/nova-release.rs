//! Builds the signed release channel that NOVA uses to update itself.
//!
//! Usage:
//!   nova-release keygen <key-file>
//!   nova-release publish <key-file> <version> <base-url> <installer> <out-dir>
//!
//! The key file holds the secret signing key. It must stay outside the
//! project. The public key goes into `.cargo/config.toml` so the launcher
//! can verify the feed it downloads.
use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("keygen") => keygen(&args[1..]),
        Some("publickey") => publickey(&args[1..]),
        Some("publish") => publish(&args[1..]),
        _ => {
            eprintln!("nova-release keygen <key-file>");
            eprintln!("nova-release publickey <key-file>");
            eprintln!("nova-release publish <key-file> <version> <base-url> <installer> <out-dir>");
            bail!("Unknown command")
        }
    }
}
/// Prints the public key that belongs to the given secret key.
fn publickey(args: &[String]) -> Result<()> {
    let path = args
        .first()
        .context("Usage: nova-release publickey <key-file>")?;
    let secret: [u8; 32] = hex::decode(fs::read_to_string(path).context("Missing key file")?)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid key file"))?;
    let key = SigningKey::from_bytes(&secret);
    println!("{}", hex::encode(key.verifying_key().to_bytes()));
    Ok(())
}
/// Creates the release key. The secret stays in the given file and the
/// public key is printed for the build configuration.
fn keygen(args: &[String]) -> Result<()> {
    let path = args
        .first()
        .context("Usage: nova-release keygen <key-file>")?;
    if Path::new(path).exists() {
        bail!("The key file already exists. Keep it safe: it can sign releases.")
    }
    let mut seed = [0u8; 32];
    seed[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    seed[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    let key = SigningKey::from_bytes(&seed);
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, hex::encode(key.to_bytes()))?;
    println!("{}", hex::encode(key.verifying_key().to_bytes()));
    Ok(())
}
/// Writes the signed feed and the installer that it points to.
fn publish(args: &[String]) -> Result<()> {
    let (key_file, version, base, installer, out) = (
        args.first().context("Usage: nova-release publish <key-file> <version> <base-url> <installer> <out-dir>")?,
        args.get(1).context("Missing version")?,
        args.get(2).context("Missing base URL")?,
        args.get(3).context("Missing installer")?,
        args.get(4).context("Missing output folder")?,
    );
    ensure!(
        semver::Version::parse(version).is_ok(),
        "The version must be a semantic version"
    );
    let secret: [u8; 32] = hex::decode(fs::read_to_string(key_file).context("Missing key file")?)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid key file"))?;
    let key = SigningKey::from_bytes(&secret);
    let installer = Path::new(installer);
    ensure!(
        installer
            .extension()
            .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("exe")),
        "The installer must be an exe file"
    );
    let name = installer
        .file_name()
        .context("Missing installer name")?
        .to_string_lossy()
        .into_owned();
    let digest = hex::encode(Sha256::digest(fs::read(installer)?));
    let base = base.trim_end_matches('/');
    let manifest = json!({
        "version": version,
        "url": format!("{base}/{name}"),
        "sha256": digest,
    });
    let payload = manifest.to_string();
    let signature = key.sign(payload.as_bytes());
    let envelope = json!({
        "manifest": payload,
        "signature": hex::encode(signature.to_bytes()),
    });
    fs::create_dir_all(out)?;
    let feed = Path::new(out).join("nova-update.json");
    fs::write(&feed, serde_json::to_string_pretty(&envelope)?)?;
    let copy = Path::new(out).join(&name);
    fs::copy(installer, &copy)?;
    println!("feed     {}", feed.display());
    println!("package  {}", copy.display());
    println!("sha256   {digest}");
    Ok(())
}
