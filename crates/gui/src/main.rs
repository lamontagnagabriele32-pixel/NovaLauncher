#![windows_subsystem = "windows"]
use anyhow::{Context, Result, bail, ensure};
use chrono::Datelike;
use nova_core::*;
use serde_json::{Value as V, json};
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};
mod desktop;
mod i18n;
mod picker;
use desktop::{english_error, official_label};
fn authorized_build() -> bool {
    std::env::var("NOVA_CLIENT_ID")
        .ok()
        .and_then(|v| uuid::Uuid::parse_str(&v).ok())
        .is_some_and(|id| !id.is_nil())
}
slint::include_modules!();
fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    Rc::new(VecModel::from(rows)).into()
}
fn strings(a: &[&str]) -> ModelRc<SharedString> {
    model(a.iter().map(|x| (*x).into()).collect())
}
fn row(icon: i32, k: &str, t: &str, i: &str, actions: &[&str]) -> Row {
    Row {
        icon,
        key: k.into(),
        title: t.into(),
        info: i.into(),
        art: Image::default(),
        actions: strings(actions),
    }
}
fn img(p: &str) -> Image {
    if p.is_empty() {
        return Image::default();
    }
    Image::load_from_path(Path::new(p)).unwrap_or_default()
}
fn rgba(buf: image::RgbaImage) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        buf.as_raw(),
        buf.width(),
        buf.height(),
    ))
}
fn data(p: &V) -> String {
    format!(
        "{}   •   {} {}   •   {} MB   •   {}",
        s(p, "version"),
        s(p, "loader"),
        s(p, "build"),
        p["ram"].as_u64().unwrap_or(4096),
        if editions::external(s(p, "loader")) {
            "Official launcher"
        } else if p["installed"].is_string() {
            "Installed"
        } else {
            "Not installed"
        }
    )
}
fn kind(n: i32) -> &'static str {
    match n {
        1 | 14 => "profiles",
        3 => "modpacks",
        4 => "mods",
        5 => "skins",
        6 => "servers",
        9 => "backups",
        11 => "users",
        12 => "resourcepacks",
        13 => "shaders",
        _ => "notifications",
    }
}
fn pick(ext: &[&str]) -> Result<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Choose a file for NOVA")
        .add_filter("Supported files", ext)
        .pick_file()
        .context("Canceled")
}
struct State {
    picker: picker::Picker,
    db: Store,
    rt: tokio::runtime::Runtime,
    ctrl: net::Control,
    timer: slint::Timer,
    page: i32,
    pending: (String, String),
    versions: Vec<V>,
    hits: Vec<V>,
    candidate: V,
    selected: String,
    angles: [f32; 3],
    tex: Option<image::RgbaImage>,
    online: bool,
    provider: String,
}
impl State {
    fn preview(&self, w: &App) -> Result<()> {
        if let Some(tex) = &self.tex {
            let [a, b, c] = self.angles;
            let slim = self.db.get("skins", &self.selected)?["slim"] == true;
            w.set_preview(rgba(skin::render(
                tex,
                (a - 50.) * 0.06283,
                (b - 50.) * 0.02,
                0.55 + c * 0.009,
                slim,
            )))
        }
        Ok(())
    }
    fn refresh(&mut self, w: &App) -> Result<()> {
        let db = &self.db;
        let n = self.page;
        let language = db.setting("language")?;
        w.set_language(language.clone().into());
        let p = db.profile()?;
        let u = db.get("users", &db.setting("user")?)?;
        let account = db.get("accounts", "msa")?;
        let st = w.global::<Style>();
        st.set_season(theme(&db.setting("theme")?, chrono::Local::now().month()) as i32);
        st.set_reduced(db.setting("motion")? == "off");
        w.set_user_color(slint::Color::from_argb_encoded(
            0xff000000
                | u32::from_str_radix(s(&u, "color").trim_start_matches('#'), 16)
                    .unwrap_or(0x734bf4),
        ));
        self.picker.sync(w, &p, &u);
        w.set_username(u["name"].as_str().unwrap_or("Local guest").into());
        w.set_avatar(if s(&u, "avatar").is_empty() {
            st.get_icons().row_data(11).unwrap()
        } else {
            img(s(&u, "avatar"))
        });
        w.set_profile(p["name"].as_str().unwrap_or("Start your adventure").into());
        w.set_detail(if p.is_null() {
            "Enter your name, select a version and click Use profile.".into()
        } else {
            data(&p).into()
        });
        let offline = db.setting("account_mode")? == "Offline";
        w.set_offline(offline);
        let direct = !offline && authorized_build();
        let signed_in = direct && !account.is_null();
        let primary = if offline {
            picker::offline_label(&p)
        } else {
            picker::action_label(&p, direct, signed_in)
        };
        w.set_play(primary.into());
        if editions::external(s(&p, "loader")) {
            w.set_detail(
                format!(
                    "{}   •   {} {}   •   {}",
                    s(&p, "version"),
                    s(&p, "loader"),
                    s(&p, "build"),
                    if primary == "Link & open" {
                        "Detected in Minecraft Launcher"
                    } else {
                        "Installer required"
                    }
                )
                .into(),
            )
        }
        // The loaders that need a separate installer keep their own status.
        if offline && !editions::external(s(&p, "loader")) {
            w.set_detail(
                if p.is_null() {
                    "Set an offline nickname in Accounts, then choose a version."
                } else if primary == "Link & open" {
                    "This edition is played through Minecraft Launcher."
                } else if p["installed"].is_null() {
                    "Ready to install. Downloads come from Mojang and need no account."
                } else {
                    "Ready to play. Singleplayer and offline servers work."
                }
                .into(),
            );
        }
        w.set_cover(img(s(&p, "cover")));
        w.set_page(n);
        w.set_show_search(matches!(n, 2 | 4 | 12 | 13));
        w.set_show_preview(n == 5 && self.tex.is_some());
        let mut rows = vec![];
        let mut sub = format!(
            "Selected   /   {}",
            p["name"].as_str().unwrap_or("No installation")
        );
        let mut heading = "";
        let mut tools: Vec<&str> = vec![];
        let query = w.get_query().to_lowercase();
        match n {
            14 => {
                heading = "Manage installation";
                tools = vec!["Library"];
                rows.push(row(
                    3,
                    s(&p, "id"),
                    s(&p, "name"),
                    &data(&p),
                    &[
                        "Edit",
                        "Duplicate",
                        if p["favorite"] == true {
                            "Unstar"
                        } else {
                            "Star"
                        },
                        "Delete",
                    ],
                ));
                rows.push(row(
                    12,
                    "",
                    "Appearance",
                    "PNG and JPEG artwork",
                    &["Icon", "Background", "Reset art"],
                ));
                rows.push(row(
                    4,
                    "",
                    "Content",
                    "Manage files for this installation",
                    &["Mods", "Resource packs", "Shaders"],
                ));
                rows.push(row(
                    9,
                    "",
                    "Preservation",
                    "Private backup or shareable pack",
                    &["Back up", "New pack"],
                ));
            }
            0 | 1 => {
                let mut all = db.list("profiles")?;
                all.sort_by_key(|r| r["favorite"] != true);
                if n == 0 {
                    sub = if offline {
                        format!("Offline   /   {}", w.get_username())
                    } else {
                        format!("Welcome, {}", w.get_username())
                    };
                    heading = "Your installations";
                    tools = vec!["Refresh editions", "Customize"];
                    if db.setting("home")? == "Activity" {
                        heading = "Recent activity";
                        for a in db.list("notifications")?.iter().take(6) {
                            rows.push(row(10, "", s(a, "name"), s(a, "date"), &[]))
                        }
                        all.clear()
                    } else {
                        all.truncate(4)
                    }
                } else {
                    heading = "Installations";
                    tools = vec!["New installation", "Resource packs", "Shaders"]
                }
                for a in all {
                    let mut r = row(
                        3,
                        s(&a, "id"),
                        &format!(
                            "{}{}",
                            if a["favorite"] == true { "★  " } else { "" },
                            s(&a, "name")
                        ),
                        &data(&a),
                        if n == 0 {
                            &["Select", "Details"]
                        } else if a["id"] == p["id"] {
                            &["Details", "Edit", "Manage"]
                        } else {
                            &["Select", "Details", "Manage"]
                        },
                    );
                    r.art = img(s(&a, "icon"));
                    rows.push(r)
                }
                if n == 0 && db.setting("home")? != "Activity" {
                    if let Some(a) = db.list("notifications")?.first() {
                        rows.push(row(10, "", s(a, "name"), s(a, "date"), &["History"]))
                    }
                    if db.setting("shortcuts")? != "off" {
                        for a in db
                            .list("servers")?
                            .iter()
                            .filter(|v| v["favorite"] == true)
                            .take(3)
                        {
                            rows.push(row(
                                6,
                                s(a, "id"),
                                s(a, "name"),
                                &if offline {
                                    format!("{}   •   Offline servers only", s(a, "address"))
                                } else {
                                    s(a, "address").to_owned()
                                },
                                &[if signed_in || offline {
                                    "Connect"
                                } else {
                                    "Copy address"
                                }],
                            ))
                        }
                    }
                }
                if n == 1 && !p.is_null() {
                    rows.insert(
                        0,
                        row(
                            14,
                            "",
                            s(&p, "name"),
                            &format!(
                                "Last played   •   {}",
                                p["played"].as_str().unwrap_or("Never")
                            ),
                            &[
                                primary,
                                if offline || editions::external(s(&p, "loader")) {
                                    "Rescan"
                                } else {
                                    "Repair"
                                },
                                "Runtime",
                                "Folder",
                            ],
                        ),
                    )
                }
            }
            2 => {
                sub = "Official Mojang catalog   /   Search version or release type".into();
                tools = vec!["Search", "Refresh", "Custom"];
                if offline {
                    sub = "Bundled release list   /   No network requests".into();
                    tools = vec!["Search"];
                    for mc in self.picker.releases().iter().filter(|v| v.contains(&query)) {
                        rows.push(row(2, mc, mc, "Local catalog   •   Release", &["Create"]))
                    }
                } else {
                    for a in self
                        .versions
                        .iter()
                        .filter(|x| format!("{} {}", s(x, "id"), s(x, "type")).contains(&query))
                        .take(80)
                    {
                        rows.push(row(
                            2,
                            s(a, "id"),
                            s(a, "id"),
                            &format!(
                                "{}   •   {}",
                                s(a, "type"),
                                s(a, "releaseTime").get(..10).unwrap_or("")
                            ),
                            &["Create"],
                        ))
                    }
                }
            }
            3 => {
                tools = vec!["New pack", "Import pack"];
                heading = "Modpack Studio";
                for a in db.list("modpacks")? {
                    rows.push(row(
                        3,
                        s(&a, "id"),
                        s(&a, "name"),
                        &format!(
                            "{}   •   {}   •   {}",
                            s(&a, "revision"),
                            s(&a, "author"),
                            s(&a, "description")
                        ),
                        &["Play", "Edit", "Export", "Delete"],
                    ))
                }
            }
            4 | 12 | 13 => {
                let t = kind(n);
                tools = if self.online {
                    vec![
                        "Search",
                        "Installed",
                        if self.provider == "CurseForge" {
                            "Modrinth"
                        } else {
                            "CurseForge"
                        },
                    ]
                } else {
                    if offline {
                        vec!["Search", "Import"]
                    } else {
                        vec!["Search", "Import", "Modrinth", "CurseForge"]
                    }
                };
                if self.online {
                    sub = format!("{}   /   {}", self.provider, sub);
                    for a in &self.hits {
                        rows.push(row(
                            n,
                            s(a, "project_id"),
                            s(a, "title"),
                            &format!("{}  •  {}", s(a, "author"), s(a, "description")),
                            &["Review"],
                        ))
                    }
                } else if !p.is_null() {
                    let d = db.dir(s(&p, "id"))?.join(catalog::folder(t)?);
                    for e in fs::read_dir(d)? {
                        let e = e?;
                        let name = e.file_name().to_string_lossy().to_string();
                        if !e.file_type()?.is_file() || !name.to_lowercase().contains(&query) {
                            continue;
                        }
                        let off = name.ends_with(".disabled");
                        rows.push(row(
                            n,
                            &name,
                            &name,
                            &format!(
                                "{:.2} MB   •   {}",
                                e.metadata()?.len() as f64 / 1e6,
                                if off { "Disabled" } else { "Available" }
                            ),
                            &[if off { "Enable" } else { "Disable" }, "Inspect", "Remove"],
                        ))
                    }
                    rows.sort_by_key(|r| r.title.to_lowercase())
                }
            }
            5 => {
                heading = "Skin Studio";
                sub = "64 × 64 PNG   /   Classic and slim models".into();
                tools = vec!["Import skin"];
                if self.tex.is_some() {
                    tools.extend(["Model", "Export PNG", "Rename", "Delete"]);
                    if signed_in {
                        tools.push("Apply")
                    }
                }
                let mut skins = db.list("skins")?;
                skins.sort_by_key(|a| a["favorite"] != true);
                for a in skins {
                    let mut r = row(
                        5,
                        s(&a, "id"),
                        s(&a, "name"),
                        if a["slim"] == true { "Slim" } else { "Classic" },
                        &[
                            "View",
                            if a["favorite"] == true {
                                "Unstar"
                            } else {
                                "Star"
                            },
                        ],
                    );
                    if let Ok(tex) =
                        skin::load(&db.root.join("skins").join(format!("{}.png", s(&a, "id"))))
                    {
                        r.art = rgba(image::imageops::crop_imm(&tex, 8, 8, 8, 8).to_image())
                    }
                    rows.push(r)
                }
            }
            6 => {
                heading = "Server Hub";
                tools = vec!["Add server"];
                let mut servers = db.list("servers")?;
                servers.sort_by_key(|v| v["favorite"] != true);
                for a in servers {
                    rows.push(row(
                        6,
                        s(&a, "id"),
                        s(&a, "name"),
                        &format!(
                            "{}  •  {}  •  {}{}",
                            s(&a, "address"),
                            s(&a, "category"),
                            s(&a, "description"),
                            if offline {
                                "  •  Offline servers only"
                            } else {
                                ""
                            }
                        ),
                        &[
                            if signed_in || offline {
                                "Connect"
                            } else {
                                "Copy address"
                            },
                            if a["favorite"] == true {
                                "Unstar"
                            } else {
                                "Star"
                            },
                            "Edit",
                            "Delete",
                        ],
                    ))
                }
            }
            7 | 10 => {
                heading = if n == 7 {
                    "Transfer history"
                } else {
                    "Activity history"
                };
                sub = "Stored on this PC".into();
                for a in db.list(if n == 7 { "downloads" } else { "notifications" })? {
                    rows.push(row(n, s(&a, "id"), s(&a, "name"), s(&a, "date"), &["Read"]))
                }
            }
            8 => {
                heading = i18n::translate(&language, "Appearance");
                if updater::configured() {
                    rows.push(row(
                        7,
                        "",
                        "Launcher updates",
                        "Check for a signed release",
                        &[
                            "Check updates",
                            if db.setting("auto")? == "yes" {
                                "Disable checks"
                            } else {
                                "Automatic checks"
                            },
                        ],
                    ))
                }
                tools = vec!["Automatic"];
                sub = format!(
                    "NOVA {}   /   {}",
                    env!("CARGO_PKG_VERSION"),
                    db.root.display()
                );
                rows.push(row(
                    13,
                    "",
                    i18n::translate(&language, "Seasonal artwork"),
                    &format!(
                        "Theme preference   •   {}",
                        db.setting("theme")?.as_str().to_owned()
                    ),
                    &[if st.get_reduced() {
                        "Enable motion"
                    } else {
                        "Reduce motion"
                    }],
                ));
                rows.push(row(
                    11,
                    "",
                    i18n::translate(&language, "Language"),
                    &format!(
                        "{}   •   {}",
                        i18n::translate(&language, "App language"),
                        i18n::translate(&language, &language)
                    ),
                    &["English", "Italian"],
                ));
                rows.push(row(
                    11,
                    "",
                    "Accounts",
                    "Local NOVA ID and Microsoft authorization",
                    &["Accounts"],
                ));
                rows.push(row(
                    7,
                    "",
                    "Performance",
                    "Concurrent transfers per installation",
                    &["Concurrency"],
                ));
                rows.push(row(
                    9,
                    "",
                    "Storage",
                    "Isolated installation and backup directories",
                    &["Backups", "Open data"],
                ));
                rows.push(row(
                    0,
                    "",
                    "Home dashboard",
                    "Choose the first section and server shortcuts",
                    &["Customize"],
                ));
            }
            9 => {
                heading = i18n::translate(&language, "Profile snapshots");
                tools = vec![
                    "Back up",
                    if db.setting("backup")? == "yes" {
                        "Disable automatic"
                    } else {
                        "Back up before play"
                    },
                ];
                for a in db.list("backups")? {
                    rows.push(row(
                        9,
                        s(&a, "id"),
                        s(&a, "name"),
                        &format!(
                            "{}   •   {:.1} MB",
                            s(&a, "date"),
                            a["size"].as_u64().unwrap_or(0) as f64 / 1e6
                        ),
                        &["Restore", "Delete"],
                    ))
                }
            }
            11 => {
                heading = i18n::translate(&language, "Local NOVA IDs");
                tools = vec!["Create ID"];
                sub = if offline {
                    "Offline mode plays with your nickname as the in-game name".into()
                } else {
                    "Local personalization and game authorization are independent".into()
                };
                rows.push(if offline {
                    row(
                        11,
                        "",
                        "Offline nickname",
                        "Your in-game name. Singleplayer and offline servers use it.",
                        &["Set nickname", "Offline help"],
                    )
                } else if !direct {
                    row(
                        11,
                        "",
                        "Microsoft account",
                        "Direct sign-in needs an approved NOVA client ID.",
                        &[official_label(), "Details"],
                    )
                } else if account.is_null() {
                    row(
                        11,
                        "",
                        "Microsoft account",
                        "Sign in to verify Minecraft ownership",
                        &["Sign in"],
                    )
                } else {
                    row(
                        11,
                        "",
                        s(&account, "name"),
                        &format!("Ownership last verified   •   {}", s(&account, "date")),
                        &["Sign in", "Sign out"],
                    )
                });
                for a in db.list("users")? {
                    let mut r = row(
                        11,
                        s(&a, "id"),
                        s(&a, "name"),
                        s(&a, "description"),
                        &["Switch", "Avatar", "Edit", "Delete"],
                    );
                    r.art = img(s(&a, "avatar"));
                    rows.push(r)
                }
            }
            _ => {}
        }
        if n == 0 && p.is_null() && db.setting("home")? != "Activity" {
            heading = "Get started";
            tools = vec!["Refresh editions", "Customize"];
            rows.insert(
                0,
                row(
                    11,
                    "",
                    "Personalize NOVA",
                    "Choose your name, avatar and profile color.",
                    &["Accounts"],
                ),
            );
            rows.insert(
                1,
                row(
                    5,
                    "",
                    "Skin Studio",
                    "Import a skin and explore the 3D preview.",
                    &["Skins"],
                ),
            );
        }
        if n == 0 && offline {
            tools = vec!["Set nickname", "Customize"];
            let mut actions = vec!["Set nickname", "Offline help"];
            if desktop::official_installed() {
                actions.insert(0, official_label());
            }
            rows.insert(
                0,
                row(
                    11,
                    "",
                    "Offline mode",
                    "Play Minecraft without a Microsoft account.",
                    &actions,
                ),
            )
        }
        if n == 0 && !direct && !offline && db.setting("home")? != "Activity" {
            rows.insert(
                0,
                row(
                    14,
                    "",
                    "Minecraft Launcher",
                    "Play using Microsoft’s own installations and sign-in.",
                    &[official_label()],
                ),
            )
        }
        if rows.is_empty() {
            let (title, info) = match n {
                0 | 1 => (
                    "Your library is empty",
                    "Create a profile or browse the official version catalog.",
                ),
                2 => (
                    "No versions shown",
                    "Refresh the catalog or change your search.",
                ),
                3 => (
                    "Build your first pack",
                    "Start from the selected installation or import an archive.",
                ),
                5 => (
                    "Your wardrobe is empty",
                    "Import a PNG to rotate and preview it here.",
                ),
                6 => (
                    "No saved servers",
                    "Add an address and assign the selected installation.",
                ),
                7 => (
                    "No transfers yet",
                    "Installation and content downloads appear here.",
                ),
                9 => (
                    "No backups yet",
                    "Back up the selected profile before making changes.",
                ),
                _ => ("Nothing here yet", "New items will appear here."),
            };
            rows.push(row(n, "", title, info, &[]))
        }
        w.set_subtitle(sub.into());
        w.set_heading(heading.into());
        w.set_tools(strings(&tools));
        w.set_rows(model(rows));
        Ok(())
    }

