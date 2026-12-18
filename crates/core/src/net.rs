use super::*;
use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::{Client, Url};
use sha1::{Digest, Sha1};
use std::{
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(thiserror::Error, Debug)]
pub enum Failure {
    #[error("Transfer canceled. Run the operation again to reuse verified files.")]
    Canceled,
    #[error("Integrity check failed. Retry the download.")]
    Integrity,
}
pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("NovaLauncher/0.3 (Windows desktop)")
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(300))
        .connect_timeout(Duration::from_secs(15))
        .build()?)
}
pub fn curseforge_key() -> Result<String> {
    const COMPILED: Option<&str> = option_env!("NOVA_CURSEFORGE_KEY");
    let key = std::env::var("NOVA_CURSEFORGE_KEY")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| COMPILED.map(str::to_owned))
        .context("CurseForge requires a licensed API key")?;
    ensure!(
        key.len() <= 256 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"$.-_".contains(&b)),
        "Invalid CurseForge API key"
    );
    Ok(key)
}
pub fn trusted(url: &str) -> Result<Url> {
    let u = Url::parse(url)?;
    ensure!(
        u.scheme() == "https"
            && matches!(
                u.host_str(),
                Some(
                    "piston-meta.mojang.com"
                        | "piston-data.mojang.com"
                        | "launchermeta.mojang.com"
                        | "launcher.mojang.com"
                        | "libraries.minecraft.net"
                        | "resources.download.minecraft.net"
                        | "maven.fabricmc.net"
                        | "maven.minecraftforge.net"
                        | "maven.neoforged.net"
                        | "optifine.net"
                        | "maven.quiltmc.org"
                        | "cdn.modrinth.com"
                        | "edge.forgecdn.net"
                        | "mediafilez.forgecdn.net"
                )
            ),
        "Unsupported file source"
    );
    Ok(u)
}
pub async fn json_url(c: &Client, url: &str) -> Result<V> {
    Ok(serde_json::from_slice(&metadata(c, url).await?)?)
}
pub async fn metadata(c: &Client, url: &str) -> Result<Vec<u8>> {
    let mut r = c.get(url).send().await?.error_for_status()?;
    ensure!(r.status().is_success(), "Unexpected metadata redirect");
    let mut buf = vec![];
    while let Some(b) = r.chunk().await? {
        ensure!(buf.len() + b.len() <= 32 << 20, "Metadata too large");
        buf.extend_from_slice(&b)
    }
    Ok(buf)
}
pub fn hash(mut r: impl Read, n: usize) -> Result<String> {
    fn digest<D: Digest + Default>(r: &mut impl Read) -> Result<String> {
        let mut h = D::default();
        let mut b = [0; 65536];
        loop {
            let n = r.read(&mut b)?;
            if n == 0 {
                break;
            }
            h.update(&b[..n])
        }
        Ok(hex::encode(h.finalize()))
    }
    match n {
        40 => digest::<Sha1>(&mut r),
        64 => digest::<sha2::Sha256>(&mut r),
        128 => digest::<sha2::Sha512>(&mut r),
        _ => anyhow::bail!("Invalid hash length"),
    }
}
#[derive(Clone, Debug)]
pub struct FileSpec {
    pub url: String,
    pub path: PathBuf,
    pub size: u64,
    pub digest: String,
}
impl FileSpec {
    pub fn from(v: &V, path: PathBuf) -> Result<Self> {
        Ok(Self {
            url: required(v, "url")?.into(),
            path,
            size: v["size"].as_u64().unwrap_or(0),
            digest: required(v, "sha1")?.into(),
        })
    }
    pub fn valid(&self) -> Result<bool> {
        Ok(self.path.is_file()
            && (self.size == 0 || self.path.metadata()?.len() == self.size)
            && hash(fs::File::open(&self.path)?, self.digest.len())? == self.digest)
    }
}
#[derive(Clone, Default)]
pub struct Control(
    pub Arc<AtomicU8>,
    pub Arc<Mutex<String>>,
    pub Arc<tokio::sync::Notify>,
);
impl Control {
    pub fn status(&self, msg: impl Into<String>) {
        *self.1.lock().unwrap() = msg.into()
    }
    pub fn change(&self, state: u8) {
        self.0.store(state, Ordering::SeqCst);
        self.2.notify_waiters()
    }
    pub async fn check(&self) -> Result<()> {
        loop {
            let wake = self.2.notified();
            match self.0.load(Ordering::SeqCst) {
                0 => return Ok(()),
                1 => wake.await,
                _ => return Err(Failure::Canceled.into()),
            }
        }
    }
}
pub async fn fetch(c: &Client, files: Vec<FileSpec>, limit: usize, ctrl: &Control) -> Result<()> {
    let count = files.len();
    let total: u64 = files.iter().map(|f| f.size.min(1 << 32)).sum();
    let start = Instant::now();
    let stats = Mutex::new((0usize, 0u64, 0u64));
    stream::iter(files).map(|f|{let stats=&stats;async move{
ctrl.check().await?;let url=trusted(&f.url)?;ensure!(f.digest.chars().all(|c|c.is_ascii_hexdigit())&&matches!(f.digest.len(),40|64|128),"Missing integrity data");
let report=|bytes:u64,done:bool|{let mut x=stats.lock().unwrap();x.1+=bytes;if done{x.0+=1;x.2+=f.size}ctrl.status(format!("{} / {} files   •   {:.1} MB received   •   {:.2} MB/s   •   {:.1} MB pending verification\n{}   ·   {}",x.0,count,x.1 as f64/1e6,x.1 as f64/1e6/start.elapsed().as_secs_f64().max(0.01),total.saturating_sub(x.2) as f64/1e6,url.host_str().unwrap_or(""),f.path.file_name().unwrap_or_default().to_string_lossy()))};
if !f.valid()?{
let parent=f.path.parent().context("No destination")?;fs::create_dir_all(parent)?;
for attempt in 0..3{
let result:Result<()>=async{
let mut tmp=tempfile::NamedTempFile::new_in(parent)?;
let mut r=c.get(url.clone()).send().await?.error_for_status()?;
ensure!(r.status().is_success(),"Unexpected redirect");let mut size=0;
while let Some(chunk)=r.chunk().await?{ctrl.check().await?;size+=chunk.len() as u64;ensure!(size<=2<<30&&(f.size==0||size<=f.size),"Invalid file size");tmp.write_all(&chunk)?;report(chunk.len() as u64,false)}
tmp.flush()?;ensure!((f.size==0||size==f.size)&&hash(tmp.reopen()?,f.digest.len())?==f.digest,Failure::Integrity);tmp.persist(&f.path)?;Ok(())}.await;
match result{Ok(())=>break,Err(e) if attempt==2=>return Err(e),Err(_)=>{ctrl.check().await?;tokio::time::sleep(Duration::from_secs(1<<attempt)).await}}
}}
report(0,true);Ok::<_,anyhow::Error>(())}}).buffer_unordered(limit.clamp(1,16)).try_collect::<Vec<_>>().await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancel_and_integrity() -> Result<()> {
        let c = Control::default();
        c.change(2);
        assert!(c.check().await.is_err());
        assert!(trusted("https://cdn.modrinth.com.example.org/x").is_err());
        assert_eq!(
            hash(&b"abc"[..], 40)?,
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        Ok(())
    }
}
