use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value as V, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;
pub mod archive;
pub mod auth;
pub mod catalog;
pub mod editions;
pub mod game;
pub mod net;
pub mod skin;
pub mod updater;

pub const TABLES: &[&str] = &[
    "users",
    "accounts",
    "profiles",
    "installations",
    "modpacks",
    "mods",
    "resourcepacks",
    "shaders",
    "skins",
    "servers",
    "downloads",
    "backups",
    "settings",
    "notifications",
    "themes",
];
pub struct Store {
    pub root: PathBuf,
    db: Connection,
}
pub fn id() -> String {
    Uuid::new_v4().to_string()
}
pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d  %H:%M").to_string()
}
pub fn theme(mode: &str, month: u32) -> usize {
    match mode {
        "Halloween" => 1,
        "Christmas" => 2,
        "Automatic" if month == 10 => 1,
        "Automatic" if month >= 11 => 2,
        _ => 0,
    }
}
pub fn s<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
pub fn required<'a>(v: &'a V, k: &str) -> Result<&'a str> {
    let t = s(v, k);
    ensure!(!t.trim().is_empty(), "Missing {k}");
    Ok(t)
}
pub fn safe(t: &str) -> Result<&str> {
    ensure!(
        !t.is_empty()
            && t.len() <= 200
            && !t.ends_with(['.', ' '])
            && !t
                .chars()
                .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c)),
        "Unsafe filename"
    );
    let base = t.split('.').next().unwrap().trim().to_uppercase();
    ensure!(
        !matches!(
            base.as_str(),
            "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
        ) && !base.is_empty()
            && !["COM", "LPT"]
                .iter()
                .any(|prefix| base
                    .strip_prefix(prefix)
                    .is_some_and(|x| x.chars().count() == 1 && x.chars().all(|c| c.is_numeric()))),
        "Reserved filename"
    );
    Ok(t)
}
pub fn relative(t: &str) -> Result<PathBuf> {
    ensure!(t.len() < 1024, "Path too long");
    let mut p = PathBuf::new();
    for part in t.split('/') {
        p.push(safe(part)?)
    }
    Ok(p)
}
impl Store {
    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let mut db = Connection::open(root.join("nova.sqlite"))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        let tx = db.transaction()?;
        let version: i64 = tx.query_row("pragma user_version", [], |r| r.get(0))?;
        ensure!(version <= 1, "Database requires a newer NOVA version");
        if version == 0 {
            for t in TABLES {
                tx.execute_batch(&format!("CREATE TABLE {t}(id TEXT PRIMARY KEY, data TEXT NOT NULL CHECK(json_valid(data)), stamp INTEGER NOT NULL); CREATE INDEX {t}_time ON {t}(stamp DESC);"))?
            }
            tx.execute_batch("pragma user_version=1;")?
        }
        tx.commit()?;
        Ok(Self { root, db })
    }
    fn table(t: &str) -> Result<()> {
        ensure!(TABLES.contains(&t), "Invalid collection");
        Ok(())
    }
    pub fn put(&self, t: &str, k: &str, mut v: V) -> Result<()> {
        Self::table(t)?;
        ensure!(v.is_object(), "Invalid record");
        v["id"] = json!(k);
        v["date"] = json!(now());
        self.db.execute(
            &format!("INSERT OR REPLACE INTO {t} VALUES(?1,?2,?3)"),
            params![k, v.to_string(), chrono::Utc::now().timestamp_micros()],
        )?;
        Ok(())
    }
    pub fn get(&self, t: &str, k: &str) -> Result<V> {
        Self::table(t)?;
        let x: Option<String> = self
            .db
            .query_row(&format!("SELECT data FROM {t} WHERE id=?"), [k], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(serde_json::from_str(x.as_deref().unwrap_or("null"))?)
    }
    pub fn list(&self, t: &str) -> Result<Vec<V>> {
        Self::table(t)?;
        let mut q = self
            .db
            .prepare(&format!("SELECT data FROM {t} ORDER BY stamp DESC"))?;
        let rows = q.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }
    pub fn remove(&self, t: &str, k: &str) -> Result<()> {
        Self::table(t)?;
        self.db
            .execute(&format!("DELETE FROM {t} WHERE id=?"), [k])?;
        Ok(())
    }
    pub fn set(&self, k: &str, val: &str) -> Result<()> {
        self.put("settings", k, json!({"value":val}))
    }
    pub fn setting(&self, k: &str) -> Result<String> {
        Ok(s(&self.get("settings", k)?, "value").into())
    }
    pub fn profile(&self) -> Result<V> {
        self.get("profiles", &self.setting("selected")?)
    }
    pub fn dir(&self, k: &str) -> Result<PathBuf> {
        Uuid::parse_str(k).context("Select an installation first")?;
        Ok(self.root.join("instances").join(k))
    }
    pub fn create(&self, mut v: V) -> Result<String> {
        let k = id();
        let path = self.dir(&k)?;
        required(&v, "name")?;
        safe(required(&v, "version")?)?;
        for d in ["mods", "resourcepacks", "shaderpacks", "saves", "config"] {
            fs::create_dir_all(path.join(d))?
        }
        v["installed"] = V::Null;
        v["played"] = V::Null;
        let tx = self.db.unchecked_transaction()?;
        self.put("profiles", &k, v)?;
        self.set("selected", &k)?;
        tx.commit()?;
        Ok(k)
    }
    pub fn notify(&self, msg: &str) -> Result<()> {
        self.put("notifications", &id(), json!({"name":msg}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Store::open(tmp.path().into())?;
        let a = db.create(json!({"name":"A","version":"1.21"}))?;
        let b = db.create(db.profile()?)?;
        fs::write(db.dir(&a)?.join("mods/a.jar"), "a")?;
        assert!(!db.dir(&b)?.join("mods/a.jar").exists());
        db.set("theme", "Christmas")?;
        drop(db);
        let db = Store::open(tmp.path().into())?;
        assert_eq!(db.setting("selected")?, b);
        assert_eq!(db.list("profiles")?.len(), 2);
        assert!(db.dir("../").is_err());
        Ok(())
    }
    #[test]
    fn seasons() {
        for m in 1..13 {
            assert_eq!(
                theme("Automatic", m),
                if m < 10 {
                    0
                } else if m == 10 {
                    1
                } else {
                    2
                }
            );
            assert_eq!(theme("Normal", m), 0)
        }
    }
}

pub mod selection;
