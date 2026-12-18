use super::*;
use std::io::Write;
pub fn official_root() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("APPDATA").context("Missing Windows roaming folder")?)
            .join(".minecraft"),
    )
}
pub fn installed(root: &Path) -> Vec<V> {
    let mut entries = vec![];
    let Ok(dir) = fs::read_dir(root.join("versions")) else {
        return entries;
    };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if game::version(&name).is_err() {
            continue;
        }
        let path = e.path().join(format!("{name}.json"));
        if !path.metadata().is_ok_and(|m| m.len() <= 4 << 20) {
            continue;
        }
        let Some(v) = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<V>(&b).ok())
        else {
            continue;
        };
        if v["id"] != name {
            continue;
        }
        let mc = s(&v, "inheritsFrom");
        if game::version(mc).is_err() {
            continue;
        }
        let choice = if let Some(build) = name.strip_prefix(&format!("{mc}-OptiFine_HD_U_")) {
            ("OptiFine", build)
        } else if let Some(build) = name.strip_prefix(&format!("{mc}-forge-")) {
            ("Forge", build)
        } else if let Some(build) = name.strip_prefix("neoforge-") {
            ("NeoForge", build)
        } else if let Some(build) = name
            .strip_prefix("fabric-loader-")
            .and_then(|t| t.strip_suffix(&format!("-{mc}")))
        {
            ("Fabric", build)
        } else if let Some(build) = name
            .strip_prefix("quilt-loader-")
            .and_then(|t| t.strip_suffix(&format!("-{mc}")))
        {
            ("Quilt", build)
        } else {
            continue;
        };
        if game::version(choice.1).is_ok() {
            entries.push(json!({"loader":choice.0,"build":choice.1,"version":mc,"target":name}))
        }
    }
    entries
}
pub fn same(a: &V, b: &V) -> bool {
    a["loader"] == b["loader"] && a["version"] == b["version"] && s(a, "build") == s(b, "build")
}
pub fn target(root: &Path, p: &V) -> Option<String> {
    if p["loader"] == "Vanilla" {
        return game::version(s(p, "version")).ok().map(str::to_owned);
    }
    installed(root)
        .iter()
        .find(|r| same(r, p))
        .map(|r| s(r, "target").into())
}
pub fn save_nickname(db: &Store, nickname: &str) -> Result<()> {
    let nick = nickname.trim();
    ensure!(
        !nick.is_empty() && nick.chars().count() <= 32 && !nick.chars().any(char::is_control),
        "Enter a local NOVA name of 1–32 characters."
    );
    let tx = db.db.unchecked_transaction()?;
    switch_user(db, nick)?;
    tx.commit()?;
    Ok(())
}
/// In offline mode the local name is also the in-game name, so it follows the
/// Minecraft rules.
pub fn save_game_name(db: &Store, nickname: &str) -> Result<()> {
    let nick = auth::game_name(nickname)?;
    let tx = db.db.unchecked_transaction()?;
    switch_user(db, nick)?;
    tx.commit()?;
    Ok(())
}
fn switch_user(db: &Store, nick: &str) -> Result<()> {
    let users = db.list("users")?;
    let user = if let Some(u) = users
        .iter()
        .find(|u| s(u, "name").eq_ignore_ascii_case(nick))
    {
        s(u, "id").to_owned()
    } else {
        let u = id();
        db.put("users", &u, json!({"name":nick,"color":"#7854ff"}))?;
        u
    };
    db.set("user", &user)
}
pub fn choose(db: &Store, nickname: &str, l: &str, mc: &str, b: &str) -> Result<String> {
    let nick = nickname.trim();
    ensure!(
        !nick.is_empty() && nick.chars().count() <= 32 && !nick.chars().any(char::is_control),
        "Enter a local NOVA name of 1–32 characters."
    );
    if db.setting("account_mode")? == "Offline" {
        auth::game_name(nick).map_err(|_| {
            anyhow::anyhow!("Offline names use 1–16 letters, numbers or underscore. Change it in Accounts.")
        })?;
    }
    game::version(mc)?;
    ensure!(editions::LOADERS.contains(&l), "Choose a listed edition");
    let build = if b == "Release" || b == "Automatic" {
        ""
    } else {
        game::version(b)?
    };
    ensure!(
        matches!(l, "Vanilla" | "Fabric" | "Quilt") || !build.is_empty(),
        "Choose a build first."
    );
    let v = json!({"name":format!("{l} {mc}"),"version":mc,"loader":l,"build":build});
    let mut records = db.list("profiles")?;
    let active = db.setting("selected")?;
    records.sort_by_key(|r| r["id"] != active);
    let existing = records.iter().find(|x| {
        same(x, &v)
            || b == "Automatic"
                && x["auto_loader"] == true
                && x["version"] == mc
                && x["loader"] == l
    });
    let k = existing.map(|x| s(x, "id").to_owned()).unwrap_or_else(id);
    if existing.is_none() {
        for d in ["mods", "resourcepacks", "shaderpacks", "saves", "config"] {
            fs::create_dir_all(db.dir(&k)?.join(d))?
        }
    }
    let tx = db.db.unchecked_transaction()?;
    switch_user(db, nick)?;
    if existing.is_none() {
        let mut v = v;
        v["auto_loader"] = json!(b == "Automatic");
        db.put("profiles", &k, v)?
    }
    db.set("selected", &k)?;
    tx.commit()?;
    Ok(k)
}
pub async fn link_profile(db: &Store, c: &reqwest::Client, root: &Path, p: &V) -> Result<String> {
    ensure!(
        root.join("launcher_profiles.json").is_file(),
        "Start Minecraft Launcher once and close it before linking."
    );
    if matches!(s(p, "loader"), "Fabric" | "Quilt") && target(root, p).is_none() {
        let mc = game::version(required(p, "version")?)?;
        let build = game::version(required(p, "build")?)?;
        ensure!(
            p["installed"].is_string(),
            "Install the selected loader first."
        );
        let (host, main) = game::loader_info(p)?;
        let v = net::json_url(
            c,
            &format!("{host}/versions/loader/{mc}/{build}/profile/json"),
        )
        .await?;
        let id = format!("{}-loader-{build}-{mc}", s(p, "loader").to_lowercase());
        game::version(&id)?;
        ensure!(
            v["inheritsFrom"] == mc && v["mainClass"] == main && v["id"] == id,
            "Unexpected loader profile"
        );
        let mut libs = vec![];
        for lib in v["libraries"]
            .as_array()
            .context("Missing loader libraries")?
        {
            let name = required(lib, "name")?;
            let parts = name
                .split(':')
                .map(game::version)
                .collect::<Result<Vec<_>>>()?;
            ensure!(parts.len() == 3, "Invalid loader coordinate");
            let url = required(lib, "url")?;
            ensure!(
                matches!(
                    net::trusted(url)?.host_str(),
                    Some("maven.fabricmc.net" | "maven.quiltmc.org" | "libraries.minecraft.net")
                ),
                "Unexpected library host"
            );
            libs.push(json!({"name":name,"url":url}));
        }
        let args = v["arguments"]["jvm"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
            .filter(|a| {
                matches!(
                    *a,
                    "-XX:+UnlockDiagnosticVMOptions"
                        | "-XX:-UseBASE64Intrinsics"
                        | "-DFabricMcEmu= net.minecraft.client.main.Main "
                )
            })
            .collect::<Vec<_>>();
        let clean = json!({"id":id,"inheritsFrom":mc,"type":"release","mainClass":main,"libraries":libs,"time":v["time"],"releaseTime":v["releaseTime"],"arguments":{"game":[],"jvm":args}});
        let folder = root.join("versions").join(&id);
        fs::create_dir_all(&folder)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&folder)?;
        serde_json::to_writer(&mut tmp, &clean)?;
        tmp.flush()?;
        tmp.persist_noclobber(folder.join(format!("{id}.json")))
            .context("Existing loader file was preserved.")?;
    }
    link(db, root, p)
}
pub fn link(db: &Store, root: &Path, p: &V) -> Result<String> {
    let k = required(p, "id")?;
    let folder = db.dir(k)?;
    ensure!(folder.is_dir(), "Missing NOVA folder.");
    let ver = target(root, p)
        .context("Install this edition in the official launcher first, then refresh.")?;
    let file = root.join("launcher_profiles.json");
    ensure!(
        file.is_file() && !file.is_symlink() && file.metadata()?.len() < 8 << 20,
        "Start Minecraft Launcher once and close it before linking."
    );
    let original = fs::read(&file)?;
    let mut doc: V = serde_json::from_slice(&original)?;
    let profiles = doc["profiles"]
        .as_object_mut()
        .context("Unsupported launcher profile format")?;
    let name = format!("NOVA • {} [{}]", required(p, "name")?, &k[..6]);
    let key = Uuid::parse_str(k)?.simple().to_string();
    if let Some(existing) = profiles.get(&key) {
        ensure!(
            existing["lastVersionId"] == ver && existing["gameDir"] == json!(folder),
            "This link already exists with different settings. No changes were made."
        );
        return Ok(s(existing, "name").to_owned());
    }
    let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    profiles.insert(key,json!({"name":name,"type":"custom","created":stamp,"lastUsed":stamp,"gameDir":folder,"lastVersionId":ver}));
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer_pretty(&mut temp, &doc)?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    ensure!(
        fs::read(&file)? == original,
        "The official launcher changed its settings. Close it and retry."
    );
    let backup = root.join("nova-profile-backups");
    fs::create_dir_all(&backup)?;
    let mut copy = fs::File::create_new(backup.join(format!("{}.json", id())))?;
    copy.write_all(&original)?;
    copy.sync_all()?;
    temp.persist(&file)?;
    Ok(name)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_selection() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Store::open(tmp.path().into())?;
        let k = choose(&db, "Alex", "Fabric", "1.21.1", "Automatic")?;
        assert_eq!(k, choose(&db, "alex", "Fabric", "1.21.1", "Automatic")?);
        assert_ne!(k, choose(&db, "Alex", "Forge", "1.21.1", "52.0.1")?);
        assert!(choose(&db, " ", "Forge", "1.21.1", "52.0.1").is_err());
        assert_eq!(db.list("users")?.len(), 1);
        assert_eq!(db.list("profiles")?.len(), 2);
        Ok(())
    }
    #[test]
    fn link_keeps_existing() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let db = Store::open(root.join("nova"))?;
        choose(&db, "Alex", "OptiFine", "26.1.2", "K1_pre2")?;
        let p = db.profile()?;
        assert!(target(root, &p).is_none());
        let ver = "26.1.2-OptiFine_HD_U_K1_pre2";
        let dir = root.join("versions").join(ver);
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join(format!("{ver}.json")),
            json!({"id":ver,"inheritsFrom":"26.1.2"}).to_string(),
        )?;
        let path = root.join("launcher_profiles.json");
        let original =
            json!({"profiles":{"existing":{"name":"Keep"}},"settings":{"preserve":true}});
        fs::write(&path, original.to_string())?;
        let name = link(&db, root, &p)?;
        assert_eq!(name, link(&db, root, &p)?);
        let doc: V = serde_json::from_slice(&fs::read(path)?)?;
        assert_eq!(
            doc["profiles"]["existing"],
            original["profiles"]["existing"]
        );
        assert_eq!(doc["settings"], original["settings"]);
        assert_eq!(doc["profiles"].as_object().unwrap().len(), 2);
        assert_eq!(fs::read_dir(root.join("nova-profile-backups"))?.count(), 1);
        Ok(())
    }
}
#[tokio::test]
#[ignore]
async fn live_link_descriptors() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    let db = Store::open(root.join("nova"))?;
    fs::write(root.join("launcher_profiles.json"), r#"{"profiles":{}}"#)?;
    let c = net::client()?;
    for (loader, build) in [("Fabric", "0.16.10"), ("Quilt", "0.30.2")] {
        choose(&db, "NOVA Test", loader, "1.21.1", build)?;
        let mut p = db.profile()?;
        p["installed"] = json!(now());
        let name = link_profile(&db, &c, root, &p).await?;
        ensure!(
            target(root, &p).is_some() && name.contains(loader),
            "Descriptor was not detected"
        );
    }
    let meta = fs::read(root.join("launcher_profiles.json"))?;
    let doc: V = serde_json::from_slice(&meta)?;
    assert_eq!(doc["profiles"].as_object().unwrap().len(), 2);
    Ok(())
}
