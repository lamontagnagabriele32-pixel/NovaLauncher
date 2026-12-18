# Architecture

The Cargo workspace uses two crates. nova-core contains the service modules and nova-launcher builds the native application with Slint's Winit backend and software renderer. build.rs embeds Slint resources and the Windows icon. The interface uses shared theme colors, reusable buttons and database-backed lists. No web view or Node runtime is required.

## Storage

Store opens a SQLite connection with a versioned migration, indexed modification times, JSON validity checks and named collections. Profile creation and the selected profile change share a transaction. The filesystem is authoritative for local content files. Metadata and Modrinth sources are attached to the profile. Several reserved collections are empty. UUID directories under instances own worlds, content and a private .nova game cache. Skin PNGs and custom artwork use separate storage.

## Execution

The UI owns State and a Tokio runtime. Service jobs have a separate SQLite connection. A single foreground operation can schedule multiple concurrent transfers. During a task, a Slint timer checks a result channel and a shared progress string. No activity timer runs when idle. net.rs writes temporary files, verifies their hashes and publishes them. game.rs resolves manifests and assembles game arguments using a validated main class. auth.rs performs device authorization and session refresh. archive.rs stages imports before publishing a new directory. catalog.rs resolves Modrinth releases. updater.rs uses a build-time trust root.

## Rendering

skin.rs builds six cuboids and their outer layers from a modern 64 by 64 UV map. Orthographic projection, back-face culling and inverse texture sampling run in Rust. Sliders change yaw, pitch and zoom. Surface ordering is approximate where layers intersect. Seasonal landscapes and line icons are original SVG assets. The standard theme is the initial default. Automatic mode follows the Windows calendar.

## Editions

editions.rs constructs a catalog from publisher metadata and verifies Forge and NeoForge installer JAR downloads. selection.rs matches exact version descriptors in the default Windows Minecraft directory, remembers the selected local identity and installation together, and creates an optional custom profile entry after confirmation. The GUI picker reads a bundled catalog on first run. Refresh editions replaces it only after successful validation. The editor keeps local identities separate from Microsoft authentication.
