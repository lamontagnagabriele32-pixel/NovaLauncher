# NOVA pack v1

A .novapack is a ZIP containing nova.json with format 1, backup false, name, version (Minecraft), loader, build, revision, description, author, optional memory and resolution metadata, and files. Entries contain a forward-slash relative path, sha256, included flag and optional source. Embedded configuration lives under files/config or files/defaultconfigs. External mods, shaders and resource packs require a permitted CDN URL in source.url. Export excludes cached client files, worlds and credentials. Portable export omits disabled files and rejects local-only binaries without an approved download source.

Private profile snapshots use backup true and may include worlds, configuration, options, screenshots and content binaries. Never publish private snapshots. Archive import rejects links, traversal, encrypted entries, ambiguous manifests, unsafe names, excessive expansion and duplicate archive entries. Limits include 20,000 entries and 8 GiB expanded data. Hashes detect corruption. An untrusted manifest can still reference malicious content.

Modrinth import accepts required client references from the Modrinth CDN and configuration overrides. CurseForge support is restricted to v1 manifests with standard overrides and authorized mod JAR references. Unsupported content fails explicitly.

