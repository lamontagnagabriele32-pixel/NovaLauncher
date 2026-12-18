use super::*;
use net::Control;
use reqwest::Client;
const TOKEN: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const MC: &str = "https://api.minecraftservices.com";
pub struct Session {
    pub name: String,
    pub uuid: String,
    pub token: String,
    pub xuid: String,
    pub client: String,
    /// True for a local session that needs no Microsoft account.
    pub offline: bool,
}
/// Identity used for free local play.
/// It matches the vanilla client helper `UUIDUtil.createOfflinePlayerUUID`:
/// the MD5 digest of the literal bytes `OfflinePlayer:<name>` with the RFC 4122
/// version 3 and IETF variant bits applied.
pub fn offline_uuid(name: &str) -> String {
    use md5::{Digest, Md5};
    let mut hash = Md5::new();
    hash.update(b"OfflinePlayer:");
    hash.update(name.as_bytes());
    let digest = hash.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest);
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}
/// Minecraft only accepts a limited character set for player names.
pub fn game_name(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(
        !name.is_empty()
            && name.chars().count() <= 16
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "Minecraft names use 1–16 letters, numbers or underscore"
    );
    Ok(name)
}
/// A local session for free play. No account, no token, no network.
pub fn local(name: &str) -> Result<Session> {
    let name = game_name(name)?;
    Ok(Session {
        name: name.into(),
        uuid: offline_uuid(name),
        token: "0".into(),
        xuid: String::new(),
        client: String::new(),
        offline: true,
    })
}
fn vault() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("NOVA Launcher", "Microsoft")?)
}
pub fn logout() -> Result<()> {
    match vault()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn verify(items: &V, profile: &V) -> Result<(String, String)> {
    ensure!(
        items["items"].as_array().is_some_and(|a| a
            .iter()
            .any(|i| matches!(s(i, "name"), "game_minecraft" | "product_minecraft"))),
        "No Minecraft Java entitlement was verified"
    );
    let uuid = required(profile, "id")?;
    Uuid::parse_str(uuid)?;
    Ok((required(profile, "name")?.into(), uuid.into()))
}
pub async fn login(c: &Client, ctrl: &Control, interactive: bool) -> Result<Session> {
    let client = std::env::var("NOVA_CLIENT_ID")
        .context("Microsoft sign-in requires an approved application ID. See docs/SECURITY.md.")?;
    Uuid::parse_str(&client)?;
    let v = if interactive {
        let d: V = c
            .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode")
            .form(&[
                ("client_id", client.as_str()),
                ("scope", "XboxLive.signin offline_access"),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        ctrl.status(format!(
            "Open https://microsoft.com/devicelogin\nEnter {} to sign in. Keep this code private.",
            required(&d, "user_code")?
        ));
        let mut delay = d["interval"].as_u64().unwrap_or(5).max(5);
        let start = std::time::Instant::now();
        loop {
            ensure!(
                start.elapsed().as_secs() < d["expires_in"].as_u64().unwrap_or(900),
                "Sign-in expired. Try again."
            );
            tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            ctrl.check().await?;
            let v: V = c
                .post(TOKEN)
                .form(&[
                    ("client_id", client.as_str()),
                    ("device_code", required(&d, "device_code")?),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ])
                .send()
                .await?
                .json()
                .await?;
            match s(&v, "error") {
                "authorization_pending" => continue,
                "slow_down" => delay += 5,
                "" => break v,
                _ => anyhow::bail!("Microsoft did not authorize sign-in"),
            }
        }
    } else {
        let refresh = vault()?
            .get_password()
            .context("Sign in with Microsoft from Accounts first")?;
        c.post(TOKEN)
            .form(&[
                ("client_id", client.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
            ])
            .send()
            .await?
            .error_for_status()
            .context("Session expired. Sign in again.")?
            .json()
            .await?
    };
    ctrl.status("Checking Xbox access and Minecraft ownership…");
    let xbox:V=c.post("https://user.auth.xboxlive.com/user/authenticate").json(&json!({"Properties":{"AuthMethod":"RPS","SiteName":"user.auth.xboxlive.com","RpsTicket":format!("d={}",required(&v,"access_token")?)},"RelyingParty":"http://auth.xboxlive.com","TokenType":"JWT"})).send().await?.error_for_status()?.json().await?;
    let x:V=c.post("https://xsts.auth.xboxlive.com/xsts/authorize").json(&json!({"Properties":{"SandboxId":"RETAIL","UserTokens":[required(&xbox,"Token")?]},"RelyingParty":"rp://api.minecraftservices.com/","TokenType":"JWT"})).send().await?.error_for_status()?.json().await?;
    let claim = &x["DisplayClaims"]["xui"][0];
    let mc:V=c.post(format!("{MC}/authentication/login_with_xbox")).json(&json!({"identityToken":format!("XBL3.0 x={};{}",required(claim,"uhs")?,required(&x,"Token")?)})).send().await?.error_for_status()?.json().await?;
    let token = required(&mc, "access_token")?.to_owned();
    let get = |p: &str| c.get(format!("{MC}/{p}")).bearer_auth(&token);
    let items = get("entitlements/mcstore")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let profile = get("minecraft/profile")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let (name, uuid) = verify(&items, &profile)?;
    ctrl.check().await?;
    if interactive || !s(&v, "refresh_token").is_empty() {
        vault()?.set_password(required(&v, "refresh_token")?)?
    }
    Ok(Session {
        name,
        uuid,
        token,
        xuid: s(claim, "xid").into(),
        client,
        offline: false,
    })
}
pub async fn apply(c: &Client, user: &Session, path: &Path, slim: bool) -> Result<()> {
    skin::load(path)?;
    let part = reqwest::multipart::Part::bytes(fs::read(path)?)
        .file_name("skin.png")
        .mime_str("image/png")?;
    c.post(format!("{MC}/minecraft/profile/skins"))
        .bearer_auth(&user.token)
        .multipart(
            reqwest::multipart::Form::new()
                .text("variant", if slim { "slim" } else { "classic" })
                .part("file", part),
        )
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}
#[test]
fn mocked_entitlements() {
    let p = json!({"name":"Tester","id":id()});
    assert!(verify(&json!({"items":[]}), &p).is_err());
    assert!(verify(&json!({"items":[{"name":"game_minecraft"}]}), &p).is_ok())
}
#[test]
fn offline_identity() -> Result<()> {
    // Values produced by the vanilla client helper for the same names.
    assert_eq!(offline_uuid("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
    assert_eq!(offline_uuid("Steve"), "5627dd98-e6be-3c21-b8a8-e92344183641");
    assert_eq!(offline_uuid("jeb_"), "a762f560-4fce-3236-812a-b80efff0b62b");
    assert_eq!(offline_uuid("Orbit"), "e3446134-a53c-3b58-89d4-bc545f1d9091");
    let session = local("Orbit")?;
    assert_eq!(session.uuid, offline_uuid("Orbit"));
    assert_eq!(session.token, "0");
    assert!(session.offline && session.client.is_empty() && session.xuid.is_empty());
    assert!(local("").is_err());
    assert!(local("a name with spaces").is_err());
    assert!(local("ThisNameIsWayTooLong").is_err());
    Ok(())
}
