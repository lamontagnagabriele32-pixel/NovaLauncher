use super::*;
use net::hash;
use std::collections::HashSet;
use std::io::{Read, Write};
use walkdir::WalkDir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
const LIMIT: u64 = 8 << 30;
fn allowed(rel: &str, backup: bool) -> bool {
    let first = rel.split('/').next().unwrap_or("");
    matches!(first, "config" | "defaultconfigs")
        || backup
            && matches!(
                first,
                "mods" | "saves" | "shaderpacks" | "resourcepacks" | "options.txt" | "screenshots"
            )
}
pub fn export(base: &Path, profile: &V, out: &Path, backup: bool) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(out.parent().context("No output directory")?)?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    let opt = SimpleFileOptions::default();
    let mut entries = vec![];
    let mut total = 0;
    for entry in WalkDir::new(base).into_iter().filter_entry(|e| {
        e.depth() == 0
            || allowed(&e.file_name().to_string_lossy(), backup)
            || e.depth() > 1
            || matches!(
                e.file_name().to_str(),
                Some("mods" | "resourcepacks" | "shaderpacks")
            )
    }) {
        let e = entry?;
        ensure!(
            !e.path().is_symlink() && !e.file_type().is_symlink(),
            "Links cannot be exported"
        );
        if !e.file_type().is_file() {
            continue;
        }
        let rel = e
            .path()
            .strip_prefix(base)?
            .to_str()
            .context("Invalid path")?
            .replace('\\', "/");
        relative(&rel)?;
        let mut f = fs::File::open(e.path())?;
        let sha = hash(&mut f, 64)?;
        let include = allowed(&rel, backup);
        if !include && rel.ends_with(".disabled") {
            continue;
        }
        if !include {
            content(&rel)?;
            let url = required(&profile["sources"][&rel], "url")
                .context("Local files have no download source. Create a private backup instead.")?;
            ensure!(
                net::trusted(url)?.host_str() == Some("cdn.modrinth.com"),
                "Provider cannot be exported"
            );
        }
        if include {
            total += e.metadata()?.len();
            ensure!(
                total <= LIMIT && entries.len() < 19999,
                "Backup exceeds limits"
            );
            zip.start_file(format!("files/{rel}"), opt)?;
            std::io::copy(&mut fs::File::open(e.path())?, &mut zip)?;
        }
        entries.push(
            json!({"path":rel,"sha256":sha,"included":include,"source":profile["sources"][&rel]}),
        )
    }
    let mut manifest = json!({"format":1,"backup":backup,"files":entries});
    for k in [
        "name",
        "version",
        "loader",
        "build",
        "author",
        "description",
        "revision",
        "ram",
        "resolution",
    ] {
        manifest[k] = profile[k].clone()
    }
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    ensure!(bytes.len() <= 8 << 20, "Manifest too large");
    zip.start_file("nova.json", opt)?;
    zip.write_all(&bytes)?;
    zip.finish()?;
    temp.persist_noclobber(out)?;
    Ok(())
}
pub fn inspect(path: &Path) -> Result<V> {
    let mut zip = ZipArchive::new(fs::File::open(path)?)?;
    ensure!(zip.len() <= 20000, "Too many entries");
    let mut total = 0;
    let mut names = HashSet::new();
    let mut manifest = None;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let n = f.name()?.trim_end_matches('/').to_owned();
        relative(&n)?;
        ensure!(
            !f.is_symlink() && !f.encrypted() && names.insert(n.to_lowercase()),
            "Duplicate, encrypted or linked entry"
        );
        ensure!(
            f.size() <= LIMIT && f.size() <= 1000 * f.compressed_size().min(LIMIT) + 65536,
            "Unsafe compression ratio"
        );
        total += f.size();
        ensure!(total <= LIMIT, "Archive exceeds 8 GiB");
        if matches!(
            n.as_str(),
            "nova.json" | "modrinth.index.json" | "manifest.json"
        ) {
            ensure!(
                manifest.is_none() && f.size() <= 8 << 20,
                "Ambiguous or oversized manifest"
            );
            let mut buf = vec![];
            (&mut f).take((8 << 20) + 1).read_to_end(&mut buf)?;
            ensure!(buf.len() <= 8 << 20, "Manifest too large");
            let mut m: V = serde_json::from_slice(&buf)?;
            ensure!(m.is_object(), "Invalid manifest");
            m["kind"] = json!(n);
            manifest = Some(m)
        }
    }
    manifest.context("No supported manifest found")
}
pub async fn import(db: &Store, path: &Path, backup: bool, ctrl: &net::Control) -> Result<String> {
    let mut m = inspect(path)?;
    let curse = m["kind"] == "manifest.json";
    if curse {
        m = curseforge(&m, ctrl).await?;
    }
    let nova = m["kind"] == "nova.json";
    ensure!(
        backup == (nova && m["backup"] == true),
        "Backup and pack formats cannot be mixed"
    );
    let mut p = json!({"name":required(&m,"name")?,"description":m["description"],"author":m["author"],"revision":m["revision"],"ram":m["ram"],"resolution":m["resolution"],"loader":"Vanilla"});
    let temp = tempfile::tempdir_in(&db.root)?;
    let dest = temp.path();
    let mut files = vec![];
    let mut checks = vec![];
    let mut unique = HashSet::new();
    let mut zip = ZipArchive::new(fs::File::open(path)?)?;
    if nova {
        ensure!(m["format"] == 1, "Unknown NOVA format");
        for k in ["version", "loader", "build"] {
            p[k] = m[k].clone()
        }
        for e in m["files"].as_array().context("Missing files")? {
            let rel = required(e, "path")?;
            ensure!(
                unique.insert(rel.to_lowercase()) && unique.len() <= 19999,
                "Duplicate file or excessive references"
            );
            let to = dest.join(relative(rel)?);
            let digest = required(e, "sha256")?.to_owned();
            if e["included"] == true {
                ensure!(allowed(rel, backup), "Unsupported pack content");
                if backup && e["source"].is_object() {
                    p["sources"][rel] = e["source"].clone()
                }
                extract(&mut zip.by_name(&format!("files/{rel}"))?, &to)?
            } else {
                content(rel)?;
                let url=required(&e["source"],"url").context("Local files have no download source. Supply them separately or use a private backup.")?;
                ensure!(
                    net::trusted(url)?.host_str() == Some("cdn.modrinth.com"),
                    "Unsupported provider"
                );
                files.push(net::FileSpec {
                    url: url.into(),
                    path: to.clone(),
                    size: 0,
                    digest: digest.clone(),
                });
                p["sources"][rel] = e["source"].clone()
            }
            checks.push((to, digest))
        }
    } else {
        ensure!(
            m["kind"] == "modrinth.index.json",
            "CurseForge installation needs approved file access"
        );
        let d = &m["dependencies"];
        p["version"] = d["minecraft"].clone();
        for (k, l) in [
            ("fabric-loader", "Fabric"),
            ("quilt-loader", "Quilt"),
            ("forge", "Forge"),
            ("neoforge", "NeoForge"),
        ] {
            if d[k].is_string() {
                p["loader"] = json!(l);
                p["build"] = d[k].clone()
            }
        }
        let mut seen = HashSet::new();
        for e in m["files"].as_array().context("Missing files")? {
            if e["env"]["client"] == "unsupported" || e["env"]["client"] == "optional" {
                continue;
            }
            let rel = required(e, "path")?;
            content(rel)?;
            ensure!(seen.insert(rel.to_lowercase()), "Duplicate destination");
            let url = e["downloads"][0].as_str().context("Missing URL")?;
            ensure!(
                if curse {
                    matches!(
                        net::trusted(url)?.host_str(),
                        Some("edge.forgecdn.net" | "mediafilez.forgecdn.net")
                    )
                } else {
                    net::trusted(url)?.host_str() == Some("cdn.modrinth.com")
                },
                "Unsupported content host"
            );
            files.push(net::FileSpec {
                url: url.into(),
                path: dest.join(relative(rel)?),
                size: e["fileSize"].as_u64().unwrap_or(0),
                digest: required(&e["hashes"], if curse { "sha1" } else { "sha512" })?.into(),
            });
            p["sources"][rel] = json!({"url":url})
        }
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let fname = f.name()?;
            if let Some(rel) = fname
                .strip_prefix("overrides/")
                .or_else(|| fname.strip_prefix("client-overrides/"))
            {
                ensure!(allowed(rel, false), "Unsupported override");
                let to = dest.join(relative(rel)?);
                extract(&mut f, &to)?
            }
        }
    }
    game::version(required(&p, "version")?)?;
    ensure!(
        matches!(
            s(&p, "loader"),
            "Vanilla" | "Fabric" | "Quilt" | "Forge" | "NeoForge"
        ),
        "Unknown loader"
    );
    net::fetch(&net::client()?, files, 4, ctrl).await?;
    for (file, digest) in checks {
        ensure!(
            hash(fs::File::open(file)?, 64)? == digest,
            "Archive hash mismatch"
        )
    }
    let k = id();
    let final_dir = db.dir(&k)?;
    fs::create_dir_all(final_dir.parent().unwrap())?;
    for d in ["mods", "resourcepacks", "shaderpacks", "saves", "config"] {
        fs::create_dir_all(dest.join(d))?
    }
    ctrl.check().await?;
    fs::rename(dest, &final_dir)?;
    let tx = db.db.unchecked_transaction()?;
    db.put("profiles", &k, p)?;
    db.set("selected", &k)?;
    tx.commit()?;
    Ok(k)
}
async fn curseforge(m: &V, ctrl: &net::Control) -> Result<V> {
    ensure!(
        m["manifestType"] == "minecraftModpack"
            && m["manifestVersion"] == 1
            && m["overrides"] == "overrides",
        "Unsupported CurseForge format"
    );
    let key =
        std::env::var("NOVA_CURSEFORGE_KEY").context("CurseForge requires a licensed API key")?;
    let c = net::client()?;
    let mc = game::version(required(&m["minecraft"], "version")?)?;
    let mut d = json!({"minecraft":mc});
    if let Some(loader) = m["minecraft"]["modLoaders"]
        .as_array()
        .and_then(|a| a.iter().find(|r| r["primary"] == true))
    {
        let (kind, build) = required(loader, "id")?
            .split_once('-')
            .context("Missing loader version")?;
        let field = match kind {
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            "forge" => "forge",
            "neoforge" => "neoforge",
            _ => anyhow::bail!("Unknown loader"),
        };
        d[field] = json!(game::version(build)?);
    }
    let mut files = vec![];
    let refs = m["files"].as_array().context("Missing file references")?;
    ensure!(refs.len() <= 1000, "Too many references");
    for r in refs {
        ctrl.check().await?;
        if r["required"] == false {
            continue;
        }
        let project = r["projectID"].as_u64().context("Invalid project")?;
        let file = r["fileID"].as_u64().context("Invalid file")?;
        ctrl.status(format!(
            "Checking CurseForge permissions for {project} / {file}"
        ));
        let resp: V = c
            .get(format!(
                "https://api.curseforge.com/v1/mods/{project}/files/{file}"
            ))
            .header("x-api-key", &key)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let f = &resp["data"];
        ensure!(
            f["isAvailable"] == true && f["id"] == file && f["modId"] == project,
            "File unavailable"
        );
        let url = required(f, "downloadUrl")
            .context("The author has not enabled third-party downloads")?;
        let name = safe(required(f, "fileName")?)?;
        ensure!(
            name.ends_with(".jar"),
            "Only CurseForge mod JAR references are supported"
        );
        let hash = f["hashes"]
            .as_array()
            .and_then(|a| a.iter().find(|h| h["algo"] == 1))
            .context("No SHA-1 supplied")?;
        files.push(json!({"path":format!("mods/{name}"),"fileSize":f["fileLength"],"hashes":{"sha1":required(hash,"value")?},"downloads":[url]}));
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    Ok(json!({"kind":"modrinth.index.json","name":m["name"],"dependencies":d,"files":files}))
}
fn content(t: &str) -> Result<()> {
    ensure!(
        (t.starts_with("mods/") && t.ends_with(".jar"))
            || ((t.starts_with("resourcepacks/") || t.starts_with("shaderpacks/"))
                && t.ends_with(".zip")),
        "Unsupported content type"
    );
    Ok(())
}
fn extract(f: &mut impl Read, to: &Path) -> Result<()> {
    fs::create_dir_all(to.parent().unwrap())?;
    let mut out = fs::File::create_new(to)?;
    let n = std::io::copy(&mut f.take(LIMIT + 1), &mut out)?;
    ensure!(n <= LIMIT, "File too large");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths() {
        for path in [
            "../x",
            "a/../../b",
            "a\\..\\b",
            "C:/tmp",
            "a:x",
            "aux.txt",
            "a/./b",
            "/a",
        ] {
            assert!(relative(path).is_err(), "{path}")
        }
    }
    #[tokio::test]
    async fn roundtrip() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Store::open(tmp.path().into())?;
        let k = db.create(json!({"name":"A","loader":"Vanilla","version":"1.21"}))?;
        let path = db.dir(&k)?;
        fs::write(path.join("config/a"), "value")?;
        fs::write(path.join("saves/world"), "world")?;
        for backup in [false, true] {
            let out = tmp.path().join(id());
            export(&path, &db.get("profiles", &k)?, &out, backup)?;
            let new = import(&db, &out, backup, &net::Control::default()).await?;
            let restored = db.dir(&new)?;
            assert_eq!(fs::read_to_string(restored.join("config/a"))?, "value");
            assert_eq!(restored.join("saves/world").exists(), backup)
        }
        Ok(())
    }
}
#[test]
fn hostile_zip() -> Result<()> {
    for path in [
        "../outside",
        "a/b/../../../outside",
        "AUX.txt",
        "C:/temp/file",
        "dir/.. /escape",
    ] {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("test.zip");
        let mut w = ZipWriter::new(fs::File::create(&file)?);
        w.start_file("nova.json", SimpleFileOptions::default())?;
        w.write_all(b"{}")?;
        w.start_file(path, SimpleFileOptions::default())?;
        w.write_all(b"payload")?;
        w.finish()?;
        ensure!(inspect(&file).is_err(), "Accepted unsafe entry {path}");
    }
    Ok(())
}
