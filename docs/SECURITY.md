# Security and deployment

## Authentication

Set NOVA_CLIENT_ID in the launch environment to an approved Microsoft public-client application ID with consumer accounts, device code flow, Xbox Live sign-in and Minecraft Services approval. No private client secret belongs in a desktop build. Follow [Microsoft device authorization guidance](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-device-code). Enter the device code only at Microsoft's device sign-in page. Sign-out removes the Windows Credential Manager entry. One Microsoft refresh credential is shared by this Windows user's local NOVA IDs.

A fresh Xbox, XSTS, Minecraft Services, entitlement and profile exchange is required before launch. The game receives an access token in the Java process arguments. Protect local process access. Avoid sharing crash reports containing command lines. No credentials are intentionally written to SQLite or application logs. No offline launch path is provided.

## Distribution services

CurseForge import requires a licensed NOVA_CURSEFORGE_KEY in the process environment. Never bundle a personal key. File access is checked through the [CurseForge API](https://docs.curseforge.com/rest-api/). Requests without download permission are rejected. Only trusted HTTPS hosts are accepted by the file transfer service. Modrinth content is third-party executable code. A hash checks integrity but cannot establish that a mod is safe. Run only trusted content. Local data directories must be writable only by trusted users.

## Updates

Release maintainers must set NOVA_UPDATE_URL to an HTTPS endpoint and NOVA_UPDATE_KEY to a hex Ed25519 public key at compile time. No public endpoint or key is assumed. The feed is a JSON object with manifest and signature strings. Sign the exact UTF-8 bytes of the inner manifest string and hex encode the signature. The manifest contains version, url and lowercase sha256. It must reference a newer same-origin EXE. The app checks signatures and the package digest and requires confirmation. Automatic checks are opt-in. The signing key stays off the client. Recovery currently relies on reinstalling a previously trusted build. Authenticode signing and rollback testing remain release requirements.

## Version selector and official launcher links

The bundled editions.json contains version identifiers only. Refresh editions queries Mojang, Fabric, Quilt, Forge, NeoForge and OptiFine. Forge and NeoForge installers are saved under installers in the launcher data folder after verifying publisher checksums. NOVA does not execute them. OptiFine downloads stay on optifine.net. Use trusted Java installers only.

Link profile is an explicit action. Close Minecraft Launcher before confirming it. NOVA creates a backup of launcher_profiles.json under %APPDATA%/.minecraft/nova-profile-backups and adds a new installation keyed by the NOVA profile UUID. Backups may contain personal settings and must remain private. Existing version descriptors are never replaced. Newly created Fabric or Quilt descriptors use the official loader services, restricted class names, library hosts and JVM flags. Existing local mods and installations are trusted user content. If recovery is required, close both launchers and preserve the current file before restoring any backup. Do not copy credentials between accounts.
