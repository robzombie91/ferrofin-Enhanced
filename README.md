# Ferrofin Enhanced 0.4.0 preview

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
- The local Ferrofin API key supports session reads, broadcasts, account lookups, library matching and moderation. Admins can test, save or remove the key. The plugin stores it in plaintext in server-side plugin state. Treat state backups as sensitive. The key is never returned through the settings form. Use a dedicated key and revoke it in Ferrofin when retiring the plugin.
- Arr admins can check configured services, inspect queues, history and calendars, search for releases, add or monitor a title, and send a release to the download client. These operations can make real changes. Progress and arrival matching require the local API key and matching provider IDs. Matching is limited to movies, series and episodes. Identification checks saved destinations.
- Seerr supports parts of discovery, requests, watchlists, issues, request management and user linking. The manual account import sends unblocked Ferrofin IDs to the first configured Seerr URL. Save the exclusion list before importing. Audit and link checks read up to 1,000 accounts. Viewer requests require a linked account and evidence of unrestricted access. A missing policy field can prevent access. Automatic imports and watchlist synchronization are absent.
- Personal bookmarks, hiding from Continue Watching and Next Up, local reviews, Catch Up, spoiler preferences, quality images and manual maintenance notices use plugin state. Activity shows the viewer's own watch history. Series badges use library status. Full episode schedules, a server-wide activity feed, enforced spoiler filtering, account lockout and scheduled maintenance are unavailable.
- Partial provider support includes AniList, MDBList, Does the Dog Die, TMDB and translation. The declared destinations are listed in Cargo.toml. A public translation endpoint may need a build-time egress change. Local usage counters cover a subset of events.
- Major remaining gaps include Leaving Soon, Maintainerr, Reclaimerr, native poster rendering, server tag cache, awards and background jobs. See PARITY.csv for individual routes. The 0.4.0 preview has been checked using mock HTTP and state, without a live server or external service.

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

Look for version 0.4.0 and the registered web transform. Hard-refresh the browser. In the dashboard’s left menu, open Jellyfin Enhanced under Plugins. This is the main settings page for Ferrofin Enhanced. Verify Overview, Display and Media Tags. Change a reversible preference and reload. Check the user menu for Jellyfin Enhanced and confirm bookmark isolation with two accounts. The web transform requires the server-hosted index.html. A separate web frontend may bypass it.

### Optional API and private service access

The local API adapter connects to http://127.0.0.1:8096 inside Ferrofin. It and private services such as Sonarr, Radarr and Seerr require the private HTTP grant. This allows the plugin to contact private network addresses. Review the plugin and service destinations before enabling it.

For the arrstack installation, [compose.enhanced.yaml](compose.enhanced.yaml) preserves the existing plugin ID and adds Ferrofin Enhanced. Check for any further IDs in the base file before applying it. Use this in place of the restart above when adding the grant. Recreating Ferrofin interrupts playback.

```sh
cd /mnt/data/arrstack
override="$HOME/Projects/ferrofin-enhanced/compose.enhanced.yaml"
sudo docker compose -f compose.ferrofin.yaml -f "$override" config --quiet
sudo docker compose -f compose.ferrofin.yaml -f "$override" up -d --no-deps --force-recreate ferrofin
```

Keep both files on future Compose runs or append the UUID to the existing comma-separated FERROFIN_WASM_PRIVATE_HTTP_ALLOW in the base file. A plain restart cannot apply an environment change.

Create a dedicated server API key in Ferrofin. In Jellyfin Enhanced open Extras → Active Streams → Ferrofin API key and choose **Test and save**. Refresh, then test again with the field empty to verify persistence. The connection check reads Sessions. Verify each external service separately using its own credentials. Removing the saved key clears the plugin copy. Revoke it separately on the server.

To roll back, reinstall the previous WASM at the same filename and restart Ferrofin. Restore the server data backup if configuration also needs to be rolled back.

## Sources and licensing

GPL-3.0-only, see LICENSE. The server interface is from [Ferrofin v1.6.1](https://github.com/mangoleaf/ferrofin/blob/v1.6.1/crates/ferrofin-wasm/wit/ferrofin-plugin.wit). Build scaffolding derives from the [MIT plugin template](https://github.com/mangoleaf/ferrofin-plugin-template), see LICENSE-template. The original web files are under upstream/. Packaging adapts the original route prefix and GUID, uses a native settings bridge and replaces the original tag-data and item statistics requests. Generated defaults and field lists derive from PluginConfiguration.cs, JellyfinEnhancedController.cs and MediaTagsPortable.cs. The style catalog adapts TagStyles.cs and TagStylePalettes.cs. Service icons from [selfh.st/icons](https://github.com/selfhst/icons) are included unmodified under CC BY 4.0, see upstream/LICENSE-selfhst. Provider and region lists come from [Jellyfin Elsewhere](https://github.com/n00bcodr/Jellyfin-Elsewhere/tree/main/resources). Other included images and logos retain their respective owners' rights.
