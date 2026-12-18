use super::*;
use reqwest::Client;
use std::io::Read;
pub fn folder(kind: &str) -> Result<&str> {
    match kind {
        "mods" => Ok("mods"),
        "resourcepacks" => Ok("resourcepacks"),
        "shaders" => Ok("shaderpacks"),
        _ => anyhow::bail!("Unknown content"),
    }
}
pub fn inspect(path: &Path) -> Result<V> {
    let mut z = zip::ZipArchive::new(fs::File::open(path)?)?;
    ensure!(z.len() < 50000, "Archive too large");
    for key in ["fabric.mod.json", "quilt.mod.json", "pack.mcmeta"] {
        if let Ok(mut f) = z.by_name(key) {
            let mut data = vec![];
            (&mut f).take(1048576).read_to_end(&mut data)?;
            let mut v: V = serde_json::from_slice(&data)?;
            ensure!(v.is_object(), "Invalid metadata");
            v["format"] = json!(key);
            return Ok(v);
        }
    }
    Ok(json!({"format":"Unknown compatibility"}))
}
pub async fn search(c: &Client, q: &str, p: &V, kind: &str) -> Result<Vec<V>> {
    let ty = match kind {
        "resourcepacks" => "resourcepack",
        "shaders" => "shader",
        _ => "mod",
    };
    let mut facets = vec![
        vec![format!("project_type:{ty}")],
        vec![format!("versions:{}", required(p, "version")?)],
    ];
    if ty == "mod" {
        ensure!(
            p["loader"] != "Vanilla",
            "Select a mod loader in Library first"
        );
        facets.push(vec![format!(
            "categories:{}",
            s(p, "loader").to_lowercase()
        )])
    }
    let r: V = c
        .get("https://api.modrinth.com/v2/search")
        .query(&[
            ("query", q),
            ("limit", "30"),
            ("facets", &serde_json::to_string(&facets)?),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(r["hits"].as_array().context("Search unavailable")?.clone())
}
pub async fn resolve(c: &Client, project: &str, p: &V, kind: &str) -> Result<V> {
    let mut req = c
        .get(format!(
            "https://api.modrinth.com/v2/project/{}/version",
            game::version(project)?
        ))
        .query(&[("game_versions", json!([p["version"]]).to_string())]);
    if kind == "mods" {
        req = req.query(&[(
            "loaders",
            json!([s(p, "loader").to_lowercase()]).to_string(),
        )])
    }
    let data: Vec<V> = req.send().await?.error_for_status()?.json().await?;
    let v = data
        .iter()
        .find(|r| r["version_type"] == "release")
        .context("No matching release")?;
    let file = v["files"]
        .as_array()
        .and_then(|a| a.iter().find(|f| f["primary"] == true))
        .context("No primary download")?;
    let name = safe(required(file, "filename")?)?;
    ensure!(
        name.ends_with(if kind == "mods" { ".jar" } else { ".zip" }),
        "Unexpected file type"
    );
    ensure!(
        net::trusted(required(file, "url")?)?.host_str() == Some("cdn.modrinth.com"),
        "Unsupported host"
    );
    let deps = v["dependencies"]
        .as_array()
        .context("Missing dependency metadata")?
        .iter()
        .filter(|d| d["dependency_type"] == "required" || d["dependency_type"] == "incompatible")
        .map(|d| format!("{} {}", s(d, "dependency_type"), s(d, "project_id")))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(
        json!({"name":name,"project":project,"url":file["url"],"size":file["size"],"hash":file["hashes"]["sha512"],"deps":v["dependencies"],"version_id":v["id"],"dependencies":deps,"profile":p["id"],"version":v["version_number"],"kind":kind}),
    )
}
pub async fn plan(db: &Store, c: &Client, project: &str, p: &V, kind: &str) -> Result<V> {
    use std::collections::{BTreeMap, VecDeque};
    let root = db.dir(required(p, "id")?)?;
    let mut known = BTreeMap::new();
    let mut conflicts = vec![];
    if let Some(sources) = p["sources"].as_object() {
        for (rel, item) in sources {
            let path = root.join(relative(rel)?);
            let proj = s(item, "project");
            if !proj.is_empty()
                && path.is_file()
                && s(item, "hash").len() == 128
                && net::hash(fs::File::open(path)?, 128)? == s(item, "hash")
            {
                known.insert(proj.to_owned(), s(item, "version_id").to_owned());
                if let Some(deps) = item["deps"].as_array() {
                    conflicts.extend(
                        deps.iter()
                            .filter(|d| d["dependency_type"] == "incompatible")
                            .cloned(),
                    )
                }
            }
        }
    }
    ensure!(
        !known.contains_key(project),
        "This project is already installed. Remove it before changing versions."
    );
    let mut queue = VecDeque::from([(project.to_owned(), String::new())]);
    let mut files = vec![];
    while let Some((proj, pin)) = queue.pop_front() {
        if let Some(found) = known.get(&proj) {
            ensure!(
                pin.is_empty() || &pin == found,
                "Dependency version conflict for {proj}"
            );
            continue;
        }
        ensure!(
            files.len() < 12,
            "Too many dependencies. Install required projects separately."
        );
        let entry = resolve(c, &proj, p, kind).await?;
        ensure!(
            pin.is_empty() || entry["version_id"] == pin,
            "A dependency requires a different version of {proj}"
        );
        known.insert(proj, s(&entry, "version_id").into());
        for dep in entry["deps"].as_array().context("Missing dependencies")? {
            match s(dep, "dependency_type") {
                "required" => queue.push_back((
                    required(dep, "project_id")?.into(),
                    s(dep, "version_id").into(),
                )),
                "incompatible" => conflicts.push(dep.clone()),
                _ => {}
            }
        }
        files.push(entry)
    }
    for dep in conflicts {
        if let Some(found) = known.get(s(&dep, "project_id")) {
            ensure!(
                !s(&dep, "version_id").is_empty() && s(&dep, "version_id") != found,
                "Incompatible project {}",
                s(&dep, "project_id")
            )
        }
    }
    let mut proposal = files[0].clone();
    proposal["dependencies"] = json!(if files.len() == 1 {
        "No new dependencies listed".into()
    } else {
        format!(
            "Also install {}",
            files
                .iter()
                .skip(1)
                .map(|x| s(x, "name"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    });
    proposal["files"] = json!(files);
    Ok(proposal)
}
pub async fn install(db: &Store, c: &Client, entry: &V, ctrl: &net::Control) -> Result<()> {
    let mut p = db.profile()?;
    ensure!(entry["profile"] == p["id"], "Installation changed");
    let mut specs = vec![];
    let mut targets = vec![];
    let mut seen = std::collections::HashSet::new();
    let staging = tempfile::tempdir_in(&db.root)?;
    for file in entry["files"]
        .as_array()
        .context("Missing installation plan")?
    {
        let rel = format!(
            "{}/{}",
            folder(required(file, "kind")?)?,
            safe(required(file, "name")?)?
        );
        let base = db.dir(required(&p, "id")?)?;
        let path = base.join(&rel);
        ensure!(
            seen.insert(rel.to_lowercase())
                && !path.exists()
                && !base.join(format!("{rel}.disabled")).exists(),
            "Duplicate file {rel}"
        );
        let temp = staging.path().join(id());
        targets.push((temp.clone(), path));
        specs.push(net::FileSpec {
            path: temp,
            url: required(file, "url")?.into(),
            size: file["size"].as_u64().unwrap_or(0),
            digest: required(file, "hash")?.into(),
        });
        p["sources"][&rel] = file.clone();
    }
    net::fetch(c, specs, 4, ctrl).await?;
    ctrl.check().await?;
    let mut created = vec![];
    let result = (|| -> Result<()> {
        for (from, to) in &targets {
            fs::hard_link(from, to)?;
            created.push(to)
        }
        db.put("profiles", required(&p, "id")?, p.clone())
    })();
    if result.is_err() {
        for path in created {
            let _ = fs::remove_file(path);
        }
    }
    result
}
pub fn update(bytes: &[u8], sig: &[u8], public: [u8; 32]) -> Result<V> {
    use ed25519_dalek::{Signature, VerifyingKey};
    VerifyingKey::from_bytes(&public)?.verify_strict(bytes, &Signature::from_slice(sig)?)?;
    let v: V = serde_json::from_slice(bytes)?;
    semver::Version::parse(required(&v, "version")?)?;
    ensure!(required(&v, "sha256")?.len() == 64, "Missing update hash");
    Ok(v)
}
#[test]
fn unsigned_update() {
    assert!(update(b"{}", &[0; 64], [1; 32]).is_err())
}
#[tokio::test]
#[ignore]
async fn live_modrinth() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path().into())?;
    let k = db.create(json!({"name":"Content test","version":"1.21.1","loader":"Fabric"}))?;
    let c = net::client()?;
    let p = db.profile()?;
    let hits = search(&c, "fabric api", &p, "mods").await?;
    let project = hits
        .iter()
        .find(|r| r["slug"] == "fabric-api")
        .context("No Fabric API in results")?;
    let entry = plan(&db, &c, required(project, "project_id")?, &p, "mods").await?;
    let ctrl = net::Control::default();
    install(&db, &c, &entry, &ctrl).await?;
    let file = db.dir(&k)?.join("mods").join(required(&entry, "name")?);
    ensure!(
        inspect(&file)?["format"] == "fabric.mod.json",
        "Invalid mod"
    );
    let pack = dir.path().join("test.novapack");
    archive::export(&db.dir(&k)?, &db.profile()?, &pack, false)?;
    let other = archive::import(&db, &pack, false, &ctrl).await?;
    ensure!(
        db.dir(&other)?
            .join("mods")
            .join(required(&entry, "name")?)
            .is_file(),
        "Missing reinstalled mod"
    );
    Ok(())
}
