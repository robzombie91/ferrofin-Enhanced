# Ferrofin Enhanced

The catalog offers **0.8.6 preview**. The [0.8.6 release](BATCH-0.8.6.md) updates the dashboard and web client branding and credits the original plugin author.

## Install from the Ferrofin plugin catalog

1. Open **Dashboard → Plugins → Repositories** and add a repository named **Ferrofin Enhanced**.
2. Paste this URL and save the repository.

   ```text
   https://raw.githubusercontent.com/robzombie91/ferrofin-Enhanced/main/manifest.json
   ```

3. Open **Dashboard → Plugins → Catalog**, search for **Ferrofin Enhanced**, and select **Install**.
4. Restart Ferrofin and check **Dashboard → Plugins** for the installed version.

For manual installation, download the [0.8.6 WASM](artifacts/0.8.6/ferrofin_enhanced.wasm), [checksum](artifacts/0.8.6/SHA256SUMS) or [ZIP](artifacts/0.8.6/ferrofin-enhanced-0.8.6.zip), then follow [Install and check](#install-and-check).

## In-player episode preview

During episode playback, select **Episodes** beside the web player’s settings button. Choose a season to see thumbnails, descriptions, runtime and watched status. Select an episode to play it from its saved position. The browser uses the signed-in viewer’s library and requires a matching local playback session to switch episodes.

This feature is enabled by default in the local build. Each viewer can turn off **In-player episode preview** beside the automatic picture-in-picture setting in Ferrofin Enhanced. Inspired by [Namo2’s InPlayerEpisodePreview](https://github.com/Namo2/InPlayerEpisodePreview).

## In-player Franchise Organizer integration

Open the player’s list button while watching a movie or episode in a [Franchise Organizer](https://github.com/robzombie91/ferrofin-franchise-organizer) library card. Select a franchise, pick a view and watch order, or play **Next Up**. The player reads the viewer’s saved preferences and keeps any changes local to the dialog.

The independent **In-player Franchise Organizer integration** toggle is enabled by default under **Ferrofin Enhanced → Playback**. See the [0.8.5 notes](BATCH-0.8.5.md) for matching rules and playback behavior.

## Port status

**Waiting on Ferrofin.** Viewer-specific spoiler filtering, native artwork overlays and selective metadata updates need [host changes](FERROFIN-BLOCKERS.md). Ferrofin has loaded 0.8.0 and registered all 12 tasks and the web client transformation. Catalog installation and end-to-end feature tests remain unverified. See the [handoff](HANDOFF.md) for next steps.

A Rust wasm32-wasip2 backend for the original [Jellyfin Enhanced client in robzombie91/ferrofin-Enhanced](https://github.com/robzombie91/ferrofin-Enhanced/tree/fd183fb53a44d06a9646c156239ce5423e3f27b7). Targets the Ferrofin 1.6.1 plugin ABI 0.5.0.

[Port status and next-session handoff](HANDOFF.md)

[0.8.0 metadata setup, migration and verification](BATCH-0.8.0.md)

[0.7.0 changes, upgrade checklist and Seerr automation](BATCH-0.7.0.md)

[0.6.0 changes, maintenance recovery and migration](BATCH-0.6.0.md)

## Scope

This build replaces the earlier custom form with the original HTML, CSS, scripts, icons and localization files. The dashboard and user menu both display Ferrofin Enhanced. The 14 admin tabs, section engine, descriptions, search, shortcut editor and tag controls come from the pinned fork. Browser modules remain JavaScript. Rust handles plugin registration, bundling and delivery, authentication checks, configuration projections, user state, styles and service adapters.

**This is an incomplete backend port.** Controls from the original are visible even when a corresponding server feature is unavailable. A saved setting says that the value was stored. It does not confirm that a related service or scheduled job ran. Do not rely on this preview to enforce access restrictions, user maintenance, content filtering or spoiler protection.

[PARITY.csv](PARITY.csv) inventories 249 HTTP method and path declarations in the original controllers. It is a source inventory, not a test pass rate. Packaged client entries serve embedded files. Local storage adapters use Ferrofin state. Client adaptations use Ferrofin web APIs. Partial adapters implement only part of the upstream behavior. The controllers are only one layer. Original middleware, background services and event consumers have separate requirements.

### Implemented paths and limits
 
- TMDB connection testing uses the unsaved key from an admin-only JSON POST. Save the key for runtime access. The client receives a TmdbEnabled flag. The server requests TMDB configuration, genres and watch providers over HTTPS. Viewer access depends on the current Ferrofin policy described below. TMDB needs public HTTPS access only. Do not add it to the private HTTP grant. The legacy GET validation path tests the stored key only.

- The original client loads its 216-module manifest in groups. All 33 bundled locales and the admin page assets are included. Local assets cover only a subset of the original CDN. Browser-specific differences may remain.
- The dashboard loads and updates native Ferrofin plugin configuration. Changes compare expected fields before a full read/merge/write. Concurrent updates are not atomic. The admin read and write APIs are restricted by Ferrofin. API keys entered here are stored in server plugin configuration.
- User settings, shortcuts, bookmarks, hidden content, Elsewhere preferences and filter profiles use per-user host state. Applying admin settings copies supported fields when a user next refreshes. The 98 settings mappings are joined by 17 Hidden Content defaults. The original 0.2 profile remains in place. A new profile starts from compatible preferences and bookmarks in that profile. New edits are not copied back to 0.2. Use the optional migration tool for selected C# settings.
- Media tags use the signed-in user's library API. Server-wide item looks are hidden until per-user library access checks can be verified. Personal looks remain available. The administrator snapshot and poster preview are described below. Native clients receive original artwork. The style editor supports the original color tables with palette tints, luminance and contrast adjustments. The personal preset store includes three built-in presets, import previews and export. Validation differs from the .NET version.
- Branding images are public web artwork. Only admins can upload and delete them. This version accepts PNG, JPEG, ICO, GIF and WebP up to 1 MiB, subject to the plugin's state quota. It adapts web logos and favicons in the browser. It cannot rewrite Ferrofin's static files.
- The local Ferrofin API key supports session reads, broadcasts, account lookups, library matching and moderation. Admins can test, save or remove the key. The plugin stores it in plaintext in server-side plugin state. Treat state backups as sensitive. The key is never returned through the settings form. Use a dedicated key and revoke it in Ferrofin when retiring the plugin.
- Arr admins can check configured services, inspect queues, history and calendars, search for releases, add or monitor a title, and send a release to the download client. These operations can make real changes. Progress and arrival matching require the local API key and matching provider IDs. Matching is limited to movies, series, seasons and episodes. Identification checks saved destinations.
- Seerr supports parts of discovery, requests, watchlists, issues, request management and user linking. The manual account import sends unblocked Ferrofin IDs to the first configured Seerr URL. Save the exclusion list before importing. Audit and link checks read up to 20,000 accounts across 100 pages. Viewer requests require a linked account and evidence of unrestricted access. A missing policy field can prevent access. Automatic account imports are optional. Watchlist tasks are described below.
- Personal bookmarks, hiding from Continue Watching and Next Up, local reviews, Catch Up, spoiler preferences, quality images and manual maintenance notices use plugin state. Spoiler filtering remains client-side. Opt-in maintenance actions can disable accounts and revoke sessions.
- Partial provider support includes AniList, MDBList, Does the Dog Die, TMDB, Wikidata awards for titles and people, and translation. The declared destinations are listed in Cargo.toml. A public translation endpoint may need a build-time egress change. Local usage counters cover a subset of events.

## NetFin desktop layout in 0.5.12

On NetFin series pages the episode strip and Seasons each occupy a full row. This adjustment leaves the cast, mobile and TV layouts alone.

## Japanese movie titles in 0.5.11

The web client checks verified movie ID pairs after explicit AniList IDs and before title searches. The first mapping links [Pokémon: The First Movie](https://www.wikidata.org/wiki/Q834799) (TMDB 10228) to [AniList 528](https://anilist.co/anime/528/).

When the library title and year give no AniList match, the plugin can use the saved TMDB key and the movie’s TMDB ID to look up its Japanese original title, English title and original release year. It retries AniList with those names and that year. Ambiguous matches are skipped. An explicit AniList ID still takes priority. No metadata is written to the library.

## Local icons in 0.5.9

The plugin serves review logos, dashboard icons, award badges, Rotten Tomatoes icons, the Seerr poster placeholder and country flags locally. The Metadata Icons setting supplies icons for 18 domains. Other metadata links retain their text. See [icon sources](port/icons/README.md) for credits. Hard-refresh after upgrading to load the updated web scripts.

## AniList movie and series matching in 0.5.8

Turn on **Elsewhere → AniList → Show AniList Reviews**. Existing AniList IDs take priority. For movies and series marked Anime or Animation, and titles without genres, the web client can also load reviews without an AniList or TMDB ID. When enabled, the fallback sends the title, original title, media format and release year to AniList for search. It accepts only one matching entry with the same release year and a matching title or alias after normalization. Incomplete or conflicting results are skipped. Regional cuts and compilations may remain unmatched. The detail page interleaves up to ten reviews from each external provider. Expand Reviews as an administrator for a diagnostic when AniList returns no cards. Test on the main series page or a movie. Season and episode pages do not fetch external reviews. No library metadata is changed. Non-admin viewers need the local Ferrofin key configured and an unrestricted account.

## Series schedules, activity and TMDB in 0.5.6

This release combines the work planned for 0.5.4 through 0.5.6. Save a dedicated local Ferrofin API key for viewer policy checks and activity. Save the TMDB key for schedules and external data.

- **Series badges** use the signed-in library and TMDB series ID. Badges can show the last and next air dates, season counts and finale information. When a special aired last, the client tries the latest regular season for the previous regular episode. A missing match, denied request or provider failure leaves library status available. These are series badges, not a separate episode calendar.
- **Activity** reads current history when the page opens. It shows the latest playback per title and user, current favorites without dates, and local movie and series reviews when enabled. The feed pages through up to 2,000 entries, 200 at a time. Repeat play history is optional. Large libraries or many accounts may exceed host request limits. If the server is unavailable the client can still show personal watch history.
- **Review privacy before upgrading.** Enabling Activity Feed with the own-only switch off shares past activity with unrestricted viewers. With own-only on, admins and unrestricted Trusted users can still see shared activity. Non-admin shared results exclude hidden and disabled authors and require viewer-visible titles. Restricted viewers receive personal activity only. Active Streams has independent permissions.
- **TMDB** allows administrators and unrestricted viewers to use the supported title, episode, season, release, review and search routes. Viewers limited only by a maximum parental rating can receive schedule fields for a rated series when Ferrofin returns the exact series under their user ID and its TMDB ID matches. They cannot browse full external metadata. Other restrictions or unverifiable access keep library status only. Genre and provider lookups remain available.
- Ferrofin 1.6.1 omits unset optional parental ratings. The shared policy check now accepts that format and rejects blocked folders and parental sub-ratings. Check existing Seerr automation settings because previously skipped unrestricted users can now qualify.

## Automatic Seerr account imports in 0.5.3

**Check the auto-import toggle and save exclusions before upgrading.** A previously saved enabled setting can now create real Seerr accounts when the web client checks access. The default is off. Configure both API keys and verify the first Seerr URL. The client can only request an import for its signed-in user. Use the scheduled task below to include users who have not opened the web client.

Both automatic paths skip excluded, disabled, restricted and already linked users. They require a complete Seerr account list within 100 pages and 20,000 results and verify the new links after import. A failed confirmation can mean the account was created but the link is not yet visible. Check Seerr before retrying.

## Event automation in 0.5.1

Ferrofin delivers library batches and playback starts and stops while the plugin is enabled. Save the local API key and enable the relevant settings. No separate timer is needed. The host may drop events under load. The dashboard tasks can reconcile missed watchlist additions, existing titles and tag snapshots.

- **Spoiler Guard** can protect a series on the first start of season 1 episode 1. The plugin checks play count, position and series progress. Manual opt-outs are remembered. Successful Seerr requests can pre-arm a TMDB ID. When new movies or series arrive, the plugin checks each account and the configured library scope before applying pending or automatic protection. Metadata-only updates do not re-arm titles. Restricted or unverifiable viewers are skipped. Reload an open page to refresh its guard list.
- **Seerr watchlist sync** checks newly added IDs when enabled. Only matching items are eligible for likes. This event only imports additions.
- **Maintenance reminders** target selected non-admin sessions during active manual or scheduled maintenance. The plugin verifies the current session, user and title and limits reminders to one per session every five minutes.
- **Admin tag snapshots** support small metadata updates. Additions, removals and larger changes trigger a rebuild on the next read. An initial rebuild is still required.

Events are best-effort. Long scans and large account lists can hit the host deadline. Check Ferrofin logs for automation warnings. Verify these workflows on a test server before enabling them for all users.

## Changes in 0.5.0

The last 33 HTTP declarations in the inventory now have handlers or packaged equivalents. The 0.5.0 inventory classified 193 of the 249 declarations as partial. The activity backend brought the current count to 194. These counts describe routing coverage. They do not measure feature parity. This build was tested with mock HTTP responses and plugin state, without live service writes.

### Leaving Soon and removal tools

Configure a dedicated Ferrofin key and the selected provider's own credentials. Reclaimerr takes precedence when enabled. The page reuses provider membership between refreshes. Browser badges reuse the viewer's list for one minute. Non-admin reads require an unrestricted viewer policy. Missing policy information can block them. The **Leaving soon home row** toggle displays up to 20 visible titles on the Ferrofin web home page, earliest removal first. Dated titles show the removal date in the browser’s locale. The toggle defaults to on. Turn it off if you already use a KefinTweaks row. The row requires the web transform and does not register native Home Screen Sections.

For a read-only list without a removal tool, enter up to 20 existing collection names under Media Tags → Leaving soon → Leaving collections, one per line. A dedicated Ferrofin key is still required. Names match exactly ignoring case and surrounding whitespace. Use unique names because only the first visible collection per name is read. The server checks direct members against the viewer’s library and honors Hide watched. Admin refresh counts unique members before watched filtering. Collections supply no deletion dates or removal actions. They are used when the selected provider lacks usable configuration. A failed request to a configured provider still returns an error.

**Marking a title or approving a request can cause permanent media deletion.** Use a test library first. Test the list, item status and user audit before enabling writes. Avoid duplicate submissions after a timeout or failed refresh. Check the provider's state directly before retrying.

- Maintainerr reads active deletion collections and paged membership. Mark checks type and library membership and prefers manual collections with rules disabled. Ambiguous destinations are rejected. Keeping and postponing require a current membership.
- Reclaimerr requires version 0.6.15 or later. Its administrator paths cover holds, recent removals, matching movie versions and series copies, scheduling, keeping, postponing, reviewing requests, account audits and imports. Scheduling requires a unique TMDB result and a linked media-server item. Season scheduling also requires a matching season. Proxy-based lookups require a trusted configuration and an active linked account. Dates use UTC. The audit checks account linkage and active status. It cannot certify token scopes.
- User deletion requests require Reclaimerr 0.6.25 or later, the request toggle and one linked active account. The list and item menu check request eligibility. Before filing, the plugin checks for a pending request for the same media type and provider ID. The requester sees whether an existing request is theirs. Concurrent submissions can still race. Only an administrator can approve or deny one. The import accepts one Jellyfin provider and uses preview revisions for accounts ready to create. It skips existing links and leaves ambiguous rows for review.

### Dashboard tasks

Ferrofin Enhanced registers twelve tasks. The operator controls their schedule in Ferrofin. The dashboard actions also run synchronously, so large libraries may exceed the host's request or state limits. Inspect the last run and provider state after any failure. A multi-user operation can complete for some users before an error.

- **Fetch Ratings from MDBList** refreshes cached ratings in batches and checks the quota reserve.
- **Refresh playback history** captures recent playback when repeat play history is enabled.
- **Remove watched requests from Seerr** permanently deletes eligible request records when enabled. Back up Seerr before scheduling this task.
- **Reconcile maintenance access** applies and restores account restrictions. Schedule every minute before using timed or scheduled restrictions.
- **Refresh Leaving Soon** refreshes removal provider membership.
- **Refresh Enhanced metadata** checks ten movies or series per run and requests a normal refresh for missing provider tags or community scores. See [provider setup](BATCH-0.8.0.md).
- **Import Ferrofin users to Seerr** checks for missing accounts when automatic import is enabled. Schedule this before watchlist tasks if you want new accounts included.
- **Sync watchlists from Seerr to Ferrofin** adds likes for matching movies and series. Requested media can be included independently. Enable re-addition prevention to remember imports for the configured retention period.
- **Sync watchlists from Ferrofin to Seerr** adds liked titles to the linked Seerr account. Save exclusions and enable the desired directions first. Both directions require unrestricted accounts and unique library matches by type and TMDB ID.
- **Sync watchlist removals** is optional. Schedule it after the enabled addition tasks. Its first run records titles present on both lists. Later runs can clear Ferrofin likes or remove Seerr entries according to the selected policy. The default lets Ferrofin removals propagate to Seerr. Changing the account link, Seerr URL or policy resets the baseline when observed. Records expire after the configured retention period. Library files are unaffected.
- **Apply Spoiler Guard** adds guard entries for unwatched titles in the saved scope. The task skips started titles. The interactive preview and apply controls let you choose. Check the preview before applying. Health reports record unreadable profiles. Acknowledging one leaves the profile untouched. The web client handles presentation. The plugin cannot strip spoilers from other clients' server responses.
- **Rebuild media tags** creates an opt-in administrator snapshot with a default limit of 2 MiB (configurable from 1 to 16 MiB) and up to 256 pages of 100 items. The snapshot includes per-version stream facts, container and size when available. Rebuild existing snapshots to populate the new fields. It requires room for the previous and new snapshots during a rebuild. After changing library exclusions, rebuild the snapshot. The plugin scans remaining virtual folders individually and deduplicates shared items. An item present in any included library can appear. A snapshot with different exclusions is withheld. Spoiler Guard disables the shared admin snapshot. Eligible viewers can opt into separate filtered snapshots that honor library exclusions.

### Web and dashboard

The quality image picker groups labels in the order used by the web renderer. It accepts PNG and WebP up to 1 MiB and 1024 × 512 pixels. The Media Tags server tab has a primary and thumbnail artwork preview using the rating, year and age classification. Scheduled maintenance banners use UTC, including overnight windows. Manual banners take precedence. Account restrictions require explicit opt-in and a dedicated key. The client includes source maps, authenticated plugin views and an avatar proxy restricted to Seerr avatar paths.

## Build and test

On CachyOS install base-devel, python, rust and rust-wasm. Alternatively use rustup with the pinned toolchain. Node is optional for the client test.

```sh
cargo test --locked --lib
python3 tests/port.py | node
bash build.sh
```

On systems with JavaScriptCore GTK 6, run `python3 -B tests/jsc.py` to check both legacy suites and the packaged client without Node.

The build packages the vendored files offline with Python's standard library. Cargo needs its dependencies once. No C# runtime is required. The output is dist/ferrofin_enhanced.wasm. The web/ directory and earlier browser tests are legacy 0.2 material. The old profile API is retained for compatibility. The current client comes from upstream/ and port/.

## Recover catalog updates after a manual install

[Ferrofin 1.6.1 checks for a GUID-named module](https://github.com/mangoleaf/ferrofin/blob/v1.6.1/crates/ferrofin-core/src/plugin_manager.rs#L1670-L1681) before upgrading an already loaded plugin. If the only installed copy is `ferrofin_enhanced.wasm`, rename it once in the active plugin directory. Leave the state and configuration files in place. If both filenames exist, stop and check which copy is active before changing anything.

On the example Docker host, run this when playback is idle, then retry the catalog update and restart again after a successful install.

```sh
cd /mnt/data/arrstack/ferrofin/data/plugins &&
sudo mv -n ferrofin_enhanced.wasm 3da0fccd-c298-482a-b70d-d48ed054826b.wasm &&
test ! -e ferrofin_enhanced.wasm &&
sudo docker restart ferrofin
```

## Install and check

Use a test server first. Back up the installed module and server data before changing versions. Install only one copy of this plugin's GUID in the plugins directory. Stop or restart the server when no one is watching.

```sh
cd ~/Projects/ferrofin-enhanced
plugins=/mnt/data/arrstack/ferrofin/data/plugins
test ! -e "$plugins/ferrofin_enhanced.wasm" || exit 1
sudo install -m 0644 dist/ferrofin_enhanced.wasm "$plugins/3da0fccd-c298-482a-b70d-d48ed054826b.wasm"
sudo docker restart ferrofin
sudo docker logs --since 2m ferrofin 2>&1 | grep -Ei 'enhanced|3da0fccd|wasm'
```

Check the installed version and the registered web transform. Hard-refresh the browser. In the dashboard’s left menu, open Ferrofin Enhanced under Plugins. This is the main settings page for Ferrofin Enhanced. Verify Overview, Display and Media Tags. Change a reversible preference and reload. Check the user menu for Ferrofin Enhanced and confirm bookmark isolation with two accounts. The web transform requires the server-hosted index.html. A separate web frontend may bypass it.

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

Create a dedicated server API key in Ferrofin. In Ferrofin Enhanced open Extras → Active Streams → Ferrofin API key and choose **Test and save**. Refresh, then test again with the field empty to verify persistence. The connection check reads Sessions. Verify each external service separately using its own credentials. Removing the saved key clears the plugin copy. Revoke it separately on the server.

To roll back, reinstall the previous WASM at the same filename and restart Ferrofin. Restore the server data backup if configuration also needs to be rolled back.

## Credits

Ferrofin Enhanced is based on [Jellyfin Enhanced](https://github.com/n00bcodr/Jellyfin-Enhanced), created by [n00bcodr](https://github.com/n00bcodr). Thank you to n00bcodr and the original project’s contributors.

## Sources and licensing

GPL-3.0-only, see LICENSE. The server interface is from [Ferrofin v1.6.1](https://github.com/mangoleaf/ferrofin/blob/v1.6.1/crates/ferrofin-wasm/wit/ferrofin-plugin.wit). Build scaffolding derives from the [MIT plugin template](https://github.com/mangoleaf/ferrofin-plugin-template), see LICENSE-template. The original web files are under upstream/. Packaging adapts the original route prefix and GUID, uses a native settings bridge and replaces the original tag-data and item statistics requests. Generated defaults and field lists derive from PluginConfiguration.cs, JellyfinEnhancedController.cs and MediaTagsPortable.cs. The style catalog adapts TagStyles.cs and TagStylePalettes.cs. Service icons from [selfh.st/icons](https://github.com/selfhst/icons) are included unmodified under CC BY 4.0, see upstream/LICENSE-selfhst. Provider and region lists come from [Jellyfin Elsewhere](https://github.com/n00bcodr/Jellyfin-Elsewhere/tree/main/resources). Other included images and logos retain their respective owners' rights.
