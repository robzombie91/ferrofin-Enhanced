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
    thread_local! {static STORE:RefCell<BTreeMap<String,Vec<u8>>>=const {RefCell::new(BTreeMap::new())};}
    thread_local! {pub static FULL:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};}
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
        if let Some(cfg) = get_state("test-config") {
            return String::from_utf8(cfg).unwrap();
        }
        r#"{"TMDB_API_KEY":"11111111111111111111111111111111","RadarrApiKey":"private-test-value","AutoPauseEnabled":true}"#.into()
    }
    pub struct Reply {
        pub headers: Vec<(String, String)>,
        pub status: u16,
        pub body: Vec<u8>,
    }
    pub fn http_fetch(r: &ferrofin::plugin::types::HttpRequest) -> Result<Reply, ()> {
        let ok = |data: Value| {
            Ok(Reply {
                headers: vec![],
                status: 200,
                body: serde_json::to_vec(&data).unwrap(),
            })
        };
        if let Some(path) = r.url.strip_prefix("http://127.0.0.1:8096/") {
            if r.headers[0].1.contains("invalid") {
                return Ok(Reply {
                    headers: vec![],
                    status: 401,
                    body: vec![],
                });
            }
            assert_eq!(
                r.headers[0],
                (
                    "Authorization".into(),
                    "MediaBrowser Token=\"local-private-key\"".into()
                )
            );
            return match path {
                "Sessions" => ok(
                    json!([{"Id":"aa","UserName":"Sam","RemoteEndPoint":"secretip","NowPlayingItem":{"Name":"Film"}},{"Id":"idle"}]),
                ),
                "Sessions/aa/Message" => {
                    assert_eq!(r.method, "POST");
                    assert_eq!(
                        serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap()["Text"],
                        "hello"
                    );
                    ok(json!({}))
                }
                "Users" => ok(
                    json!([{"Id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","Name":"Sam","Policy":{"IsAdministrator":false}},{"Id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","Name":"Admin","Policy":{"IsAdministrator":true}}]),
                ),
                "Users/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" => ok(
                    json!({"Id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","Policy":{"IsDisabled":false,"EnableAllFolders":true,"BlockedTags":[],"AllowedTags":[],"BlockUnratedItems":[],"MaxParentalRating":null}}),
                ),
                s if s.starts_with("Items?Recursive=true&Fields=ProviderIds&Ids=") => ok(
                    json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","Name":"Film","ProviderIds":{"Tmdb":"12"}}]}),
                ),
                "Items?Recursive=true&Fields=ProviderIds&IncludeItemTypes=Movie&AnyProviderIdEquals=Tmdb.12&Limit=10"=>ok(json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","RunTimeTicks":1,"ProviderIds":{"Tmdb":"12"}}]})),
                _ => panic!("unexpected local API call {path}"),
            };
        }
        if let Some(path) = r.url.strip_prefix("http://seerr:5055/api/v1/") {
            assert_eq!(r.headers[0].1, "seerr-secret");
            if path == "settings/jobs/jellyfin-recently-added-scan/run" {
                assert_eq!(r.method, "POST");
                return ok(json!({"success":true}));
            }
            if path == "user/import-from-jellyfin" {
                assert_eq!(r.method, "POST");
                assert_eq!(
                    serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap(),
                    json!({"jellyfinUserIds":[ACCOUNT]})
                );
                return ok(json!([{"id":42}]));
            }
            if path == "user?take=1000" {
                return ok(
                    json!({"results":[{"jellyfinUserId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","id":42}]}),
                );
            }
            assert_eq!(r.headers[2], ("X-Api-User".into(), "42".into()));
            return match path {
                "request" => {
                    assert_eq!(r.method, "POST");
                    assert_eq!(
                        serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap(),
                        json!({"mediaId":123,"mediaType":"movie"})
                    );
                    ok(json!({"id":77}))
                }
                "search?query=hello%26userId%3D1" => ok(
                    json!({"results":[{"title":"Film","requestedBy":{"email":"private"},"apiKey":"secret"}]}),
                ),
                "request/42/approve" => {
                    assert_eq!(r.method, "POST");
                    ok(json!({}))
                }
                "request/count" => ok(json!({"pending":4})),
                "request?take=20&skip=0" => ok(
                    json!({"pageInfo":{"pages":1,"results":1},"results":[{"id":42,"status":1,"type":"movie","media":{"tmdbId":12,"title":"Film"}}]}),
                ),
                _ => panic!("unexpected Seerr call {path}"),
            };
        }
        if r.url == "http://radarr:7878/api/v3/queue?includeMovie=true&pageSize=1000" {
            return ok(
                json!({"records":[{"movie":{"title":"Film","tmdbId":12},"size":400,"sizeleft":100,"downloadId":"private"}]}),
            );
        }
        match r.url.as_str() {
            "http://radarr:7878/api/v3/movie?tmdbId=12" => {
                return ok(json!([{"id":23,"tmdbId":12,"monitored":true}]))
            }
            "http://radarr:7878/api/v3/command" => {
                assert_eq!(r.method, "POST");
                assert_eq!(
                    serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap(),
                    json!({"name":"MoviesSearch","movieIds":[23]})
                );
                return ok(json!({}));
            }
            "http://radarr:7878/api/v3/release?movieId=23" => {
                return ok(json!([{"guid":"private-guid","indexerId":1,"title":"Film"}]))
            }
            "http://radarr:7878/api/v3/release" => {
                assert_eq!(r.method, "POST");
                assert_eq!(
                    serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap(),
                    json!({"guid":"private-guid","indexerId":1})
                );
                return ok(json!({}));
            }
            "http://radarr:7878/api/v3/movie/editor" => {
                assert_eq!(r.method, "PUT");
                return ok(json!({}));
            }
            "https://api.mdblist.com/tmdb/movie/42?apikey=test" => {
                return ok(
                    json!({"ratings":[{"source":"imdb","value":8.2,"score":82,"votes":100}]}),
                )
            }
            "http://translate:5000/translate" => return ok(json!({"translatedText":"Bonjour"})),
            "https://graphql.anilist.co" => {
                return ok(
                    json!({"data":{"Media":{"reviews":{"nodes":[{"user":{"name":"Reviewer"},"body":"A review","score":80}]}}}}),
                )
            }
            "https://www.doesthedogdie.com/api/v3/items?tmdb=603" => {
                return Ok(Reply {
                    status: 200,
                    body: b"{}".to_vec(),
                    headers: vec![("X-RateLimit-Remaining-Month".into(), "42".into())],
                })
            }
            "https://www.doesthedogdie.com/api/v3/items?tmdb=42" => {
                return ok(json!([{"itemTypeName":"Movie","id":11}]))
            }
            "https://www.doesthedogdie.com/api/v3/items/11" => {
                return ok(
                    json!({"topicItemStats":[{"topicId":23,"topicName":"test","yesSum":3,"noSum":2}]}),
                )
            }
            _ => {}
        }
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
                headers: vec![],
                status,
                body: body.as_bytes().to_vec(),
            });
        }
        assert_eq!(r.url, "http://radarr:7878/api/v3/system/status");
        assert_eq!(r.method, "GET");
        assert_eq!(r.headers[0].1, "test");
        assert!(r.body.is_none());
        Ok(Reply {
            headers: vec![],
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

fn post(path: &str, body: Value) -> PluginRequest {
    PluginRequest {
        method: "POST".into(),
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: Some(serde_json::to_vec(&body).unwrap()),
        ..user(path)
    }
}
fn configure(body: Value) {
    host::set_state("test-config", Some(&serde_json::to_vec(&body).unwrap())).unwrap()
}
fn admin(mut r: PluginRequest) -> PluginRequest {
    r.is_admin = true;
    r
}
const ACCOUNT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
#[test]
fn key_lifecycle_and_stream_permissions() {
    let path = "/admin/ferrofin-key";
    let mut req = post(path, json!({"key":"local-private-key","save":true}));
    assert_eq!(handle(&req).status, 403);
    req.is_admin = true;
    parse(handle(&req));
    assert_eq!(
        handle(&admin(post(path, json!({"key":"invalid","save":true})))).status,
        403
    );
    assert_eq!(saved_key().unwrap(), "local-private-key");
    for url in ["/bootstrap", "/public-config", "/private-config", path] {
        assert!(!parse(handle(&admin(user(url))))
            .to_string()
            .contains("local-private-key"));
    }
    let sessions = "/active-streams/sessions";
    assert_eq!(handle(&user(sessions)).status, 403);
    configure(json!({"TrustedUsers":"abcd","ActiveStreamsEnabled":true}));
    let list = parse(handle(&user(sessions)));
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert!(!list.to_string().contains("secretip"));
    assert_eq!(
        parse(handle(&admin(user(sessions))))[0]["NowPlayingItem"]["Name"],
        "Film"
    );
    let msg = post("/active-streams/broadcast", json!({"text":"hello"}));
    assert_eq!(handle(&msg).status, 403);
    assert_eq!(parse(handle(&admin(msg)))["sent"], 1);
    assert_eq!(
        parse(handle(&admin(user("/MaintenanceMode/Users"))))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    req.method = "DELETE".into();
    parse(handle(&req));
    assert_eq!(handle(&admin(user(sessions))).status, 503);
}
#[test]
fn scan_requires_admin() {
    let mut r = post("/jellyseerr/trigger-recently-added-scan", json!({}));
    r.query = "url=http%3A%2F%2Fseerr%3A5055".into();
    r.headers
        .push(("X-Arr-ApiKey".into(), "seerr-secret".into()));
    assert_eq!(handle(&r).status, 403);
    r.is_admin = true;
    assert_eq!(parse(handle(&r)), json!({"ok":true}));
}

#[test]
fn seerr_links_and_constrains_requests() {
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret"}),
    );
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let mut r = user("/jellyseerr/search");
    r.user_id = Some(ACCOUNT.into());
    r.query = "query=hello%26userId%3D1".into();
    assert_eq!(parse(handle(&r)), json!({"results":[{"title":"Film"}]}));
    let mut r = post(
        "/jellyseerr/request",
        json!({"mediaType":"movie","mediaId":123,"userId":1,"serverId":5}),
    );
    r.user_id = Some(ACCOUNT.into());
    assert_eq!(parse(handle(&r))["id"], 77);
    r.path = "/jellyseerr/issue/1/status".into();
    assert_eq!(handle(&r).status, 403);
    assert!(seerr_read("movie/../settings", "", 42, true).is_err());
    assert_eq!(
        seerr_read("discover/movies/genre/35", "page=2", 42, false).unwrap(),
        "discover/movies?genre=35&page=2"
    );
    assert!(seerr_read("sonarr/1", "", 42, false).is_err());
}
#[test]
fn guard_state_is_personal_and_reversible() {
    let mut add = post(&format!("/spoiler-blur/series/{ACCOUNT}"), json!({}));
    parse(handle(&add));
    parse(handle(&post(
        "/spoiler-blur/user-prefs",
        json!({"HideReviews":false}),
    )));
    parse(handle(&post("/spoiler-blur/pending/movie/42", json!({}))));
    let mut get = user("/spoiler-blur/series");
    let state = parse(handle(&get));
    assert!(state["Series"][ACCOUNT].is_object());
    assert_eq!(state["Prefs"]["HideReviews"], false);
    assert!(state["PendingTmdb"]["movie:42"].is_object());
    get.user_id = Some("def".into());
    assert_eq!(parse(handle(&get))["Series"], json!({}));
    add.method = "DELETE".into();
    parse(handle(&add));
    assert_eq!(
        parse(handle(&user("/spoiler-blur/series")))["Series"],
        json!({})
    );
    assert_eq!(
        handle(&post("/spoiler-blur/movies/bad", json!({}))).status,
        400
    );
}
#[test]
fn catchup_feed_and_undo() {
    configure(json!({"CatchUpEnabled":true,"CatchUpLogEnabled":true}));
    let log = |action| {
        post(
            "/catchup/event",
            json!({"itemId":ACCOUNT,"user":"forged","action":action,"undoOf":"watched","ok":true}),
        )
    };
    parse(handle(&log("watched")));
    let summary = || parse(handle(&admin(user("/catchup/summary"))));
    assert_eq!(summary()["topWatched"][0]["count"], 1);
    parse(handle(&log("undo")));
    assert_eq!(summary()["users"][0]["watched"], 0);
    assert_eq!(handle(&user("/catchup/events")).status, 403);
    assert_eq!(
        parse(handle(&admin(user("/catchup/events"))))["events"][0]["user"],
        "ab-cd"
    );
}
#[test]
fn quality_image_storage_and_catalog() {
    let mut req = post("/quality-tag-images/4k", json!({}));
    assert_eq!(handle(&req).status, 403);
    req.is_admin = true;
    assert_eq!(handle(&req).status, 415);
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x20\0\0\0\x10".to_vec();
    png.resize(33, 0);
    req.body = Some(png.clone());
    assert_eq!(parse(handle(&req))["Width"], 32);
    assert_eq!(handle(&request("/quality-tag-image/4k")).body, png);
    assert_eq!(
        parse(handle(&user("/bootstrap")))["PublicConfig"]["QualityTagImages"]["4K"]["Height"],
        16
    );
    req.method = "DELETE".into();
    parse(handle(&req));
    assert_eq!(handle(&request("/quality-tag-image/4k")).status, 404);
}
#[test]
fn arr_queue_projection() {
    configure(json!({"RadarrUrl":"http://radarr:7878","RadarrApiKey":"test"}));
    let r = user("/arr/queue");
    assert_eq!(handle(&r).status, 403);
    let out = parse(handle(&admin(r)));
    assert_eq!(out["items"][0]["progress"], 75.0);
    assert!(!out.to_string().contains("private"));
}
#[test]
fn hidden_admin_edits_and_whats_new() {
    let path = format!("/admin/hidden-content/{ACCOUNT}");
    let add = post(
        &format!("{path}/hide"),
        json!([{"itemId":ACCOUNT,"name":"Example"}]),
    );
    assert_eq!(handle(&add).status, 403);
    assert_eq!(parse(handle(&admin(add)))["added"], 1);
    assert_eq!(
        parse(handle(&admin(user(&path))))["hiddenContent"]["Items"][ACCOUNT]["Name"],
        "Example"
    );
    parse(handle(&admin(post(
        &format!("{path}/unhide"),
        json!([ACCOUNT]),
    ))));
    assert_eq!(
        parse(handle(&admin(user(&path))))["hiddenContent"]["Items"],
        json!({})
    );
    let updates = || parse(handle(&admin(user("/whats-new"))));
    assert!(updates()["newSettings"]["feServerKey"].is_string());
    parse(handle(&admin(post("/whats-new/dismiss", json!({})))));
    assert_eq!(updates()["newSettings"], json!({}));
}

fn as_account(mut r: PluginRequest) -> PluginRequest {
    r.user_id = Some(ACCOUNT.into());
    r
}
#[test]
fn native_reviews_visibility_and_moderation() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(json!({"ShowUserReviews":true}));
    let path = "/reviews/tv/42:s2:e3";
    let write = |n| as_account(post(path, json!({"content":"A show","rating":n})));
    assert_eq!(handle(&write(3.7)).status, 400);
    parse(handle(&write(3.5)));
    assert_eq!(
        parse(handle(&as_account(user(path))))["reviews"][0]["userName"],
        "Sam"
    );
    let mut ratings = as_account(user("/reviews/ratings"));
    ratings.query = "keys=tv%3A42%3As2%3Ae3".into();
    assert_eq!(
        parse(handle(&ratings))["ratings"]["tv:42:s2:e3"]["average"],
        3.5
    );
    let mut other = as_account(user(path));
    other.user_id = Some("b".repeat(32));
    assert_eq!(parse(handle(&other))["reviews"], json!([]));
    let mut delete = user(&format!("/reviews/admin/{ACCOUNT}/tv/42:s2:e3"));
    delete.user_id = other.user_id.clone();
    delete.method = "DELETE".into();
    assert_eq!(handle(&delete).status, 403);
    parse(handle(&admin(delete)));
    assert_eq!(parse(handle(&as_account(user(path))))["reviews"], json!([]));
}
#[test]
fn home_scope_and_bookmark_edits() {
    let path = "/user-settings/abcd/bookmark.json";
    let saved = parse(handle(&post(
        &format!("{path}/add"),
        json!({"itemId":ACCOUNT,"timestamp":0.5}),
    )));
    let id = saved["id"].as_str().unwrap();
    assert_eq!(
        parse(handle(&user(path)))["Bookmarks"][id]["ItemId"],
        ACCOUNT
    );
    let mut remove = user(&format!("{path}/{id}"));
    remove.method = "DELETE".into();
    parse(handle(&remove));
    assert_eq!(parse(handle(&user(path)))["Bookmarks"], json!({}));
    let mut r = post(&format!("/next-up/hide/{ACCOUNT}"), json!({}));
    assert_eq!(parse(handle(&r))["entry"]["HideScope"], "nextup");
    r.path = format!("/continue-watching/hide/{ACCOUNT}");
    assert_eq!(parse(handle(&r))["entry"]["HideScope"], "homesections");
    r.method = "DELETE".into();
    parse(handle(&r));
    assert_eq!(
        parse(handle(&user("/user-settings/abcd/hidden-content.json")))["Items"][ACCOUNT]
            ["HideScope"],
        "nextup"
    );
}
#[test]
fn arr_search_confines_writes_to_verified_target() {
    configure(
        json!({"ArrSearchEnabled":true,"ArrSearchManageEnabled":true,"RadarrUrl":"http://radarr:7878","RadarrApiKey":"test"}),
    );
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let mut get = admin(user("/arr/search/context"));
    get.query = format!("itemId={ACCOUNT}&instanceName=Radarr");
    let ctx = parse(handle(&get));
    assert_eq!(ctx["targets"][0]["monitored"], true);
    let r = post("/arr/search/auto", json!({"itemId":ACCOUNT}));
    assert_eq!(handle(&r).status, 403);
    assert_eq!(
        parse(handle(&admin(r)))["dispatched"][0]["commandName"],
        "MoviesSearch"
    );
    let monitor = |rev| {
        admin(post(
            "/arr/search/monitor",
            json!({"itemId":ACCOUNT,"instanceName":"Radarr","monitored":false,"revision":rev}),
        ))
    };
    assert_eq!(handle(&monitor("changed")).status, 409);
    parse(handle(&monitor(
        ctx["targets"][0]["revision"].as_str().unwrap(),
    )));
    get.path = "/arr/search/releases".into();
    let releases = parse(handle(&get));
    assert!(!releases.to_string().contains("private-guid"));
    let request = admin(post(
        "/arr/search/grab",
        json!({"itemId":ACCOUNT,"key":releases["releases"][0]["key"]}),
    ));
    assert_eq!(parse(handle(&request))["ok"], true);
    assert_ne!(handle(&request).status, 200);
    let rows = parse(handle(&admin(post(
        "/arr/progress",
        json!({"ids":[ACCOUNT]}),
    ))));
    assert_eq!(rows["items"][0]["pct"], 75.0);
}
#[test]
fn seerr_request_management() {
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret"}),
    );
    let get = |url| parse(handle(&admin(as_account(user(url)))));
    assert_eq!(get("/arr/requests/pending-count")["count"], 4);
    assert_eq!(get("/arr/requests")["requests"][0]["title"], "Film");
    let mut approve = as_account(user("/arr/requests/42/approve"));
    approve.method = "POST".into();
    assert_eq!(handle(&approve).status, 403);
    parse(handle(&admin(approve)));
}
#[test]
fn metadata_providers() {
    configure(
        json!({"DoesTheDogDieApiKey":"test","DoesTheDogDieEnabled":true,"MdblistApiKey":"test","MdblistRatingsEnabled":true,"ReviewTranslationEnabled":true,"ReviewTranslationUrl":"http://translate:5000","ShowAnilistReviews":true}),
    );
    assert_eq!(parse(handle(&user("/ddd/movie/42")))["Topics"][0]["Yes"], 3);
    assert_eq!(
        parse(handle(&user("/mdblist-ratings/movie/42")))["Ratings"][0]["Score"],
        82
    );
    assert_eq!(
        parse(handle(&post(
            "/translate",
            json!({"text":"Hello","target":"fr"})
        )))["text"],
        "Bonjour"
    );
    let mut r = admin(user("/anilist/reviews"));
    r.query = "anilistId=42".into();
    assert_eq!(parse(handle(&r))["Reviews"][0]["Author"], "Reviewer");
}
#[test]
fn maintenance_does_not_lock_users_out() {
    assert_eq!(iso_date(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(iso_date(951782400000), "2000-02-29T00:00:00.000Z");
    let enable = |action| {
        post(
            "/MaintenanceMode/Enable",
            json!({"message":"Updating","durationMinutes":10,"action":action}),
        )
    };
    assert_eq!(handle(&enable("none")).status, 403);
    assert_eq!(handle(&admin(enable("disable_accounts"))).status, 501);
    parse(handle(&admin(enable("none"))));
    assert_eq!(
        parse(handle(&request("/public-config")))["MaintenanceModeMessage"],
        "Updating"
    );
    parse(handle(&admin(post("/MaintenanceMode/Disable", json!({})))));
    assert_eq!(
        parse(handle(&request("/public-config")))["MaintenanceModeEnabled"],
        false
    );
}
#[test]
fn portable_admin_and_local_usage() {
    let doc = parse(handle(&admin(user("/admin/media-tags/export"))));
    assert!(!doc.to_string().contains("private-test-value"));
    assert_eq!(
        parse(handle(&admin(post("/admin/media-tags/preview", doc))))["changes"],
        json!([])
    );
    let track = post("/usage/track", json!({"key":"seerr.request_submitted"}));
    assert_eq!(handle(&track).status, 403);
    configure(json!({"AnalyticsEnabled":true,"AnalyticsShareUsageCounts":true}));
    parse(handle(&track));
    assert_eq!(
        parse(handle(&admin(post(
            "/usage/preview",
            json!({"shareUsageCounts":true})
        ))))["Payload"]["usageCounts"]["seerr.request_submitted"],
        1
    );
}

#[test]
fn quota_is_admin_only_and_identification_rejects_unknown_destinations() {
    configure(
        json!({"DoesTheDogDieApiKey":"test","RadarrUrl":"http://radarr:7878","RadarrApiKey":"test"}),
    );
    let mut r = user("/ddd/usage");
    r.query = "refresh=true".into();
    assert_eq!(handle(&r).status, 403);
    assert_eq!(parse(handle(&admin(r)))["RemainingMonth"], 42);
    assert_eq!(
        parse(handle(&admin(user("/ddd/usage"))))["RemainingMonth"],
        42
    );
    let mut r = admin(user("/arr/identify-url"));
    r.query = "url=http://unconfigured".into();
    assert_eq!(handle(&r).status, 404);
}

#[test]
fn account_audit_and_blocked_import() {
    let cfg = json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","JellyseerrImportBlockedUsers":"bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb","JellyseerrShowAdvanced":true});
    assert!(permission_issues(2, &cfg).is_empty());
    assert_eq!(
        permission_issues(32, &cfg),
        vec!["Advanced request options are hidden"]
    );
    configure(cfg);
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let audit = parse(handle(&admin(user("/jellyseerr/permission-audit"))));
    assert_eq!(audit[0]["linked"], true);
    assert_eq!(audit[1]["linked"], false);
    let mut r = post("/jellyseerr/import-users", json!({}));
    assert_eq!(handle(&r).status, 403);
    r.is_admin = true;
    assert_eq!(parse(handle(&r))["totalUsers"], 1);
    assert_eq!(handle(&r).status, 429);
}

#[test]
fn arrival_requires_admin_and_a_distinct_item() {
    configure(json!({"ArrSearchEnabled":true}));
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let mut r = user("/arr/progress/arrival");
    r.query = "itemId=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb&key=movie%3A12".into();
    assert_eq!(handle(&r).status, 403);
    r.is_admin = true;
    assert_eq!(parse(handle(&r))["openItemId"], ACCOUNT);
    r.query = format!("itemId={ACCOUNT}&key=movie:12");
    assert!(parse(handle(&r))["openItemId"].is_null());
}
