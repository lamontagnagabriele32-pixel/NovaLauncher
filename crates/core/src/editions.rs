use super::*;
use net::{Control, FileSpec, json_url, metadata};
use reqwest::Client;
pub const LOADERS: [&str; 6] = [
    "Vanilla", "OptiFine", "Forge", "Fabric", "NeoForge", "Quilt",
];
pub fn external(l: &str) -> bool {
    let _ = l;
    false
}
fn push(cat: &mut V, l: &str, mc: &str, b: &str) {
    if game::version(mc).is_err()
        || game::version(b).is_err()
        || !cat["games"]
            .as_array()
            .is_some_and(|a| a.iter().any(|g| g == mc))
    {
        return;
    }
    let arr = &mut cat[l][mc];
    if arr.is_null() {
        *arr = json!([])
    }
    if let Some(a) = arr.as_array_mut() {
        if !a.iter().any(|x| x == b) {
            a.push(json!(b))
        }
    }
}
fn neo_game(build: &str) -> Option<String> {
    let nums = build
        .split('-')
        .next()?
        .split('.')
        .map(|x| x.parse::<u32>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?;
    Some(match nums[..] {
        [major @ 20..=21, minor, _] => {
            if minor == 0 {
                format!("1.{major}")
            } else {
                format!("1.{major}.{minor}")
            }
        }
        [year @ 26..=99, release, patch, _] => {
            if patch == 0 {
                format!("{year}.{release}")
            } else {
                format!("{year}.{release}.{patch}")
            }
        }
        _ => return None,
    })
}
pub async fn catalog(c: &Client) -> Result<V> {
    let (versions, promos, neo, opt, fabric, quilt, fl, ql, xml) = tokio::try_join!(
        game::versions(c),
        json_url(
            c,
            "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json"
        ),
        json_url(
            c,
            "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge"
        ),
        metadata(c, "https://optifine.net/downloads"),
        json_url(c, "https://meta.fabricmc.net/v2/versions/game"),
        json_url(c, "https://meta.quiltmc.org/v3/versions/game"),
        json_url(c, "https://meta.fabricmc.net/v2/versions/loader"),
        json_url(c, "https://meta.quiltmc.org/v3/versions/loader"),
        metadata(
            c,
            "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml"
        )
    )?;
    let games: Vec<_> = versions
        .iter()
        .filter(|v| v["type"] == "release" && game::version(s(v, "id")).is_ok())
        .map(|v| s(v, "id"))
        .collect();
    let mut cat = json!({"games":games});
    for mc in &games {
        push(&mut cat, "Vanilla", mc, "Release");
        for tag in ["recommended", "latest"] {
            if let Some(b) = promos["promos"][format!("{mc}-{tag}")].as_str() {
                push(&mut cat, "Forge", mc, b)
            }
        }
    }
    for ver in std::str::from_utf8(&xml)?
        .split("<version>")
        .skip(1)
        .filter_map(|x| x.split_once("</version>"))
        .map(|x| x.0)
    {
        if let Some((mc, b)) = ver.split_once('-') {
            if !b.contains('-') {
                push(&mut cat, "Forge", mc, b)
            }
        }
    }
    for beta in [false, true] {
        for b in neo["versions"]
            .as_array()
            .context("Missing NeoForge releases")?
            .iter()
            .rev()
            .filter_map(V::as_str)
            .filter(|b| b.contains('-') == beta)
        {
            if let Some(mc) = neo_game(b) {
                push(&mut cat, "NeoForge", &mc, b)
            }
        }
    }
    for file in std::str::from_utf8(&opt)?
        .split("changelog?f=")
        .skip(1)
        .filter_map(|t| t.split_once(".jar"))
        .map(|p| p.0)
    {
        if let Some((mc, b)) = file
            .trim_start_matches("preview_")
            .strip_prefix("OptiFine_")
            .and_then(|x| x.split_once("_HD_U_"))
        {
            push(&mut cat, "OptiFine", mc, b)
        }
    }
    for (l, v) in [("Fabric", fabric), ("Quilt", quilt)] {
        for item in v.as_array().context("Missing loader versions")? {
            push(&mut cat, l, s(item, "version"), "Automatic")
        }
    }
    for (l, v) in [("Fabric", fl), ("Quilt", ql)] {
        let stable: Vec<_> = v
            .as_array()
            .context("Missing builds")?
            .iter()
            .map(|x| s(x, "version"))
            .filter(|t| !t.contains('-') && game::version(t).is_ok())
            .take(24)
            .collect();
        cat["builds"][l] = json!(stable);
    }
    for l in LOADERS {
        ensure!(
            cat[l].as_object().is_some_and(|o| !o.is_empty()),
            "Missing {l} data. Keeping the last catalog."
        )
    }
    Ok(cat)
}
pub fn options(cat: &V, l: &str, mc: &str) -> Vec<String> {
    let values = if mc.is_empty() {
        &cat["games"]
    } else {
        &cat[l][mc]
    };
    values
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .filter(|v| !mc.is_empty() || cat[l][v].is_array())
        .map(str::to_owned)
        .collect()
}
pub fn optifine_url(mc: &str, b: &str) -> Result<String> {
    game::version(mc)?;
    game::version(b)?;
    let prefix = if b.contains("_pre") { "preview_" } else { "" };
    Ok(format!(
        "https://optifine.net/adloadx?f={prefix}OptiFine_{mc}_HD_U_{b}.jar"
    ))
}
pub async fn installer(c: &Client, dir: &Path, p: &V, ctrl: &Control) -> Result<PathBuf> {
    let mc = game::version(required(p, "version")?)?;
    let b = game::version(required(p, "build")?)?;
    if required(p, "loader")? == "OptiFine" {
        let prefix = if b.contains("_pre") { "preview_" } else { "" };
        let name = format!("{prefix}OptiFine_{mc}_HD_U_{b}.jar");
        let page = metadata(c, &optifine_url(mc, b)?).await?;
        let html = String::from_utf8(page)?;
        let link = html
            .split("href='")
            .skip(1)
            .filter_map(|x| x.split_once('\'').map(|(link, _)| link))
            .find(|link| link.starts_with("downloadx?"))
            .context("OptiFine download link missing")?;
        let url = format!("https://optifine.net/{link}");
        ensure!(
            reqwest::Url::parse(&url)?.host_str() == Some("optifine.net"),
            "Unexpected OptiFine host"
        );
        let bytes = metadata(c, &url).await?;
        ensure!(bytes.len() > 1 << 20, "Invalid OptiFine download");
        let path = dir.join(&name);
        fs::write(&path, bytes)?;
        let mut jar = zip::ZipArchive::new(fs::File::open(&path)?)?;
        jar.by_name("optifine/Installer.class")
            .context("Missing OptiFine installer")?;
        ctrl.status(format!("OptiFine   •   {name}"));
        return Ok(path);
    }
    let (base, name, algo, len) = match required(p, "loader")? {
        "Forge" => (
            format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{b}"),
            format!("forge-{mc}-{b}-installer.jar"),
            "sha1",
            40,
        ),
        "NeoForge" => {
            ensure!(
                neo_game(b).as_deref() == Some(mc),
                "NeoForge version mismatch"
            );
            (
                format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{b}"),
                format!("neoforge-{b}-installer.jar"),
                "sha256",
                64,
            )
        }
        _ => anyhow::bail!("Unsupported installer"),
    };
    let url = format!("{base}/{name}");
    let hash = String::from_utf8(metadata(c, &format!("{url}.{algo}")).await?)?;
    let digest = hash
        .split_whitespace()
        .next()
        .context("Missing checksum")?
        .to_lowercase();
    ensure!(digest.len() == len, "Incorrect checksum length");
    let path = dir.join(name);
    net::fetch(
        c,
        vec![FileSpec {
            url,
            path: path.clone(),
            digest,
            size: 0,
        }],
        1,
        ctrl,
    )
    .await?;
    let mut jar = zip::ZipArchive::new(fs::File::open(&path)?)?;
    jar.by_name("install_profile.json")
        .context("Missing installer manifest")?;
    Ok(path)
}
pub async fn universal(c: &Client, p: &V, dir: &Path) -> Result<FileSpec> {
    let mc = game::version(required(p, "version")?)?;
    let b = game::version(required(p, "build")?)?;
    let (base, name, rel) = match required(p, "loader")? {
        "Forge" => (
            format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{b}"),
            format!("forge-{mc}-{b}-universal.jar"),
            format!("net/minecraftforge/forge/{mc}-{b}/forge-{mc}-{b}-universal.jar"),
        ),
        "NeoForge" => (
            format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{b}"),
            format!("neoforge-{b}-universal.jar"),
            format!("net/neoforged/neoforge/{b}/neoforge-{b}-universal.jar"),
        ),
        _ => anyhow::bail!("Unsupported universal artifact"),
    };
    let url = format!("{base}/{name}");
    let digest = String::from_utf8(metadata(c, &format!("{url}.sha1")).await?)?
        .split_whitespace()
        .next()
        .context("Missing universal checksum")?
        .to_owned();
    Ok(FileSpec {
        url,
        path: dir.join("libraries").join(relative(&rel)?),
        digest,
        size: 0,
    })
}
#[test]
fn mappings() {
    assert_eq!(neo_game("21.1.200").unwrap(), "1.21.1");
    assert_eq!(neo_game("26.4.0.15-beta").unwrap(), "26.4");
    assert!(optifine_url("../x", "a").is_err());
    assert!(
        optifine_url("26.1.2", "K1_pre2")
            .unwrap()
            .contains("preview_OptiFine_26.1.2_HD_U_K1_pre2.jar")
    )
}
#[tokio::test]
#[ignore]
async fn installers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let c = net::client()?;
    let cat = catalog(&c).await?;
    for (l, mc, b) in [
        ("Forge", "1.20.1", "47.4.10"),
        ("NeoForge", "1.21.1", "21.1.200"),
        ("OptiFine", "1.20.1", "I6"),
    ] {
        ensure!(
            options(&cat, l, mc).contains(&b.to_string()),
            "Missing {l} build"
        );
        let path = installer(
            &c,
            dir.path(),
            &json!({"version":mc,"loader":l,"build":b}),
            &Control::default(),
        )
        .await?;
        ensure!(path.exists(), "Download missing");
    }
    Ok(())
}
