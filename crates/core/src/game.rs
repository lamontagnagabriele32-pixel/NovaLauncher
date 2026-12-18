use super::*;
use net::*;
use reqwest::Client;
use std::{
    collections::HashSet,
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
};
use walkdir::WalkDir;
pub const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub async fn versions(c: &Client) -> Result<Vec<V>> {
    let mut v = json_url(c, MANIFEST).await?;
    Ok(v["versions"]
        .take()
        .as_array()
        .context("Invalid catalog")?
        .clone())
}
/// Launch options that decide which optional client arguments are used.
#[derive(Default)]
pub struct Features {
    pub demo: bool,
    pub resolution: bool,
    pub quick_play_path: Option<String>,
    pub quick_play_singleplayer: Option<String>,
    pub quick_play_multiplayer: Option<String>,
    pub quick_play_realms: Option<String>,
}
fn os_version_matches(pattern: &str) -> bool {
    // Mojang only uses "^10\\." for modern Windows releases. Windows 11 keeps
    // the 10.x version family, so the rule still matches.
    let pattern = pattern.trim_start_matches('^').replace("\\.", "");
    pattern.starts_with("10")
}
fn os_matches(rule: &V) -> bool {
    let os = &rule["os"];
    if os.is_null() {
        return true;
    }
    if !os["name"].is_null() && !s(&os, "name").eq_ignore_ascii_case("windows") {
        return false;
    }
    if !os["arch"].is_null() && !matches!(s(&os, "arch"), "amd64" | "x86_64") {
        return false;
    }
    if !os["version"].is_null() && !os_version_matches(s(&os, "version")) {
        return false;
    }
    true
}
fn features_match(rule: &V, features: &Features) -> bool {
    let list = &rule["features"];
    if list.is_null() {
        return true;
    }
    let Some(items) = list.as_object() else {
        return false;
    };
    for (name, wanted) in items {
        let enabled = match name.as_str() {
            "is_demo_user" => features.demo,
            "has_custom_resolution" => features.resolution,
            // The version file uses this flag for the quick play path
            // argument alone. It belongs to the launcher only when a world
            // path is known, otherwise the client would read an empty path.
            "has_quick_plays_support" => features.quick_play_path.is_some(),
            "is_quick_play_singleplayer" => features.quick_play_singleplayer.is_some(),
            "is_quick_play_multiplayer" => features.quick_play_multiplayer.is_some(),
            "is_quick_play_realms" => features.quick_play_realms.is_some(),
            _ => false,
        };
        if wanted.as_bool().unwrap_or(false) != enabled {
            return false;
        }
    }
    true
}
/// A rule passes when an allow rule matches this system or when a disallow
/// rule does not. Every rule of an entry has to pass, like the reference
/// launcher does.
fn rule_passes(rule: &V, features: &Features) -> bool {
    let allow = s(rule, "action") == "allow";
    let matches = os_matches(rule) && features_match(rule, features);
    if allow { matches } else { !matches }
}
fn rule_allows(rules: &V, features: &Features) -> bool {
    let Some(list) = rules.as_array() else {
        return true;
    };
    list.iter().all(|rule| rule_passes(rule, features))
}
fn applies(v: &V) -> bool {
    rule_allows(&v["rules"], &Features::default())
}
/// The native libraries are published as jars with a classifier in the
/// coordinate, for example `org.lwjgl:lwjgl:3.3.1:natives-windows`.
fn native_classifier(name: &str) -> Option<&str> {
    let parts: Vec<&str> = name.split(':').collect();
    match parts.as_slice() {
        [_, _, _, classifier] => Some(classifier),
        _ => None,
    }
}
/// The native build that matches this machine. The rules in the version file
/// only name the operating system, so the architecture is decided here.
fn platform_natives() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "natives-windows-arm64",
        "x86" => "natives-windows-x86",
        _ => "natives-windows",
    }
}
pub(crate) fn loader_info(p: &V) -> Result<(&'static str, &'static str)> {
    match s(p, "loader") {
        "Fabric" => Ok((
            "https://meta.fabricmc.net/v2",
            "net.fabricmc.loader.impl.launch.knot.KnotClient",
        )),
        "Quilt" => Ok((
            "https://meta.quiltmc.org/v3",
            "org.quiltmc.loader.impl.launch.knot.KnotClient",
        )),
        _ => anyhow::bail!("This loader requires a separate installer and is unsupported"),
    }
}
pub fn version(t: &str) -> Result<&str> {
    ensure!(
        !t.is_empty()
            && t.len() < 80
            && t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b)),
        "Invalid version identifier"
    );
    safe(t)
}
fn substitute(text: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = &after[..end];
        match values.iter().find(|(name, _)| *name == key) {
            Some((_, value)) => out.push_str(value),
            None => {
                out.push_str("${");
                out.push_str(key);
                out.push('}');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}
/// The Mojang templates keep an option and its value in one string, so the
/// template is split before the placeholders are filled in. That keeps paths
/// that contain spaces intact.
fn push(out: &mut Vec<String>, text: &str, values: &[(&str, String)]) {
    for token in text.split_whitespace() {
        out.push(substitute(token, values));
    }
}
fn server_args(address: &str) -> Result<Vec<String>> {
    let (host, port) = address
        .rsplit_once(':')
        .map(|(host, port)| (host, port))
        .unwrap_or((address, "25565"));
    ensure!(
        !host.is_empty()
            && host.len() <= 253
            && host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
            && port.parse::<u16>().is_ok_and(|p| p > 0),
        "Invalid server address"
    );
    Ok(vec![
        "--server".into(),
        host.into(),
        "--port".into(),
        port.into(),
    ])
}
/// Looks for an option in the game arguments. The value of a rule entry can
/// be a single string or a list of strings.
fn has_option(list: &V, name: &str) -> bool {
    let Some(items) = list.as_array() else {
        return false;
    };
    items.iter().any(|item| match &item["value"] {
        V::String(text) => text.contains(name),
        V::Array(values) => values
            .iter()
            .filter_map(V::as_str)
            .any(|text| text.contains(name)),
        _ => false,
    })
}
fn expand(list: &V, features: &Features, values: &[(&str, String)]) -> Vec<String> {
    let mut out = vec![];
    let Some(items) = list.as_array() else {
        return out;
    };
    for item in items {
        if let Some(text) = item.as_str() {
            push(&mut out, text, values);
            continue;
        }
        if !rule_allows(&item["rules"], features) {
            continue;
        }
        match &item["value"] {
            V::String(text) => push(&mut out, text, values),
            V::Array(list) => {
                for entry in list {
                    if let Some(text) = entry.as_str() {
                        push(&mut out, text, values)
                    }
                }
            }
            _ => {}
        }
    }
    out
}
async fn loader(
    c: &Client,
    p: &mut V,
    cache: &Path,
    game_dir: &Path,
    files: &mut Vec<FileSpec>,
    java: &Path,
    ctrl: &Control,
) -> Result<(String, Vec<String>, Vec<String>, Option<String>)> {
    if s(p, "loader") == "Vanilla" {
        return Ok(("net.minecraft.client.main.Main".into(), vec![], vec![], None));
    }
    if matches!(s(p, "loader"), "Forge" | "NeoForge") {
        let installer = editions::installer(c, cache, p, ctrl).await?;
        let temp = tempfile::tempdir_in(cache)?;
        prepare_official_dir(cache, temp.path(), required(p, "version")?)?;
        let output = Command::new(java)
            .creation_flags(0x08000000)
            .arg("-jar")
            .arg(&installer)
            .arg("--installClient")
            .arg(temp.path())
            .output()
            .context("Loader processor failed to start")?;
        ensure!(
            output.status.success(),
            "Loader processor failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let profile = jar_json(&installer, "version.json")?;
        let id = required(&profile, "id")?;
        let generated = match s(p, "loader") {
            "Forge" => temp.path().join("libraries").join("net/minecraftforge/forge")
                .join(format!("{}-{}", required(p, "version")?, required(p, "build")?))
                .join(format!(
                    "forge-{}-{}-client.jar",
                    required(p, "version")?,
                    required(p, "build")?
                )),
            "NeoForge" => temp.path().join("libraries").join("net/neoforged/neoforge")
                .join(required(p, "build")?)
                .join(format!("neoforge-{}-universal.jar", required(p, "build")?)),
            _ => unreachable!(),
        };
        let profile_jar = temp.path().join("versions").join(id).join(format!("{id}.jar"));
        fs::create_dir_all(profile_jar.parent().context("Missing profile jar folder")?)?;
        fs::copy(generated, &profile_jar)?;
        copy_tree(&temp.path().join("versions"), &game_dir.join("versions"))?;
        copy_tree(&temp.path().join("libraries"), &game_dir.join("libraries"))?;
        write_profile(game_dir, &profile)?;
        let parts = profile_parts(c, &profile, game_dir, files).await?;
        return Ok((
            parts.0,
            parts.1,
            parts.2,
            Some(required(&profile, "id")?.into()),
        ));
    }
    if s(p, "loader") == "OptiFine" {
        let jar = editions::installer(c, cache, p, ctrl).await?;
        let mc = required(p, "version")?;
        let b = required(p, "build")?;
        let id = format!("{mc}-OptiFine_HD_U_{b}");
        let rel = format!("optifine/OptiFine/{mc}_HD_U_{b}/OptiFine-{mc}_HD_U_{b}.jar");
        let path = game_dir.join("libraries").join(relative(&rel)?);
        fs::create_dir_all(path.parent().context("Missing OptiFine destination")?)?;
        fs::copy(&jar, &path)?;
        let digest = hash(fs::File::open(&path)?, 40)?;
        let profile = json!({
            "id": id,
            "inheritsFrom": mc,
            "type":"release",
            "mainClass":"net.minecraft.client.main.Main",
            "arguments":{"game":[],"jvm":[]},
            "libraries":[{
                "name":format!("optifine:OptiFine:{mc}_HD_U_{b}"),
                "downloads":{"artifact":{
                    "path":rel,
                    "url":"https://optifine.net/",
                    "sha1":digest,
                    "size":path.metadata()?.len()
                }}
            }]
        });
        write_profile(game_dir, &profile)?;
        let parts = profile_parts(c, &profile, game_dir, files).await?;
        return Ok((
            parts.0,
            parts.1,
            parts.2,
            Some(required(&profile, "id")?.into()),
        ));
    }
    let (host, main) = loader_info(p)?;
    let mc = version(required(p, "version")?)?;
    let list = json_url(c, &format!("{host}/versions/loader/{mc}")).await?;
    let l = list
        .as_array()
        .context("Invalid loader response")?
        .iter()
        .find(|r| {
            if s(p, "build").is_empty() {
                r["loader"]["stable"] != false && !s(&r["loader"], "version").contains('-')
            } else {
                r["loader"]["version"] == p["build"]
            }
        })
        .context("No matching loader for this version")?;
    let build = version(required(&l["loader"], "version")?)?;
    let profile = json_url(
        c,
        &format!("{host}/versions/loader/{mc}/{build}/profile/json"),
    )
    .await?;
    ensure!(
        profile["inheritsFrom"] == mc && profile["mainClass"] == main,
        "Unsupported loader profile"
    );
    p["build"] = json!(build);
    for lib in profile["libraries"]
        .as_array()
        .context("Missing loader libraries")?
    {
        let parts = required(lib, "name")?
            .split(':')
            .map(version)
            .collect::<Result<Vec<_>>>()?;
        let [group, name, ver] = parts[..] else {
            anyhow::bail!("Unsupported library coordinate")
        };
        let rel = format!("{}/{name}/{ver}/{name}-{ver}.jar", group.replace('.', "/"));
        let url = format!("{}{rel}", required(lib, "url")?);
        trusted(&url)?;
        let digest = if s(lib, "sha1").is_empty() {
            c.get(format!("{url}.sha1"))
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?
                .split_whitespace()
                .next()
                .unwrap_or("")
                .into()
        } else {
            s(lib, "sha1").into()
        };
        files.push(FileSpec {
            url,
            digest,
            path: cache.join("loader").join(relative(&rel)?),
            size: lib["size"].as_u64().unwrap_or(0),
        })
    }
    // The loader profile names the emulated Minecraft entry point. The value
    // keeps its spaces, so it is passed exactly as the publisher wrote it.
    let mut extra = vec![];
    for arg in profile["arguments"]["jvm"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
    {
        if arg.starts_with("-DFabricMcEmu=") || arg.starts_with("-DQuiltMcEmu=") {
            extra.push(arg.to_owned());
        }
    }
    Ok((main.into(), extra, vec![], None))
}
fn jar_json(path: &Path, name: &str) -> Result<V> {
    let mut jar = zip::ZipArchive::new(fs::File::open(path)?)?;
    let mut entry = jar.by_name(name).context("Missing loader profile")?;
    Ok(serde_json::from_reader(&mut entry)?)
}
fn prepare_official_dir(cache: &Path, game_dir: &Path, mc: &str) -> Result<()> {
    let versions = game_dir.join("versions").join(mc);
    fs::create_dir_all(&versions)?;
    fs::copy(cache.join("version.json"), versions.join(format!("{mc}.json")))?;
    fs::copy(cache.join("client.jar"), versions.join(format!("{mc}.jar")))?;
    fs::write(
        game_dir.join("launcher_profiles.json"),
        json!({
            "profiles": {
                "nova": {
                    "name": "NOVA",
                    "lastVersionId": mc,
                    "gameDir": game_dir.display().to_string()
                }
            }
        })
        .to_string(),
    )?;
    Ok(())
}
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    ensure!(from.is_dir(), "Loader processor did not create {}", from.display());
    for entry in WalkDir::new(from) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(from)?;
        let target = to.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(target)?;
        } else {
            fs::create_dir_all(target.parent().context("Missing copy destination")?)?;
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
fn write_profile(game_dir: &Path, profile: &V) -> Result<()> {
    let id = required(profile, "id")?;
    let folder = game_dir.join("versions").join(id);
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{id}.json"));
    let mut file = fs::File::create(path)?;
    serde_json::to_writer(&mut file, profile)?;
    file.sync_all()?;
    Ok(())
}
#[cfg(test)]
fn installed_profile(
    game_dir: &Path,
    mc: &str,
    build: &str,
    loader: &str,
) -> Result<V> {
    let versions = game_dir.join("versions");
    let mut found = vec![];
    for entry in fs::read_dir(&versions).context("Loader installer did not create versions")? {
        let entry = entry?;
        let path = entry.path().join(format!("{}.json", entry.file_name().to_string_lossy()));
        let Ok(bytes) = fs::read(path) else { continue };
        let Ok(v) = serde_json::from_slice::<V>(&bytes) else { continue };
        let id = s(&v, "id");
        let lower = id.to_lowercase();
        if v["inheritsFrom"] == mc
            && id.contains(build)
            && lower.contains(&loader.to_lowercase())
        {
            found.push(v);
        }
    }
    found.pop().context("Loader installer did not create a matching profile")
}
fn profile_arguments(list: &V) -> Vec<String> {
    let mut out = vec![];
    let Some(items) = list.as_array() else { return out };
    for item in items {
        if let Some(text) = item.as_str() {
            out.push(text.into());
            continue;
        }
        if !rule_allows(&item["rules"], &Features::default()) {
            continue;
        }
        match &item["value"] {
            V::String(text) => out.push(text.into()),
            V::Array(values) => out.extend(values.iter().filter_map(V::as_str).map(str::to_owned)),
            _ => {}
        }
    }
    out
}
async fn profile_parts(
    c: &Client,
    profile: &V,
    game_dir: &Path,
    files: &mut Vec<FileSpec>,
) -> Result<(String, Vec<String>, Vec<String>)> {
    let main = required(profile, "mainClass")?.to_owned();
    let jvm = profile_arguments(&profile["arguments"]["jvm"]);
    let game = profile_arguments(&profile["arguments"]["game"]);
    let Some(libraries) = profile["libraries"].as_array() else {
        return Ok((main, jvm, game));
    };
    for lib in libraries.iter().filter(|l| applies(l)) {
        let name = required(lib, "name")?;
        if let Some(classifier) = native_classifier(name) {
            if classifier.starts_with("natives-") && classifier != platform_natives() {
                continue;
            }
        }
        let artifact = &lib["downloads"]["artifact"];
        if !artifact["url"].is_null() {
            let path = game_dir
                .join("libraries")
                .join(relative(required(artifact, "path")?)?);
            files.push(FileSpec::from(artifact, path)?);
            continue;
        }
        let parts: Vec<_> = name.split(':').map(version).collect::<Result<_>>()?;
        let [group, name, ver] = parts[..] else {
            anyhow::bail!("Unsupported loader library")
        };
        let rel = format!("{}/{name}/{ver}/{name}-{ver}.jar", group.replace('.', "/"));
        let path = game_dir.join("libraries").join(relative(&rel)?);
        if path.is_file() {
            continue;
        }
        let url = format!("{}{}", required(lib, "url")?, rel);
        let digest = if s(lib, "sha1").is_empty() {
            String::from_utf8(metadata(c, &format!("{url}.sha1")).await?)?
                .split_whitespace()
                .next()
                .context("Missing loader checksum")?
                .to_owned()
        } else {
            s(lib, "sha1").into()
        };
        files.push(FileSpec {
            url,
            path,
            digest,
            size: lib["size"].as_u64().unwrap_or(0),
        });
    }
    Ok((main, jvm, game))
}
async fn runtime(
    c: &Client,
    ctrl: &Control,
    cache: &Path,
    component: &str,
    limit: usize,
) -> Result<PathBuf> {
    const RUNTIMES: &str = "https://piston-meta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
    let runtime = cache.join("runtime").join(version(component)?);
    let catalog = json_url(c, RUNTIMES).await?;
    let manifest = &catalog["windows-x64"][component][0]["manifest"];
    let path = runtime.join("runtime.json");
    let meta = FileSpec::from(manifest, path.clone())
        .context("No Mojang runtime available. Choose java.exe in Library.")?;
    ensure!(
        trusted(&meta.url)?.host_str() == Some("piston-meta.mojang.com"),
        "Unexpected runtime metadata host"
    );
    fetch(c, vec![meta], 1, ctrl).await?;
    let v: V = serde_json::from_slice(&fs::read(path)?)?;
    let mut files = vec![];
    let mut java = None;
    for (rel, item) in v["files"].as_object().context("Missing runtime files")? {
        let to = runtime.join(relative(rel)?);
        match s(item, "type") {
            "directory" => fs::create_dir_all(to)?,
            "file" => {
                let spec = FileSpec::from(&item["downloads"]["raw"], to.clone())?;
                ensure!(
                    trusted(&spec.url)?.host_str() == Some("piston-data.mojang.com"),
                    "Unexpected runtime host"
                );
                if rel == "bin/java.exe" {
                    java = Some(to)
                }
                files.push(spec)
            }
            _ => anyhow::bail!("Unsupported Java runtime link"),
        }
    }
    fetch(c, files, limit, ctrl).await?;
    java.context("Runtime lacks java.exe")
}
pub async fn prepare(
    db: &Store,
    c: &Client,
    ctrl: &Control,
    p: &mut V,
    user: Option<auth::Session>,
    server: Option<String>,
) -> Result<()> {
    let key = required(p, "id")?.to_owned();
    let base = db.dir(&key)?;
    let mc = version(required(p, "version")?)?.to_owned();
    let limit = db.setting("parallel")?.parse().unwrap_or(6);
    ctrl.status("Resolving Minecraft metadata…");
    let entry = versions(c)
        .await?
        .into_iter()
        .find(|x| x["id"] == mc)
        .context("Version missing from Mojang catalog")?;
    let cache = base.join(".nova");
    let meta = cache.join("version.json");
    fetch(c, vec![FileSpec::from(&entry, meta.clone())?], limit, ctrl).await?;
    let v: V = serde_json::from_slice(&fs::read(meta)?)?;
    ensure!(
        v["mainClass"] == "net.minecraft.client.main.Main" && v["arguments"]["game"].is_array(),
        "Only modern Java Edition profiles are supported"
    );
    let major = v["javaVersion"]["majorVersion"]
        .as_u64()
        .context("Unknown Java version")?;
    ensure!(
        major >= 17,
        "Legacy Java and native extraction are unsupported"
    );
    let assets = cache.join("assets");
    let idx = safe(required(&v["assetIndex"], "id")?)?;
    let index = assets.join("indexes").join(format!("{idx}.json"));
    fetch(
        c,
        vec![FileSpec::from(&v["assetIndex"], index.clone())?],
        limit,
        ctrl,
    )
    .await?;
    let objects: V = serde_json::from_slice(&fs::read(index)?)?;
    let mut files = vec![];
    let java = if s(p, "java").is_empty() {
        ctrl.status("Checking the Mojang Java runtime…");
        runtime(
            c,
            ctrl,
            &cache,
            required(&v["javaVersion"], "component")?,
            limit,
        )
        .await?
    } else {
        PathBuf::from(required(p, "java")?)
    };
    ctrl.check().await?;
    ensure!(
        java.is_absolute() && java.file_name().is_some_and(|x| x == "java.exe"),
        "Choose an absolute java.exe path"
    );
    let check = Command::new(&java)
        .creation_flags(0x08000000)
        .arg("-version")
        .output()
        .context("Install Java or choose java.exe in Library")?;
    ensure!(
        String::from_utf8_lossy(&check.stderr).contains(&format!("version \"{major}.")),
        "Choose Java {major} in Library"
    );
    for lib in v["libraries"]
        .as_array()
        .context("No libraries")?
        .iter()
        .filter(|l| applies(l))
    {
        ensure!(
            lib["natives"].is_null(),
            "Older extracted natives are unsupported"
        );
        // Only the native build of this architecture may reach the classpath.
        // The game unpacks the libraries from these jars on its own.
        if let Some(classifier) = native_classifier(required(lib, "name")?) {
            if classifier.starts_with("natives-") && classifier != platform_natives() {
                continue;
            }
        }
        let a = &lib["downloads"]["artifact"];
        let path = cache
            .join("libraries")
            .join(relative(required(a, "path")?)?);
        files.push(FileSpec::from(a, path)?)
    }
    files.push(FileSpec::from(
        &v["downloads"]["client"],
        cache.join("client.jar"),
    )?);
    fetch(c, files.clone(), limit, ctrl).await?;
    let (main, extra_jvm, extra_game, profile_id) =
        loader(c, p, &cache, &base, &mut files, &java, ctrl).await?;
    let version_name = match s(p, "loader") {
        "Forge" => format!("{mc}-forge-{}", required(p, "build")?),
        "NeoForge" => format!("neoforge-{}", required(p, "build")?),
        "OptiFine" => format!("{mc}-OptiFine_HD_U_{}", required(p, "build")?),
        "Fabric" => format!("fabric-loader-{}-{mc}", required(p, "build")?),
        "Quilt" => format!("quilt-loader-{}-{mc}", required(p, "build")?),
        _ => mc.clone(),
    };
    let profile_jar = profile_id
        .filter(|_| matches!(s(p, "loader"), "Forge" | "NeoForge"))
        .map(|id| base.join("versions").join(&id).join(format!("{id}.jar")));
    if let Some(path) = &profile_jar {
        ensure!(path.is_file(), "Loader processor did not create {}", path.display());
    }
    if profile_jar.is_some() {
        files.retain(|f| f.path != cache.join("client.jar"));
    }
    let cp = std::env::join_paths(
        files.iter().map(|f| &f.path).chain(profile_jar.iter()),
    )?;
    let sep = if cfg!(windows) { ";" } else { ":" };
    // The template needs the classpath as text, the argument needs it as a path.
    let cp_text = cp.to_string_lossy().into_owned();
    let mut seen = HashSet::new();
    for o in objects["objects"]
        .as_object()
        .context("Invalid asset list")?
        .values()
    {
        let h = required(o, "hash")?;
        ensure!(
            h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid asset hash"
        );
        if !seen.insert(h) {
            continue;
        }
        let rel = format!("{}/{h}", &h[..2]);
        files.push(FileSpec {
            url: format!("https://resources.download.minecraft.net/{rel}"),
            path: assets.join("objects").join(&rel),
            digest: h.into(),
            size: o["size"].as_u64().unwrap_or(0),
        })
    }
    fetch(c, files, limit, ctrl).await?;
    ctrl.check().await?;
    p["installed"] = json!(now());
    p["javaMajor"] = json!(major);
    db.put("installations", &key, p.clone())?;
    db.put("profiles", &key, p.clone())?;
    let Some(user) = user else { return Ok(()) };
    let ram = p["ram"].as_u64().unwrap_or(4096).clamp(512, 65536);
    let natives = cache.join("natives");
    fs::create_dir_all(&natives)?;
    for sub in ["java", "jna", "lwjgl", "netty"] {
        fs::create_dir_all(natives.join(sub))?;
    }
    let resolution = s(p, "resolution")
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
        .filter(|(w, h)| *w >= 240 && *h >= 240);
    let features = Features {
        demo: false,
        resolution: resolution.is_some(),
        quick_play_multiplayer: server.clone(),
        ..Default::default()
    };
    if server.is_some() {
        ensure!(
            has_option(&v["arguments"]["game"], "--quickPlayMultiplayer"),
            "Quick Play unavailable for this version"
        );
    }
    let (width, height) = resolution.unwrap_or((854, 480));
    let values: Vec<(&str, String)> = vec![
        ("natives_directory", natives.display().to_string()),
        ("launcher_name", "nova".into()),
        ("launcher_version", env!("CARGO_PKG_VERSION").into()),
        ("classpath", cp_text.clone()),
        ("auth_player_name", user.name.clone()),
        ("version_name", version_name),
        ("game_directory", base.display().to_string()),
        ("assets_root", assets.display().to_string()),
        ("assets_index_name", idx.to_owned()),
        ("auth_uuid", user.uuid.clone()),
        ("auth_access_token", user.token.clone()),
        ("clientid", user.client.clone()),
        ("auth_xuid", user.xuid.clone()),
        (
            "user_type",
            if user.offline { "legacy".into() } else { "msa".into() },
        ),
        ("version_type", s(&v, "type").into()),
        ("user_properties", "{}".into()),
        ("profile_properties", "{}".into()),
        ("resolution_width", width.to_string()),
        ("resolution_height", height.to_string()),
        (
            "game_assets",
            assets.join("virtual").join("legacy").display().to_string(),
        ),
        ("auth_session", user.token.clone()),
        ("library_directory", base.join("libraries").display().to_string()),
        ("classpath_separator", sep.into()),
        ("quickPlayPath", features.quick_play_path.clone().unwrap_or_default()),
        (
            "quickPlaySingleplayer",
            features.quick_play_singleplayer.clone().unwrap_or_default(),
        ),
        (
            "quickPlayMultiplayer",
            features.quick_play_multiplayer.clone().unwrap_or_default(),
        ),
        (
            "quickPlayRealms",
            features.quick_play_realms.clone().unwrap_or_default(),
        ),
    ];
    ensure!(
        v["arguments"]["jvm"].is_array() && v["arguments"]["game"].is_array(),
        "Missing launch arguments"
    );
    let mut jvm = expand(&v["arguments"]["jvm"], &features, &values);
    jvm.retain(|a| !a.is_empty());
    jvm.extend(extra_jvm.into_iter().map(|a| {
        let arg = substitute(&a, &values);
        if matches!(s(p, "loader"), "Forge" | "NeoForge")
            && arg.starts_with("-DignoreList=")
            && !arg.contains("client-srg.jar")
        {
            arg.replacen("client-extra,", "client-extra,client-srg.jar,", 1)
        } else {
            arg
        }
    }));
    if !jvm.iter().any(|a| a == "-cp") {
        jvm.push("-cp".into());
        jvm.push(cp_text);
    }
    let mut game = expand(&v["arguments"]["game"], &features, &values);
    for arg in extra_game {
        push(&mut game, &arg, &values);
    }
    if let Some(address) = server {
        game.extend(server_args(&address)?);
    }
    let mut args = Vec::with_capacity(game.len());
    let mut index = 0;
    while index < game.len() {
        let arg = &game[index];
        // Optional credentials are left out when the session has none.
        if matches!(arg.as_str(), "--clientId" | "--xuid")
            && game.get(index + 1).map(String::as_str).unwrap_or("").is_empty()
        {
            index += 2;
            continue;
        }
        args.push(arg.clone());
        index += 1;
    }
    let mut cmd = Command::new(java);
    cmd.creation_flags(0x08000000)
        .current_dir(&base)
        .arg(format!("-Xmx{ram}M"))
        .args(&jvm)
        .arg(main)
        .args(&args);
    ctrl.check().await?;
    let mut child = cmd.spawn().context("Java failed to start")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    p["played"] = json!(now());
    db.put("profiles", &key, p.clone())?;
    Ok(())
}
#[test]
fn rules() {
    assert!(!applies(
        &json!({"rules":[{"action":"allow","os":{"name":"linux"}}]})
    ));
    assert!(applies(
        &json!({"rules":[{"action":"allow"},{"action":"disallow","os":{"name":"osx"}}]})
    ));
    assert!(!applies(
        &json!({"rules":[{"action":"disallow","os":{"name":"windows"}}]})
    ));
    assert!(applies(
        &json!({"rules":[{"action":"disallow","os":{"name":"osx"}}]})
    ));
    assert!(version("../foo").is_err())
}
#[test]
fn native_selection() {
    assert_eq!(
        native_classifier("org.lwjgl:lwjgl:3.3.1:natives-windows"),
        Some("natives-windows")
    );
    assert_eq!(native_classifier("org.lwjgl:lwjgl:3.3.1"), None);
    assert!(platform_natives().starts_with("natives-windows"));
}
#[test]
fn template_arguments() {
    let v = json!({
        "id": "1.20.1",
        "type": "release",
        "arguments": {
            "game": [
                "--username ${auth_player_name}",
                "--version ${version_name}",
                "--uuid ${auth_uuid}",
                "--accessToken ${auth_access_token}",
                "--clientId ${clientid}",
                "--xuid ${auth_xuid}",
                "--userType ${user_type}",
                "--versionType ${version_type}",
                {"rules": [{"action": "allow", "features": {"is_demo_user": true}}], "value": "--demo"},
                {"rules": [{"action": "allow", "features": {"has_custom_resolution": true}}], "value": ["--width", "${resolution_width}", "--height", "${resolution_height}"]},
                {"rules": [{"action": "allow", "features": {"is_quick_play_multiplayer": true}}], "value": ["--quickPlayMultiplayer", "${quickPlayMultiplayer}"]}
            ],
            "jvm": [
                {"rules": [{"action": "allow", "os": {"name": "osx"}}], "value": "-XstartOnFirstThread"},
                {"rules": [{"action": "allow", "os": {"name": "windows"}}], "value": "-XX:HeapDumpPath=x.heapdump"},
                "-cp ${classpath}"
            ]
        }
    });
    let values = vec![
        ("auth_player_name", "Orbit".into()),
        ("version_name", "1.20.1".into()),
        ("auth_uuid", "e3446134-a53c-3b58-89d4-bc545f1d9091".into()),
        ("auth_access_token", "0".into()),
        ("clientid", "".into()),
        ("auth_xuid", "".into()),
        ("user_type", "legacy".into()),
        ("version_type", "release".into()),
        ("resolution_width", "1280".into()),
        ("resolution_height", "720".into()),
        ("quickPlayMultiplayer", "localhost:25565".into()),
        ("classpath", "C:\\Games\\client.jar".into()),
    ];
    let features = Features {
        resolution: true,
        quick_play_multiplayer: Some("localhost:25565".into()),
        ..Default::default()
    };
    let game = expand(&v["arguments"]["game"], &features, &values);
    assert_eq!(game[0], "--username");
    assert_eq!(game[1], "Orbit");
    assert!(game.contains(&"--userType".to_string()));
    assert!(game.contains(&"legacy".to_string()));
    assert!(game.contains(&"--width".to_string()));
    assert!(game.contains(&"1280".to_string()));
    assert!(game.contains(&"--quickPlayMultiplayer".to_string()));
    assert!(!game.contains(&"--demo".to_string()));
    let jvm = expand(&v["arguments"]["jvm"], &features, &values);
    assert_eq!(
        jvm,
        vec![
            "-XX:HeapDumpPath=x.heapdump",
            "-cp",
            "C:\\Games\\client.jar"
        ]
    );
}
#[test]
fn direct_server_arguments() -> Result<()> {
    assert_eq!(
        server_args("localhost:25565")?,
        ["--server", "localhost", "--port", "25565"]
    );
    assert_eq!(
        server_args("play.example.com")?,
        ["--server", "play.example.com", "--port", "25565"]
    );
    assert!(server_args("bad host:25565").is_err());
    assert!(server_args("localhost:0").is_err());
    Ok(())
}
#[tokio::test]
#[ignore]
async fn live_catalog() -> Result<()> {
    let c = client()?;
    let versions = versions(&c).await?;
    let release = versions.iter().find(|x| x["type"] == "release").unwrap();
    let tmp = tempfile::tempdir()?;
    let f = FileSpec::from(release, tmp.path().join("v.json"))?;
    fetch(&c, vec![f.clone()], 1, &Control::default()).await?;
    assert!(f.valid()?);
    Ok(())
}
#[tokio::test]
#[ignore]
async fn live_install() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = Store::open(tmp.path().into())?;
    db.create(
        json!({"name":"Integration test","version":"1.21.1","loader":"Fabric","build":"0.16.10"}),
    )?;
    let mut p = db.profile()?;
    let c = client()?;
    let ctrl = Control::default();
    prepare(&db, &c, &ctrl, &mut p, None, None).await?;
    let client = db.dir(required(&p, "id")?)?.join(".nova/client.jar");
    ensure!(client.metadata()?.len() > 1000000, "Invalid client");
    fs::write(&client, b"broken")?;
    prepare(&db, &c, &ctrl, &mut p, None, None).await?;
    ensure!(client.metadata()?.len() > 1000000, "Repair failed");
    Ok(())
}
/// Starts the installed game with a local identity and waits for the client
/// log to show that the window opened. This is the real end to end check of
/// free play.
#[tokio::test]
#[ignore]
async fn live_offline_launch() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing LocalAppData")?)
        .join("NovaLauncher");
    let db = Store::open(root)?;
    let mut p = db
        .list("profiles")?
        .into_iter()
        .find(|p| p["installed"].is_string())
        .context("No installed profile to launch")?;
    let user = auth::local("NovaTester")?;
    let c = client()?;
    let ctrl = Control::default();
    let dir = db.dir(required(&p, "id")?)?;
    let log = dir.join("logs").join("latest.log");
    let _ = fs::remove_file(&log);
    prepare(&db, &c, &ctrl, &mut p, Some(user), None).await?;
    let mut text = String::new();
    for _ in 0..180 {
        if let Ok(bytes) = fs::read(&log) {
            text = String::from_utf8_lossy(&bytes).into_owned();
            if text.contains("textures-atlas") || text.contains("OpenGL initialized") {
                break;
            }

        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    ensure!(
        text.contains("NovaTester") && !text.contains("Exception in thread \"main\""),
        "The client did not reach the main window:\n{text}"
    );
    Ok(())
}

/// Installs each supported loader inside a NOVA profile without the official
/// launcher. This live check is intentionally ignored because it downloads
/// complete clients and loader installers.
#[tokio::test]
#[ignore]
async fn live_internal_loaders() -> Result<()> {
    let c = client()?;
    let ctrl = Control::default();
    for (loader, mc, build) in [
        ("Forge", "1.20.1", "47.4.28"),
        ("NeoForge", "1.21.1", "21.1.200"),
        ("OptiFine", "1.20.1", "I6"),
    ] {
        let tmp = tempfile::tempdir()?;
        let db = Store::open(tmp.path().into())?;
        db.create(json!({
            "name": format!("{loader} integration"),
            "version": mc,
            "loader": loader,
            "build": build,
        }))?;
        let mut p = db.profile()?;
        prepare(&db, &c, &ctrl, &mut p, None, None).await?;
        let dir = db.dir(required(&p, "id")?)?;
        ensure!(
            dir.join("versions").is_dir(),
            "{loader} did not create a version profile"
        );
        ensure!(
            installed_profile(&dir, mc, build, loader).is_ok(),
            "{loader} profile was not discovered"
        );
        let log = dir.join("logs").join("latest.log");
        let _ = fs::remove_file(&log);
        prepare(
            &db,
            &c,
            &ctrl,
            &mut p,
            Some(auth::local("NovaTester")?),
            None,
        )
        .await?;
        let mut text = String::new();
        for _ in 0..180 {
            if let Ok(bytes) = fs::read(&log) {
                text = String::from_utf8_lossy(&bytes).into_owned();
                if text.contains("textures-atlas") || text.contains("OpenGL initialized") {
                    break;
                }

            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        ensure!(
            text.contains("NovaTester") && !text.contains("Exception in thread \"main\""),
            "{loader} did not reach the main window:\n{text}"
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore]
async fn live_forge_server_connect() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = Store::open(tmp.path().into())?;
    db.create(json!({
        "name": "Forge server test",
        "version": "1.20.1",
        "loader": "Forge",
        "build": "47.4.28",
    }))?;
    let mut p = db.profile()?;
    let c = client()?;
    let ctrl = Control::default();
    let dir = db.dir(required(&p, "id")?)?;
    let log = dir.join("logs").join("latest.log");
    let _ = fs::remove_file(&log);
    prepare(
        &db,
        &c,
        &ctrl,
        &mut p,
        Some(auth::local("NovaTester")?),
        Some("localhost:25565".into()),
    )
    .await?;
    let mut text = String::new();
    for _ in 0..180 {
        if let Ok(bytes) = fs::read(&log) {
            text = String::from_utf8_lossy(&bytes).into_owned();
            if text.contains("textures-atlas") || text.contains("OpenGL initialized") {
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    ensure!(
        text.contains("--quickPlayMultiplayer")
            && text.contains("localhost:25565")
            && !text.contains("Exception in thread \"main\""),
        "Direct server arguments did not reach the client:\n{text}"
    );
    Ok(())
}
