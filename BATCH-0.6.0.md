# Ferrofin Enhanced 0.6.0 preview

Built for the Ferrofin 0.5.0 plugin ABI. Local tests use simulated services. Keep the previous WASM and back up configuration and plugin state before upgrading. Treat backups as secrets.

## Maintenance and recovery

Banner-only is the default. The updated dashboard requires an explicit choice to disable accounts, block remote access or do both. Old saved actions alone cannot activate the new policy code.

1. Save a dedicated local Ferrofin key and schedule **Reconcile maintenance access** every minute. Check that the task runs successfully.
2. Test with a disposable non-admin. Confirm the selected accounts before saving. The all-users option targets non-admin accounts. Disabling an account revokes sessions and the user must sign in again after restoration.
3. Test a short manual window and a scheduled UTC window. Verify the account policy before, during and after each window. Manual maintenance takes precedence. Ending it during an active schedule can return to scheduled restrictions.
4. Before disabling Enhanced, removing its key or rolling back, disable the schedule, end manual maintenance and run reconciliation. Check the admin maintenance status for zero restricted accounts and no recovery pending. Verify the affected accounts in Ferrofin.

Enhanced records the original values of changed flags before sending full policies and checks the saved flags afterward. If restoration fails, keep the plugin state, restore key access and rerun reconciliation. Review affected accounts manually if recovery still fails. Concurrent administrator edits can race a full policy update. A timed window depends on a working scheduler, key and plugin. Restrictions can outlast the banner if any of these fail.

## Changes to verify

- **Media tags** support small incremental metadata updates and a configurable 1–16 MiB administrator snapshot limit. The default is 2 MiB. Leave space for two snapshots plus other plugin state. Library changes can require a full rebuild. Test an update and a removal. The optional viewer mode needs server mode, unrestricted access and library exclusions turned off. It reads the user's library in pages of 50. Check two accounts and a protected series. Guard changes invalidate the viewer revision. Native API responses remain unchanged.
- **Leaving Soon** caches provider membership for 1–168 hours and rechecks the viewer's library. Schedule **Refresh Leaving Soon** if you want background refreshes. Named collections remain live. Maintainerr checks library membership and rule settings. Multiple equally eligible collections require administrator review. Reclaimerr resolves a season against its linked parent and season number. Only enable proxy identity headers on a trusted deployment. Test with disposable media before allowing deletion requests.
- **Seerr** pages account and request lists, rejects ambiguous links, expands discovery filters and checks linked permissions for advanced requests, delegated requests and issues. Verify a restricted viewer, a normal linked user and a manager. **Arr** pages queues and history and adds series, season and version information for progress and release matching. Missing or conflicting provider IDs can prevent matching.
- **Activity** supports older pages and optional repeat playback history from playback stops, capped at 100 records per account. Review sharing and own-only settings before enabling. Stops can include unfinished items. Missed events cannot be reconstructed and favorites lack reliable timestamps.
- **Providers** add AniList series aliases from TMDB, language and page options, MDBList rating handling, Does the Dog Die usage tracking, grouped Wikidata award recipients and chunked review translations. Provider coverage depends on available IDs, credentials and network permissions.
- **Appearance and usage** include revised palette calculations, stricter preset validation and a separate administrator control for the server splash image. Usage counters accept the two known event names locally. Automatic Continue Watching removal reporting still lacks an event source.

## Import selected C# settings

Run an offline preview first. Either source argument can be omitted.

```sh
python3 -B tools/migrate.py --config /path/to/config.xml --user-dir /path/to/account
```

The tool reads selected scalar preferences and supported settings, bookmarks, shortcuts, Elsewhere, hidden-content and trigger documents. It skips sensitive and automation configuration. Review media IDs before importing across servers. The tool does not remap IDs or copy the original database.

To apply on the machine hosting Ferrofin, append `--apply --target USER_UUID --backup NEW_DIRECTORY`. Enter the matching session token at the prompt. XML changes require an administrator. The tool connects directly to 127.0.0.1 on port 8096. It saves originals in a private directory before writes and verifies each changed document. Existing values including defaults take priority unless you explicitly supply `--replace`. A failure can leave earlier documents applied. Inspect the backup before retrying.

## Remaining limits

See [host requirements](FERROFIN-BLOCKERS.md) for native artwork overlays, server-side spoiler filtering, native home rows, branding across clients and independent policy expiry. Shared item looks remain hidden. The standalone KefinTweaks grid stays separate. [PARITY.csv](PARITY.csv) retains conservative adapter classifications. Live provider behavior, browser rendering, policy recovery and large-library performance still need verification.
