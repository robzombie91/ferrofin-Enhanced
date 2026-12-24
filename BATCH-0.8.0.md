# Ferrofin Enhanced 0.8.0 preview

The new movie and series metadata provider is off by default. Back up the module and server data before testing. Use a small test library first. **Tags become visible throughout the library.** Disabling the provider stops future contributions and leaves existing tags in place.

## Setup

1. Install the [WASM component](artifacts/0.8.0/ferrofin_enhanced.wasm) following the [README](README.md). Check the version after restart. Configure the dedicated local Ferrofin API key and private HTTP grants for the server and enabled Arr instances.
2. Review the audio and Arr switches, prefixes and filters. Filter Arr labels before adding a prefix, one per line. Radarr movies match by TMDB ID and Sonarr series by TVDB ID. Each instance has its own five-minute label cache. The provider checks up to eight instances per service.
3. For audio tags, the plugin reads all available movie versions or up to 2,000 episodes per series. It skips unknown language codes. The web client uses the same language names as the provider.
4. For scores, enable MDBList, configure the key and community source and fallback, then fetch ratings before enabling **Offer cached MDBList community scores**. A cache miss supplies no score.
5. Turn on **Enable Ferrofin metadata provider** and select Ferrofin Enhanced in the library metadata downloaders. Put it last to fill gaps. Ferrofin controls provider order, field locks and merging.
6. Run **Refresh Enhanced metadata** once before scheduling it. Each run checks ten movies or series and queues normal refreshes for missing tags or scores. Series refreshes may trigger additional scanning. Queue acceptance does not confirm that Ferrofin persisted the values.

## Live verification and limits

Check a movie with multiple audio tracks and a series with different languages across episodes. Verify tag filters, unrelated tags, locked fields, artwork and the community score after scanning. Repeat with an unavailable Arr instance. Complete a full pass and verify unchanged items are skipped when revisited.

There is no selective removal of old tags, forced rating replacement or native critic rating contribution. The plugin avoids full item updates. Restore the backup if test changes must be undone.

Content warnings now reject ambiguous provider matches and mismatched detail IDs. Duplicate results with the same identity are accepted.

## Personal data migration

Run `python3 -B tools/migrate.py --user-dir /path/to/account` for a local preview. The importer now reads `media-tag-presets.json` and `discovery-filter-profiles.json`. Follow the [migration instructions](BATCH-0.6.0.md) for authenticated writes. Existing names are preserved case-insensitively unless you use `--replace`. Replacements retain their IDs. The importer checks for stale lists, backs up data before writes and verifies the result. Each list is applied separately, so check the backup and output after an interruption.

## Build verification

116 Rust tests, browser, dashboard, packaged client and migration suites passed locally. Formatting, native and WASM Clippy, release component validation and [checksum](artifacts/0.8.0/SHA256SUMS) passed. Live server checks are pending.
