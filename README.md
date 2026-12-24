# Ferrofin Enhanced 0.3.3 preview

A Rust wasm32-wasip2 backend for the original [Jellyfin Enhanced client in robzombie91/ferrofin-Enhanced](https://github.com/robzombie91/ferrofin-Enhanced/tree/fd183fb53a44d06a9646c156239ce5423e3f27b7). Targets the Ferrofin 1.6.1 plugin ABI 0.5.0.

## Scope

This build replaces the earlier custom form with the original HTML, CSS, scripts, icons and localization files. The dashboard and the user menu retain the name Jellyfin Enhanced where the original client expects it. The server lists the plugin as Ferrofin Enhanced. The 14 admin tabs, section engine, descriptions, search, shortcut editor and tag controls come from the pinned fork. Browser modules remain JavaScript. Rust handles plugin registration, bundling and delivery, authentication checks, configuration projections, user state, styles and service adapters.

**This is an incomplete backend port.** Controls from the original are visible even when a corresponding server feature is unavailable. A saved setting says that the value was stored. It does not confirm that a related service or scheduled job ran. Do not rely on this preview to enforce access restrictions, user maintenance, content filtering or spoiler protection.

[PARITY.csv](PARITY.csv) inventories 249 HTTP method and path declarations in the original controllers. It is a source inventory, not a test pass rate. Packaged client entries serve embedded files. Local storage adapters use Ferrofin state. Client adaptations use Ferrofin web APIs. Partial adapters implement only part of the upstream behavior. The controllers are only one layer. Original middleware, background services and event consumers have separate requirements.

### Implemented paths and limits
 
- TMDB connection testing uses the unsaved key from an admin-only JSON POST. Save the key for runtime access. The client receives a TmdbEnabled flag. The server requests TMDB configuration, genres and watch providers over HTTPS. Movie and episode details, release dates, reviews and search are limited to admins until the original parental policy can be enforced. TMDB needs public HTTPS access only. Do not add it to the private HTTP grant. The legacy GET validation path tests the stored key only.

- The original client loads its 216-module manifest in groups. All 33 bundled locales and the admin page assets are included. Local assets cover only a subset of the original CDN. Browser-specific differences may remain.
- The dashboard loads and updates native Ferrofin plugin configuration. Changes compare expected fields before a full read/merge/write. Concurrent updates are not atomic. The admin read and write APIs are restricted by Ferrofin. API keys entered here are stored in server plugin configuration.
- User settings, shortcuts, bookmarks, hidden content, Elsewhere preferences and filter profiles use per-user host state. Applying admin settings copies supported fields when a user next refreshes. 98 server-to-user field mappings are included. The original 0.2 profile remains in place. A new profile starts from compatible preferences and bookmarks in that profile. New edits are not copied back to 0.2. The C# plugin's on-disk data is not imported.
- Media tags use the signed-in user's library API. Server-wide item looks are hidden until per-user library access checks can be verified. Personal looks remain available. Native server-side poster painting, the original tag cache and extended metadata extraction are absent. The style editor supports the original color tables with simplified palette calculations. The personal preset store includes three built-in presets, import previews and export. Validation differs from the .NET version.
- Branding images are public web artwork. Only admins can upload and delete them. This version accepts PNG, JPEG, ICO, GIF and WebP up to 1 MiB, subject to the plugin's state quota. It adapts web logos and favicons in the browser. It cannot rewrite Ferrofin's static files.
- Admin connection tests for Sonarr, Radarr and Seerr and individual Sonarr/Radarr title lookups are implemented. No broad internet grant is requested. Build-time hostnames are sonarr, radarr, seerr and api.themoviedb.org. Private network access also requires a separate Ferrofin operator grant. The existing Compose file grants it only to a different plugin. This build does not edit that file. No live service tests have been run.
- Seerr requests, permissions and discovery, Arr management and queues, calendar, external reviews, activity, Catch Up, third-party provider synchronization, maintenance actions, user moderation, native filtering, downloads, notifications, scheduled jobs and other routes listed as unported are incomplete or unavailable. Some tabs may report failed requests. Analytics reporting is absent.

## Build and test

On CachyOS install base-devel, python, rust and rust-wasm. Alternatively use rustup with the pinned toolchain. Node is optional for the client test.

```sh
cargo test --locked --lib
python3 tests/port.py | node
bash build.sh
```

The build packages the vendored files offline with Python's standard library. Cargo needs its dependencies once. No C# runtime is required. The output is dist/ferrofin_enhanced.wasm. The web/ directory and earlier browser tests are legacy 0.2 material. The old profile API is retained for compatibility. The current client comes from upstream/ and port/.

## Install and check

Use a test server first. Back up the installed module and server data before changing versions. Install only one copy of this plugin's GUID in the plugins directory. Stop or restart the server when no one is watching.

```sh
cd ~/Projects/ferrofin-enhanced
plugins=/mnt/data/arrstack/ferrofin/data/plugins
sudo install -m 0644 dist/ferrofin_enhanced.wasm "$plugins/ferrofin_enhanced.wasm"
sudo docker restart ferrofin
sudo docker logs --since 2m ferrofin 2>&1 | grep -Ei 'enhanced|3da0fccd|wasm'
```

Look for version 0.3.3 and the registered web transform. Hard-refresh the browser. In the dashboard’s left menu, open Jellyfin Enhanced under Plugins. This is the main settings page for Ferrofin Enhanced. Verify Overview, Display and Media Tags. Change a reversible preference and reload. Check the user menu for Jellyfin Enhanced and confirm bookmark isolation with two accounts. The web transform requires the server-hosted index.html. A separate web frontend may bypass it.

The optional LAN grant for the three service checks is controlled by FERROFIN_WASM_PRIVATE_HTTP_ALLOW. This plugin's UUID is 3da0fccd-c298-482a-b70d-d48ed054826b. The list is comma-separated. Granting it allows the plugin to reach private addresses through the host. Review before granting. Keep existing entries. No LAN grant is needed to view settings.

To roll back, reinstall the previous WASM at the same filename and restart Ferrofin. Restore the server data backup if configuration also needs to be rolled back.

## Sources and licensing

GPL-3.0-only, see LICENSE. The server interface is from [Ferrofin v1.6.1](https://github.com/mangoleaf/ferrofin/blob/v1.6.1/crates/ferrofin-wasm/wit/ferrofin-plugin.wit). Build scaffolding derives from the [MIT plugin template](https://github.com/mangoleaf/ferrofin-plugin-template), see LICENSE-template. The original web files are under upstream/. Packaging adapts the original route prefix and GUID, uses a native settings bridge and replaces the original tag-data and item statistics requests. Generated defaults and field lists derive from PluginConfiguration.cs, JellyfinEnhancedController.cs and MediaTagsPortable.cs. The style catalog adapts TagStyles.cs and TagStylePalettes.cs. Service icons from [selfh.st/icons](https://github.com/selfhst/icons) are included unmodified under CC BY 4.0, see upstream/LICENSE-selfhst. Provider and region lists come from [Jellyfin Elsewhere](https://github.com/n00bcodr/Jellyfin-Elsewhere/tree/main/resources). Other included images and logos retain their respective owners' rights.
