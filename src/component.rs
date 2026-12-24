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
        None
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
        vec![]
    }
    fn run_task(_: String) -> Result<(), String> {
        Err("Unknown task".into())
    }

    fn on_event(_event_name: String, _event_json: String) {}

    fn remote_images(_item: ItemSummary) -> Result<Vec<ImageCandidate>, String> {
        Ok(vec![])
    }

    fn metadata_lookup(
        _item: ItemSummary,
        _provider_ids: Vec<(String, String)>,
    ) -> Result<Option<MetadataResult>, String> {
        Ok(None)
    }
}

bindings::export!(Plugin with_types_in bindings);
