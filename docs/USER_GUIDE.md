# Using NOVA

## Quick start

On Home enter a **NOVA name**, choose an **Edition**, select a **Minecraft** release and choose the **Build**. Click **Use profile** to create or switch to an isolated installation. Using the same local name switches back to your saved NOVA ID. The name is for launcher personalization only. The edition, game version and build identify a reusable installation. Your NOVA IDs share this library.

- **Vanilla** uses official Mojang releases. Older clients that need extracted natives should be launched through the official launcher.
- **Fabric and Quilt** offer Automatic and specific loader versions. NOVA checks the loader service when installing. A loader release appearing in the list does not guarantee it works with every game version.
- **Forge and NeoForge** use **Get installer**. Confirm the download, then open the verified JAR in Explorer and choose Install client. Close the official launcher before installing. The installer requires a compatible Java runtime. Return to NOVA and click Rescan. Older Forge builds may have no installer or published checksum.
- **OptiFine** uses **Get OptiFine** to open the publisher's page for the selected build. Follow the publisher's installation steps. Return to NOVA and rescan. Do not mix OptiFine, Forge and Fabric unless compatibility is independently established.

**Refresh editions** reloads the online catalogs. The last saved catalog remains available if a service is down. Local OptiFine, Forge, NeoForge, Fabric and Quilt descriptors in the default Minecraft directory can also appear in the selector. **Versions** offers the broader Mojang catalog including snapshots.

## Playing via Microsoft

After preparing the selected installation, close Minecraft Launcher. Choose **Link & open** and review the confirmation. **Link profile** backs up launcher_profiles.json and adds a new custom entry for this NOVA folder. Existing installations are preserved. When prompted, open the official launcher, select the displayed NOVA installation and sign in to play. Opening the official launcher directly does not add a link. No profile is added until you confirm.

If you later delete a linked NOVA profile, remove its installation entry in the official launcher too. Links use the default Windows Minecraft directory. They do not synchronize saves from other installations.

## Other controls

1. Open the account area at bottom left and create a local ID. Add an avatar or switch identities there. Local IDs personalize the same Windows library. They provide no authorization to run Minecraft.
2. Open Versions, wait for the public catalog, enter a version or release type, and select Search. Create an installation with an exact version. Fabric and Quilt accept an optional loader build. Only modern metadata with Java 17 or newer and classpath natives is supported.
3. In Library select an installation. Runtime sets memory and window size. Leave Java blank to download the matching Mojang runtime or choose an absolute java.exe path. Install downloads the game. Repair rechecks files. Manage opens appearance, duplication and content actions. Keep the game closed during changes.
4. On this build, choose Open official launcher on Home to play through Microsoft. That app uses its own installations. NOVA does not transfer your local profile or sign you in there. If NOVA cannot detect a Store installation, Get official launcher opens the publisher’s download site. In Servers, Copy address puts the selected address on your clipboard for Direct Connection.

   With an approved NOVA client ID configured, sign in with an entitled account from Accounts. Device authorization displays a temporary code for Microsoft's sign-in page. See SECURITY.md for application registration. Play revalidates the session and installation. Add a server with its hostname and optional port to use supported Quick Play.
5. Mods, Resource packs and Shaders operate on the selected installation. Use Modrinth to search, then Review to inspect the proposed download. Review lists additional required projects. Check local files independently for conflicts. Disabling appends .disabled to a file. Enable restores its filename. Choose resource packs and shader packs in game. Shader packs need a compatible shader implementation.
6. Import modern PNG skins in Skins. Select View, move the three sliders, choose Model to toggle arm width and use Export PNG to save a copy for the official launcher. Apply is available for an authenticated account.
7. Create a pack linked to a profile in Modpacks. Edit that profile's content to change the pack. Check config files for secrets before export. Backups save private copies. Restore and Duplicate create independent profiles. A restored installation needs Install to rebuild the client cache.
8. Settings changes themes, motion and transfer concurrency. Customize changes the Home section and server shortcuts. Automatic mode selects Halloween in October and Christmas in November and December.

The recovery folder under launcher data holds removed files. Review it before permanently deleting anything. Uninstall from Windows Installed apps. Uninstallation leaves data and any saved credentials intact. Sign out before uninstalling to remove the refresh credential.



