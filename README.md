# NOVA Launcher 0.2.0

A Windows x64 engineering preview for Java Edition installations. Independent project, unaffiliated with Mojang or Microsoft. No game files or credentials ship with this project.

Run dist/nova-launcher.exe directly or use dist/Nova-Setup-x64.exe. Both builds are unsigned. The installer targets the current Windows user. Launcher data lives separately under %LOCALAPPDATA%/NovaLauncher and survives uninstall.

## English edition

Open NOVA Launcher from the Windows Start menu after installation. On Home, type your local NOVA name, pick Edition, Minecraft and Build, then click Use profile. The main button changes to the next action for the selected installation. Link & open can add a separate installation to the official launcher after confirmation. The Microsoft account determines your in-game identity. See the [quick start](docs/USER_GUIDE.md) for installer and linking instructions.

NOVA starts in English. Settings can switch the interface to Italian. Windows file pickers and system prompts follow the Windows display language. Third-party titles, descriptions, and user-entered names retain their original text.

NOVA downloads and installs Vanilla, Forge, NeoForge, Fabric, Quilt and OptiFine
files directly inside each profile. It does not run an external loader installer.
The edition catalog refreshes automatically at startup, including new Minecraft
and loader releases.

The Mods page can search Modrinth or CurseForge. CurseForge requests use the
`NOVA_CURSEFORGE_KEY` build secret; the key is never stored in source or in the
public repository. Modpack Studio imports CurseForge or Modrinth archives into
a new playable profile, and its Play action starts the associated profile.
Versions can also create exact custom Minecraft/loader combinations.

## Development

Use stable Rust for x86_64-pc-windows-msvc, MSVC Build Tools and a Windows SDK. Run from the workspace root.

```powershell
cargo build --release --locked
cargo test --release --workspace --locked
cargo test --release -p nova-core -- --include-ignored
cargo run --release -p nova-core --example update_catalog
Start-Process target/release/nova-launcher.exe -ArgumentList '--smoke-test' -Wait
./package.ps1
```

The live tests contact public distribution servers. The installation test downloads a complete client, libraries and assets into temporary storage. It never authenticates or launches. The smoke test uses an isolated directory and writes screen captures under target.

See [the user guide](docs/USER_GUIDE.md), [architecture](docs/ARCHITECTURE.md), [security](docs/SECURITY.md), [pack format](docs/MODPACK_FORMAT.md), [troubleshooting](docs/TROUBLESHOOTING.md), [verification status](docs/STATUS.md) and [third-party notices](docs/THIRD_PARTY.txt).
Use verify-installer.ps1 to install into a unique test folder, verify the binary, run the GUI smoke test and uninstall. It skips machines with an existing NOVA registration.

## Releases and updates

The installer and signed update feed are published from GitHub Actions. Add a
base64-encoded Ed25519 release key as the `NOVA_RELEASE_KEY_BASE64` repository
secret, then push a tag such as `v0.3.1`. The workflow builds the Windows
installer, signs `nova-update.json`, creates the GitHub release and uploads
the installer plus the signed feed.

The launcher is English by default. The language selector in Settings switches
between English and Italian and saves the choice locally. Startup shows a short
animated NOVA splash.


