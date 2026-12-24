# Ferrofin Enhanced handoff · 2026-12-24

**Catalog version is 0.8.1 preview.** See [audit fixes and live checklist](BATCH-0.8.1.md) and [checksums](artifacts/0.8.1/SHA256SUMS). Live testing is pending. The catalog retains 0.8.0. Server logs confirmed the earlier 0.8.0 startup and registration of twelve tasks.

## Waiting on Ferrofin

The 0.8.0 preview is the checkpoint on `main` from the `ferrofin-0.3.3` branch. Pause work on viewer-specific spoiler filtering, native artwork overlays and selective metadata updates until Ferrofin exposes the required hooks. Recheck the [host requirements](FERROFIN-BLOCKERS.md) against the next available API before resuming. No upstream delivery date is confirmed.

Live testing can proceed independently. Follow the [0.8.1 checklist](BATCH-0.8.1.md) and [0.8.0 checklist](BATCH-0.8.0.md) on a test server first.

The upstream client is pinned in `upstream/`. Make client adaptations in `port/` and `port/assets.py`, backend changes in `src/`. The old `web/` client is legacy.

## Implemented and locally tested

Checked boxes cover the named behavior. See [README](README.md) for configuration, access and size limits. The port remains incomplete.

- [x] Dashboard plugin menu, original admin and viewer settings, tab pause/resume controls, Media Tags conflicts and list edits, stale-tab revision handling, 0.2 settings migration, bootstrap when storage is full. Auto-pause must be enabled for the viewer.
- [x] Through 0.5.0 — all 249 original controller declarations have routes or adaptations. Includes partial Arr, Seerr, Leaving Soon, Maintainerr, Reclaimerr, provider, branding, personal storage, tag snapshot, artwork preview and maintenance banner support.
- [x] 0.5.1 — library and playback events for Spoiler Guard, watchlist additions, maintenance reminders and tag invalidation.
- [x] 0.5.2 — bidirectional Seerr watchlist additions and a separate removal task. The first removal run records shared entries.
- [x] 0.5.3 — optional Seerr self-import and scheduled account imports. Six dashboard tasks in total.
- [x] 0.5.6 — combined 0.5.4–0.5.6 work on episode schedule badges, shared activity with visibility checks, TMDB access for unrestricted viewers and limited schedule fields for eligible rating-limited viewers.
- [x] 0.5.7–0.5.8 — AniList movie and series matching, mixed review sources and admin diagnostics.
- [x] 0.5.9 — local icon routes, artwork fallbacks, metadata icons and flag sprite.
- [x] 0.5.10–0.5.11 — Japanese movie title and year fallback via TMDB, plus one verified movie mapping from TMDB 10228 to AniList 528. Explicit AniList IDs take priority.
- [x] 0.5.12 — NetFin desktop row adjustment in `port/netfin.js`. No cast changes.
- [x] 0.5.13 — read-only Leaving Soon from named collections, including badges, viewer list, item DTOs and admin status/refresh. Verify BoxSet discovery and direct ParentId membership on a live server with a known collection and two viewers.
- [x] 0.5.14 — Leaving Soon web home row and KefinTweaks Limit support, Reclaimerr request eligibility and duplicate handling, Media Tags snapshot library exclusions and per-version streams, quality-image picker response and grouping.

- [x] 0.6.0 — [Batch changes and recovery instructions](BATCH-0.6.0.md). Eight tasks. Keep maintenance restrictions off until the reconciliation task is scheduled and tested.

- [x] 0.7.0 — [Plugin changes and upgrade checklist](BATCH-0.7.0.md). Eleven tasks. Seerr playback requests and watched-request deletion require fresh opt-in. MDBList scores are projected into tag snapshots.

- [x] 0.8.0 — [Metadata provider and personal migrations](BATCH-0.8.0.md). Twelve tasks. Provider disabled by default.

**Inventory** [PARITY.csv](PARITY.csv) now has 194 partial adapters, 24 local storage adapters, 16 client adaptations (including one with shared looks disabled), 13 packaged client entries, one bundled subset and one plugin handler. The former 193 partial count predates the activity backend. These are endpoint classifications, not feature completion percentages.

## Verification

The following passed again at handoff. No live service writes were performed.

```sh
cargo fmt --check
cargo test --locked --offline -q
python3 -B tests/jsc.py
python3 -B tests/migration.py
cargo clippy --locked --offline --tests -- -D warnings
cargo clippy --locked --offline --target wasm32-wasip2 -- -D warnings
(cd dist && sha256sum -c SHA256SUMS)
```

126 Rust tests passed. JavaScriptCore passed the browser, dashboard and packed-client suites. Build with `bash build.sh` after code changes. Refresh the checksum after rebuilding.

**User-reported live results** include visible schedule, activity and TMDB features, TMDB reviews on some titles, AniList labels after a library scan and three reviews from a direct lookup of AniList 528. Automatic matching for that film after the mapping change remains unverified. These observations do not establish complete provider or permission behavior.

## Open work

See [Ferrofin host requirements](FERROFIN-BLOCKERS.md) for the 1.6.1 and 1.6.2 source audit.

- [ ] Test 0.8.0 using the release checklist. Repeat the 0.7.0 checks. Check watched-request deletion with disposable Seerr history and inspect the three new tasks. Check the web row after switching accounts, the quality image picker and a tag rebuild excluding one library. Check Reclaimerr with disposable accounts.
- [ ] Verify the NetFin layout, local icons and flags, and automatic Pokémon mapping on a live server. Consider broader verified ID mappings. Digimon's international compilation has no confirmed one-to-one mapping.
- [ ] Test watchlist additions and removal baselines, account imports, activity privacy and parental restrictions using separate test accounts. Review saved settings before running tasks that modify accounts or lists.
- [ ] Remaining backend work includes independent maintenance expiry, native home screen integration, native metadata write safety and live provider parity. The earlier proposed version numbers for these features were used for other fixes.
- [ ] Audit native artwork, server-side spoiler filtering, branding and event coverage against Ferrofin host capabilities. Keep **server-wide item looks hidden** per user decision until library access checks are verified.
- [ ] Check Git state before publishing. No push was performed at handoff.

## Separate work outside this plugin

The user explicitly separated the all-seasons grid from Ferrofin Enhanced. It is a KefinTweaks JavaScript Injector override. The latest standalone script is `/tmp/kefintweaks-grid/all-seasons-v7.js` with simulated tests in `test-v7.py`. These temporary files may disappear. V7 retains the continuous grid, thumbnails, season jump and flash, and calls KefinTweaks playback directly. Live Play and Resume are awaiting confirmation. Do not fold this script into the WASM project.
