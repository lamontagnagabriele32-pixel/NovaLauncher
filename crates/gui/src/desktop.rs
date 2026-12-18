use anyhow::{Context, Result, ensure};
use std::path::Path;
const FAMILY: &str = "Microsoft.4297127D64EC6_8wekyb3d8bbwe";
pub fn official_installed() -> bool {
    std::env::var_os("LOCALAPPDATA")
        .is_some_and(|root| Path::new(&root).join("Packages").join(FAMILY).is_dir())
}
pub fn official_label() -> &'static str {
    if official_installed() {
        "Open official launcher"
    } else {
        "Get official launcher"
    }
}
pub fn open_official() -> Result<()> {
    if official_installed() {
        let explorer = std::env::var_os("SystemRoot").context("Missing Windows directory")?;
        std::process::Command::new(Path::new(&explorer).join("explorer.exe"))
            .arg(format!(r"shell:AppsFolder\{FAMILY}!Minecraft"))
            .spawn()?;
    } else {
        webbrowser::open("https://www.minecraft.net/en-us/download")?;
    }
    Ok(())
}
pub fn export_skin(tex: &image::RgbaImage, path: &Path) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png")),
        "Choose a PNG file name."
    );
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("Select a folder.")?)?;
    tex.write_to(tmp.as_file_mut(), image::ImageFormat::Png)?;
    tmp.persist_noclobber(path)
        .context("Choose a new file name. Existing skins are never overwritten.")?;
    Ok(())
}
pub fn english_error(error: &anyhow::Error) -> String {
    use std::io::ErrorKind;
    for source in error.chain() {
        if let Some(io) = source.downcast_ref::<std::io::Error>() {
            let advice = match io.kind() {
                ErrorKind::NotFound => {
                    "A required file or folder is missing. Check the path and try again."
                }
                ErrorKind::PermissionDenied => {
                    "Access denied. Close Minecraft and check your folder permissions."
                }
                ErrorKind::AlreadyExists => "This file already exists. Choose a different name.",
                ErrorKind::StorageFull => "The drive is full. Free up space and try again.",
                ErrorKind::TimedOut
                | ErrorKind::ConnectionAborted
                | ErrorKind::ConnectionRefused
                | ErrorKind::ConnectionReset
                | ErrorKind::NotConnected => {
                    "Connection interrupted. Check your internet connection and retry."
                }
                _ => "Windows could not complete the operation. Check your files and retry.",
            };
            return match io.raw_os_error() {
                Some(code) => format!("{advice} (Windows error {code})"),
                None => advice.into(),
            };
        }
    }
    error.to_string()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_localized_errors() {
        let e = std::io::Error::from_raw_os_error(5);
        assert!(english_error(&e.into()).starts_with("Access denied"))
    }
    #[test]
    fn png_export() -> Result<()> {
        let d = tempfile::tempdir()?;
        let f = d.path().join("skin.png");
        let tex = image::RgbaImage::new(64, 64);
        export_skin(&tex, &f)?;
        assert_eq!(nova_core::skin::load(&f)?, tex);
        assert!(export_skin(&tex, &f).is_err());
        Ok(())
    }
}
