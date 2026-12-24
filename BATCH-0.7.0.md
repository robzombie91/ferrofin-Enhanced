# Ferrofin Enhanced 0.7.0 preview

This build uses Ferrofin's existing plugin ABI 0.5.0. The installed file matched 0.6.0 during packaging. The 0.7.0 build has only been tested locally with mock services.

## Upgrade checklist

1. Back up your plugin state, configuration and previous WASM. Backups may contain API keys. Follow [installation instructions](README.md) and hard-refresh your browser.
2. Check the three Seerr switches below. They default to off, even if the equivalent legacy switches were enabled. Keep them off while testing account links. Check previously saved MDBList, maintenance, activity and watchlist settings before scheduling tasks.
3. Rebuild existing tag snapshots. Check one title in each included and excluded library, a protected series and two different viewer accounts.
4. Use a disposable library and test service accounts before enabling writes. Follow the [maintenance recovery procedure](BATCH-0.6.0.md) before removing the plugin or rolling back.

## Seerr automation

- **Auto Movie Requests** finds the next dated movie in the TMDB collection, checks local and Seerr availability and supports default, original and custom quality settings. Original mode reads the linked requester's approved profile when available. The minutes trigger needs both elapsed time and playback progress since the start event. This approximates viewing time. Pauses and seeking can affect it.
- **Auto Season Requests** uses the linked user's episode and series IDs, Seerr episode counts, the configured threshold and optional prior-episode checks. It skips specials and avoids requesting an already present next season.
- **Remove Watched Requests** enables a separate scheduled task. **This permanently deletes Seerr request history and can free request quota.** It leaves media files alone. Back up Seerr first. Only linked, eligible requesters count. The task checks approval and availability, verifies that the requester played the movie or all numbered episodes in every requested season, and rechecks the request before deletion. Concurrent edits can still race the final call.

Automatic submissions use the linked user's permissions. Each account retains up to 64 attempted targets for 24 hours to reduce duplicate requests, including after an uncertain network response. Check Seerr before retrying manually. The original automatic account import and watchlist tasks remain separate.

## Other changes

| Area | Behavior in this build |
| --- | --- |
| Hidden Content | All 17 server defaults can seed, apply and reset personal preferences. Applying selected fields preserves other choices and hidden items. |
| Seerr and Arr | Checks linked management and 4K permissions, validates season requests, binds grabs to the original Arr target and ranks concurrent transfers by status and progress. Release listings use eight slots per user. |
| Maintainerr | Same-library ties can use Radarr or Sonarr ownership. The endpoint must match an enabled Enhanced instance. Unknown or ambiguous destinations stop the action. |
| Reclaimerr | Multiple rows with one TMDB ID require a unique media-server or version link. Incomplete results stop the action. |
| Media tags | Personal snapshots honor library exclusions. Small updates stop scanning once every changed ID is found. Rebuilds advance past the most recent update. |
| Activity | The optional **Refresh playback history** task records the latest known play for up to 100 recent items per active account. Repeat plays require distinct recorded timestamps. Favorite times and missed intermediate plays cannot be reconstructed. |
| Providers | AniList checks up to five pages per search and rejects repeated or ambiguous matches. TMDB supports localized reviews, credits, videos, translations, alternate titles, external IDs and TV content ratings. Wikidata distinguishes same-named award IDs. Does the Dog Die responses use a bounded cache. |
| Translation | Server translation requests automatic language detection with an English fallback on rejected language requests. The language list is cached for one hour. Review text stays out of the cache. |
| Styles and assets | Stricter preset validation, 18 metadata domains, local Colored Ratings and 16 Jellyfish palettes. External logo and background overrides are omitted. See [credits](port/icons/README.md). |
| Local usage | With analytics and counts enabled, a verified resumable-to-completed transition increments the automatic removal counter once. This is an estimate based on playback events. No external reporting is added. |

### MDBList

The optional **Fetch Ratings from MDBList** task scans up to 100 library items per run, requests up to 20 uncached ratings and resumes from a saved cursor. It checks the account's reported quota against the configured reserve at the start of each run. Concurrent API use can consume that reserve. The 128 cache slots expire after seven days for matches and three days for confirmed misses. Slots may be reused earlier.

Enable **Use cached MDBList scores in Media Tags** to apply source, fallback and overwrite preferences when generating snapshots. Run the fetch task before rebuilding. This version leaves native library ratings alone because the [Ferrofin item update handler](https://github.com/mangoleaf/ferrofin/blob/v1.6.1/crates/ferrofin-api/src/handlers/item_update.rs) can clear unrelated metadata on a partial write.

### C# migration

The [migration tool](tools/migrate.py) also accepts spoilerblur.json. Full imports and interactive edits use the same Spoiler Guard storage. Each guard category accepts at most 1,000 entries and a guard document must fit within 512 KiB.

For an offline preview with a media mapping, run

```sh
python3 -B tools/migrate.py --user-dir /path/to/account --id-map /path/to/media-map.json
```

Use a JSON object mapping original media UUIDs to Ferrofin media UUIDs. The tool remaps known ID fields in bookmarks, hidden items and Spoiler Guard lists. It rejects collisions. Unmapped IDs remain in place. Check them before using the [apply and backup options](BATCH-0.6.0.md). Database history, service credentials and arbitrary file paths are outside this importer.

## Verification

110 Rust tests passed along with formatting, both Clippy targets, JavaScriptCore browser, dashboard and packed-client tests, migration and remapping tests, release compilation and the [artifact checksum](dist/SHA256SUMS). [PARITY.csv](PARITY.csv) retains conservative route classifications. End-to-end provider parity, live browser rendering, write recovery and performance under host quotas remain unverified. [Host limitations](FERROFIN-BLOCKERS.md) still apply. Shared item looks remain hidden and the standalone KefinTweaks grid stays separate.