    fn dialog(
        &mut self,
        w: &App,
        op: &str,
        key: &str,
        title: &str,
        msg: &str,
        button: &str,
        fields: &[&str],
        vals: &[&str],
    ) {
        self.pending = (op.into(), key.into());
        w.set_dialog(title.into());
        w.set_message(msg.into());
        w.set_submit(button.into());
        w.set_fields(strings(fields));
        let val = |i: usize| SharedString::from(vals.get(i).copied().unwrap_or(""));
        w.set_f1(val(0));
        w.set_f2(val(1));
        w.set_f3(val(2));
        w.set_f4(val(3));
        w.set_f5(val(4))
    }
    fn info(&mut self, w: &App, title: &str, msg: &str) {
        self.dialog(w, "", "", title, msg, "", &[], &[])
    }
    fn go(&mut self, w: &App, n: i32) -> Result<()> {
        self.page = n;
        self.online = false;
        self.provider = "Modrinth".into();
        self.hits.clear();
        w.set_query("".into());
        self.refresh(w)
    }
    fn action(
        &mut self,
        w: &App,
        action: &str,
        key: &str,
        me: std::rc::Weak<RefCell<State>>,
    ) -> Result<()> {
        match action {
            "dismiss" => {
                w.set_dialog("".into());
                return Ok(());
            }
            "Pause" | "Resume" | "Cancel" => {
                self.ctrl.change(match action {
                    "Pause" => 1,
                    "Resume" => 0,
                    _ => 2,
                });
                w.set_paused(action == "Pause");
                return Ok(());
            }
            _ => {}
        }
        let pair = self.pending.clone();
        let (a, k) = if action == "confirm" {
            w.set_dialog("".into());
            (pair.0.as_str(), pair.1.as_str())
        } else {
            (action, key)
        };
        let n = self.page;
        let t = kind(n);
        let db = &self.db;
        let mut p = db.profile()?;
        let pk = s(&p, "id").to_owned();
        let mut v = if k.is_empty() {
            json!({})
        } else {
            db.get(t, k)?
        };
        let [x, y, z, b, d] = [w.get_f1(), w.get_f2(), w.get_f3(), w.get_f4(), w.get_f5()]
            .map(|v| v.trim().to_owned());
        let name = || -> Result<String> {
            ensure!(
                !x.is_empty() && x.len() <= 100 && !x.chars().any(char::is_control),
                "Enter a name of 1–100 characters"
            );
            Ok(x.clone())
        };
        let id_or = || if k.is_empty() { id() } else { k.into() };
        let dest = match a {
            "nav" => Some(k.parse()?),
            "Library" => Some(1),
            "Accounts" => Some(11),
            "Skins" => Some(5),
            "Backups" => Some(9),
            "History" => Some(10),
            "Resource packs" => Some(12),
            "Shaders" => Some(13),
            "Mods" => Some(4),
            _ => None,
        };
        if let Some(page) = dest {
            self.go(w, page)?;
            if page == 2 && !w.get_offline() && self.versions.is_empty() && !w.get_busy() {
                self.job(w, "Refresh", "", me)?
            }
            return Ok(());
        }
        ensure!(
            !w.get_busy(),
            "Wait for the current task or cancel it first."
        );
        match a {
            "Offline"|"Microsoft"=>{
                db.set("account_mode",a)?;
                self.online=false;
                self.hits.clear();
                if a=="Offline"{
                    // The offline identity is the in-game name, so a display
                    // name that does not fit becomes a valid nickname.
                    let current=db.get("users",&db.setting("user")?)?;
                    let name=s(&current,"name").to_owned();
                    if auth::game_name(&name).is_err(){
                        let fixed=offline_name(&name);
                        selection::save_game_name(db,&fixed)?;
                        self.info(w,"Offline nickname",&format!("Offline mode plays with a valid in-game name. Your nickname is now {fixed}."));
                    }
                }
            },
            "English"|"Italian"=>{
                db.set("language",a)?;
                w.set_language(a.into());
                self.refresh(w)?;
            },
"Set nickname"=>self.dialog(w,"local-nickname","","Offline nickname","Save the name you play with. Offline mode uses 1–16 letters, numbers or underscore as your in-game name. Choose an existing name to switch NOVA IDs.","Save",&["Nickname"],&[w.get_nickname().as_str()]),
"local-nickname"=>{if w.get_offline(){selection::save_game_name(db,&x)?;}else{selection::save_nickname(db,&x)?;}w.set_nickname(x.into());},
"Offline help"=>self.info(w,"Playing without an account","NOVA installs and launches Minecraft with a local identity. Singleplayer and servers in offline mode work. Realms, online servers, achievements and the official skin service still need a purchased Microsoft account. Downloads come from Mojang and need no account."),
"Normal" | "Halloween" | "Christmas" | "Automatic" => db.set("theme", a)?,
            "Reduce motion" | "Enable motion" => {
                db.set("motion", if a == "Reduce motion" { "off" } else { "on" })?
            }
            "Create ID" | "Edit" if n == 11 => self.dialog(
                w,
                "save-id",
                k,
                "Local NOVA ID",
                if db.setting("account_mode")? == "Offline" {
                    "In offline mode this name is also your in-game name. Use 1–16 letters, numbers or underscore."
                } else {
                    "A local ID personalizes this launcher only."
                },
                "Save",
                &["Username", "Description", "Profile color (#RRGGBB)"],
                &[
                    s(&v, "name"),
                    s(&v, "description"),
                    v["color"].as_str().unwrap_or("#7854ff"),
                ],
            ),
            "save-id" => {
                let id = id_or();
                ensure!(
                    b.is_empty()
                        && z.len() == 7
                        && z.starts_with('#')
                        && z[1..].chars().all(|c| c.is_ascii_hexdigit()),
                    "Enter a six-digit hex color"
                );
                ensure!(
                    !db.list("users")?
                        .iter()
                        .any(|r| r["id"] != id && s(r, "name").eq_ignore_ascii_case(&x)),
                    "Username is taken"
                );
                let nick = name()?;
                // In offline mode the local name is the in-game name, so it
                // follows the Minecraft rules.
                if db.setting("account_mode")? == "Offline" {
                    auth::game_name(&nick).map_err(|_| {
                        anyhow::anyhow!(
                            "Offline names use 1–16 letters, numbers or underscore."
                        )
                    })?;
                }
                v["name"] = json!(nick);
                v["description"] = json!(y);
                v["color"] = json!(z);
                db.put(t, &id, v)?;
                db.set("user", &id)?
            }
            "Avatar" | "Icon" | "Background" => {
                let file = pick(&["png", "jpg", "jpeg"])?;
                let (width, height) = image::image_dimensions(&file)?;
                ensure!(
                    width as u64 * height as u64 <= 16000000,
                    "Choose a smaller image"
                );
                let dir = db.root.join("art");
                fs::create_dir_all(&dir)?;
                let path = dir.join(format!("{}.png", id()));
                image::open(file)?.thumbnail(1920, 1080).save(&path)?;
                if a == "Avatar" {
                    v["avatar"] = json!(path);
                    db.put(t, k, v)?
                } else {
                    p[if a == "Icon" { "icon" } else { "cover" }] = json!(path);
                    db.put("profiles", &pk, p)?
                }
            }
            "Reset art" => {
                p["icon"] = V::Null;
                p["cover"] = V::Null;
                db.put("profiles", &pk, p)?
            }
            "Switch" => db.set("user", k)?,
            "Sign out" => {
                auth::logout()?;
                db.remove("accounts", "msa")?
            }
            "Select" => {
                db.set("selected", k)?;
                return self.go(w, 0);
            }
            "Manage" => {
                db.set("selected", k)?;
                return self.go(w, 14);
            }
            "Open official launcher"|"Get official launcher"=>desktop::open_official()?,
"Details" if n==11=>{self.dialog(w,official_label(),"","Playing Minecraft","NOVA can install and manage files locally. Direct play requires an approved Microsoft application ID. Use Link & open on Home to add a NOVA installation to Minecraft Launcher.",official_label(),&[],&[])},
"Copy address"=>{let item=db.get("servers",k)?;arboard::Clipboard::new()?.set_text(required(&item,"address")?)?;self.info(w,"Address copied","Paste this address into Direct Connection in Minecraft.")},
"Export PNG"=>{if let Some(path)=rfd::FileDialog::new().set_title("Export skin as PNG").set_file_name("My skin.png").add_filter("PNG image",&["png"]).save_file(){desktop::export_skin(self.tex.as_ref().context("Select a skin first.")?,&path)?;self.info(w,"Skin exported","Your PNG is ready to import in Minecraft Launcher.")}},
"Details" => {
                let r = db.get("profiles", k)?;
                self.info(
                    w,
                    s(&r, "name"),
                    &format!(
                        "{}\n{}\nLast played  •  {}",
                        data(&r),
                        s(&r, "description"),
                        r["played"].as_str().unwrap_or("Never")
                    ),
                )
            }
            "variant"|"game"|"build"=>{self.picker.change(w,a,k);return Ok(())},
"choose"|"Choose version"=>{self.picker.choose(w,db)?;return self.go(w,0)},
"Rescan"=>{self.picker=picker::Picker::new(db)?;},
"Get OptiFine"=>{let url=editions::optifine_url(required(&p,"version")?,required(&p,"build")?)?;webbrowser::open(&url)?;self.dialog(w,"Rescan","","OptiFine setup","Download the selected build on optifine.net. Use the official installer for the same Minecraft version, then rescan to link your profile.","Rescan",&[],&[])},
"Get installer"=>self.dialog(w,"installer","","Download installer",&format!("Download {} {} for Minecraft {}? NOVA checks the publisher’s checksum and saves the JAR without running it.",s(&p,"loader"),s(&p,"build"),s(&p,"version")),"Download",&[],&[]),
"Link & open" if w.get_offline()=>self.dialog(w,"link-profile","","Link local installation","Close Minecraft Launcher. NOVA will back up its profile list and add this local installation. No files will be downloaded. Microsoft determines offline availability.","Link profile",&[],&[]),
"Link & open"=>self.dialog(w,"link-profile","","Link to Minecraft Launcher","Close Minecraft Launcher first. NOVA will back up its profile list and add a separate installation using this game folder. Missing Fabric or Quilt descriptors will be added. Sign in through Microsoft to play.","Link profile",&[],&[]),
"installer"|"link-profile"|"Refresh editions"=>return self.job(w,a,k,me),
"Custom" if n == 2 => {
    self.dialog(w,"save-profile","","Custom version","Create a version with an exact Minecraft ID and loader. The catalog updates automatically.","Create",&["Display name","Minecraft version","Loader (Vanilla, Forge, NeoForge, Fabric, Quilt or OptiFine)","Loader version","Description"],&["Custom Minecraft","","Vanilla","",""])
}
"New installation" | "Create" | "Edit" if matches!(n, 0 | 1 | 2 | 14) => {
                let ver = if a == "Create" { k } else { s(&v, "version") };let suggested=if a=="Create"{format!("Minecraft {ver}")}else{s(&v,"name").to_owned()};
                self.dialog(w,"save-profile",if a=="Edit"{k}else{""},"Installation","Choose a modern release from Versions or enter its exact ID. Changing the game version requires a new installation.","Save",&["Display name","Minecraft version","Loader (Vanilla, Forge, NeoForge, Fabric, Quilt or OptiFine)","Loader version (blank for recommended)","Description"],&[&suggested,ver,v["loader"].as_str().unwrap_or("Vanilla"),s(&v,"build"),s(&v,"description")])
            }
            "save-profile" => {
                game::version(&y)?;
                let loader = match z.to_lowercase().as_str() {
                    "vanilla" => "Vanilla",
                    "fabric" => "Fabric",
                    "quilt" => "Quilt",
                    "forge" => "Forge",
                    "neoforge" => "NeoForge",
                    "optifine" => "OptiFine",
                    _ => bail!("Choose Vanilla, Forge, NeoForge, Fabric, Quilt or OptiFine"),
                };
                if !b.is_empty() {
                    game::version(&b)?;
                }
                if !k.is_empty() {
                    ensure!(
                        v["version"] == y && v["loader"] == loader && v["build"] == b,
                        "Create another installation to change the game or loader"
                    )
                }
                v["name"] = json!(name()?);
                v["version"] = json!(y);
                v["loader"] = json!(loader);
                v["build"] = json!(b);
                v["description"] = json!(d);
                if k.is_empty() {
                    db.create(v)?;
                } else {
                    db.put("profiles", k, v)?
                }
                return self.go(w, 1);
            }
            "Runtime" => self.dialog(
                w,
                "runtime",
                "",
                "Java and display",
                "Use a trusted java.exe matching this release. Leave blank for the matching Mojang runtime.",
                "Save",
                &[
                    "Java executable",
                    "Memory in MB",
                    "Window size (width x height)",
                ],
                &[
                    s(&p, "java"),
                    &p["ram"].as_u64().unwrap_or(4096).to_string(),
                    p["resolution"].as_str().unwrap_or("1280x720"),
                ],
            ),
            "runtime" => {
                let ram = y.parse::<u64>()?;
                ensure!((512..=65536).contains(&ram), "Use 512–65536 MB");
                let (a, b) = z.split_once('x').context("Use 1280x720 format")?;
                for l in [a, b] {
                    ensure!(
                        (240..=8192).contains(&l.parse::<u32>()?),
                        "Invalid window size"
                    )
                }
                p["java"] = json!(x);
                p["ram"] = json!(ram);
                p["resolution"] = json!(z);
                db.put("profiles", &pk, p)?
            }
            "Play" if n == 3 => {
                let pack = db.get("modpacks", k)?;
                db.set("selected", required(&pack, "profile")?)?;
                return self.job(w, "Play", "", me);
            }
            "New pack" | "Edit" if n == 3 || a == "New pack" => {
                ensure!(!pk.is_empty(), "Choose an installation first");
                self.dialog(w,"save-pack",k,"Modpack Studio","A pack tracks the selected profile’s content. Export includes configuration files and download references.","Save",&["Name","Author","Pack version","Description"],&[v["name"].as_str().unwrap_or(s(&p,"name")),s(&v,"author"),v["revision"].as_str().unwrap_or("1.0.0"),s(&v,"description")])
            }
            "save-pack" => {
                db.put("modpacks",&id_or(),json!({"name":name()?,"author":y,"revision":z,"description":b,"profile":v["profile"].as_str().unwrap_or(&pk)}))?;
                return self.go(w, 3);
            }
            "Add server" | "Edit" if n == 6 => {
                ensure!(!pk.is_empty(), "Choose an installation first");
                self.dialog(
                    w,
                    "save-server",
                    k,
                    "Server details",
                    "Saving assigns the selected installation to this server.",
                    "Save",
                    &["Name", "Host or host:port", "Category", "Description"],
                    &[
                        s(&v, "name"),
                        s(&v, "address"),
                        s(&v, "category"),
                        s(&v, "description"),
                    ],
                )
            }
            "save-server" => {
                let (host, port) = y.split_once(':').unwrap_or((&y, "25565"));
                ensure!(
                    !host.is_empty()
                        && host.len() <= 253
                        && host
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
                        && port.parse::<u16>()? > 0,
                    "Enter a valid server address"
                );
                v["name"] = json!(name()?);
                v["address"] = json!(format!("{host}:{port}"));
                v["category"] = json!(z);
                v["description"] = json!(b);
                v["profile"] = json!(pk);
                db.put(t, &id_or(), v)?
            }
            "Star" | "Unstar" => {
                v["favorite"] = json!(a == "Star");
                db.put(t, k, v)?
            }
            "Read" => self.info(w, s(&v, "date"), s(&v, "name")),
            "Folder" | "Open data" => {
                std::process::Command::new("explorer.exe")
                    .arg(if a == "Folder" {
                        db.dir(&pk)?
                    } else {
                        db.root.clone()
                    })
                    .spawn()?;
            }
            "Concurrency" => self.dialog(
                w,
                "limit",
                "",
                "Network",
                "Choose between 1 and 16 concurrent transfers.",
                "Save",
                &["Concurrent files"],
                &[&db.setting("parallel")?],
            ),
            "limit" => {
                ensure!((1..=16).contains(&x.parse::<usize>()?), "Choose 1–16");
                db.set("parallel", &x)?
            }
            "Customize" => self.dialog(
                w,
                "dashboard",
                "",
                "Home dashboard",
                "Select the main section and visibility of favorite servers.",
                "Save",
                &[
                    "Section (Installations or Activity)",
                    "Server shortcuts (on or off)",
                ],
                &[&db.setting("home")?, &db.setting("shortcuts")?],
            ),
            "dashboard" => {
                ensure!(
                    matches!(x.as_str(), "Installations" | "Activity")
                        && matches!(y.as_str(), "on" | "off"),
                    "Use the listed options"
                );
                db.set("home", &x)?;
                db.set("shortcuts", &y)?
            }
            "Import skin" => {
                let path = pick(&["png"])?;
                let tex = skin::load(&path)?;
                let k = id();
                let dir = db.root.join("skins");
                fs::create_dir_all(&dir)?;
                tex.save(dir.join(format!("{k}.png")))?;
                db.put(
                    t,
                    &k,
                    json!({"name":path.file_stem().unwrap_or_default().to_string_lossy()}),
                )?;
                self.selected = k;
                self.tex = Some(tex);
                self.preview(w)?
            }
            "View" => {
                self.selected = k.into();
                self.tex = Some(skin::load(&db.root.join(format!("skins/{k}.png")))?);
                self.preview(w)?
            }
            "Model" | "Rename" | "Apply" => {
                let k = self.selected.clone();
                let mut v = db.get(t, &k)?;
                if a == "Model" {
                    v["slim"] = json!(v["slim"] != true);
                    db.put(t, &k, v)?;
                    self.preview(w)?
                } else if a == "Rename" {
                    self.dialog(
                        w,
                        "rename",
                        &k,
                        "Skin name",
                        "",
                        "Save",
                        &["Name"],
                        &[s(&v, "name")],
                    )
                } else {
                    self.dialog(
                        w,
                        "upload",
                        &k,
                        "Apply skin",
                        "This changes your authenticated Minecraft profile.",
                        "Apply",
                        &[],
                        &[],
                    )
                }
            }
            "rename" => {
                v["name"] = json!(name()?);
                db.put(t, k, v)?
            }
            "Delete" | "Remove" => {
                let k = if n == 5 {
                    self.selected.clone()
                } else {
                    k.into()
                };
                self.dialog(w,"delete",&k,"Remove this item?","The item will leave your library. Local files are moved to the recovery folder. This cannot be undone in the launcher.","Remove",&[],&[])
            }
            "delete" => {
                let file = match n {
                    14 => Some(db.dir(k)?),
                    9 => Some(db.root.join(format!("backups/{k}.zip"))),
                    5 => Some(db.root.join(format!("skins/{k}.png"))),
                    4 | 12 | 13 => Some(db.dir(&pk)?.join(catalog::folder(t)?).join(safe(k)?)),
                    _ => None,
                };
                if let Some(f) = file.filter(|f| f.exists()) {
                    let dir = db.root.join("recovery").join(id());
                    fs::create_dir_all(&dir)?;
                    fs::rename(&f, dir.join(f.file_name().unwrap()))?
                }
                db.remove(t, k)?;
                if n == 14 {
                    db.remove("installations", k)?;
                    db.set("selected", "")?;
                    return self.go(w, 1);
                }
                if n == 5 && k == self.selected {
                    self.tex = None;
                    self.selected.clear()
                }
                if n == 11 && db.setting("user")? == k {
                    db.set("user", "")?
                }
            }
            "Import" => {
                db.dir(&pk)?;
                let path = pick(if n == 4 { &["jar"] } else { &["zip"] })?;
                let meta = catalog::inspect(&path)?;
                self.dialog(w,"local",&path.to_string_lossy(),"Review local content",&format!("{} • {} {}\nCompatibility is unverified. Mods can execute code. Only install trusted files.",s(&meta,"format"),s(&meta,"name"),s(&meta,"version")),"Import",&[],&[])
            }
            "local" => {
                let path = Path::new(k);
                let name = safe(
                    path.file_name()
                        .and_then(|x| x.to_str())
                        .context("Invalid filename")?,
                )?;
                ensure!(
                    name.ends_with(if n == 4 { ".jar" } else { ".zip" }),
                    "Incorrect file type"
                );
                let dir = db.dir(&pk)?.join(catalog::folder(t)?);
                let to = dir.join(name);
                ensure!(
                    !to.exists() && !dir.join(format!("{name}.disabled")).exists(),
                    "Already imported"
                );
                let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
                std::io::copy(&mut fs::File::open(path)?, &mut tmp)?;
                tmp.persist_noclobber(to)?;
            }
            "Inspect" | "Enable" | "Disable" => {
                let dir = db.dir(&pk)?.join(catalog::folder(t)?);
                let file = dir.join(safe(k)?);
                if a == "Inspect" {
                    let m = catalog::inspect(&file)?;
                    self.info(
                        w,
                        s(&m, "format"),
                        &format!(
                            "{} {}\n{}",
                            s(&m, "name"),
                            s(&m, "version"),
                            m.to_string().chars().take(148).collect::<String>()
                        ),
                    )
                } else {
                    let new = dir.join(if a == "Enable" {
                        k.trim_end_matches(".disabled").to_owned()
                    } else {
                        format!("{k}.disabled")
                    });
                    ensure!(!new.exists(), "Destination already exists");
                    fs::rename(file, new)?
                }
            }
            "Installed" => {
                self.online = false;
                w.set_query("".into())
            }
            "Modrinth" | "CurseForge" => {
                self.provider = a.into();
                self.online = true;
                return self.job(w, "Search", "", me);
            }
            "Search" if !self.online => {}
            "Back up before play" | "Disable automatic" => db.set(
                "backup",
                if a == "Back up before play" {
                    "yes"
                } else {
                    "no"
                },
            )?,
            "Automatic checks" | "Disable checks" => {
                db.set("auto", if a == "Automatic checks" { "yes" } else { "no" })?
            }
            "install-update" | "Check updates" | "Install" | "Play" | "Connect" | "Repair"
            | "Sign in" | "Refresh" | "Review" | "Search" | "download" | "Duplicate" | "upload"
            | "backup" | "restore" | "import-pack" | "export" => return self.job(w, a, k, me),
            "Back up" => {
                db.dir(&pk)?;
                self.dialog(
                    w,
                    "backup",
                    "",
                    "Private backup",
                    "Includes saves, content and configurations. Close Minecraft first.",
                    "Create",
                    &["Description"],
                    &[s(&p, "name")],
                )
            }
            "Restore" => self.dialog(
                w,
                "restore",
                k,
                "Restore as a new profile?",
                "The original installation will remain unchanged.",
                "Restore",
                &[],
                &[],
            ),
            "Export" => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("My pack.novapack")
                    .save_file()
                {
                    ensure!(!path.exists(), "Choose a new file name");
                    self.candidate = json!(path);
                    self.dialog(w,"export",k,"Export pack","Check that configuration files are safe to share. Local-only files require a private backup.","Export",&[],&[])
                }
            }
            "Import pack" => {
                let path = pick(&["novapack", "mrpack", "zip"])?;
                let manifest = archive::inspect(&path)?;
                self.dialog(
                    w,
                    "import-pack",
                    &path.to_string_lossy(),
                    "Import into a new profile",
                    &format!(
                        "{}  •  {}\nMods may execute code. Import only trusted archives.",
                        s(&manifest, "name"),
                        s(&manifest, "kind")
                    ),
                    "Import",
                    &[],
                    &[],
                )
            }
            _ => bail!("Unknown command {a}"),
        }
        self.refresh(w)
    }
    fn job(
        &mut self,
        w: &App,
        op: &str,
        key: &str,
        me: std::rc::Weak<RefCell<State>>,
    ) -> Result<()> {
        let offline = self.db.setting("account_mode")? == "Offline";
        // Every download in NOVA comes from a public host, so offline mode can
        // still install and launch the game. Only the Microsoft account
        // services stay out of reach.
        ensure!(
            !offline || !matches!(op, "Sign in" | "upload"),
            "Microsoft sign-in and skin upload need a purchased Microsoft account."
        );
        let root = self.db.root.clone();
        let kind = kind(self.page);
        let query = w.get_query().to_string();
        let provider = self.provider.clone();
        let label = w.get_f1().to_string();
        let candidate = self.candidate.clone();
        let k = key.to_owned();
        let task = op.to_string();
        self.ctrl = net::Control::default();
        self.ctrl.status(format!("{}…", task_title(op)));
        w.set_activity(format!("{}…", task_title(op)).into());
        w.set_transferable(matches!(
            op,
            "Install"
                | "installer"
                | "Repair"
                | "Play"
                | "Connect"
                | "download"
                | "import-pack"
                | "install-update"
                | "Sign in"
        ));
        w.set_busy(true);
        w.set_paused(false);
        let ctrl = self.ctrl.clone();
        let (send, recv) = std::sync::mpsc::channel();
        let handle = self.rt.handle().clone();
        self.rt.spawn_blocking(move || {
            let outcome: Result<V> = handle.block_on(async {
                let db = Store::open(root)?;
                let c = net::client()?;
                let mut p = db.profile()?;
                match task.as_str() {
"link-profile" if offline=>{ensure!(local_link_available(&p),"Install this edition in Minecraft Launcher first, then refresh NOVA.");return Ok(json!(selection::link(&db,&selection::official_root()?,&p)?))},
                    "Refresh editions"=>{let cat=editions::catalog(&c).await?;db.put("settings","edition_catalog",cat.clone())?;return Ok(cat)},
"installer"=>{let path=editions::installer(&c,&db.root.join("installers"),&p,&ctrl).await?;return Ok(json!(path))},
"link-profile"=>return Ok(json!(selection::link_profile(&db,&c,&selection::official_root()?,&p).await?)),
"Check updates" => return updater::check(&c).await,
                    "install-update" => updater::install(&db, &c, &ctrl, &candidate).await?,
                    "Refresh" => return Ok(V::Array(game::versions(&c).await?)),
                    "Search" => return Ok(V::Array(catalog::search_provider(&c, &query, &p, kind, &provider).await?)),
                    "Review" => return catalog::plan_provider(&db,&c, &k, &p, kind, &provider).await,
                    "download" => catalog::install(&db, &c, &candidate, &ctrl).await?,
                    "Sign in" | "upload" => {
                        let user = auth::login(&c, &ctrl, task == "Sign in").await?;
                        if task == "upload" {
                            auth::apply(
                                &c,
                                &user,
                                &db.root.join(format!("skins/{k}.png")),
                                db.get("skins", &k)?["slim"] == true,
                            )
                            .await?
                        }
                        db.put(
                            "accounts",
                            "msa",
                            json!({"name":user.name,"uuid":user.uuid}),
                        )?
                    }
                    "Install" | "Repair" | "Play" | "Connect" => {
                        let mut server = None;
                        if task == "Connect" {
                            let sv = db.get("servers", &k)?;
                            p = db.get("profiles", required(&sv, "profile")?)?;
                            server = Some(required(&sv, "address")?.into())
                        }
                        required(&p, "id").context("Select a valid installation")?;
                        let user = if task == "Play" || task == "Connect" {
                            if offline {
                                let record = db.get("users", &db.setting("user")?)?;
                                let name = s(&record, "name").to_owned();
                                Some(auth::local(&name).context(
                                    "Set an offline nickname in Accounts before playing. It uses 1–16 letters, numbers or underscore.",
                                )?)
                            } else {
                                Some(auth::login(&c, &ctrl, false).await?)
                            }
                        } else {
                            None
                        };
                        if user.is_some() && db.setting("backup")?=="yes"{
ctrl.status("Backing up before launch…");
let dir=db.root.join("backups");fs::create_dir_all(&dir)?;let id=id();let path=dir.join(format!("{id}.zip"));
archive::export(&db.dir(required(&p,"id")?)?,&p,&path,true)?;
db.put("backups",&id,json!({"name":format!("Before play • {}",s(&p,"name")),"size":path.metadata()?.len()}))?;}
game::prepare(&db, &c, &ctrl, &mut p, user, server).await?;
                    }
                    "backup" | "Duplicate" => {
                        let dir = db.root.join("backups");
                        fs::create_dir_all(&dir)?;
                        let id = id();
                        let path = dir.join(format!("{id}.zip"));
                        let mut copy = p.clone();
                        if task == "Duplicate" {
                            copy["name"] = json!(format!("{} copy", s(&p, "name")))
                        }
                        archive::export(&db.dir(required(&p, "id")?)?, &copy, &path, true)?;
                        if task == "Duplicate" {
                            let result = archive::import(&db, &path, true, &ctrl).await;
                            fs::remove_file(path)?;
                            result?;
                        } else {
                            db.put(
                                "backups",
                                &id,
                                json!({"name":label,"size":path.metadata()?.len()}),
                            )?
                        }
                    }
                    "restore" | "import-pack" => {
                        let path = if task == "restore" {
                            db.root.join(format!("backups/{k}.zip"))
                        } else {
                            PathBuf::from(k)
                        };
                        archive::import(&db, &path, task == "restore", &ctrl).await?;
                    }
                    "export" => {
                        let pack = db.get("modpacks", &k)?;
                        let owner = required(&pack, "profile")?;
                        let mut config = db.get("profiles", owner)?;
                        required(&config, "id").context("Linked installation removed")?;
                        for field in ["name", "description", "revision", "author"] {
                            config[field] = pack[field].clone()
                        }
                        archive::export(
                            &db.dir(owner)?,
                            &config,
                            Path::new(candidate.as_str().context("Missing destination")?),
                            false,
                        )?
                    }
                    _ => bail!("Unavailable task"),
                }
                Ok(V::Null)
            });
            let _ = send.send(outcome);
        });
        let weak = w.as_weak();
        let op = op.to_owned();
        let page = self.page;
        let weak_state = me.clone();
        self.timer.start(slint::TimerMode::Repeated,Duration::from_millis(150),move||{
let (Some(me),Some(w))=(me.upgrade(),weak.upgrade())else{return};let mut state=me.borrow_mut();let status=state.ctrl.1.lock().unwrap().clone();w.set_activity(status.into());
let result=match recv.try_recv(){Ok(r)=>r,Err(std::sync::mpsc::TryRecvError::Empty)=>return,_=>Err(anyhow::anyhow!("Worker stopped unexpectedly"))};
state.timer.stop();w.set_busy(false);
let msg=match result{
Ok(v)=>{match op.as_str(){
"Refresh editions"=>{state.picker.reload(v);state.info(&w,"Editions updated","The latest release lists are available on Home.")},
"installer"=>{if let Some(path)=v.as_str(){let _=std::process::Command::new("explorer.exe").arg(format!("/select,{path}")).spawn();}state.dialog(&w,"Rescan","","Installer verified","Open the selected JAR and choose Install client. Close the official launcher before installing, then return here and rescan.","Rescan",&[],&[])},
"link-profile"=>state.dialog(&w,official_label(),"","Installation linked",&format!("Select “{}” in Minecraft Launcher, sign in with Microsoft and press Play.",v.as_str().unwrap_or("NOVA")),official_label(),&[],&[]),
"Check updates" if !v.is_null()=>{state.candidate=v.clone();state.dialog(&w,"install-update","","Update available",&format!("Install NOVA {}? The signed manifest and installer hash will be verified.",s(&v,"version")),"Install",&[],&[])},
"Check updates"=>state.info(&w,"Launcher updates","You have the latest release."),
"Refresh"=>state.versions=v.as_array().cloned().unwrap_or_default(),
"Search" if state.page==page=>{state.hits=v.as_array().cloned().unwrap_or_default();state.online=true}
"Review" if state.page==page=>{state.candidate=v.clone();state.dialog(&w,"download","","Review Modrinth release",&format!("{}\n{}\nLocal files may still conflict. Only install trusted content.",s(&v,"name"),s(&v,"dependencies")),"Install",&[],&[])}
"restore"|"Duplicate"|"import-pack"=>state.page=1,
_=>{}}
format!("{} completed",task_title(&op))}
Err(e)=>{let msg=format!("{} failed • {}",task_title(&op),english_error(&e));state.info(&w,"Could not complete the task",&msg);tracing::warn!("Task failed: {}",op);msg}
};
if matches!(op.as_str(),"installer"|"Install"|"Repair"|"download"|"import-pack"|"Play"|"Connect"){let _=state.db.put("downloads",&id(),json!({"name":msg}));}
if !matches!(op.as_str(),"Refresh"|"Search"|"Review"){let _=state.db.notify(&msg);}
if let Err(err)=state.refresh(&w){state.info(&w,"Refresh failed",&english_error(&err))}
let queue_updater=op=="Refresh editions" && updater::configured() && state.db.setting("auto").unwrap_or_default()=="yes";
drop(state);
if queue_updater {
    if let Some(me)=weak_state.upgrade() {
        let _=me.borrow_mut().job(&w,"Check updates","",Rc::downgrade(&me));
    }
}
});
        Ok(())
    }
}
fn local_link_available(p: &V) -> bool {
    let Ok(root) = selection::official_root() else {
        return false;
    };
    let Some(id) = selection::target(&root, p) else {
        return false;
    };
    root.join("versions")
        .join(&id)
        .join(format!("{id}.json"))
        .is_file()
}
/// Turns a launcher name into a name that Minecraft accepts in game.
fn offline_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(16)
        .collect();
    if out.is_empty() {
        out = "Player".into();
    }
    out
}
fn task_title(op: &str) -> &str {
    match op {
        "installer" => "Installer download",
        "link-profile" => "Profile link",
        "install-update" => "Launcher update",
        "upload" => "Skin upload",
        "download" => "Download",
        "backup" => "Backup",
        "restore" => "Restore",
        "import-pack" => "Pack import",
        "export" => "Pack export",
        "Play" | "Connect" => "Game launch",
        "Review" => "Dependency check",
        "Refresh" => "Catalog refresh",
        "Install" => "Installation",
        "Duplicate" => "Profile copy",
        _ => op,
    }
}
fn run() -> Result<()> {
    let smoke = std::env::args().any(|a| a == "--smoke-test");
    let root = if smoke {
        std::env::temp_dir().join(id())
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing LocalAppData")?)
            .join("NovaLauncher")
    };
    let db = Store::open(root.clone())?;
    for (k, v) in [
        ("theme", "Normal"),
        ("parallel", "6"),
        ("home", "Installations"),
        ("shortcuts", "on"),
        // NOVA starts in offline mode, so the game can be installed and played
        // without a purchased Microsoft account.
        ("account_mode", "Offline"),
        ("auto", "no"),
        ("language", "English"),
    ] {
        if db.setting(k)?.is_empty() {
            db.set(k, v)?
        }
    }
    if db.setting("user")?.is_empty() {
        selection::save_game_name(&db, "Player")?
    }
    let state = Rc::new(RefCell::new(State {
        picker: picker::Picker::new(&db)?,
        db,
        rt: tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()?,
        ctrl: Default::default(),
        timer: Default::default(),
        page: 0,
        pending: Default::default(),
        versions: vec![],
        hits: vec![],
        candidate: V::Null,
        selected: String::new(),
        angles: [46., 50., 50.],
        tex: None,
        online: false,
        provider: "Modrinth".into(),
    }));
    let w = App::new()?;
    w.set_splash_visible(true);
    w.set_splash_progress(0.);
    let weak = w.as_weak();
    let st = state.clone();
    w.on_action(move |a, k| {
        let w = weak.unwrap();
        let mut app = st.borrow_mut();
        if let Err(err) = app.action(&w, &a, &k, Rc::downgrade(&st)) {
            if err.to_string() != "Canceled" {
                tracing::warn!("Action failed: {}", a);
                app.info(&w, "Check this action", &english_error(&err))
            }
        }
    });
    let weak = w.as_weak();
    let st = state.clone();
    w.on_rotate(move |i, v, _| {
        let mut app = st.borrow_mut();
        app.angles[i as usize] = v;
        let _ = app.preview(&weak.unwrap());
    });
    state.borrow_mut().refresh(&w)?;
    if smoke {
        smoke_test(&w, &state)?;
        drop(w);
        drop(state);
        fs::remove_dir_all(root)?;
    } else {
        state
            .borrow_mut()
            .job(&w, "Refresh editions", "", Rc::downgrade(&state))?;
        w.show()?;
        let splash_timer = Rc::new(RefCell::new(slint::Timer::default()));
        let weak_timer = Rc::downgrade(&splash_timer);
        let weak = w.as_weak();
        let started = std::time::Instant::now();
        splash_timer.borrow_mut().start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                let elapsed = started.elapsed().as_secs_f32();
                let Some(w) = weak.upgrade() else { return };
                w.set_splash_progress((elapsed / 1.2).min(1.));
                if elapsed >= 1.2 {
                    w.set_splash_visible(false);
                    if let Some(timer) = weak_timer.upgrade() {
                        timer.borrow_mut().stop();
                    }
                }
            },
        );
        w.run()?;
        state.borrow().ctrl.change(2)
    }
    Ok(())
}
fn smoke_test(w: &App, state: &Rc<RefCell<State>>) -> Result<()> {
    w.show()?;
    let act = |a: &str, k: &str| w.invoke_action(a.into(), k.into());
    let snap = |name: &str| -> Result<()> {
        slint::platform::update_timers_and_animations();
        let img = w.window().take_snapshot()?;
        image::save_buffer(
            format!("target/{name}.png"),
            img.as_bytes(),
            img.width(),
            img.height(),
            image::ColorType::Rgba8,
        )?;
        Ok(())
    };
    snap("home")?;
    act("Offline", "");
    act("Set nickname", "");
    w.set_f1("Orbit".into());
    act("confirm", "");
    ensure!(
        w.get_offline() && w.get_username() == "Orbit",
        "Offline identity failed"
    );
    let reopened = Store::open(state.borrow().db.root.clone())?;
    ensure!(
        reopened.setting("account_mode")? == "Offline"
            && reopened.get("users", &reopened.setting("user")?)?["name"] == "Orbit",
        "Offline settings lost"
    );
    drop(reopened);
    snap("offline")?;
    act("nav", "2");
    ensure!(
        !w.get_busy() && w.get_rows().row_count() > 20,
        "Offline catalog failed"
    );
    act("Sign in", "");
    ensure!(
        !w.get_busy() && !w.get_dialog().is_empty(),
        "Offline guard failed"
    );
    act("dismiss", "");
    act("nav", "11");
    snap("offline-accounts")?;
    act("Microsoft", "");
    ensure!(
        !w.get_offline() && w.get_username() == "Orbit",
        "Switch changed nickname"
    );
    act("nav", "0");
    w.set_nickname("Orbit".into());
    act("variant", "OptiFine");
    act("game", "26.1.2");
    act("build", "K1_pre2");
    act("choose", "");
    ensure!(
        w.get_username() == "Orbit" && w.get_profile() == "OptiFine 26.1.2",
        "Picker failed"
    );
    snap("optifine")?;
    act("variant", "Forge");
    act("game", "1.20.1");
    act("build", "47.4.10");
    act("choose", "");
    ensure!(w.get_profile() == "Forge 1.20.1", "Forge failed");
    snap("forge")?;
    act("variant", "Fabric");
    act("game", "1.21.1");
    act("choose", "");
    act("choose", "");
    ensure!(w.get_profile() == "Fabric 1.21.1", "Fabric failed");
    snap("fabric")?;
    act("variant", "NeoForge");
    act("game", "1.21.1");
    act("build", "21.1.200");
    snap("neoforge")?;
    act("variant", "Quilt");
    act("game", "1.21.1");
    snap("quilt")?;
    if !authorized_build() {
        act("nav", "11");
        act("Details", "");
        ensure!(
            w.get_dialog() == "Playing Minecraft",
            "Missing account explanation"
        );
        act("dismiss", "");
        act("nav", "0");
    }
    act("Skins", "");
    ensure!(w.get_page() == 5, "Skin shortcut");
    act("nav", "0");
    act("nav", "11");
    act("Create ID", "");
    w.set_f1("Nova Test".into());
    act("confirm", "");
    ensure!(w.get_username() == "Nova Test", "Account creation failed");
    act("nav", "1");
    act("New installation", "");
    snap("form")?;
    w.set_f1("Test profile".into());
    w.set_f2("1.21.1".into());
    act("confirm", "");
    ensure!(w.get_profile() == "Test profile", "Profile creation failed");
    snap("library")?;
    act("nav", "6");
    act("Add server", "");
    w.set_f1("Local test".into());
    w.set_f2("localhost".into());
    act("confirm", "");
    ensure!(
        state.borrow().db.list("servers")?.len() == 1,
        "Server creation failed"
    );
    act("nav", "8");
    snap("settings")?;
    act("Back up before play", "");
    ensure!(
        state.borrow().db.setting("backup")? == "yes",
        "Backup preference"
    );
    act("nav", "5");
    let key = id();
    let test = state.borrow().db.root.join("skins");
    fs::create_dir_all(&test)?;
    let tex = image::RgbaImage::from_fn(64, 64, |x, y| {
        image::Rgba([x as u8 * 4, y as u8 * 4, 170, 255])
    });
    tex.save(test.join(format!("{key}.png")))?;
    state
        .borrow()
        .db
        .put("skins", &key, json!({"name":"UV test"}))?;
    act("View", &key);
    act("Model", "");
    w.invoke_rotate(0., 57., 0.);
    snap("skin")?;
    for page in [0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14] {
        act("nav", &page.to_string());
        ensure!(
            w.get_page() == page && w.get_dialog().is_empty(),
            "Page {page} failed"
        );
    }
    for theme in ["Halloween", "Christmas", "Normal"] {
        act("nav", "8");
        act(theme, "");
        act("nav", "0");
        snap(theme)?;
        w.window().set_size(slint::LogicalSize::new(1200., 800.));
    }
    ensure!(
        state.borrow().db.list("profiles")?.len() == 4,
        "Isolation failed"
    );
    w.hide()?;
    Ok(())
}
fn main() {
    tracing_subscriber::fmt().init();
    if let Err(e) = run() {
        if std::env::args().any(|a| a == "--smoke-test") {
            let _ = fs::write("target/smoke-error.txt", format!("{e:#}"));
        } else {
            rfd::MessageDialog::new()
                .set_title("NOVA Launcher")
                .set_description(english_error(&e))
                .show();
        }
        std::process::exit(1)
    }
}
