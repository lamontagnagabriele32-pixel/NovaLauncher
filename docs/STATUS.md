# NOVA Launcher 0.2.0 verification record

Engineering preview for Windows x64, 14 December 2026. Do not publish this build as a production release.

## English edition

Home and Accounts offer a separate route to the official launcher when NOVA has no Microsoft application registration. Detection checks the Store package data directory, which may remain after removal. NOVA hides direct Play, Apply and Connect actions when authorization is unavailable. The official launcher manages its own profiles. Link & open can register a separate installation after explicit confirmation. Authentication stays in the official launcher.

## Verified paths

- Release builds use Rust stable, MSVC and Slint. The GUI smoke test exercises local account creation, profile creation, server creation, navigation, skin rendering and seasonal changes using a temporary data store. Screenshots are from Slint's renderer.
- The core suite exercises migrations and persistence, isolation, season mapping, UV rendering and dimensions, entitlement response fixtures, hash and cancellation checks, Windows path rejection, malformed ZIP rejection, pack and backup round trips, Windows library rules and rejection of unsigned or tampered releases.
- Public endpoint integration tests downloaded and verified the current Mojang release descriptor. The live installation test installed 1.21.1 with Fabric 0.16.10, including libraries, assets and Mojang's matching Java runtime, corrupted the disposable client and ran repair. The Modrinth test searched for Fabric API, downloaded the mod, opened its metadata and exported and reinstalled the pack.
- cargo-audit initially reported two vulnerabilities. The lockfile now uses libsqlite3-sys 0.41.0 and curve25519-dalek 5.1.0. The repeat audit reported zero known vulnerabilities and seven unmaintained-package warnings. See AUDIT.txt. The dependency inventory and collected license texts do not constitute release clearance.

## Release blockers

- Microsoft and Xbox sign-in, token rotation, Credential Manager, paid launch, Quick Play and skin upload have no live account verification. No approved client ID was supplied. The entitlement fixtures exercise the decision only. No official game process was started.
- No licensed CurseForge key or authenticated update feed was available. CurseForge import, a real signed release, rollback and out-of-process update behavior remain unverified. Neither binary has Authenticode signing.
- Forge and NeoForge installer JAR downloads were verified against published checksums. Their installers were not executed. OptiFine downloads are handled by the publisher. Legacy clients with extracted natives require the official launcher. The profile-link tests use temporary directories, not the live Minecraft profile list. Quilt has no end-to-end launch verification. Profile editing keeps the base version fixed. There is no import from another launcher's directory or advanced JVM argument editor.
- Content management has local operations and Modrinth search. Required dependency planning is bounded, accepts matching releases only and cannot reliably infer local project identity. No comprehensive conflict solver, in-place mod upgrades, rich metadata for every format, shader implementation detection or automatic in-game pack activation. Remote installs currently require a filesystem supporting hard links.
- Pack editing links to the current content of a profile. No visual configuration editor or pack cover editor. Unsupported overrides and portable files without a permitted source are rejected. Backups cover profile content only. Global settings, local skin library and artwork need independent preservation.
- Downloads show aggregate measured progress and the active file. Only one foreground job can run at once. There is no persistent per-file scheduler or cross-process byte-range resume. Pause and cancellation are cooperative. Large local imports and image loads can still block the UI.
- The dashboard supports limited section selection and shortcuts. No full drag rearrangement, live server status polling, localization, full settings matrix, seasonal audio, comprehensive tooltips, OS notifications or automatic rollback. Seasonal editions share the same component layout. High-DPI, Windows 10 and long-duration performance have not been independently qualified.

## Reproduction

See README.md. The test scripts use temporary profiles. The live tests require network access. Follow SECURITY.md for trust and credential configuration.

## Final run

The previous 0.1.0 installer passed a clean installation and removal test. The 0.2.0 build adds the Home selector, profile reuse, verified installer downloads and optional links to Minecraft Launcher. See VERIFICATION.txt for the captured results.




