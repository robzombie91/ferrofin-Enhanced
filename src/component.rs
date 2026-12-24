#[allow(clippy::too_many_arguments)]
mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "plugin",
    });
}

use bindings::*;

use ferrofin::plugin::host;

struct Plugin;
include!("routes.rs");

fn response(status: u16, body: Vec<u8>) -> PluginResponse {
    PluginResponse {
        status,
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("cache-control".into(), "private, no-store".into()),
        ],
        body,
    }
}

fn error(status: u16) -> PluginResponse {
    response(status, format!(r#"{{"status":{status}}}"#).into_bytes())
}

impl Guest for Plugin {
    fn descriptor() -> PluginDescriptor {
        PluginDescriptor {
            id: env!("FERROFIN_PLUGIN_GUID").to_owned(),
            name: env!("FERROFIN_PLUGIN_NAME").to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: env!("FERROFIN_PLUGIN_DESCRIPTION").to_owned(),
        }
    }

    fn default_config() -> String {
        String::from_utf8(resources::required("@defaults").to_vec()).unwrap()
    }
    fn config_pages() -> Vec<ConfigPage> {
        resources::pages()
            .map(|(name, html, enable_in_main_menu)| ConfigPage {
                name: name.into(),
                content: html.to_vec(),
                enable_in_main_menu,
            })
            .collect()
    }
    fn declared_egress() -> Vec<String> {
        env!("FERROFIN_PLUGIN_EGRESS")
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn provider_info() -> Option<ProviderDescriptor> {
        Some(ProviderDescriptor {
            name: "Ferrofin Enhanced".into(),
            supported_kinds: vec!["Movie".into(), "Series".into()],
        })
    }

    fn scan_targets() -> Vec<String> {
        Vec::new()
    }

    fn scan_media(_item: ItemSummary) -> Result<(), String> {
        Ok(())
    }

    fn web_transforms() -> Vec<WebTransform> {
        let id = env!("FERROFIN_PLUGIN_GUID");
        let version = env!("CARGO_PKG_VERSION");
        vec![WebTransform {
            path_pattern: r"^index\.html$".into(),
            search: "</body>".into(),
            replace: format!(
                r#"<script plugin="Jellyfin Enhanced" version="{version}" dev="false" src="../Plugins/{id}/web/script?v={version}" defer></script></body>"#
            ),
        }]
    }
    fn handle_request(req: PluginRequest) -> PluginResponse {
        if req.path != "/profile" {
            return handle(&req);
        }
        let Some(key) = profile::key(req.is_authenticated, req.user_id.as_deref()) else {
            return error(401);
        };
        if req.method != "GET" && req.method != "POST" {
            return error(405);
        }
        let stored = host::get_state(&key);
        let Ok(mut data) = profile::Profile::load(stored.as_deref(), &host::get_config()) else {
            return error(500);
        };
        if req.method == "POST" {
            if !req.headers.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("content-type")
                    && v.split(';').next() == Some("application/json")
            }) {
                return error(415);
            }
            if data.apply(req.body.as_deref().unwrap_or_default()).is_err() {
                return error(400);
            }
        }
        let Ok(bytes) = serde_json::to_vec(&data) else {
            return error(500);
        };
        if req.method == "POST" && host::set_state(&key, Some(&bytes)).is_err() {
            return error(507);
        }
        response(200, bytes)
    }

    fn tasks() -> Vec<TaskDescriptor> {
        [
            (
                "enhanced-metadata",
                "Refresh Enhanced metadata",
                "Check ten movies or series and queue missing tags and community scores",
            ),
            (
                "seerr-watched",
                "Remove watched requests from Seerr",
                "Permanently remove approved available requests after the requester watches them",
            ),
            (
                "mdb-fetch",
                "Fetch Ratings from MDBList",
                "Refresh a batch of missing or stale ratings within the saved quota reserve",
            ),
            (
                "activity-refresh",
                "Refresh playback history",
                "Record recent playback for accounts when repeat play history is enabled",
            ),
            (
                "leaving-refresh",
                "Refresh Leaving Soon",
                "Refresh Maintainerr or Reclaimerr membership for web lists and badges",
            ),
            (
                "maintenance",
                "Reconcile maintenance access",
                "Apply scheduled account restrictions and restore expired policy changes",
            ),
            (
                "tag-cache",
                "Rebuild media tags",
                "Refresh the administrator tag snapshot",
            ),
            (
                "seerr-import",
                "Import Ferrofin users to Seerr",
                "Create missing Seerr accounts for eligible users when automatic import is enabled",
            ),
            (
                "seerr-sync",
                "Sync watchlists from Seerr to Ferrofin",
                "Add available titles for linked accounts",
            ),
            (
                "seerr-export",
                "Sync watchlists from Ferrofin to Seerr",
                "Add liked movies and series to linked Seerr watchlists",
            ),
            (
                "seerr-removals",
                "Sync watchlist removals",
                "Reconcile previously shared titles according to the configured removal policy",
            ),
            (
                "spoiler-apply",
                "Apply Spoiler Guard",
                "Guard existing unwatched titles in configured libraries",
            ),
        ]
        .into_iter()
        .map(|(id, name, description)| TaskDescriptor {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            category: "Ferrofin Enhanced".into(),
        })
        .collect()
    }
    fn run_task(id: String) -> Result<(), String> {
        let result = match id.as_str() {
            "mdb-fetch" => refresh_mdb(),
            "activity-refresh" => refresh_activity(),
            "enhanced-metadata" => refresh_metadata(),
            "seerr-watched" => remove_watched_requests(),
            "leaving-refresh" => refresh_leaving(),
            "maintenance" => reconcile_maintenance(),
            "tag-cache" => build_tags(),
            "seerr-import" => auto_import_seerr(None),
            "seerr-sync" => sync_pass(WatchPass::Import, None),
            "seerr-export" => sync_pass(WatchPass::Export, None),
            "seerr-removals" => sync_pass(WatchPass::Remove, None),
            "spoiler-apply" => guard_run(true, true),
            _ => return Err("Unknown task".into()),
        };
        let report = result.map_err(|code| format!("{id} failed ({code})"))?;
        if report["usersFailed"].as_u64().unwrap_or(0) > 0
            || report["errors"]
                .as_array()
                .is_some_and(|list| !list.is_empty())
        {
            let count = report["usersFailed"].as_u64().unwrap_or_default()
                + report["errors"]
                    .as_array()
                    .map_or(0, |rows| rows.len() as u64);
            let sample = match id.as_str() {
                "mdb-fetch" | "enhanced-metadata" | "seerr-watched" => report["errors"]
                    .as_array()
                    .and_then(|rows| rows.first())
                    .map(|row| format!(" First failure: {row}"))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            return Err(format!(
                "{id} completed with {count} skipped accounts or items.{sample}"
            ));
        }
        Ok(())
    }

    fn on_event(name: String, payload: String) {
        if let Err(code) = plugin_event(&name, &payload) {
            host::log(
                ferrofin::plugin::types::LogLevel::Warn,
                &format!("Enhanced {name} automation incomplete ({code})"),
            );
        }
    }

    fn remote_images(_item: ItemSummary) -> Result<Vec<ImageCandidate>, String> {
        Ok(vec![])
    }

    fn metadata_lookup(
        item: ItemSummary,
        ids: Vec<(String, String)>,
    ) -> Result<Option<MetadataResult>, String> {
        if !matches!(item.kind.as_str(), "Movie" | "Series") {
            return Ok(None);
        }
        let cfg = compat::config(&host::get_config());
        let offer = native_offer(&cfg, &item.id, &item.kind, &ids);
        if offer.failed {
            host::log(
                ferrofin::plugin::types::LogLevel::Warn,
                "Enhanced metadata source unavailable or ambiguous",
            );
        }
        if offer.tags.is_empty() && offer.rating.is_none() {
            return Ok(None);
        }
        Ok(Some(MetadataResult {
            overview: None,
            production_year: None,
            community_rating: offer.rating,
            genres: vec![],
            provider_ids: vec![],
            tagline: None,
            studios: vec![],
            tags: offer.tags.into_values().collect(),
            official_rating: None,
            end_date: None,
        }))
    }
}

bindings::export!(Plugin with_types_in bindings);
