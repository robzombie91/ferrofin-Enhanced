// Exercise the same request dispatch used by WASM with isolated in-memory state.
use crate::{branding, compat, portable, resources, services, styles};
use std::cell::RefCell;
use std::collections::BTreeMap;
#[derive(Default)]
struct PluginRequest {
    path: String,
    method: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    is_admin: bool,
    is_authenticated: bool,
    user_id: Option<String>,
}
struct PluginResponse {
    status: u16,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
}
fn response(status: u16, body: Vec<u8>) -> PluginResponse {
    PluginResponse {
        status,
        body,
        headers: vec![("content-type".into(), "application/json".into())],
    }
}
fn error(status: u16) -> PluginResponse {
    response(status, vec![])
}
mod ferrofin {
    pub mod plugin {
        pub mod types {
            pub struct HttpRequest {
                pub method: String,
                pub url: String,
                pub headers: Vec<(String, String)>,
                pub body: Option<Vec<u8>>,
            }
        }
    }
}
mod host {
    use super::*;
    thread_local! {static STORE:RefCell<BTreeMap<String,Vec<u8>>>=RefCell::new(BTreeMap::new());}
    thread_local! {pub static FULL:std::cell::Cell<bool>=std::cell::Cell::new(false);}
    pub fn get_state(key: &str) -> Option<Vec<u8>> {
        STORE.with(|s| s.borrow().get(key).cloned())
    }
    pub fn set_state(key: &str, value: Option<&[u8]>) -> Result<(), ()> {
        if FULL.get() && value.is_some() {
            return Err(());
        }
        STORE.with(|s| {
            if let Some(v) = value {
                s.borrow_mut().insert(key.into(), v.to_vec());
            } else {
                s.borrow_mut().remove(key);
            }
        });
        Ok(())
    }
    pub fn get_config() -> String {
        r#"{"TMDB_API_KEY":"11111111111111111111111111111111","RadarrApiKey":"private-test-value","AutoPauseEnabled":true}"#.into()
    }
    pub struct Reply {
        pub status: u16,
        pub body: Vec<u8>,
    }
    pub fn http_fetch(r: &ferrofin::plugin::types::HttpRequest) -> Result<Reply, ()> {
        if let Some(path) = r.url.strip_prefix("https://api.themoviedb.org/3/") {
            assert_eq!(r.method, "GET");
            let (status, body) = match path {
                "configuration?api_key=22222222222222222222222222222222" => {
                    (200, r#"{"images":{}}"#)
                }
                "configuration?api_key=33333333333333333333333333333333" => (401, "{}"),
                "configuration" => {
                    assert_eq!(r.headers[1].1, "Bearer test.token.here");
                    (200, r#"{"images":{}}"#)
                }
                "movie/42/watch/providers?api_key=11111111111111111111111111111111" => {
                    (200, r#"{"results":{}}"#)
                }
                _ => panic!("unexpected TMDB request"),
            };
            return Ok(Reply {
                status,
                body: body.as_bytes().to_vec(),
            });
        }
        assert_eq!(r.url, "http://radarr:7878/api/v3/system/status");
        assert_eq!(r.method, "GET");
        assert_eq!(r.headers[0].1, "test");
        assert!(r.body.is_none());
        Ok(Reply {
            status: 200,
            body: b"{}".to_vec(),
        })
    }
}
include!("routes.rs");
fn request(path: &str) -> PluginRequest {
    PluginRequest {
        path: path.into(),
        method: "GET".into(),
        ..Default::default()
    }
}
fn user(path: &str) -> PluginRequest {
    PluginRequest {
        user_id: Some("ab-cd".into()),
        is_authenticated: true,
        ..request(path)
    }
}
fn parse(reply: PluginResponse) -> Value {
    assert_eq!(reply.status, 200);
    serde_json::from_slice(&reply.body).unwrap()
}
#[test]
fn assets_and_privacy() {
    assert_eq!(handle(&request("/bootstrap")).status, 401);
    assert_eq!(
        handle(&request("/Configuration/page.js")).headers[0].1,
        "application/javascript"
    );
    let data = parse(handle(&user("/bootstrap")));
    assert_eq!(data["UserSettings"]["Settings"]["IsAdmin"], false);
    assert_eq!(data["UserSettings"]["Settings"]["AutoPauseEnabled"], true);
    assert!(!data.to_string().contains("private-test-value"));
    assert!(data["ComponentGroups"].is_array());
    assert_eq!(
        handle(&user("/user-settings/aaaa/settings.json")).status,
        403
    );
}
#[test]
fn persist_and_apply() {
    let mut req = user("/user-settings/abcd/settings.json");
    req.method = "POST".into();
    req.body = Some(br#"{"AutoPauseEnabled":false,"IsAdmin":true}"#.to_vec());
    assert_eq!(handle(&req).status, 415);
    req.headers
        .push(("Content-Type".into(), "application/json".into()));
    assert_eq!(handle(&req).status, 200);
    let read = || parse(handle(&user("/user-settings/abcd/settings.json")));
    assert_eq!(read()["IsAdmin"], false);
    assert_eq!(read()["AutoPauseEnabled"], false);
    let stale = req;
    let mut req = user("/apply-user-settings");
    req.method = "POST".into();
    req.body = Some(br#"{"properties":["AutoPauseEnabled","RadarrApiKey"]}"#.to_vec());
    assert_eq!(handle(&req).status, 403);
    req.is_admin = true;
    assert_eq!(parse(handle(&req))["applied"], 1);
    assert_eq!(handle(&stale).status, 200);
    assert_eq!(read()["AutoPauseEnabled"], true);
    assert_eq!(handle(&stale).status, 200);
    assert_eq!(read()["AutoPauseEnabled"], false);
    assert!(read().get("RadarrApiKey").is_none());
}
#[test]
fn admin_only_actions() {
    let mut req = user("/arr/validate/radarr");
    req.query = "url=http%3A%2F%2Fradarr%3A7878".into();
    req.headers.push(("X-Arr-ApiKey".into(), "test".into()));
    assert_eq!(handle(&req).status, 403);
    req.is_admin = true;
    assert_eq!(parse(handle(&req))["ok"], true);
    req.path = "/UploadBrandingImage".into();
    req.method = "POST".into();
    req.query = "fileName=icon-transparent.png".into();
    req.body = Some(b"<svg/>".to_vec());
    assert_eq!(handle(&req).status, 415);
    req.body = Some(b"\x89PNG\r\n\x1a\n".to_vec());
    assert_eq!(handle(&req).status, 200);
    assert_eq!(
        parse(handle(&request("/BrandingStatus")))["icon-transparent.png"],
        true
    );
    req.path = "/DeleteBrandingImage".into();
    assert_eq!(handle(&req).status, 200);
    assert_eq!(
        parse(handle(&request("/BrandingStatus")))["icon-transparent.png"],
        false
    );
}

#[test]
fn tmdb_validation_tests_the_unsaved_key_for_admins_only() {
    let mut req = user("/tmdb/validate");
    req.method = "POST".into();
    req.headers.push((
        "Content-Type".into(),
        "application/json; charset=utf-8".into(),
    ));
    req.body = Some(br#"{"apiKey":"22222222222222222222222222222222"}"#.to_vec());
    assert_eq!(handle(&req).status, 403);
    req.is_admin = true;
    assert_eq!(parse(handle(&req)), json!({"ok":true}));
    req.body = Some(br#"{"apiKey":"test.token.here"}"#.to_vec());
    assert_eq!(parse(handle(&req)), json!({"ok":true}));
    req.body = Some(br#"{"apiKey":"33333333333333333333333333333333"}"#.to_vec());
    assert_eq!(handle(&req).status, 401);
    req.body = Some(br#"{"apiKey":""}"#.to_vec());
    assert_eq!(handle(&req).status, 400);
}
#[test]
fn tmdb_runtime_uses_private_server_key() {
    let data = parse(handle(&user("/bootstrap")));
    assert_eq!(data["PublicConfig"]["TmdbEnabled"], true);
    assert!(!data
        .to_string()
        .contains("11111111111111111111111111111111"));
    assert_eq!(
        handle(&request("/tmdb/movie/42/watch/providers")).status,
        401
    );
    assert_eq!(handle(&user("/tmdb/movie/42")).status, 403);
    let mut req = user("/tmdb/movie/42/watch/providers");
    req.query = "api_key=override&append_to_response=credits".into();
    assert_eq!(parse(handle(&req)), json!({"results":{}}));
    let page = std::str::from_utf8(resources::required("/Configuration/page.js")).unwrap();
    assert!(page.contains("data: JSON.stringify({apiKey})"));
    assert!(!page.contains("tmdb/validate`, { apiKey"));
    assert!(env!("FERROFIN_PLUGIN_EGRESS")
        .split(',')
        .any(|v| v == "api.themoviedb.org"));
}

#[test]
fn imported_settings_receive_policy_even_when_full() {
    host::set_state(
        "profile:ab-cd",
        Some(br#"{"settings":{"autoPauseEnabled":false,"randomButtonEnabled":true}}"#),
    )
    .unwrap();
    let mut apply = user("/apply-user-settings");
    apply.method = "POST".into();
    apply.is_admin = true;
    apply.body = Some(br#"{"properties":["AutoPauseEnabled"]}"#.to_vec());
    assert_eq!(handle(&apply).status, 200);
    let key = "je:ab-cd:settings.json";
    host::FULL.set(true);
    let settings = parse(handle(&user("/bootstrap")))["UserSettings"]["Settings"].clone();
    assert_eq!(settings["AutoPauseEnabled"], true);
    assert_eq!(settings["RandomButtonEnabled"], true);
    assert!(host::get_state(key).is_none());
    assert_eq!(handle(&apply).status, 507);
    host::FULL.set(false);
    host::set_state(key, Some(br#"{"AutoPauseEnabled":false}"#)).unwrap();
    host::FULL.set(true);
    assert_eq!(
        parse(handle(&user("/bootstrap")))["UserSettings"]["Settings"]["AutoPauseEnabled"],
        true
    );
    host::FULL.set(false);
    parse(handle(&user("/bootstrap")));
    assert_eq!(
        serde_json::from_slice::<Value>(&host::get_state(key).unwrap()).unwrap()["__feRevision"],
        1
    );
}
