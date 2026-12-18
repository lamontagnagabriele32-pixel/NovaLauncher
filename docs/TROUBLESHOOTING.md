# Troubleshooting

- Missing version on Home. Use Refresh editions. The picker lists releases and matches each edition to its catalog. Use Versions for snapshots.
- Get installer still appears after setup. Run the publisher's installer for the exact build, choose the default Minecraft directory and select Rescan in Library. Forge and NeoForge are external installers.
- Link unavailable. Open Minecraft Launcher once to initialize its configuration, close it, then use Link & open. The linked installation is named NOVA followed by the edition and a short identifier.
- Build rejected. Select Automatic for Fabric or Quilt. Some combinations require a particular loader build. Existing installations are kept separate.

- Empty catalog. Check connectivity to piston-meta.mojang.com and choose Refresh. Narrow results with a version or release type.
- Interrupted download. Retry Install or Repair. Completed files pass a hash check before reuse. Partial files restart from zero.
- Java mismatch. Open Library and choose Runtime. Supply a trusted absolute path to java.exe for the major version required by the release.
- Missing client ID or expired sign-in. See SECURITY.md. Sign in again after registration. A NOVA ID cannot provide Minecraft access.
- Pack rejected. Check supported paths, content providers, size limits and hash metadata. Keep the original archive. Do not disable validation.
- Database unavailable. Close other copies, preserve the complete data directory and inspect available disk space and Windows permissions. Avoid deleting nova.sqlite.
- Update failed. Keep the current installation and rerun a known-good installer. Application data lives outside the installation directory.

