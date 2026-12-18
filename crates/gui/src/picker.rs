use super::*;
use editions::{LOADERS, options};
pub struct Picker {
    catalog: V,
    local: Vec<V>,
    pub loader: String,
    pub mc: String,
    pub build: String,
    active: String,
    user: String,
    offline: bool,
}
impl Picker {
    pub fn new(db: &Store) -> Result<Self> {
        let catalog = match db.get("settings", "edition_catalog")? {
            V::Object(obj) if obj["games"].is_array() => V::Object(obj),
            _ => serde_json::from_slice(include_bytes!("../../../assets/editions.json"))?,
        };
        let mut picker = Self {
            catalog,
            local: vec![],
            loader: "Vanilla".into(),
            mc: String::new(),
            build: String::new(),
            active: "-".into(),
            user: "-".into(),
            offline: db.setting("account_mode")? == "Offline",
        };
        picker.scan();
        Ok(picker)
    }
    fn scan(&mut self) {
        self.local = selection::official_root()
            .map(|root| selection::installed(&root))
            .unwrap_or_default();
        for item in &self.local {
            let (l, mc, b) = (s(item, "loader"), s(item, "version"), s(item, "build"));
            if let Some(games) = self.catalog["games"].as_array_mut() {
                if !games.iter().any(|g| g == mc) {
                    games.push(json!(mc))
                }
            }
            let arr = &mut self.catalog[l][mc];
            if arr.is_null() {
                *arr = json!([])
            }
            if let Some(list) = arr.as_array_mut() {
                list.retain(|v| v != b);
                list.insert(0, json!(b))
            }
        }
    }
    pub fn releases(&self) -> Vec<String> {
        let all = options(&self.catalog, "Vanilla", "");
        if self.offline {
            // NOVA installs the modern client only. The old versions need the
            // official launcher, so they are not offered as new installations.
            return all.into_iter().filter(|v| !legacy(v)).collect();
        }
        all
    }
    pub fn reload(&mut self, v: V) {
        self.catalog = v;
        self.scan();
        self.active = "-".into()
    }
    pub fn sync(&mut self, w: &App, p: &V, u: &V) {
        let identity = format!("{}:{}", s(u, "id"), s(u, "name"));
        if self.user != identity {
            self.user = identity;
            w.set_nickname(s(u, "name").into())
        }
        let key = format!(
            "{}:{}:{}:{}",
            s(p, "id"),
            s(p, "version"),
            s(p, "loader"),
            s(p, "build")
        );
        if key != self.active {
            self.active = key;
            self.loader = p["loader"].as_str().unwrap_or("Vanilla").into();
            self.mc = s(p, "version").to_owned();
            self.build = s(p, "build").to_owned();
            w.set_variants(strings(&LOADERS));
            self.render(w)
        }
    }
    pub fn change(&mut self, w: &App, field: &str, value: &str) {
        match field {
            "variant" => {
                if !LOADERS.contains(&value) {
                    return;
                }
                self.loader = value.into();
                self.build.clear();
                if let Some(a) = self.local.iter().find(|r| r["loader"] == value) {
                    self.mc = s(a, "version").into();
                    self.build = s(a, "build").into()
                }
            }
            "game" => {
                self.mc = value.into();
                self.build.clear()
            }
            "build" => self.build = value.into(),
            _ => return,
        }
        self.render(w)
    }
    fn render(&mut self, w: &App) {
        let l = self.loader.as_str();
        let games = options(&self.catalog, l, "");
        let gi = games.iter().position(|g| g == &self.mc).unwrap_or(0);
        self.mc = games.get(gi).cloned().unwrap_or_default();
        let mut builds = options(&self.catalog, l, &self.mc);
        for b in self.catalog["builds"][l]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
        {
            if !builds.iter().any(|x| x == b) {
                builds.push(b.into())
            }
        }
        let bi = builds.iter().position(|b| b == &self.build).unwrap_or(0);
        self.build = builds.get(bi).cloned().unwrap_or_default();
        w.set_variant_index(LOADERS.iter().position(|x| *x == l).unwrap_or(0) as i32);
        w.set_games(model(games.into_iter().map(SharedString::from).collect()));
        w.set_game_index(gi as i32);
        w.set_builds(model(builds.into_iter().map(SharedString::from).collect()));
        w.set_build_index(bi as i32);
        let local = self
            .local
            .iter()
            .any(|r| r["loader"] == l && r["version"] == self.mc && r["build"] == self.build);
        w.set_setup_label("Use profile".into());
        w.set_setup_hint(if local{"Detected in Minecraft Launcher. Select this profile to link its game folder."}else{match l{
"OptiFine"=>"Choose a build. NOVA installs OptiFine inside this profile.",
"Forge"|"NeoForge"=>"Choose a build. NOVA installs the loader inside this profile.",
"Fabric"|"Quilt"=>"Loader compatibility is checked during installation. Automatic picks a stable build.",
_=>if self.offline{"Your offline nickname is the in-game name. Singleplayer and offline servers work."}else{"Your NOVA name personalizes this launcher only."}
}}.into())
    }
    pub fn choose(&mut self, w: &App, db: &Store) -> Result<()> {
        selection::choose(db, &w.get_nickname(), &self.loader, &self.mc, &self.build)?;
        self.active = "-".into();
        self.user = "-".into();
        Ok(())
    }
}
pub fn offline_label(p: &V) -> &'static str {
    if p.is_null() {
        return "Choose version";
    }
    let l = s(p, "loader");
    let installed = selection::official_root()
        .ok()
        .and_then(|r| selection::target(&r, p))
        .is_some();
    if editions::external(l) {
        return if installed {
            "Link & open"
        } else if l == "OptiFine" {
            "Get OptiFine"
        } else {
            "Get installer"
        };
    }
    if l == "Vanilla" && legacy(s(p, "version")) {
        return "Link & open";
    }
    if p["installed"].is_null() {
        "Install"
    } else {
        "Play"
    }
}
pub fn action_label(p: &V, direct: bool, signed: bool) -> &'static str {
    if p.is_null() {
        return "Choose version";
    }
    let l = s(p, "loader");
    let installed = selection::official_root()
        .ok()
        .and_then(|r| selection::target(&r, p))
        .is_some();
    if editions::external(l) {
        return if installed {
            "Link & open"
        } else if l == "OptiFine" {
            "Get OptiFine"
        } else {
            "Get installer"
        };
    }
    if !direct && installed && l != "Vanilla" {
        return "Link & open";
    }
    if !direct && l == "Vanilla" && legacy(s(p, "version")) {
        return "Link & open";
    }
    if p["installed"].is_null() {
        "Install"
    } else if !direct {
        "Link & open"
    } else if !signed {
        "Accounts"
    } else {
        "Play"
    }
}
fn legacy(mc: &str) -> bool {
    mc.strip_prefix("1.")
        .and_then(|t| t.split('.').next()?.parse::<u32>().ok())
        .is_some_and(|x| x < 19)
}
