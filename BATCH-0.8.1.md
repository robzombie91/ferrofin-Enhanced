# Ferrofin Enhanced 0.8.1 preview

The repository manifest lists 0.8.1 first and retains 0.8.0. Back up plugin state and the installed WASM before testing.

## Recovery and task progress

- Maintenance clears a deleted account from the restore journal on a 404 from the account lookup. Other failures, including a rejected policy write, keep the entry for retry.
- MDBList and metadata refresh skip failed titles, advance the cursor and report partial failures. A failed MDBList call consumes budget. The next library pass can retry a skipped title.
- Watched-request cleanup leaves unverified requests alone and continues checking later requests. Playback refresh and Spoiler Guard isolate account failures. The dashboard may report a partial failure even when other work succeeded.
- Arr history seeks to the requested page for one instance. With multiple instances it merges newest-first pages, buffering at most one page per source. Deep combined pages still require scanning earlier entries.

## Storage and caching

- Personal settings, bookmarks, hidden content, presets, filters and spoiler state share a 1 MiB allowance per account. The per-document limit is 256 KiB. Oversized saves return HTTP 413. Existing data stays readable. Replace old oversized documents with smaller ones. The server's plugin-wide quota still applies across all users and caches.
- New reviews use eight storage buckets and a separate 128 KiB allowance per author. Legacy reviews remain readable and editable in place. An older plugin cannot display reviews written to the new buckets.
- Versioned assets can be cached privately for a year. Unversioned packaged assets use one hour. Dynamic responses retain their existing cache policy. Dashboard screenshot links open externally on demand.
- Seerr searches and discovery can reuse a viewer's linked numeric ID for 15 seconds. Changes to a link may take that long to appear in browsing. Management and write operations recheck the link.

## Verification

126 Rust tests passed, plus browser, dashboard, packed-client and migration suites. Formatting, native and WASM Clippy, release component validation and checksum verification passed locally. The WASM is 16,317,174 bytes. GitHub Actions and live Ferrofin behavior have not been verified for this build.

On a test server, confirm recovery with a disposable deleted account, quota rejection without data loss, Arr date ordering, cursor progress on a failed title and cleanup around a stale Seerr link. Use disposable requests for deletion tests.
