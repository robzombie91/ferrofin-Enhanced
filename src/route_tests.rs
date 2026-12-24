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
        if r.url.contains("/api/v3/history?") {
            let page: usize = services::param(r.url.split_once('?').unwrap().1, "page")
                .unwrap()
                .parse()
                .unwrap();
            let mut calls = state_doc("test:pages-read", json!([])).unwrap();
            calls.as_array_mut().unwrap().push(json!(page));
            store_doc("test:pages-read", &calls).unwrap();
            let base = (page - 1) * 200;
            let rows: Vec<_> = (base..(base + 200).min(15005))
                .map(|i| json!({"id":i,"date":format!("{:06}",15005-i)}))
                .collect();
            return ok(json!({"page":page,"records":rows,"totalRecords":15005}));
        }
        if r.url == "https://api.mdblist.com/tmdb/movie/43?apikey=test" {
            return Err(());
        }
        if r.url.starts_with("https://query.wikidata.org/sparql?") {
            assert!(r.url.contains("P4947"));
            return ok(
                json!({"results":{"bindings":[{"awardLabel":{"value":"Prize"},"result":{"value":"Won"}}]}}),
            );
        }
        if r.url == "http://seerr:5055/avatar/sam.png" {
            assert!(r.headers.is_empty());
            return Ok(Reply {
                headers: vec![],
                status: 200,
                body: b"\x89PNG\r\n\x1a\n12345678".to_vec(),
            });
        }
        if let Some(path) = r.url.strip_prefix("http://maintainerr:6246/") {
            assert_eq!(r.headers[1].1, "maint-test");
            return match path {
                "api/settings/radarr" => ok(
                    json!([{"id":8,"url":"http://radarr:7878/"},{"id":9,"url":"http://other:7878"}]),
                ),
                "api/collections" if get_state("test:tie").is_some() => ok(json!([
                    {"id":5,"type":1,"manualCollection":true,"libraryId":ACCOUNT,"radarrSettingsId":8},
                    {"id":6,"type":1,"manualCollection":true,"libraryId":ACCOUNT,"radarrSettingsId":9}])),
                "api/collections" if get_state("test:rules").is_some() => ok(json!([
                    {"id":1,"type":"movie","manualCollection":true,"libraryId":ACCOUNT},
                    {"id":2,"type":"movies","libraryId":ACCOUNT},
                    {"id":3,"type":1,"manualCollection":true,"libraryId":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}])),
                "api/rules" => ok(json!({"data":[{"useRules":false,"collection":{"id":2}}]})),
                "api/collections" => ok(
                    json!([{"id":42,"type":"movie","manualCollection":true,"title":"Movies","deleteAfterDays":2}]),
                ),
                "api/collections/media/42/content/1?size=500" => ok(
                    json!({"items":[{"mediaServerId":ACCOUNT,"addDate":"2028-02-28T02:30:00.000Z"}],"totalSize":1}),
                ),
                "api/collections/media/postpone" => {
                    assert_eq!(
                        serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap(),
                        json!({"collectionId":42,"mediaId":ACCOUNT,"days":7})
                    );
                    ok(json!({}))
                }
                _ => panic!("unexpected Maintainerr action {path}"),
            };
        }
        if let Some(path) = r.url.strip_prefix("http://reclaimerr:9000/") {
            if path == "openapi.json" {
                assert_eq!(r.headers.len(), 1);
                let version = if get_state("test:old_reclaim").is_some() {
                    "0.6.15"
                } else {
                    "0.6.25"
                };
                return ok(json!({"info":{"version":version}}));
            }
            if path == "api/media/series/55/seasons" {
                assert_eq!(r.headers, vec![("Remote-User".into(), "Sam".into())]);
                return ok(json!([{"season_number":1,"id":66},{"season_number":2,"id":77}]));
            }
            assert_eq!(r.headers[1].1, "Bearer reclamation-test");
            return match path {
                "api/v1/candidates?auto_delete_state=blocked&per_page=100&page=1" => ok(
                    json!({"items":[{"title":"Hold","auto_delete_state":"blocked","auto_delete_blockers":[{"code":"playing"}]}]}),
                ),
                "api/v1/scheduled-deletions?per_page=100&page=1" => ok(json!({"items":[]})),
                s if s.starts_with("api/v1/events?limit=200&event_type=") => ok(
                    json!({"items":[{"id":"id","type":"candidate.deleted","occurred_at":"2026-12-23T10:50:00Z","payload":{"candidate":{"title":"History"}}}]}),
                ),
                "api/v1/leaving-soon?per_page=100&page=1" => ok(json!({"items":[]})),
                "api/v1/movies?tmdb_id=12&per_page=5" if get_state("test:versions").is_some() => {
                    ok(state_doc("test:versions", Value::Null).unwrap())
                }
                "api/v1/movies?tmdb_id=12&per_page=5" => ok(
                    json!({"items":[{"id":33,"tmdb_id":12,"versions":[{"id":83,"service_item_id":ACCOUNT,"service_media_id":ACCOUNT}]}]}),
                ),
                "api/v1/users?limit=1000&offset=0" if get_state("test:no_link").is_some() => {
                    ok(json!([]))
                }
                "api/v1/users?limit=1000&offset=0" => ok(
                    json!([{"username":"Sam","is_active":true,"media_identities":[{"source_service":"jellyfin","source_user_id":ACCOUNT}]}]),
                ),
                "api/v1/delete-requests" => {
                    let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    assert_eq!(body["requester"]["source_user_id"], ACCOUNT);
                    assert!(get_state("test:requested").is_none());
                    set_state("test:requested", Some(b"yes")).unwrap();
                    assert_eq!(body["media_id"], 33);
                    ok(json!({"id":3}))
                }
                "api/v1/series?tmdb_id=45&per_page=5" => ok(
                    json!({"items":[{"id":55,"tmdb_id":45,"media_server_items":[{"source_service":"jellyfin","source_item_id":"dddddddddddddddddddddddddddddddd"}]}]}),
                ),
                "api/v1/scheduled-deletions" if get_state("test:season").is_some() => {
                    let data: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    assert_eq!(data["media_type"], "series");
                    assert_eq!(data["media_id"], 55);
                    assert_eq!(data["season_id"], 77);
                    store_doc("test:scheduled", &data).unwrap();
                    ok(json!({}))
                }
                "api/v1/scheduled-deletions" => {
                    let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    assert_eq!(body["movie_version_id"], 83);
                    assert_eq!(body["media_id"], 33);
                    ok(json!({"id":7}))
                }
                "api/v1/delete-requests?status=pending&per_page=100&page=1" => {
                    let mut items = vec![json!({"id":3,"status":"pending"})];
                    if get_state("test:other_pending").is_some() {
                        items.push(json!({"media_id":33,"media_type":"movie","status":"pending"}));
                    }
                    if get_state("test:requested").is_some() {
                        items.push(json!({"id":4,"status":"pending","media_id":33,"media_type":"movie","requested_by_media_identities":[{"source_service":"jellyfin","source_user_id":ACCOUNT}]}));
                    }
                    ok(json!({"items":items}))
                }
                "api/v1/delete-requests/approval-options" => {
                    ok(json!({"delete_request_grace_period_days":3}))
                }
                "api/v1/delete-requests/3/approve" => {
                    let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    assert!(body.get("scheduled_at").is_none());
                    ok(json!({}))
                }
                "api/v1/users/import-from-media-server/providers" => {
                    ok(json!([{"service_type":"jellyfin","service_config_id":8}]))
                }
                "api/v1/users/import-from-media-server?preview=true" => ok(
                    json!({"rows":[{"source_user_id":ACCOUNT,"status":"ready_to_create","revision":"a"},{"source_user_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","status":"ready_to_create","revision":"b"}]}),
                ),
                "api/v1/users/import-from-media-server?preview=false" => {
                    let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    assert_eq!(
                        body["source_user_ids"],
                        json!(["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"])
                    );
                    assert_eq!(
                        body["expected_revisions"],
                        json!({"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb":"b"})
                    );
                    assert_eq!(body["role"], "user");
                    assert_eq!(body["service_config_id"], 8);
                    ok(
                        json!({"rows":[{"source_user_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","status":"created"}]}),
                    )
                }
                _ => panic!("unexpected Reclaimerr action {path}"),
            };
        }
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
            if path == "Users/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                || path.starts_with("Items/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/Refresh?")
            {
                return Ok(Reply {
                    status: state_doc("test:status", json!(404))
                        .unwrap()
                        .as_u64()
                        .unwrap() as u16,
                    body: vec![],
                    headers: vec![],
                });
            }
            if path.starts_with("Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds&SortBy=SortName") && get_state("test:mdb-page").is_some() {
                return ok(state_doc("test:mdb-page",Value::Null).unwrap());
            }
            return match path {
                s if s.starts_with("Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=Tags,ProviderIds,CommunityRating&")=>ok(state_doc("test:metadata",Value::Null).unwrap()),
                s if s.starts_with(&format!("Items/{ACCOUNT}/Refresh?"))=>{
                    assert_eq!(r.method,"POST");
                    assert!(r.body.is_none());
                    assert_eq!(s,format!("Items/{ACCOUNT}/Refresh?metadataRefreshMode=Default&imageRefreshMode=None&replaceAllMetadata=false&replaceAllImages=false&regenerateTrickplay=false"));
                    assert!(get_state("test:refresh").is_none());
                    store_doc("test:refresh",&json!(true)).unwrap();
                    ok(Value::Null)
                }
                s if s.starts_with("Items?Recursive=true&Fields=MediaSources,MediaStreams&Ids=")=>ok(state_doc("test:audio",Value::Null).unwrap()),
                s if s.starts_with(&format!("Items?ParentId={ACCOUNT}&Recursive=true&IncludeItemTypes=Episode&Fields=MediaSources,MediaStreams&StartIndex="))=>{
                    let lang=if s.contains("StartIndex=0&"){"es-MX"}else{"deu"};
                    ok(json!({"TotalRecordCount":2,"Items":[{"Type":"Episode","SeriesId":ACCOUNT,"MediaStreams":[{"Type":"Audio","Language":lang}]}]}))
                }
                s if s.starts_with("Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds&SortBy=SortName")=>ok(json!({"Items":[{"Type":"Movie","ProviderIds":{"Tmdb":"42"}}],"TotalRecordCount":1})),
                s if s.starts_with("Items?Recursive=true&ParentId=")=>if s.contains(&format!("ParentId={ACCOUNT}")){ok(json!({"Items":[{"Id":ACCOUNT}]}))}else{ok(json!({"Items":[]}))},
                "Items?Recursive=true&Fields=ProviderIds&Ids=dddddddddddddddddddddddddddddddd&Limit=1"=>ok(json!({"Items":[{"Id":"dddddddddddddddddddddddddddddddd","Type":"Series","ProviderIds":{"Tmdb":"45"}}]})),
                "Library/VirtualFolders" => ok(json!([{"ItemId":ACCOUNT},{"ItemId":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},{"ItemId":"cccccccccccccccccccccccccccccccc"}])),
                s if s.starts_with("Items?Recursive=true&IncludeItemTypes=Movie,Series,Season") && get_state("test:scoped").is_some() => {
                    assert!(s.contains("ParentId=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb") || s.contains("ParentId=cccccccccccccccccccccccccccccccc"));
                    assert!(s.contains("Fields=MediaSources,MediaStreams"));
                    ok(json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","Name":"Film"}]}))
                }
                s if s.starts_with("Items?Recursive=true&IncludeItemTypes=Movie,Series,Season")=>ok(json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","Name":"Film","Path":"hidden","MediaStreams":[{"Codec":"aac","Path":"secret"}]}]})),
                "Items/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Images/Primary?MaxWidth=640&MaxHeight=960&Format=Jpg"=>Ok(Reply{status:200,headers:vec![],body:vec![255,216,255,0]}),
                s if s.starts_with(&format!("Items?UserId={ACCOUNT}&Recursive=true")) && s.contains("IncludeItemTypes=BoxSet")=>ok(json!({"Items":[{"Type":"BoxSet","Name":"Departing","Id":ACCOUNT},{"Type":"BoxSet","Name":"Departing Later","Id":"invalid"}]})),
                s if s.starts_with(&format!("Items?UserId={ACCOUNT}&Recursive=false")) && s.contains(&format!("ParentId={ACCOUNT}"))=>ok(json!({"Items":[{"Id":ACCOUNT},{"Id":ACCOUNT},{"Id":"cccccccccccccccccccccccccccccccc"},{"Id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}]})),
                s if s.starts_with("Items?UserId=")&&s.contains("SortBy=SortName") && get_state("test:roots").is_some()=>{
                    assert!(!s.contains(&format!("ParentId={ACCOUNT}")));
                    assert!(s.contains("ParentId="));
                    ok(json!({"Items":[]}))
                }
                s if s.starts_with("Items?UserId=")&&s.contains("&Ids=")&&get_state("test:visible").is_some()=>ok(state_doc("test:visible",Value::Null).unwrap()),
                s if s.starts_with("Items?UserId=")&&get_state("test:library").is_some()=>ok(state_doc("test:library",Value::Null).unwrap()),
                "UserItems/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/UserData?userId=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"=>{
                    assert_eq!(r.method,"GET");
                    ok(state_doc("test:rating",Value::Null).unwrap())
                }
                "UserItems/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Rating?userId=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"=>{
                    assert_eq!(r.method,"DELETE");
                    set_state("test:local-delete",Some(b"true")).unwrap();
                    ok(json!({"ItemId":ACCOUNT,"Played":false}))
                }
                s if s.starts_with("Items?UserId=")&&s.contains("IncludeItemTypes=Episode")=>{
                    let ep=state_doc("test:episode",json!({})).unwrap();
                    ok(json!({"Items":[ep]}))
                }
                s if s.starts_with("Items?UserId=")&&s.contains("Ids=dddddddddddddddddddddddddddddddd")=>ok(json!({"Items":[{"Id":"dddddddddddddddddddddddddddddddd","Type":"Series","UserData":{"Played":false}}]})),
                s if s.starts_with("Items?UserId=")&&s.contains("ParentId=")=>ok(json!({"Items":[]})),
                s if s.starts_with("Items?UserId=")=>ok(json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","Name":"Film","ProductionYear":2025,"ProviderIds":{"Tmdb":"12"},"UserData":{"Played":false}},{"Id":"cccccccccccccccccccccccccccccccc","Type":"Movie","UserData":{"Played":true}}]})),
                "UserItems/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Rating?userId=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&likes=true"=>{assert_eq!(r.method,"POST");ok(json!({"Likes":true}))},
                "Sessions" => ok(
                    json!([{"Id":"aa","UserName":"Sam","UserId":ACCOUNT,"RemoteEndPoint":"secretip","NowPlayingItem":{"Name":"Film","Id":ACCOUNT}},{"Id":"idle"}]),
                ),
                "Sessions/aa/Message" => {
                    assert_eq!(r.method, "POST");
                    let count=state_doc("test:messages",json!(0)).unwrap().as_u64().unwrap();
                    store_doc("test:messages",&json!(count+1)).unwrap();
                    assert_eq!(
                        serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap()["Text"],
                        "hello"
                    );
                    ok(json!({}))
                }
                "Users/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Policy"=>{
                    assert_eq!(r.method,"POST");
                    let policy:Value=serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    store_doc("test:policy",&policy).unwrap();
                    if get_state("test:policy-timeout").is_some(){set_state("test:policy-timeout",None).unwrap();return Err(());}
                    ok(json!({}))
                }
                "Users" if get_state("test:actors").is_some()=>ok(state_doc("test:actors",Value::Null).unwrap()),
                "Users/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" if get_state("test:policy").is_some()=>ok(json!({"Id":ACCOUNT,"Policy":state_doc("test:policy",Value::Null).unwrap()})),
                "Users" => ok(
                    json!([{"Id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","Name":"Sam","Policy":{"IsAdministrator":false}},{"Id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","Name":"Admin","Policy":{"IsAdministrator":true}}]),
                ),
                "Users/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" if get_state("test:restricted").is_some()=>ok(json!({"Id":ACCOUNT,"Policy":{"IsDisabled":false,"EnableAllFolders":false}})),
                "Users/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" => ok(
                    json!({"Id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","Policy":{"IsAdministrator":false,"IsDisabled":false,"EnableAllFolders":true,"BlockedTags":[],"AllowedTags":[],"BlockUnratedItems":[],"MaxParentalRating":null}}),
                ),
                s if s.starts_with("Items?Recursive=true&Fields=MediaSources,MediaStreams,Genres,ProviderIds,ParentId,DateCreated,Tags&Ids=")=>ok(json!({"Items":[{"Id":ACCOUNT,"Name":"Updated","Type":"Movie"}]})),
                s if s.starts_with("Items?Recursive=true&Fields=ProviderIds,ParentId,MediaSources&Ids=") => ok(json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","Name":"Film","ProviderIds":{"Tmdb":"12"},"MediaSources":[{"Id":"one","Size":555,"Path":"secret"}]}]})),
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
                store_doc("test:imported", &json!(true)).unwrap();
                return ok(json!([{"id":42}]));
            }
            if get_state("test:watched").is_some() {
                let row = state_doc("test:watched", Value::Null).unwrap();
                if path == "request?take=500&skip=0&sort=added&filter=all" {
                    if get_state("test:stale").is_some() {
                        let mut stale = row.clone();
                        stale["requestedBy"]["id"] = json!(41);
                        stale["id"] = json!(8);
                        return ok(json!({"pageInfo":{"results":2},"results":[stale,row]}));
                    }
                    return ok(json!({"pageInfo":{"results":1},"results":[row]}));
                }
                if path == "request/9" {
                    if r.method == "DELETE" {
                        store_doc("test:deleted", &json!(true)).unwrap();
                        return ok(json!({}));
                    }
                    return ok(state_doc("test:latest", row).unwrap());
                }
            }
            if path == "user?take=1000&skip=1" {
                return ok(
                    json!({"pageInfo":{"results":2},"results":[{"id":42,"jellyfinUserId":ACCOUNT}]}),
                );
            }
            if path == "user?take=1000" {
                if let Ok(Some(n)) = get_state("test:permissions")
                    .map(|data| serde_json::from_slice::<u64>(&data))
                    .transpose()
                {
                    return ok(
                        json!({"pageInfo":{"results":1},"results":[{"jellyfinUserId":ACCOUNT,"id":42,"permissions":n}]}),
                    );
                }
                if get_state("test:pages").is_some() {
                    return ok(
                        json!({"pageInfo":{"results":2},"results":[{"id":41,"jellyfinUserId":if get_state("test:duplicate").is_some(){ACCOUNT}else{"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}]}),
                    );
                }
                if get_state("test:partial").is_some() {
                    return ok(json!({"pageInfo":{"results":1},"results":[]}));
                }
                if get_state("test:unlinked").is_some()
                    && (get_state("test:imported").is_none() || get_state("test:no-link").is_some())
                {
                    return ok(json!({"pageInfo":{"results":0},"results":[]}));
                }
                return ok(
                    json!({"pageInfo":{"results":1},"results":[{"jellyfinUserId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","id":42}]}),
                );
            }
            assert_eq!(r.headers[2], ("X-Api-User".into(), "42".into()));
            return match path {
                "tv/42" if get_state("test:next").is_some() => ok(
                    json!({"id":42,"mediaInfo":{"status":4,"seasons":[{"seasonNumber":1,"status":5}]},"seasons":[{"seasonNumber":1,"episodeCount":10},{"seasonNumber":2,"episodeCount":8}]}),
                ),
                "request" if get_state("test:next").is_some() => {
                    assert_eq!(r.method, "POST");
                    let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    assert_eq!(body, json!({"mediaId":42,"mediaType":"tv","seasons":[2]}));
                    assert!(get_state("test:next-sent").is_none());
                    store_doc("test:next-sent", &json!(true)).unwrap();
                    ok(json!({"id":78}))
                }
                "movie/123" if get_state("test:auto").is_some() => {
                    ok(json!({"id":123,"mediaInfo":null}))
                }
                "request" => {
                    if get_state("test:auto").is_some() {
                        let count = state_doc("test:count", json!(0)).unwrap().as_u64().unwrap();
                        store_doc("test:count", &json!(count + 1)).unwrap();
                    }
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
                "issue/5" => {
                    ok(json!({"id":5,"createdBy":{"username":"private"},"message":"test"}))
                }
                "auth/me" => ok(state_doc("test:me", json!({"id":42})).unwrap()),
                "watchlist" => {
                    assert_eq!(r.method, "POST");
                    let data: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                    store_doc("test:export", &data).unwrap();
                    ok(data)
                }
                "watchlist/12?mediaType=movie" => {
                    assert_eq!(r.method, "DELETE");
                    assert!(r.body.is_none());
                    set_state("test:remote-delete", Some(b"true")).unwrap();
                    Ok(Reply {
                        status: 204,
                        body: vec![],
                        headers: vec![],
                    })
                }
                "user/42/watchlist?page=1" => ok(state_doc(
                    "test:page1",
                    json!({"results":[{"mediaType":"movie","tmdbId":12}]}),
                )
                .unwrap()),
                "user/42/watchlist?page=2" => ok(state_doc("test:page2", Value::Null).unwrap()),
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
        if r.url == "http://radarr:7878/api/v3/queue?includeMovie=true&pageSize=1000&page=2" {
            return ok(
                json!({"page":2,"totalRecords":2,"records":[{"movie":{"tmdbId":12},"size":400,"sizeleft":100}]}),
            );
        }
        if r.url == "http://radarr:7878/api/v3/queue?includeMovie=true&pageSize=1000" {
            if get_state("test:pages").is_some() {
                return ok(json!({"page":1,"totalRecords":2,"records":[{"movie":{"tmdbId":345}}]}));
            }
            return ok(
                json!({"records":[{"movie":{"title":"Film","tmdbId":12},"size":400,"sizeleft":100,"downloadId":"private"}]}),
            );
        }
        match r.url.as_str() {
            "http://radarr:7878/api/v3/movie?tmdbId=12"
                if get_state("test:radarr-labels").is_some() =>
            {
                return ok(state_doc("test:radarr-labels", Value::Null).unwrap())
            }
            "http://radarr:7878/api/v3/tag" => {
                return ok(
                    json!([{"id":2,"label":"Pinned"},{"id":3,"label":"Ignore"},{"id":4,"label":"<b>bad</b>"}]),
                )
            }
            "http://other:7878/api/v3/tag" => return ok(json!([{"id":2,"label":"Archive"}])),
            "http://sonarr:8989/api/v3/series?tvdbId=34" => {
                return ok(json!([{"tvdbId":34,"tags":[2]}]))
            }
            "http://sonarr:8989/api/v3/tag" => return ok(json!([{"id":2,"label":"TV"}])),
            "http://other:7878/api/v3/movie?tmdbId=12" => {
                return ok(state_doc("test:other", json!([])).unwrap())
            }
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
            "https://api.mdblist.com/user?apikey=test" => {
                return ok(
                    json!({"rate_limit_remaining":state_doc("test:quota",json!(400)).unwrap()}),
                )
            }
            "https://api.mdblist.com/tmdb/movie/42?apikey=test" => {
                return ok(
                    json!({"ratings":[{"source":"imdb","value":8.2,"score":82,"votes":100,"fresh":1,"certified":1}]}),
                )
            }
            "http://translate:5000/languages" => {
                return ok(json!([{"code":"en","targets":["fr","zh-Hans"]},{"code":"de"}]))
            }
            "http://translate:5000/translate" => {
                let data: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                assert!(data["source"] == "en" || data["source"] == "auto");
                if data["q"] == json!(["Hello", "World"]) {
                    return ok(json!({"translatedText":["Bonjour","Monde"]}));
                }
                return ok(json!({"translatedText":"Bonjour"}));
            }
            "https://graphql.anilist.co" => {
                let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
                if let Some(term) = body["variables"]["term"].as_str() {
                    let key = format!("test:anime:{term}");
                    let page = state_doc(
                        &format!("{key}:{}", body["variables"]["page"]),
                        state_doc(&key, Value::Null).unwrap(),
                    )
                    .unwrap();
                    assert!(page.is_object(), "unexpected search {term}");
                    return ok(json!({"data":{"Page":page}}));
                }
                assert_eq!(body["variables"]["v"], 42);
                return ok(
                    json!({"data":{"Media":{"reviews":{"nodes":[{"user":{"name":"Reviewer"},"body":"A review","score":80}]}}}}),
                );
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
                "movie/42?api_key=11111111111111111111111111111111" => {
                    (200, r#"{"id":42,"belongs_to_collection":{"id":7}}"#)
                }
                "collection/7?api_key=11111111111111111111111111111111" => (
                    200,
                    r#"{"id":7,"parts":[{"id":123,"release_date":"2024-02-01"},{"id":42,"release_date":"2001-06-01"}]}"#,
                ),
                "tv/101?api_key=11111111111111111111111111111111" => (
                    200,
                    r#"{"id":101,"original_language":"ja","original_name":"映画","first_air_date":"1999-01-01"}"#,
                ),
                "movie/42?language=fr-FR&api_key=11111111111111111111111111111111" => {
                    (200, r#"{"id":42,"title":"Bonjour"}"#)
                }
                "movie/101?api_key=11111111111111111111111111111111" => (
                    200,
                    r#"{"id":101,"original_language":"ja","original_title":"映画","title":"Pokemon Movie","release_date":"1999-07-03"}"#,
                ),
                "tv/42?api_key=11111111111111111111111111111111" => (
                    200,
                    r#"{"id":42,"name":"Hidden title","status":"Returning Series","last_episode_to_air":{"episode_number":2,"season_number":1,"air_date":"2026-10-01","overview":"private"},"seasons":[{"season_number":1,"episode_count":10,"poster_path":"secret"}]}"#,
                ),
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
    let catalog = user("/quality-tag-images");
    assert_eq!(handle(&catalog).status, 403);
    let data = parse(handle(&admin(catalog)));
    assert_eq!(data["MaxFileBytes"], 1024 * 1024);
    let labels = data["Labels"].as_array().unwrap();
    let find = |slug: &str| labels.iter().find(|l| l["Slug"] == slug).unwrap();
    assert_eq!(find("4k")["Width"], 32);
    assert_eq!(find("4k")["Category"], "resolution");
    assert_eq!(find("4k")["Rank"], 1);
    assert_eq!(find("hdr10-plus")["Category"], "dynamicRange");
    assert_eq!(find("director-s-cut")["Category"], "edition");
    assert_eq!(find("truehd-atmos")["Category"], "audioInfo");
    assert_eq!(find("imax")["Category"], "specialFormat");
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
    assert_eq!(handle(&admin(enable("disable_accounts"))).status, 409);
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

#[test]
fn extras_views_and_maps() {
    let map = parse(handle(&user("/bundle.js.map")));
    assert_eq!(map["sections"][0]["offset"]["line"], 1);
    assert!(map["sections"].as_array().unwrap().len() > 150);
    assert_eq!(handle(&user("/activityPage")).status, 200);
    configure(
        json!({"ShowAwards":true,"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055"}),
    );
    assert_eq!(parse(handle(&user("/awards/movie/12")))["Wins"], 1);
    assert_eq!(handle(&user("/awards/movie/12%20")).status, 400);
    let mut r = user("/proxy/avatar");
    for q in [
        "path=//evil/path",
        "path=/avatar/../admin",
        "path=avatar/%252e%252e/foo",
    ] {
        r.query = q.into();
        assert_eq!(handle(&r).status, 400);
    }
    r.query = "path=%2Favatar%2Fsam.png".into();
    assert_eq!(handle(&r).status, 200);
}

#[test]
fn guards_preview_health_and_apply() {
    configure(json!({"SpoilerBlurEnabled":true}));
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let preview = user("/spoiler-blur/apply-existing/preview");
    assert_eq!(handle(&preview).status, 403);
    let report = parse(handle(&admin(preview)));
    assert_eq!(report["MoviesArmed"], 2);
    assert_eq!(report["SkippedWatched"], 2);
    let key = format!("fe:guard:{ACCOUNT}");
    assert!(host::get_state(&key).is_none());
    assert_eq!(
        handle(&admin(post("/spoiler-blur/apply-existing", json!({})))).status,
        200
    );
    assert_eq!(guard_run(false, false).unwrap()["AlreadyArmed"], 2);
    host::set_state(&key, Some(b"bad")).unwrap();
    assert!(guard_doc(ACCOUNT).is_err());
    let r = user("/spoiler-blur/health");
    assert_eq!(parse(handle(&r))["healthy"], true);
    assert_eq!(parse(handle(&admin(r)))["healthy"], false);
    let mut ack = user(&format!("/spoiler-blur/health/{ACCOUNT}"));
    ack.method = "DELETE".into();
    assert_eq!(handle(&ack).status, 403);
    assert_eq!(handle(&admin(ack)).status, 200);
    assert_eq!(host::get_state(&key).unwrap(), b"bad");
}

#[test]
fn sync_only_adds_once() {
    configure(
        json!({"SyncJellyseerrWatchlist":true,"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret"}),
    );
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let r = post("/jellyseerr/sync-watchlist", json!({}));
    assert_eq!(handle(&r).status, 403);
    assert_eq!(parse(handle(&admin(r)))["itemsAdded"], 1);
    assert_eq!(sync_watchlist().unwrap()["itemsAdded"], 0);
}

#[test]
fn leaving_uses_viewer_and_validates_membership() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"LeavingSoonMaintainerrUrl":"http://maintainerr:6246","LeavingSoonMaintainerrApiKey":"maint-test"}),
    );
    let mut r = user("/leaving-soon/list");
    r.user_id = Some(ACCOUNT.into());
    let data = parse(handle(&r));
    assert_eq!(data["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        data["items"][0]["deleteAt"],
        utc_ms("2028-03-01T02:30:00Z").unwrap()
    );
    assert!(utc_ms("2027-02-29T02:30:00Z").is_none());
    r.query = "userId=other".into();
    assert_eq!(handle(&r).status, 403);
    let postp = post("/maintainerr/postpone", json!({"itemId":ACCOUNT,"days":7}));
    assert_eq!(handle(&postp).status, 403);
    assert_eq!(handle(&admin(postp)).status, 200);
    assert_eq!(
        handle(&admin(post("/maintainerr/mark", json!({"itemId":ACCOUNT})))).status,
        409
    );
    assert_eq!(
        handle(&admin(post(
            "/maintainerr/postpone",
            json!({"itemId":ACCOUNT,"days":0})
        )))
        .status,
        400
    );
}
#[test]
fn reclaim_verifies_version_identity_and_grace() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let config = json!({"ReclaimerrEnabled":true,"ReclaimerrUserRequests":true,"ReclaimerrUrl":"http://reclaimerr:9000","ReclaimerrToken":"reclamation-test"});
    configure(config.clone());
    let overview = parse(handle(&admin(user("/reclaimerr/overview"))));
    assert_eq!(overview["removed"][0]["title"], "History");
    assert_eq!(overview["held"][0]["reasons"][0]["code"], "playing");
    let audit = parse(handle(&admin(user("/reclaimerr/user-audit"))));
    assert_eq!(audit["users"][0]["linked"], true);
    assert_eq!(audit["users"][1]["linked"], false);
    let mut r = post(
        "/reclaimerr/request",
        json!({"itemId":ACCOUNT,"requester":"other"}),
    );
    r.user_id = Some(ACCOUNT.into());
    assert_eq!(handle(&r).status, 200);
    assert_eq!(parse(handle(&r))["AlreadyRequested"], "mine");
    let date = iso_date(now_ms() + DAY);
    let mark = post("/reclaimerr/mark", json!({"itemId":ACCOUNT,"date":date}));
    assert_eq!(handle(&mark).status, 403);
    assert_eq!(handle(&admin(mark)).status, 200);
    assert_eq!(
        handle(&admin(post(
            "/reclaimerr/mark",
            json!({"itemId":ACCOUNT,"date":date,"mediaSourceId":"wrong"})
        )))
        .status,
        409
    );
    let source = source_id(&Cleanup::new(&config).unwrap());
    for (origin, days, status) in [("changed", 3, 409), (&source, 2, 409), (&source, 3, 200)] {
        assert_eq!(
            handle(&admin(post(
                "/reclaimerr/requests/3/approve",
                json!({"source":origin,"when":"default","graceDays":days})
            )))
            .status,
            status
        );
    }
}

#[test]
fn cache_and_preview_are_private_and_recover_after_storage_failure() {
    configure(json!({"TagCacheServerMode":true}));
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let r = post("/tag-cache/rebuild", json!({}));
    assert_eq!(handle(&r).status, 403);
    assert_eq!(parse(handle(&admin(r)))["entries"], 1);
    let before = cache_index().unwrap();
    host::FULL.set(true);
    assert_eq!(build_tags(), Err(507));
    host::FULL.set(false);
    assert_eq!(cache_index().unwrap(), before);
    let mut get = user(&format!("/tag-cache/{ACCOUNT}"));
    get.user_id = Some(ACCOUNT.into());
    assert_eq!(handle(&get).status, 403);
    get.is_admin = true;
    let page = parse(handle(&get));
    assert_eq!(
        page["items"][ACCOUNT]["StreamData"]["Streams"][0]["Codec"],
        "aac"
    );
    assert!(!page.to_string().contains("secret"));
    get.query = format!("since={}", page["timestamp"]);
    assert_eq!(parse(handle(&get))["items"], json!({}));
    get.query.clear();
    get.path = format!("/native-poster-tags/preview/{ACCOUNT}");
    let preview = String::from_utf8(handle(&get).body).unwrap();
    assert!(preview.contains("2025") && preview.contains("data:image/jpeg;base64,/9j/AA=="));
    get.is_admin = false;
    assert_eq!(handle(&get).status, 403);
}
#[test]
fn overnight_schedule_is_banner_only() {
    let mut cfg = json!({"MaintenanceScheduleEnabled":true,"MaintenanceScheduleStart":"23:30","MaintenanceScheduleEnd":"01:00","MaintenanceScheduleAction":"none"});
    assert!(schedule(&cfg, DAY * 2 + 3600000).is_none());
    assert_eq!(
        schedule(&cfg, DAY * 2).unwrap()["deadline"],
        DAY * 2 + 3600000
    );
    cfg["MaintenanceScheduleAction"] = json!("disable_accounts");
    assert!(schedule(&cfg, DAY * 2).is_none());
}

#[test]
fn reclaim_import_pins_preview_and_ignores_supplied_accounts() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"ReclaimerrEnabled":true,"ReclaimerrUrl":"http://reclaimerr:9000","ReclaimerrToken":"reclamation-test"}),
    );
    let path = "/reclaimerr/import-users";
    let r = post(
        path,
        json!({"role":"admin","pages":["dashboard"],"permissions":["request"],"source_user_ids":[ACCOUNT]}),
    );
    assert_eq!(handle(&r).status, 403);
    let result = parse(handle(&admin(r)));
    assert_eq!(result["created"], json!(["Admin"]));
    assert_eq!(result["alreadyLinked"], 1);
    assert_eq!(
        handle(&admin(post(
            path,
            json!({"pages":["dashboard"],"permissions":["admin"]})
        )))
        .status,
        400
    );
    for path in ["/public-config", "/bootstrap", "/private-config"] {
        assert!(!parse(handle(&admin(user(path))))
            .to_string()
            .contains("reclamation-test"));
    }
}

fn playback_payload() -> Value {
    json!({"UserId":ACCOUNT,"SessionId":"aa","ItemId":ACCOUNT,"Item":{"Id":ACCOUNT},"PositionTicks":0})
}
#[test]
fn playback_reminders_check_recipient_session_and_cooldown() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(json!({"MaintenanceModeRemindOnPlayback":true,"MaintenanceModeAffectedUsers":"[]"}));
    store_doc(
        MAINTENANCE,
        &json!({"IsActive":true,"NotificationMessage":"hello"}),
    )
    .unwrap();
    let mut payload = playback_payload();
    plugin_event("PlaybackStart", &payload.to_string()).unwrap();
    assert!(host::get_state("test:messages").is_none());
    configure(json!({"MaintenanceModeRemindOnPlayback":true}));
    payload["SessionId"] = json!("idle");
    plugin_event("PlaybackStart", &payload.to_string()).unwrap();
    assert!(host::get_state("test:messages").is_none());
    for _ in 0..2 {
        plugin_event("PlaybackStart", &playback_payload().to_string()).unwrap();
    }
    assert_eq!(state_doc("test:messages", Value::Null).unwrap(), 1);
    store_doc("fe:reminders", &json!({"aa":now_ms()-300001})).unwrap();
    plugin_event("PlaybackStart", &playback_payload().to_string()).unwrap();
    assert_eq!(state_doc("test:messages", Value::Null).unwrap(), 2);
}
#[test]
fn first_play_checks_episode_and_respects_manual_disable() {
    let series = "dddddddddddddddddddddddddddddddd";
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(json!({"SpoilerBlurEnabled":true,"SpoilerAutoEnableOnFirstPlay":true}));
    let start = || plugin_event("PlaybackStart", &playback_payload().to_string()).unwrap();
    let guarded = || guard_doc(ACCOUNT).unwrap().1["Series"][series].is_object();
    for (episode, count, expected) in [(2, 1, false), (1, 2, false), (1, 1, true)] {
        store_doc("test:episode",&json!({"Id":ACCOUNT,"Type":"Episode","SeriesId":series,"IndexNumber":episode,"ParentIndexNumber":1,"UserData":{"Played":false,"PlayCount":count}})).unwrap();
        start();
        assert_eq!(guarded(), expected);
    }
    let mut r = as_account(user(&format!("/spoiler-blur/series/{series}")));
    r.method = "DELETE".into();
    assert_eq!(handle(&r).status, 200);
    start();
    assert!(!guarded());
}
#[test]
fn library_events_filter_new_titles_and_promote_pending_for_owner_only() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(json!({"SpoilerBlurEnabled":true}));
    let pending = as_account(post("/spoiler-blur/pending/movie/12", json!({})));
    assert_eq!(handle(&pending).status, 200);
    let other = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    plugin_event(
        "LibraryChanged",
        &json!({"ItemsUpdated":[ACCOUNT]}).to_string(),
    )
    .unwrap();
    assert!(guard_doc(ACCOUNT).unwrap().1["Movies"][ACCOUNT].is_null());
    plugin_event(
        "LibraryChanged",
        &json!({"ItemsAdded":[ACCOUNT,ACCOUNT]}).to_string(),
    )
    .unwrap();
    let doc = guard_doc(ACCOUNT).unwrap().1;
    assert!(doc["PendingTmdb"]["movie:12"].is_null());
    assert!(doc["Movies"][ACCOUNT].is_object());
    assert!(guard_doc(other).unwrap().1["Movies"][ACCOUNT].is_null());
    configure(json!({"SpoilerBlurEnabled":true,"SpoilerAutoEnableOnLibraryAdd":true}));
    for event in [
        json!({"ItemsAdded":[other]}),
        json!({"ItemsAdded":[ACCOUNT],"ItemsRemoved":[ACCOUNT]}),
    ] {
        plugin_event("LibraryChanged", &event.to_string()).unwrap();
        assert!(guard_doc(other).unwrap().1["Movies"][ACCOUNT].is_null());
    }
    plugin_event(
        "LibraryChanged",
        &json!({"ItemsAdded":[ACCOUNT]}).to_string(),
    )
    .unwrap();
    assert!(guard_doc(other).unwrap().1["Movies"][ACCOUNT].is_object());
}
#[test]
fn tag_snapshot_is_invalidated_and_refreshed_on_demand() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(json!({"TagCacheServerMode":true}));
    let old = build_tags().unwrap()["lastModified"].as_u64().unwrap();
    plugin_event("PlaybackProgress", "ignored").unwrap();
    assert!(cache_index().unwrap()["dirty"].is_null());
    plugin_event(
        "LibraryChanged",
        &json!({"ItemsRemoved":[ACCOUNT]}).to_string(),
    )
    .unwrap();
    assert_eq!(cache_index().unwrap()["dirty"], true);
    let r = admin(as_account(user(&format!("/tag-cache/{ACCOUNT}"))));
    assert!(parse(handle(&r))["version"].as_u64().unwrap() > old);
    assert!(cache_index().unwrap()["dirty"].is_null());
}
#[test]
fn seerr_automation_limits_sync_to_arrivals_and_arms_successful_requests() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","SpoilerBlurEnabled":true,"SpoilerAutoEnableOnSeerrRequest":true,"SyncJellyseerrWatchlist":true}),
    );
    let r = as_account(post(
        "/jellyseerr/request",
        json!({"mediaType":"movie","mediaId":123}),
    ));
    assert_eq!(handle(&r).status, 200);
    assert!(guard_doc(ACCOUNT).unwrap().1["PendingTmdb"]["movie:123"].is_object());
    let key = format!("fe:sync:{ACCOUNT}");
    plugin_event(
        "LibraryChanged",
        r#"{"ItemsAdded":["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"]}"#,
    )
    .unwrap();
    assert!(host::get_state(&key).is_none());
    plugin_event(
        "LibraryChanged",
        &json!({"ItemsAdded":[ACCOUNT]}).to_string(),
    )
    .unwrap();
    assert!(state_doc(&key, Value::Null).unwrap()["Movie:12"].is_number());
}

#[test]
fn automatic_guards_respect_library_scope_and_restricted_profiles() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"SpoilerBlurEnabled":true,"SpoilerAutoEnableOnLibraryAdd":true,"SpoilerAutoEnableLibraryIds":"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"}),
    );
    let event = json!({"ItemsAdded":[ACCOUNT]}).to_string();
    plugin_event("LibraryChanged", &event).unwrap();
    assert!(guard_doc(ACCOUNT).unwrap().1["Movies"][ACCOUNT].is_null());
    configure(json!({"SpoilerBlurEnabled":true,"SpoilerAutoEnableOnLibraryAdd":true}));
    host::set_state("test:restricted", Some(b"true")).unwrap();
    plugin_event("LibraryChanged", &event).unwrap();
    assert!(guard_doc(ACCOUNT).unwrap().1["Movies"][ACCOUNT].is_null());
}
#[test]
fn failed_automation_writes_preserve_pending_and_remote_success() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","SpoilerBlurEnabled":true,"SpoilerAutoEnableOnSeerrRequest":true}),
    );
    let r = as_account(post("/spoiler-blur/pending/movie/12", json!({})));
    assert_eq!(handle(&r).status, 200);
    host::FULL.set(true);
    let r = as_account(post(
        "/jellyseerr/request",
        json!({"mediaType":"movie","mediaId":123}),
    ));
    assert_eq!(parse(handle(&r))["id"], 77);
    assert!(plugin_event(
        "LibraryChanged",
        &json!({"ItemsAdded":[ACCOUNT]}).to_string()
    )
    .is_err());
    assert!(guard_doc(ACCOUNT).unwrap().1["PendingTmdb"]["movie:12"].is_object());
    host::FULL.set(false);
}

fn watch_setup(mode: &str) {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","SyncJellyseerrWatchlist":true,"SyncJellyfinWatchlistToSeerr":true,"WatchlistRemovalSync":mode}),
    );
}
fn watch_state(local: bool, remote: bool) {
    let mut rating = json!({"ItemId":ACCOUNT,"Played":false});
    if local {
        rating["Likes"] = json!(true);
    }
    store_doc("test:rating", &rating).unwrap();
    store_doc("test:library",&json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","ProviderIds":{"Tmdb":"12"},"UserData":rating}]})).unwrap();
    let rows = if remote {
        vec![json!({"mediaType":"movie","tmdbId":12})]
    } else {
        vec![]
    };
    store_doc(
        "test:page1",
        &json!({"page":1,"totalPages":1,"totalResults":rows.len(),"results":rows}),
    )
    .unwrap();
}
#[test]
fn watch_removals_require_shared_baseline_and_authority() {
    watch_setup("both");
    watch_state(true, false);
    assert_eq!(
        sync_pass(WatchPass::Remove, None).unwrap()["removedFromFerrofin"],
        0
    );
    watch_state(true, true);
    assert_eq!(sync_pass(WatchPass::Remove, None).unwrap()["success"], true);
    watch_state(true, false);
    assert_eq!(sync_watchlist().unwrap()["itemsExported"], 0);
    assert_eq!(
        sync_pass(WatchPass::Remove, None).unwrap()["removedFromFerrofin"],
        1
    );
    assert!(host::get_state("test:local-delete").is_some());
    watch_state(true, true);
    sync_pass(WatchPass::Remove, None).unwrap();
    watch_state(false, true);
    assert_eq!(sync_watchlist().unwrap()["itemsAdded"], 0);
    assert_eq!(
        sync_pass(WatchPass::Remove, None).unwrap()["removedFromSeerr"],
        1
    );
    assert!(host::get_state("test:remote-delete").is_some());
}
#[test]
fn watch_direction_and_off_mode() {
    for mode in ["jellyfin", "seerr", "off"] {
        watch_setup(mode);
        watch_state(true, true);
        sync_pass(WatchPass::Remove, None).unwrap();
        watch_state(true, false);
        assert_eq!(
            sync_pass(WatchPass::Remove, None).unwrap()["removedFromFerrofin"],
            u64::from(mode == "seerr")
        );
        watch_state(true, true);
        sync_pass(WatchPass::Remove, None).unwrap();
        watch_state(false, true);
        assert_eq!(
            sync_pass(WatchPass::Remove, None).unwrap()["removedFromSeerr"],
            u64::from(mode == "jellyfin")
        );
    }
}
#[test]
fn watch_rejects_incomplete_pages_and_changed_identity() {
    watch_setup("both");
    watch_state(true, true);
    sync_pass(WatchPass::Remove, None).unwrap();
    store_doc("test:page1",&json!({"page":1,"totalResults":2,"totalPages":2,"results":[{"mediaType":"tv","tmdbId":12}]})).unwrap();
    assert_eq!(
        sync_pass(WatchPass::Remove, None).unwrap()["success"],
        false
    );
    store_doc("test:page2",&json!({"page":2,"totalResults":2,"totalPages":2,"results":[{"mediaType":"movie","tmdbId":12}]})).unwrap();
    assert_eq!(sync_pass(WatchPass::Remove, None).unwrap()["success"], true);
    assert_eq!(
        sync_pass(WatchPass::Export, None).unwrap()["itemsExported"],
        0
    );
    watch_state(true, false);
    store_doc("test:me", &json!({"id":1})).unwrap();
    assert_eq!(
        sync_pass(WatchPass::Remove, None).unwrap()["success"],
        false
    );
    assert!(host::get_state("test:local-delete").is_none());
    assert!(host::get_state("test:export").is_none());
}
#[test]
fn watch_export_requires_unique_match_and_exact_media_type() {
    watch_setup("off");
    watch_state(true, false);
    let mut data = state_doc("test:library", Value::Null).unwrap();
    data["Items"][0]["Type"] = json!("Series");
    let copy = data["Items"][0].clone();
    data["Items"].as_array_mut().unwrap().push(copy);
    store_doc("test:library", &data).unwrap();
    assert_eq!(
        sync_pass(WatchPass::Export, None).unwrap()["itemsExported"],
        0
    );
    data["Items"].as_array_mut().unwrap().pop();
    store_doc("test:library", &data).unwrap();
    assert_eq!(
        sync_pass(WatchPass::Export, None).unwrap()["itemsExported"],
        1
    );
    assert_eq!(
        state_doc("test:export", Value::Null).unwrap(),
        json!({"mediaType":"tv","tmdbId":12})
    );
}
#[test]
fn watch_missing_library_or_conflicting_rating_does_not_remove() {
    watch_setup("both");
    watch_state(true, true);
    sync_pass(WatchPass::Remove, None).unwrap();
    store_doc("test:library", &json!({"Items":[]})).unwrap();
    assert_eq!(
        sync_pass(WatchPass::Remove, None).unwrap()["removedFromSeerr"],
        0
    );
    watch_state(false, true);
    store_doc(
        "test:rating",
        &json!({"ItemId":ACCOUNT,"Played":false,"Likes":true}),
    )
    .unwrap();
    assert_eq!(
        sync_pass(WatchPass::Remove, None).unwrap()["success"],
        false
    );
    assert!(host::get_state("test:remote-delete").is_none());
}

#[test]
fn watch_expired_pair_cannot_trigger_removal() {
    watch_setup("both");
    watch_state(true, true);
    sync_pass(WatchPass::Remove, None).unwrap();
    let key = format!("fe:sync:{ACCOUNT}");
    let mut memory = state_doc(&key, Value::Null).unwrap();
    assert!(memory["paired"]["Movie:12"].is_string());
    memory["Movie:12"] = json!(now_ms() - 366 * DAY);
    store_doc(&key, &memory).unwrap();
    watch_state(true, false);
    assert_eq!(sync_pass(WatchPass::Remove, None).unwrap()["success"], true);
    assert!(host::get_state("test:local-delete").is_none());
}

fn auto_setup(enabled: bool, blocked: &str) {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrAutoImportUsers":enabled,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","JellyseerrImportBlockedUsers":blocked}),
    );
}
#[test]
fn auto_import_only_authenticated_self_and_confirm_link() {
    auto_setup(true, "");
    store_doc("test:unlinked", &json!(true)).unwrap();
    let mut req = user("/jellyseerr/user-status");
    req.user_id = Some(ACCOUNT.into());
    assert_eq!(parse(handle(&req))["reason"], "unlinked");
    assert!(host::get_state("test:imported").is_none());
    let mut req = post(
        "/jellyseerr/import-self",
        json!({"jellyfinUserIds":["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"]}),
    );
    req.user_id = Some(ACCOUNT.into());
    assert_eq!(parse(handle(&req))["usersImported"], 1);
    assert_eq!(handle(&req).status, 429);
    req.path = "/jellyseerr/user-status".into();
    req.method = "GET".into();
    assert_eq!(parse(handle(&req))["userFound"], true);
}
#[test]
fn scheduled_import_excludes_blocked_and_skips_existing() {
    auto_setup(true, "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb");
    assert_eq!(auto_import_seerr(None).unwrap()["usersImported"], 0);
    store_doc("test:unlinked", &json!(true)).unwrap();
    assert_eq!(auto_import_seerr(None).unwrap()["usersImported"], 1);
    assert_eq!(auto_import_seerr(None), Err(429));
}
#[test]
fn auto_import_requires_complete_lookup_enabled_and_unrestricted() {
    auto_setup(false, "");
    assert_eq!(auto_import_seerr(Some(ACCOUNT)), Err(409));
    auto_setup(true, ACCOUNT);
    assert_eq!(
        auto_import_seerr(Some(ACCOUNT)).unwrap()["usersImported"],
        0
    );
    auto_setup(true, "");
    store_doc("test:partial", &json!(true)).unwrap();
    assert_eq!(auto_import_seerr(Some(ACCOUNT)), Err(502));
    host::set_state("test:partial", None).unwrap();
    store_doc("test:unlinked", &json!(true)).unwrap();
    store_doc("test:restricted", &json!(true)).unwrap();
    assert_eq!(
        auto_import_seerr(Some(ACCOUNT)).unwrap()["usersImported"],
        0
    );
    assert!(host::get_state("test:imported").is_none());
}
#[test]
fn auto_import_fails_if_seerr_does_not_confirm() {
    auto_setup(true, "");
    store_doc("test:unlinked", &json!(true)).unwrap();
    store_doc("test:no-link", &json!(true)).unwrap();
    assert_eq!(auto_import_seerr(Some(ACCOUNT)), Err(502));
    assert!(host::get_state("test:imported").is_some());
}

fn viewer_route(path: &str) -> PluginRequest {
    let mut req = user(path);
    req.user_id = Some(ACCOUNT.into());
    req
}
fn feed_fixture() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"ActivityFeedEnabled":true,"ShowUserReviews":true,"TMDB_API_KEY":"11111111111111111111111111111111"}),
    );
    store_doc("test:policy",&json!({"IsDisabled":false,"EnableAllFolders":true,"BlockedTags":[],"AllowedTags":[],"BlockUnratedItems":[]})).unwrap();
    store_doc("test:actors",&json!([{"Id":ACCOUNT,"Name":"Sam"},{"Id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","Name":"Other","Policy":{"IsHidden":false,"IsDisabled":false}},{"Id":"cccccccccccccccccccccccccccccccc","Name":"Hidden","Policy":{"IsHidden":true,"IsDisabled":false}}])).unwrap();
    store_doc("test:library",&json!({"Items":[{"Id":ACCOUNT,"Name":"Film","Type":"Movie","Path":"secret","ProviderIds":{"Tmdb":"42"},"RunTimeTicks":100,"UserData":{"Played":false,"PlaybackPositionTicks":25,"LastPlayedDate":"2026-01-01T10:02:03Z","IsFavorite":true}}]})).unwrap();
}
#[test]
fn feed_is_scoped_projected_and_sorted() {
    feed_fixture();
    store_doc("fe:reviews",&json!({"movie:42":{(ACCOUNT):{"updatedAt":"2026-02-01T00:00:00Z","rating":4,"content":"Nice"}}})).unwrap();
    let page = parse(handle(&viewer_route("/activity")));
    let rows = page["items"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["Content"], "Nice");
    assert_eq!(rows[1]["Progress"], 0.25);
    assert_eq!(rows[4]["ActivityType"], "Favorited");
    assert!(rows[4]["Timestamp"].is_null());
    assert!(rows.iter().any(|r| r["UserName"] == "Other"));
    for forbidden in ["secret", "UserData", "Hidden"] {
        assert!(!page.to_string().contains(forbidden));
    }
}
#[test]
fn feed_respects_viewer_visibility_and_admin_limit() {
    feed_fixture();
    store_doc("test:visible", &json!({"Items":[]})).unwrap();
    let mut req = viewer_route("/activity");
    assert_eq!(parse(handle(&req))["items"], json!([]));
    req.query = "limit=1".into();
    assert_eq!(
        parse(handle(&admin(req)))["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn feed_honors_own_only_restrictions_and_switches() {
    feed_fixture();
    configure(
        json!({"ActivityFeedEnabled":true,"ActivityFeedOwnOnlyForNonAdmins":true,"ActivityFeedShowFavorited":false}),
    );
    let req = viewer_route("/activity");
    let page = parse(handle(&req));
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["UserId"], ACCOUNT);
    configure(json!({"ActivityFeedEnabled":true,"ActivityFeedShowWatched":false}));
    store_doc("test:policy", &json!({"EnableAllFolders":false})).unwrap();
    let page = parse(handle(&req));
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["ActivityType"], "Favorited");
    configure(json!({}));
    assert_eq!(handle(&req).status, 403);
}
#[test]
fn tmdb_viewer_access_checks_optional_and_required_policy_fields() {
    feed_fixture();
    let req = viewer_route("/tmdb/tv/42");
    assert_eq!(parse(handle(&req))["name"], "Hidden title");
    let policy = state_doc("test:policy", Value::Null).unwrap();
    for (k, v) in [
        ("BlockedTags", json!(["adult"])),
        ("IsDisabled", json!(true)),
        ("MaxParentalSubRating", json!(1)),
        ("BlockedMediaFolders", json!([ACCOUNT])),
        ("AllowedTags", Value::Null),
        ("EnableAllFolders", json!(false)),
    ] {
        let mut next = policy.clone();
        next[k] = v;
        store_doc("test:policy", &next).unwrap();
        assert_eq!(handle(&req).status, 403);
    }
    assert_eq!(parse(handle(&admin(req)))["id"], 42);
}
#[test]
fn rating_limited_schedule_requires_matching_visible_rated_series() {
    feed_fixture();
    let mut policy = state_doc("test:policy", Value::Null).unwrap();
    policy["MaxParentalRating"] = json!(5);
    store_doc("test:policy", &policy).unwrap();
    let mut req = viewer_route("/tmdb/tv/42");
    assert_eq!(handle(&req).status, 403);
    req.query = format!("scheduleItem={ACCOUNT}");
    assert_eq!(handle(&req).status, 403);
    let row =
        json!({"Id":ACCOUNT,"Type":"Series","OfficialRating":"TV-G","ProviderIds":{"Tmdb":"42"}});
    for (field, value) in [
        ("OfficialRating", Value::Null),
        ("Id", json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")),
        ("ProviderIds", json!({"Tmdb":"41"})),
    ] {
        let mut changed = row.clone();
        changed[field] = value;
        store_doc("test:visible", &json!({"Items":[changed]})).unwrap();
        assert_eq!(handle(&req).status, 403);
    }
    store_doc("test:visible", &json!({"Items":[row]})).unwrap();
    let schedule = parse(handle(&req));
    assert_eq!(schedule["last_episode_to_air"]["episode_number"], 2);
    assert_eq!(schedule["seasons"][0]["episode_count"], 10);
    assert!(!schedule.to_string().contains("private"));
    assert!(schedule.get("name").is_none());
    req.path = "/tmdb/tv/42/reviews".into();
    assert_eq!(handle(&req).status, 403);
}
#[test]
fn busy_feed_reserves_room_for_undated_favorites() {
    feed_fixture();
    let row = state_doc("test:library", Value::Null).unwrap()["Items"][0].clone();
    store_doc("test:library", &json!({"Items":vec![row;5]})).unwrap();
    let mut req = viewer_route("/activity");
    req.query = "limit=5".into();
    let page = parse(handle(&req));
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    assert_eq!(items[3]["ActivityType"], "Watched");
    assert_eq!(items[4]["ActivityType"], "Favorited");
}

fn anime_search_request() -> PluginRequest {
    configure(json!({"ShowAnilistReviews":true}));
    let mut r = admin(user("/anilist/reviews"));
    r.query = "title=Pokemon%3A%20Movie&year=2000".into();
    r
}
fn anime_page(term: &str, rows: Value, more: bool) {
    store_doc(
        &format!("test:anime:{term}"),
        &json!({"pageInfo":{"hasNextPage":more},"media":rows}),
    )
    .unwrap();
}
#[test]
fn anime_search_uses_original_title_without_provider_ids() {
    let mut r = anime_search_request();
    r.query.push_str("&original=Original");
    anime_page("Pokemon: Movie", json!([]), false);
    anime_page(
        "Original",
        json!([{"format":"MOVIE","id":42,"startDate":{"year":2000},"title":{"native":"Original"}}]),
        false,
    );
    assert_eq!(parse(handle(&r))["Reviews"][0]["Author"], "Reviewer");
    anime_page(
        "Pokemon: Movie",
        json!([{"format":"MOVIE","id":77,"startDate":{"year":2000},"title":{"english":"Pokémon Movie"}}]),
        false,
    );
    assert_eq!(parse(handle(&r))["Reviews"], json!([]));
}
#[test]
fn anime_search_requires_unique_complete_movie_and_year() {
    let r = anime_search_request();
    let row =
        json!({"format":"MOVIE","id":42,"startDate":{"year":2000},"synonyms":["Pokémon Movie"]});
    anime_page("Pokemon: Movie", json!([row]), false);
    assert_eq!(parse(handle(&r))["Reviews"][0]["Score"], 80);
    anime_page("Pokemon: Movie", json!([row]), true);
    assert_eq!(handle(&r).status, 502);
    for (field, value) in [
        ("format", json!("TV")),
        ("startDate", json!({"year":1999})),
        ("synonyms", json!(["Pokemon Movie 2"])),
    ] {
        let mut wrong = row.clone();
        wrong[field] = value;
        anime_page("Pokemon: Movie", json!([wrong]), false);
        assert_eq!(parse(handle(&r))["Reviews"], json!([]));
    }
}
#[test]
fn anime_explicit_id_bypasses_search_and_invalid_input_is_rejected() {
    let mut r = anime_search_request();
    r.query.push_str("&anilistId=42");
    assert_eq!(parse(handle(&r))["Reviews"][0]["Score"], 80);
    for bad in [
        "title=Film",
        "title=...&year=2000",
        "year=2000",
        "anilistId=0",
    ] {
        r.query = bad.into();
        assert_eq!(handle(&r).status, 400);
    }
}

#[test]
fn anime_series_search_filters_out_same_name_movie() {
    let mut r = anime_search_request();
    r.query.push_str("&kind=series");
    anime_page(
        "Pokemon: Movie",
        json!([
            {"id":88,"format":"MOVIE","title":{"english":"Pokemon Movie"},"startDate":{"year":2000}},
            {"id":42,"format":"TV","title":{"english":"Pokemon Movie"},"startDate":{"year":2000}}
        ]),
        false,
    );
    let data = parse(handle(&r));
    assert_eq!(data["AniListId"], 42);
    assert_eq!(data["Reviews"][0]["Author"], "Reviewer");
}

#[test]
fn logical_icon_urls_serve_local_images_without_login() {
    for path in [
        "anilist-static/icon.svg",
        "mdblist-logos/anilist.png",
        "ddd-static/favicon.ico",
        "mdblist-static/favicon.ico",
        "moonbase/moonfin-client",
        "ibb/fdbkXQdP/jellyseerr-poster-not-found.png",
        "dashboard-icons/svg/javascript.svg",
        "jelly-helper/media/favicon.ico",
        "jellyfish/logos/favicon.ico",
        "selfhst/png/youtube.png",
        "flags.svg",
    ] {
        let reply = handle(&request(&format!("/cdn/{path}")));
        assert_eq!(reply.status, 200, "{path}");
        assert!(reply.headers[0].1.starts_with("image/"), "{path}");
        assert!(!reply.body.is_empty());
    }
    assert_eq!(
        handle(&request("/cdn/mdblist-logos/anilist.png")).headers[0].1,
        "image/svg+xml"
    );
    assert_eq!(
        handle(&request("/cdn/icon-metadata/public-icon.css")).headers[0].1,
        "text/css"
    );
    for name in [
        "oscar",
        "golden-globe",
        "bafta",
        "emmy",
        "sag",
        "critics-choice",
        "national-board-of-review",
        "saturn",
        "kids-choice",
        "toronto-critics",
        "cannes",
    ] {
        let reply = handle(&request(&format!("/cdn/award-logos/{name}")));
        assert_eq!(reply.status, 200, "{name}");
        assert_eq!(
            reply.headers[0].1,
            if matches!(name, "national-board-of-review" | "kids-choice") {
                "image/png"
            } else {
                "image/svg+xml"
            }
        );
    }
    assert!(resources::asset("/cdn/award-logos/../misc/anilist-icon").is_none());
}

#[test]
fn anime_regional_movie_retries_verified_original_title_and_year() {
    let mut r = anime_search_request();
    r.query.push_str("&tmdbId=101");
    anime_page("Pokemon: Movie", json!([]), false);
    assert_eq!(parse(handle(&r))["Reviews"], json!([]));
    configure(json!({"ShowAnilistReviews":true,"TMDB_API_KEY":"11111111111111111111111111111111"}));
    anime_page(
        "映画",
        json!([{"id":42,"format":"MOVIE","title":{"native":"映画"},"startDate":{"year":1999}}]),
        false,
    );
    anime_page("Pokemon Movie", json!([]), false);
    assert_eq!(parse(handle(&r))["AniListId"], 42);
    anime_page(
        "Pokemon Movie",
        json!([{"id":99,"format":"MOVIE","title":{"english":"Pokemon Movie"},"startDate":{"year":1999}}]),
        false,
    );
    assert_eq!(parse(handle(&r))["Reviews"], json!([]));
    assert_eq!(anime_title("Ｔōkyō ２"), anime_title("Tokyo 2"));
}

#[test]
fn manual_leaving_collections_are_viewer_scoped() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"LeavingSoonCollections":" DEPARTING \r\nDeparting\nMissing","LeavingSoonHideWatched":true}),
    );
    let mut r = user("/leaving-soon/list");
    r.user_id = Some(ACCOUNT.into());
    let data = parse(handle(&r));
    assert_eq!(data["provider"], "collections");
    assert_eq!(data["actions"], false);
    assert_eq!(data["items"].as_array().unwrap().len(), 1);
    assert_eq!(data["items"][0]["id"], ACCOUNT);
    r.query = "badges=1".into();
    assert_eq!(
        parse(handle(&r)),
        json!({"items":[{"id":ACCOUNT,"deleteAt":null}]})
    );
    r.query = "userId=other".into();
    assert_eq!(handle(&r).status, 403);
    r.query.clear();
    r.path = "/leaving-soon/items".into();
    assert_eq!(parse(handle(&r))["TotalRecordCount"], 1);
    r.path = "/admin/leaving-soon/refresh".into();
    r.method = "POST".into();
    assert_eq!(handle(&r).status, 403);
    let status = parse(handle(&admin(r)));
    assert_eq!(status["Collections"], 2);
    assert_eq!(status["CollectionsFound"], 1);
    assert_eq!(status["Items"], 3);
}

#[test]
fn reclaim_honors_other_pending_request_without_another_write() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    host::set_state("test:other_pending", Some(b"yes")).unwrap();
    configure(
        json!({"ReclaimerrEnabled":true,"ReclaimerrUserRequests":true,"ReclaimerrUrl":"http://reclaimerr:9000","ReclaimerrToken":"reclamation-test"}),
    );
    let mut r = post("/reclaimerr/request", json!({"itemId":ACCOUNT}));
    r.user_id = Some(ACCOUNT.into());
    assert_eq!(parse(handle(&r))["AlreadyRequested"], "other");
    assert!(host::get_state("test:requested").is_none());
}

#[test]
fn leaving_home_respects_kefin_limit_and_toggle() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let mut r = user("/leaving-soon/items");
    r.user_id = Some(ACCOUNT.into());
    configure(json!({"LeavingSoonCollections":"Departing","LeavingSoonHomeRow":false}));
    assert_eq!(parse(handle(&r))["Items"].as_array().unwrap().len(), 2);
    r.query = "Limit=1".into();
    assert_eq!(parse(handle(&r))["Items"].as_array().unwrap().len(), 1);
    r.query = "UserId=other".into();
    assert_eq!(handle(&r).status, 403);
    r.query.clear();
    r.path = "/admin/leaving-soon".into();
    r.is_admin = true;
    for enabled in [false, true] {
        configure(json!({"LeavingSoonCollections":"Departing","LeavingSoonHomeRow":enabled}));
        assert_eq!(
            parse(handle(&r))["HomeRow"],
            if enabled { "web" } else { "off" }
        );
        let cfg = compat::config(&host::get_config());
        assert_eq!(
            client_config(&cfg, true, false)["LeavingSoonHomeRow"],
            enabled
        );
    }
}

#[test]
fn cache_scans_included_roots_only_and_rejects_stale_scope() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    host::set_state("test:scoped", Some(b"yes")).unwrap();
    let mut cfg = json!({"TagCacheServerMode":true,"TagCacheExcludeLibraries":true,"TagCacheExcludedLibraryIds":"AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA"});
    configure(cfg.clone());
    assert_eq!(build_tags().unwrap()["entries"], 1);
    let req = admin(as_account(user(&format!("/tag-cache/{ACCOUNT}"))));
    assert_eq!(parse(handle(&req))["items"][ACCOUNT]["Name"], "Film");
    assert_eq!(client_config(&cfg, true, true)["TagCacheServerMode"], true);
    cfg["TagCacheExcludedLibraryIds"] = json!(format!(
        "{ACCOUNT},bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb,cccccccccccccccccccccccccccccccc"
    ));
    configure(cfg.clone());
    assert_eq!(client_config(&cfg, true, true)["TagCacheServerMode"], false);
    assert_eq!(handle(&req).status, 404);
    assert_eq!(build_tags().unwrap()["entries"], 0);
    assert_eq!(parse(handle(&req))["items"], json!({}));
    cfg["TagCacheExcludedLibraryIds"] = json!("bad");
    configure(cfg);
    assert_eq!(build_tags(), Err(400));
    assert_eq!(handle(&req).status, 404);
}

#[test]
fn tag_sources_retain_version_facts_without_paths_or_duplicate_streams() {
    let row = json!({"Id":ACCOUNT,"MediaStreams":[{"Codec":"h264","Path":"secret"}],
        "MediaSources":[{"Id":"hd","Size":4321,"Path":"secret","RequiredHttpHeaders":{"token":"secret"}},
        {"Id":"uhd","Container":"mkv","MediaStreams":[{"Type":"Video","Codec":"hevc","BitRate":1234,"Path":"secret"}]}]});
    let data = tag_projection(&row, 100, &json!({})).unwrap();
    let info = &data["StreamData"];
    assert_eq!(info["Sources"][0]["Size"], 4321);
    assert_eq!(info["Sources"][1]["Container"], "mkv");
    assert_eq!(info["Streams"].as_array().unwrap().len(), 2);
    assert_eq!(info["Streams"][0]["SourceId"], "hd");
    assert_eq!(info["Streams"][1]["SourceId"], "uhd");
    assert_eq!(info["Streams"][1]["BitRate"], 1234);
    assert!(!data.to_string().contains("secret"));
}

#[test]
fn reclaim_list_requires_supported_version_and_active_link() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"ReclaimerrEnabled":true,"ReclaimerrUserRequests":true,"ReclaimerrUrl":"http://reclaimerr:9000","ReclaimerrToken":"reclamation-test"}),
    );
    let req = as_account(user("/leaving-soon/list"));
    for flag in ["test:no_link", "test:old_reclaim"] {
        host::set_state(flag, Some(b"yes")).unwrap();
        let data = parse(handle(&req));
        assert_eq!(data["canRequest"], false);
        assert_eq!(data["mine"], json!([]));
        host::set_state(flag, None).unwrap();
    }
}

#[test]
fn maintenance_flags_restore_from_journal_and_preserve_other_edits() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"MaintenancePolicyOptIn":true,"MaintenanceModeAction":"both","MaintenanceModeAffectedUsers":json!([ACCOUNT]).to_string()}),
    );
    store_doc(
        "test:policy",
        &json!({"IsAdministrator":false,"IsDisabled":false,"EnableRemoteAccess":true,"Custom":3}),
    )
    .unwrap();
    let request = || {
        admin(post(
            "/MaintenanceMode/Enable",
            json!({"action":"both","message":"test","durationMinutes":15,"affectedUserIds":[ACCOUNT]}),
        ))
    };
    let policy = || state_doc("test:policy", Value::Null).unwrap();
    for mode in ["timeout", "success"] {
        if mode == "timeout" {
            host::set_state("test:policy-timeout", Some(b"true")).unwrap();
            assert_eq!(handle(&request()).status, 502);
        } else {
            parse(handle(&request()));
            assert_eq!(policy()["IsDisabled"], true);
            assert_eq!(policy()["EnableRemoteAccess"], false);
            let mut changed = policy();
            changed["Custom"] = json!(4);
            store_doc("test:policy", &changed).unwrap();
            let mut state = maintenance_state().unwrap();
            state["deadline"] = json!(1);
            store_doc(MAINTENANCE, &state).unwrap();
            reconcile_maintenance().unwrap();
            assert_eq!(policy()["Custom"], 4);
        }
        assert_eq!(policy()["IsDisabled"], false);
        assert_eq!(policy()["EnableRemoteAccess"], true);
        assert!(host::get_state(POLICY_LOG).is_none());
    }
}

#[test]
fn maintenance_schedule_skips_admins_and_preserves_disabled_accounts() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let minute = now_ms() % DAY / 60000;
    let clock = |m: u64| format!("{:02}:{:02}", m / 60 % 24, m % 60);
    configure(
        json!({"MaintenancePolicyOptIn":true,"MaintenanceScheduleEnabled":true,"MaintenanceScheduleStart":clock(minute+1438),"MaintenanceScheduleEnd":clock(minute+2),"MaintenanceScheduleAction":"both"}),
    );
    store_doc(
        "test:policy",
        &json!({"IsAdministrator":false,"IsDisabled":true,"EnableRemoteAccess":true}),
    )
    .unwrap();
    assert_eq!(reconcile_maintenance().unwrap()["restricted"], 1);
    assert_eq!(
        state_doc("test:policy", Value::Null).unwrap()["EnableRemoteAccess"],
        false
    );
    configure(json!({}));
    reconcile_maintenance().unwrap();
    let policy = state_doc("test:policy", Value::Null).unwrap();
    assert_eq!(policy["IsDisabled"], true);
    assert_eq!(policy["EnableRemoteAccess"], true);
}

#[test]
fn paged_seerr_links_and_arr_queue() {
    host::set_state("test:pages", Some(b"yes")).unwrap();
    let client = Seerr {
        base: "http://seerr:5055",
        key: "seerr-secret",
    };
    assert_eq!(client.linked(ACCOUNT), Ok(Some((42, None))));
    host::set_state("test:duplicate", Some(b"yes")).unwrap();
    assert_eq!(client.linked(ACCOUNT), Err(409));
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"RadarrUrl":"http://radarr:7878","RadarrApiKey":"test","ArrSearchEnabled":true}),
    );
    let data = parse(handle(&admin(user(&format!(
        "/arr/progress/item/{ACCOUNT}"
    )))));
    assert_eq!(data["progress"]["pct"], 75.);
    assert_eq!(data["versions"], 1);
    assert!(data["fp"].is_string());
    assert!(!data.to_string().contains("secret"));
}

#[test]
fn leaving_refresh_and_library_rule_selection() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"LeavingSoonMaintainerrUrl":"http://maintainerr:6246","LeavingSoonMaintainerrApiKey":"maint-test"}),
    );
    assert_eq!(refresh_leaving().unwrap()["items"], 1);
    let cfg = compat::config(&host::get_config());
    let client = Cleanup::new(&cfg).unwrap();
    host::set_state("test:rules", Some(b"true")).unwrap();
    assert_eq!(
        leaving_snapshot(&client, &cfg, false).unwrap()["items"][0]["owner"],
        42
    );
    assert_eq!(maintain_owner(&client, ACCOUNT, "movie"), Ok(2));
    assert_eq!(maintain_owner(&client, ACCOUNT, "season"), Err(409));
}
#[test]
fn reclaim_season_resolves_parent_link_and_exact_scope() {
    configure(
        json!({"ReclaimerrEnabled":true,"ReclaimerrUserRequests":true,"ReclaimerrUrl":"http://reclaimerr:9000","ReclaimerrToken":"reclamation-test"}),
    );
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    host::set_state("test:season", Some(b"yes")).unwrap();
    let cfg = compat::config(&host::get_config());
    let client = Cleanup::new(&cfg).unwrap();
    let mut season =
        json!({"Type":"Season","SeriesId":"dddddddddddddddddddddddddddddddd","IndexNumber":2});
    let body = json!({"date":iso_date(now_ms()+DAY)});
    assert_eq!(
        reclaim_action(&client, &season, "series", None, "mark", &body, ACCOUNT),
        Ok(None)
    );
    assert!(host::get_state("test:scheduled").is_some());
    season["IndexNumber"] = json!(3);
    assert_eq!(
        reclaim_action(&client, &season, "series", None, "mark", &body, ACCOUNT),
        Err(409)
    );
    let pending = [
        json!({"target_scope":"season","season_number":2,"media_id":55,"media_type":"series","status":"pending"}),
    ];
    assert_eq!(
        pending_request(&pending, "series", &json!(55), ACCOUNT, None),
        None
    );
    assert_eq!(
        pending_request(&pending, "series", &json!(55), ACCOUNT, Some(2)),
        Some("other")
    );
}

#[test]
fn metadata_delta_and_full_page_agree() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(json!({"TagCacheServerMode":true}));
    let version = build_tags().unwrap()["lastModified"].as_u64().unwrap();
    plugin_event(
        "LibraryChanged",
        &json!({"ItemsUpdated":[ACCOUNT]}).to_string(),
    )
    .unwrap();
    let mut req = admin(viewer_route(&format!("/tag-cache/{ACCOUNT}")));
    req.query = format!("since={version}");
    let delta = parse(handle(&req));
    assert_eq!(delta["version"], version);
    assert_eq!(delta["items"][ACCOUNT]["Name"], "Updated");
    req.query = format!("since={}", delta["timestamp"]);
    assert_eq!(parse(handle(&req))["items"], json!({}));
    req.query.clear();
    assert_eq!(parse(handle(&req))["items"], delta["items"]);
}
#[test]
fn paged_activity_does_not_repeat_rows() {
    feed_fixture();
    let mut req = viewer_route("/activity");
    req.query = "offset=0&limit=2".into();
    let first = parse(handle(&req));
    assert_eq!(first["nextOffset"], 2);
    req.query = "offset=2&limit=2".into();
    let second = parse(handle(&req));
    assert!(second["nextOffset"].is_null());
    assert_ne!(
        first["items"][0]["ActivityType"],
        second["items"][0]["ActivityType"]
    );
}

#[test]
fn review_translation_keeps_structure_and_validates_targets() {
    configure(
        json!({"ReviewTranslationEnabled":true,"ReviewTranslationUrl":"http://translate:5000"}),
    );
    let data = parse(handle(&user("/translate/languages")));
    assert_eq!(data["languages"], json!(["fr", "zh-Hans"]));
    let translate = |target| {
        post(
            "/translate",
            json!({"target":target,"text":"Hello\r\n\r\nWorld"}),
        )
    };
    assert_eq!(parse(handle(&translate("fr")))["text"], "Bonjour\n\nMonde");
    assert_eq!(handle(&translate("fr-")).status, 400);
    let text = format!("{} 🌼  word\nnext", "🌼".repeat(1001));
    let parts = review_chunks(&text);
    assert!(parts
        .iter()
        .all(|(part, _)| part.encode_utf16().count() <= 2000));
    assert_eq!(
        parts
            .iter()
            .map(|(s, sep)| format!("{s}{sep}"))
            .collect::<String>(),
        text
    );
}
#[test]
fn awards_combine_recipients_and_superseded_nominations() {
    let binding = |name, result| json!({"awardLabel":{"value":"Prize"},"year":{"value":"2001"},"personLabel":{"value":name},"result":{"value":result}});
    let rows = [
        binding("A", "Nominated"),
        binding("B", "Won"),
        binding("A", "Won"),
    ];
    let grouped = group_awards(&rows, false).unwrap();
    assert_eq!(grouped["Wins"], 1);
    assert_eq!(grouped["Nominations"], 0);
    assert_eq!(grouped["Awards"][0]["Recipients"], json!(["A", "B"]));
}
#[test]
fn metadata_aliases_locales_and_certified_facts() {
    configure(
        json!({"ShowAnilistReviews":true,"TMDB_API_KEY":"11111111111111111111111111111111","MdblistApiKey":"test","MdblistRatingsEnabled":true}),
    );
    let mut req = admin(user("/anilist/reviews"));
    req.query = "title=Alias&year=2000&kind=series&tmdbId=101".into();
    anime_page("Alias", json!([]), false);
    anime_page(
        "映画",
        json!([{"id":42,"format":"TV","title":{"native":"映画"},"startDate":{"year":1999}}]),
        false,
    );
    assert_eq!(parse(handle(&req))["AniListId"], 42);
    req.path = "/tmdb/movie/42".into();
    req.query = "language=fr-FR".into();
    assert_eq!(parse(handle(&req))["title"], "Bonjour");
    let data = parse(handle(&user("/mdblist-ratings/movie/42")));
    assert_eq!(data["Ratings"][0]["Certified"], true);
    assert_eq!(data["Ratings"][0]["Fresh"], 1);
}

#[test]
fn viewer_snapshot_never_exposes_global_entries_or_guarded_titles() {
    feed_fixture();
    configure(
        json!({"TagCacheServerMode":true,"TagCacheViewerMode":true,"SpoilerBlurEnabled":true}),
    );
    let req = viewer_route(&format!("/tag-cache/{ACCOUNT}"));
    assert_eq!(
        parse(handle(&viewer_route("/public-config")))["TagCacheServerMode"],
        true
    );
    let page = parse(handle(&req));
    assert_eq!(page["items"][ACCOUNT]["Name"], "Film");
    assert!(!page.to_string().contains("secret"));
    let (key, mut guard) = guard_doc(ACCOUNT).unwrap();
    guard["Movies"][ACCOUNT] = json!({});
    store_doc(&key, &guard).unwrap();
    let guarded = parse(handle(&req));
    assert_ne!(guarded["filterRevision"], page["filterRevision"]);
    assert_eq!(guarded["items"], json!({}));
    assert_eq!(handle(&viewer_route("/tag-cache/other")).status, 403);
    assert_eq!(handle(&viewer_route("/tag-cache/summary")).status, 403);
    store_doc(
        "test:policy",
        &json!({"IsDisabled":false,"EnableAllFolders":false}),
    )
    .unwrap();
    assert_eq!(handle(&req).status, 403);
}

#[test]
fn seerr_permission_projection_and_issue_visibility() {
    feed_fixture();
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret"}),
    );
    let status = viewer_route("/jellyseerr/user-status");
    let issue = viewer_route("/jellyseerr/issue/5");
    store_doc("test:permissions", &json!(8192 | 256 | 2097152)).unwrap();
    let data = parse(handle(&status));
    assert_eq!(data["autoApprove"]["movie"], true);
    assert_eq!(data["autoApprove"]["tv"], false);
    assert_eq!(data["canRequestAdvanced"], true);
    assert_eq!(data["canSetRequestUser"], false);
    assert_eq!(parse(handle(&issue)), json!({"id":5,"message":"test"}));
    store_doc("test:permissions", &json!(32)).unwrap();
    assert_ne!(handle(&issue).status, 200);
    store_doc("test:permissions", &json!(8 | 16)).unwrap();
    assert_eq!(parse(handle(&status))["canSetRequestUser"], false);
    assert_eq!(parse(handle(&admin(status)))["canSetRequestUser"], true);
}

#[test]
fn stop_history_requires_opt_in_and_current_library_visibility() {
    feed_fixture();
    let event = playback_payload().to_string();
    let key = format!("fe:played:{ACCOUNT}");
    plugin_event("PlaybackStopped", &event).unwrap();
    assert!(host::get_state(&key).is_none());
    configure(
        json!({"ActivityFeedEnabled":true,"ActivityFeedShowFavorited":false,"ActivityFeedShowReviewed":false,"ActivityFeedOwnOnlyForNonAdmins":true,"ActivityFeedPlaybackHistory":true}),
    );
    plugin_event("PlaybackStopped", &event).unwrap();
    plugin_event("PlaybackStopped", &event).unwrap();
    assert_eq!(
        state_doc(&key, Value::Null)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let req = viewer_route("/activity");
    let mut library = state_doc("test:library", Value::Null).unwrap();
    library["Items"][0]["UserData"]["LastPlayedDate"] = json!("2026-02-03T12:00:00Z");
    store_doc("test:library", &library).unwrap();
    let data = parse(handle(&req));
    assert_eq!(data["items"].as_array().unwrap().len(), 2);
    assert!(!data.to_string().contains("secret"));
    store_doc("test:library", &json!({"Items":[]})).unwrap();
    assert_eq!(parse(handle(&req))["items"], json!([]));
}

#[test]
fn hidden_settings_apply_reset_preserve_titles_and_personal_edits() {
    let path = "/user-settings/abcd/hidden-content.json";
    let get = || parse(handle(&user(path)));
    assert_eq!(get()["Settings"].as_object().unwrap().len(), 17);
    configure(json!({"HiddenContentDefaultEnabled":true,"HiddenContentDefaultFilterLibrary":true}));
    let save = || {
        parse(handle(&post(
            path,
            json!({"Items":{"abc":{"Name":"keep"}},"Settings":{"Enabled":false,"FilterLibrary":false}}),
        )))
    };
    save();
    let response = parse(handle(&admin(post(
        "/apply-user-settings",
        json!({"properties":["HiddenContentDefaultEnabled","HiddenContentDefaultFake"]}),
    ))));
    assert_eq!(response["applied"], 1);
    assert_eq!(response["unsupported"], json!(["HiddenContentDefaultFake"]));
    assert_eq!(get()["Settings"]["Enabled"], true);
    assert_eq!(get()["Settings"]["FilterLibrary"], false);
    save();
    assert_eq!(get()["Settings"]["Enabled"], false);
    parse(handle(&admin(post("/reset-all-users-settings", json!({})))));
    assert_eq!(get()["Settings"]["FilterLibrary"], true);
    assert_eq!(get()["Items"]["abc"]["Name"], "keep");
    assert!(get().get("__feRevision").is_none());
}

#[test]
fn watched_cleanup_requires_new_opt_in_and_identical_approved_request() {
    feed_fixture();
    let mut cfg = json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","AutoRequestRemovalEnabled":true});
    configure(cfg.clone());
    assert_eq!(remove_watched_requests(), Err(409));
    cfg["FerrofinRemoveWatchedRequests"] = json!(true);
    configure(cfg);
    let mut row = json!({"type":"movie","media":{"mediaType":"movie","tmdbId":42,"status":5},"status":2,"id":9,"requestedBy":{"id":42},"is4k":false});
    store_doc("test:watched", &row).unwrap();
    assert_eq!(remove_watched_requests().unwrap()["removed"], 0);
    store_doc(
        "test:library",
        &json!({"Items":[{"Type":"Movie","ProviderIds":{"Tmdb":"42"},"UserData":{"Played":true}}]}),
    )
    .unwrap();
    row["status"] = json!(1);
    store_doc("test:latest", &row).unwrap();
    assert_eq!(remove_watched_requests().unwrap()["removed"], 0);
    assert!(host::get_state("test:deleted").is_none());
    host::set_state("test:latest", None).unwrap();
    assert_eq!(remove_watched_requests().unwrap()["removed"], 1);
    assert!(host::get_state("test:deleted").is_some());
    let ep = json!({"Type":"Episode","SeriesId":ACCOUNT,"UserData":{"Played":true},"ParentIndexNumber":1,"IndexNumber":1});
    assert!(!season_watched(&[ep.clone(), ep.clone()], ACCOUNT, 1, 2));
    assert!(season_watched(&[ep], ACCOUNT, 1, 1));
}

#[test]
fn activity_refresh_captures_only_new_playback() {
    feed_fixture();
    assert_eq!(refresh_activity(), Err(409));
    configure(
        json!({"ActivityFeedEnabled":true,"ActivityFeedPlaybackHistory":true,"ActivityFeedShowWatched":true}),
    );
    store_doc(
        "test:actors",
        &json!([{"Id":ACCOUNT,"Policy":{"IsDisabled":false}}]),
    )
    .unwrap();
    assert_eq!(refresh_activity().unwrap()["updated"], 1);
    assert_eq!(refresh_activity().unwrap()["updated"], 0);
}
#[test]
fn maintainerr_resolves_known_servers_and_rejects_duplicate_owners() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    host::set_state("test:tie", Some(b"true")).unwrap();
    let cfg = json!({"LeavingSoonMaintainerrEnabled":true,"LeavingSoonMaintainerrUrl":"http://maintainerr:6246","LeavingSoonMaintainerrApiKey":"maint-test","RadarrInstances":[{"Url":"http://radarr:7878","ApiKey":"test"},{"Url":"http://other:7878","ApiKey":"test"}]});
    configure(cfg.clone());
    let client = Cleanup::new(&cfg).unwrap();
    assert_eq!(maintain_owner(&client, ACCOUNT, "movie"), Ok(5));
    store_doc("test:other", &json!([{"tmdbId":12}])).unwrap();
    assert_eq!(maintain_owner(&client, ACCOUNT, "movie"), Err(409));
}
#[test]
fn provider_pages_cache_and_permissions() {
    let r = anime_search_request();
    anime_page(
        "Pokemon: Movie",
        json!([{"id":45,"format":"MOVIE","startDate":{"year":2000},"title":{"english":"Unrelated"}}]),
        true,
    );
    store_doc("test:anime:Pokemon: Movie:2",&json!({"pageInfo":{"hasNextPage":false},"media":[{"id":42,"format":"MOVIE","startDate":{"year":2000},"title":{"english":"Pokémon Movie"}}]})).unwrap();
    assert_eq!(parse(handle(&r))["Reviews"][0]["Score"], 80);
    cached_public("test", "a", 1000, || Ok(json!(3))).unwrap();
    assert_eq!(cached_public("test", "a", 1000, || panic!()), Ok(json!(3)));
    assert_eq!(cached_public("test", "b", 1000, || Err(502)), Err(502));
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret"}),
    );
    store_doc("test:permissions", &json!(32)).unwrap();
    assert_eq!(
        handle(&admin(as_account(user("/arr/requests")))).status,
        403
    );
}

#[test]
fn usage_requires_resumption_and_completion_and_is_idempotent() {
    feed_fixture();
    let event = playback_payload().to_string();
    plugin_event("PlaybackStart", &event).unwrap();
    assert!(host::get_state("fe:usage").is_none());
    configure(json!({"AnalyticsEnabled":true,"AnalyticsShareUsageCounts":true}));
    plugin_event("PlaybackStart", &event).unwrap();
    store_doc(
        "test:library",
        &json!({"Items":[{"Id":ACCOUNT,"UserData":{"Played":true,"PlaybackPositionTicks":0}}]}),
    )
    .unwrap();
    for _ in 0..2 {
        plugin_event("PlaybackStopped", &event).unwrap();
    }
    assert_eq!(
        state_doc("fe:usage", Value::Null).unwrap()["continue_watching.auto_removed"],
        1
    );
}

#[test]
fn spoiler_migration_uses_the_active_guard_and_rejects_bad_maps() {
    let path = "/user-settings/abcd/spoilerblur.json";
    let doc = json!({"Movies":{(ACCOUNT):{}}});
    parse(handle(&post(path, doc)));
    assert_eq!(
        parse(handle(&user("/spoiler-blur/series")))["Movies"][ACCOUNT],
        json!({})
    );
    assert_eq!(
        handle(&post(path, json!({"Movies":{"invalid":{}}}))).status,
        400
    );
    assert_eq!(parse(handle(&user(path)))["Movies"][ACCOUNT], json!({}));
}

#[test]
fn automatic_movie_requires_fresh_opt_in_link_and_deduplicates() {
    feed_fixture();
    let mut cfg = json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","AutoMovieRequestEnabled":true,"AutoMovieRequestTriggerType":"OnStart","TMDB_API_KEY":"11111111111111111111111111111111"});
    configure(cfg.clone());
    store_doc("test:auto", &json!(true)).unwrap();
    let payload = playback_payload().to_string();
    plugin_event("PlaybackStart", &payload).unwrap();
    cfg["FerrofinAutoMovieRequests"] = json!(true);
    configure(cfg);
    plugin_event("PlaybackStart", &payload).unwrap();
    assert!(host::get_state("test:count").is_none());
    store_doc("test:permissions", &json!(32)).unwrap();
    for _ in 0..2 {
        plugin_event("PlaybackStart", &payload).unwrap();
    }
    assert_eq!(state_doc("test:count", Value::Null).unwrap(), 1);
    let films = [
        json!({"id":42,"release_date":"2000-01-01"}),
        json!({"id":123,"release_date":"2099-01-01"}),
    ];
    assert_eq!(next_movie(&films, 42, "2026-12-24", true), None);
    assert!(!advance_season(&[], ACCOUNT, 1, 7, 10, &json!({})));
    assert!(advance_season(&[], ACCOUNT, 1, 8, 10, &json!({})));
    assert!(!advance_season(
        &[],
        ACCOUNT,
        1,
        8,
        10,
        &json!({"AutoSeasonRequestRequireAllWatched":true})
    ));
}
#[test]
fn viewer_snapshots_skip_exclusions_and_bounds_check_cursors() {
    feed_fixture();
    configure(
        json!({"TagCacheServerMode":true,"TagCacheViewerMode":true,"TagCacheExcludeLibraries":true,"TagCacheExcludedLibraryIds":ACCOUNT}),
    );
    store_doc("test:roots", &json!(true)).unwrap();
    let mut req = viewer_route(&format!("/tag-cache/{ACCOUNT}"));
    let first = parse(handle(&req));
    assert_eq!(first["next"], "100000");
    req.query = "after=100000".into();
    assert!(parse(handle(&req))["next"].is_null());
    req.query = "after=200000".into();
    assert_eq!(handle(&req).status, 400);
}
#[test]
fn shipped_styles_and_presets() {
    assert!(resources::asset("/cdn/je-css/ratings.css").is_some());
    assert!(resources::asset("/cdn/jellyfish/colors/aurora.css").is_some());
    let list: Value = serde_json::from_slice(resources::required("@presets")).unwrap();
    for preset in list.as_array().unwrap() {
        let preview = portable::preview(preset, &json!({})).unwrap();
        assert_eq!(preview["skipped"], json!([]));
    }
    let invalid = json!({"v":1,"kind":"je-media-tags-user","settings":{"RatingTagsMinScore":900,"GenreTagsPosition":"bad","QualityMinimumResolution":900,"TagGroupOrder":42}});
    assert_eq!(
        portable::preview(&invalid, &json!({})).unwrap()["skipped"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn mdb_task_respects_reserve_and_skips_fresh_ratings() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    configure(
        json!({"MdblistApiKey":"test","MdblistRatingsEnabled":true,"MdblistRatingsFetchEnabled":true}),
    );
    assert_eq!(refresh_mdb().unwrap()["fetched"], 0);
    store_doc("test:quota", &json!(401)).unwrap();
    assert_eq!(refresh_mdb().unwrap()["fetched"], 1);
    assert_eq!(refresh_mdb().unwrap()["fetched"], 0);
    assert_eq!(
        parse(handle(&user("/mdblist-ratings/movie/42")))["Ratings"][0]["Source"],
        "imdb"
    );
}

#[test]
fn ratings_fallback_preserves_existing_metadata() {
    mdb_cached("test", "movie/42", true).unwrap();
    let cfg = json!({"MdblistApiKey":"test","MdblistRatingsEnabled":true,"MdblistRatingsAutoSyncEnabled":true,"MdblistCommunityRatingSource":"tmdb","MdblistCommunityRatingFallbackSource":"imdb","MdblistCriticRatingSource":"imdb"});
    let row = json!({"Id":ACCOUNT,"Type":"Movie","ProviderIds":{"Tmdb":"42"},"CriticRating":70});
    let tag = tag_projection(&row, 1, &cfg).unwrap();
    assert_eq!(tag["CommunityRating"], 8.2);
    assert_eq!(tag["CriticRating"], 70);
    assert!(row["CommunityRating"].is_null());
}

#[test]
fn next_season_is_requested_once_and_only_for_a_missing_season() {
    feed_fixture();
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","FerrofinAutoSeasonRequests":true}),
    );
    store_doc("test:permissions", &json!(524288)).unwrap();
    store_doc("test:next", &json!(true)).unwrap();
    let series = "dddddddddddddddddddddddddddddddd";
    let mut rows = json!({"Items":[{"Id":ACCOUNT,"Type":"Episode","SeriesId":series,"ParentIndexNumber":1,"IndexNumber":8},{"Id":series,"Type":"Series","ProviderIds":{"Tmdb":"42"}},{"Type":"Episode","SeriesId":series,"ParentIndexNumber":2}]});
    let event = playback_payload().to_string();
    store_doc("test:library", &rows).unwrap();
    plugin_event("PlaybackStart", &event).unwrap();
    assert!(host::get_state("test:next-sent").is_none());
    rows["Items"].as_array_mut().unwrap().pop();
    store_doc("test:library", &rows).unwrap();
    plugin_event("PlaybackStart", &event).unwrap();
    plugin_event("PlaybackStopped", &event).unwrap();
    assert!(host::get_state("test:next-sent").is_some());
}

#[test]
fn reclaim_uses_exact_version_among_same_tmdb_rows() {
    let cfg = json!({"ReclaimerrEnabled":true,"ReclaimerrUrl":"http://reclaimerr:9000","ReclaimerrToken":"reclamation-test"});
    let client = Cleanup::new(&cfg).unwrap();
    let movie = json!({"Id":ACCOUNT,"ProviderIds":{"Tmdb":"12"}});
    let mut doc = json!({"items":[{"id":1,"tmdb_id":12,"versions":[]},{"id":2,"tmdb_id":12,"versions":[{"service_item_id":ACCOUNT}]}]});
    store_doc("test:versions", &doc).unwrap();
    assert_eq!(reclaim_media(&client, &movie, "movie").unwrap()["id"], 2);
    doc["items"][0]["versions"] = doc["items"][1]["versions"].clone();
    store_doc("test:versions", &doc).unwrap();
    assert_eq!(reclaim_media(&client, &movie, "movie"), Err(409));
}

#[test]
fn native_languages_match_web_chips_across_versions_and_episode_pages() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    let mut req = user("/audio-language-tags");
    req.query = "codes=eng%2Cen_US%2Cund%2Cfr-CA%2Czh-Hant-TW".into();
    assert_eq!(parse(handle(&req)), json!({}));
    configure(json!({"FerrofinMetadataEnabled":true,"AudioLanguageTagSyncEnabled":true}));
    let cfg = compat::config(&host::get_config());
    let names = parse(handle(&req));
    assert_eq!(names["eng"]["baseTag"], "JE Language: English");
    assert_eq!(
        names["en_US"]["variantTag"],
        "JE Language: English (United States)"
    );
    assert_eq!(
        names["zh-Hant-TW"]["variantTag"],
        "JE Language: Chinese (Traditional, Taiwan)"
    );
    assert!(names.get("und").is_none());
    store_doc("test:audio",&json!({"Items":[{"Id":ACCOUNT,"Type":"Movie","MediaStreams":[{"Type":"Audio","Language":"eng"},{"Type":"Subtitle","Language":"ja"}],"MediaSources":[{"MediaStreams":[{"Type":"Audio","Language":"fr-CA"}]},{"MediaStreams":[{"Type":"Audio","Language":"en-US"}]}]}]})).unwrap();
    let result = native_offer(&cfg, ACCOUNT, "Movie", &[]);
    assert!(!result.failed);
    assert_eq!(result.tags.len(), 4);
    assert!(result
        .tags
        .values()
        .any(|s| s == &names["fr-CA"]["variantTag"]));
    let series = native_offer(&cfg, ACCOUNT, "Series", &[]);
    assert_eq!(series.tags.len(), 3);
    assert!(series.tags.contains_key("je language: german"));
}
#[test]
fn native_arr_labels_use_instance_scoped_dictionaries_and_exact_ids() {
    let mut cfg = json!({"ArrTagsSyncEnabled":true,"ArrTagsPrefix":"From Arr: ","ArrTagsSyncFilter":"pinned\nARCHIVE\nTV",
        "RadarrInstances":[{"Url":"http://radarr:7878","ApiKey":"test"},{"Url":"http://other:7878","ApiKey":"other"},{"Enabled":false,"Url":"http://ignored:7070"}],
        "SonarrInstances":[{"Url":"http://sonarr:8989","ApiKey":"series"}]});
    let ids = vec![("TMDB".into(), "12".into()), ("Tvdb".into(), "34".into())];
    assert!(native_offer(&cfg, ACCOUNT, "Movie", &ids).tags.is_empty());
    cfg["FerrofinMetadataEnabled"] = json!(true);
    store_doc(
        "test:radarr-labels",
        &json!([{"tmdbId":12,"tags":[2,3,4]},{"tmdbId":77,"tags":[3]}]),
    )
    .unwrap();
    store_doc("test:other", &json!([{"tmdbId":12,"tags":[2]}])).unwrap();
    let movie = native_offer(&cfg, ACCOUNT, "Movie", &ids);
    assert_eq!(
        movie.tags.into_values().collect::<Vec<_>>(),
        ["From Arr: Archive", "From Arr: Pinned"]
    );
    assert_eq!(
        native_offer(&cfg, ACCOUNT, "Series", &ids).tags["from arr: tv"],
        "From Arr: TV"
    );
    assert!(native_offer(&cfg, ACCOUNT, "Episode", &ids).tags.is_empty());
    let mut conflicting = ids.clone();
    conflicting.push(("tmdb".into(), "99".into()));
    assert!(native_offer(&cfg, ACCOUNT, "Movie", &conflicting)
        .tags
        .is_empty());
    cfg["ArrTagsSyncFilter"] = json!("");
    assert_eq!(native_offer(&cfg, ACCOUNT, "Movie", &ids).tags.len(), 3);
    store_doc(
        "test:other",
        &json!([{"tmdbId":12,"tags":[2]},{"tmdbId":12,"tags":[2]}]),
    )
    .unwrap();
    let result = native_offer(&cfg, ACCOUNT, "Movie", &ids);
    assert!(result.failed && !result.tags.contains_key("from arr: archive"));
}
#[test]
fn refresh_queues_only_missing_cached_scores_and_keeps_existing_metadata() {
    host::set_state(SERVER_KEY, Some(b"local-private-key")).unwrap();
    assert_eq!(refresh_metadata(), Err(409));
    configure(
        json!({"FerrofinMetadataEnabled":true,"FerrofinCommunityRating":true,"MdblistRatingsEnabled":true,"MdblistApiKey":"test","MdblistCommunityRatingFallbackSource":"imdb"}),
    );
    let cfg = compat::config(&host::get_config());
    let get = || native_offer(&cfg, ACCOUNT, "Movie", &[("Tmdb".into(), "42".into())]).rating;
    assert_eq!(get(), None);
    mdb_cached("test", "movie/42", true).unwrap();
    assert_eq!(get(), Some(8.2));
    let mut page = json!({"TotalRecordCount":2,"Items":[{"Type":"Movie","Id":ACCOUNT,"ProviderIds":{"Tmdb":"42"},"Tags":["User tag"]}]});
    store_doc("test:metadata", &page).unwrap();
    assert_eq!(
        refresh_metadata().unwrap(),
        json!({"queued":1,"next":1,"errors":[]})
    );
    page["Items"][0]["CommunityRating"] = json!(7.2);
    store_doc("test:metadata", &page).unwrap();
    assert_eq!(
        refresh_metadata().unwrap(),
        json!({"queued":0,"next":0,"errors":[]})
    );
}

#[test]
fn import_profiles_checks_owner_revision_and_validates_whole_batch() {
    let path = "/user-settings/abcd/discovery-filter-profiles";
    let import = format!("{path}/import");
    let list = || parse(handle(&user(path)))["profiles"].clone();
    let mut body = json!({"entries":[{"name":"Films","filters":"jeType=movies&jeGenres=1,2"}],"before":[],"apply":false});
    let preview = parse(handle(&post(&import, body.clone())));
    assert_eq!(list(), json!([]));
    body["apply"] = json!(true);
    assert_eq!(
        handle(&post(&import.replace("abcd", "ffff"), body.clone())).status,
        403
    );
    assert_eq!(parse(handle(&post(&import, body.clone()))), preview);
    assert_eq!(handle(&post(&import, body.clone())).status, 409);
    let before = list();
    body["before"] = before.clone();
    body["entries"][0]["filters"] = json!("jeLanguage=de");
    parse(handle(&post(&import, body.clone())));
    assert_eq!(list(), before);
    body["replace"] = json!(true);
    body["entries"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Bad","filters":"jeType=movie&jeType=tv"}));
    assert_eq!(handle(&post(&import, body.clone())).status, 400);
    assert_eq!(before, list());
    body["entries"].as_array_mut().unwrap().pop();
    parse(handle(&post(&import, body)));
    assert_eq!(list()[0]["filters"], "jeLanguage=de");
    assert_eq!(list()[0]["id"], before[0]["id"]);
}

#[test]
fn preset_batches_report_invalid_fields_before_committing() {
    let path = "/user-settings/abcd/media-tags/presets";
    let mut body = json!({"before":[],"entries":[{"name":"Cinema","kind":"je-media-tags-preset","v":1,"settings":{"GenreTagsEnabled":true,"RatingTagsMinScore":500}}]});
    let save = |data| parse(handle(&post(&format!("{path}/import"), data)));
    let plan = save(body.clone());
    assert_eq!(
        plan["skipped"][0]["fields"][0]["field"],
        "RatingTagsMinScore"
    );
    assert_eq!(parse(handle(&user(path)))["mine"], json!([]));
    body["apply"] = json!(true);
    assert_eq!(save(body), plan);
    assert_eq!(
        parse(handle(&user(path)))["mine"][0]["settings"],
        json!({"GenreTagsEnabled":true})
    );
}

const DELETED: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn missing_account_clears_journal_but_outage_does_not() {
    feed_fixture();
    store_doc(
        "test:policy",
        &json!({"IsAdministrator":false,"IsDisabled":false}),
    )
    .unwrap();
    store_doc(
        POLICY_LOG,
        &json!({"changes":{(DELETED):{"IsDisabled":false},(ACCOUNT):{"IsDisabled":false}}}),
    )
    .unwrap();
    store_doc("test:status", &json!(500)).unwrap();
    assert_eq!(restore_policies(), Err(502));
    assert_eq!(
        state_doc(POLICY_LOG, Value::Null).unwrap()["changes"],
        json!({(DELETED):{"IsDisabled":false}})
    );
    store_doc("test:status", &json!(404)).unwrap();
    restore_policies().unwrap();
    assert!(host::get_state(POLICY_LOG).is_none());
    let mut req = admin(user("/api-key"));
    req.method = "DELETE".into();
    assert!(api_credentials(&req).is_ok());
}

#[test]
fn personal_writes_limit_both_document_and_account() {
    let write = |name: &str, n| {
        handle(&post(
            &format!("/user-settings/abcd/{name}.json"),
            json!({"value":"x".repeat(n),"Bookmarks":{}}),
        ))
        .status
    };
    assert_eq!(write("settings", 1_000_000), 413);
    for name in ["settings", "shortcuts", "elsewhere", "bookmark"] {
        assert_eq!(write(name, 250_000), 200);
    }
    assert_eq!(write("ddd-triggers", 60_000), 413);
    assert_eq!(
        store_doc("je:ab-cd:media-tags/presets", &json!("a".repeat(60000))),
        Err(413)
    );
    assert_eq!(
        store_doc("je:other:media-tags/presets", &json!("a".repeat(60000))),
        Ok(())
    );
    assert_eq!(write("elsewhere", 500), 200);
    assert_eq!(write("ddd-triggers", 60_000), 200);
}

#[test]
fn history_jumps_to_page_and_merges_sources_without_fetching_the_archive() {
    let mut cfg = json!({"SonarrInstances":[],"RadarrInstances":[],"RadarrUrl":"http://radarr:7878","RadarrApiKey":"test"});
    let page = arr_rows(&cfg, "history", "take=20").unwrap();
    assert_eq!(page["totalPages"], 751);
    assert_eq!(page["items"][19]["id"], "19");
    let page = arr_rows(&cfg, "history", "skip=10195&take=20").unwrap();
    assert_eq!(page["items"][19]["id"], "10214");
    assert_eq!(
        state_doc("test:pages-read", Value::Null).unwrap(),
        json!([1, 51, 52])
    );
    cfg["SonarrUrl"] = json!("http://sonarr:8989");
    cfg["SonarrApiKey"] = json!("test");
    let page = arr_rows(&cfg, "history", "skip=20&take=20").unwrap();
    assert_eq!(page["totalPages"], 1501);
    assert_eq!(page["items"][0]["id"], "10");
    assert_eq!(page["items"][19]["id"], "19");
    assert_eq!(
        state_doc("test:pages-read", Value::Null).unwrap(),
        json!([1, 51, 52, 1, 1])
    );
}

#[test]
fn title_failures_do_not_pin_the_refresh_cursors() {
    feed_fixture();
    configure(
        json!({"MdblistApiKey":"test","MdblistRatingsEnabled":true,"MdblistRatingsFetchEnabled":true,"FerrofinMetadataEnabled":true,"FerrofinCommunityRating":true,"MdblistCommunityRatingFallbackSource":"imdb"}),
    );
    store_doc("test:quota", &json!(402)).unwrap();
    store_doc("test:mdb-page",&json!({"Items":[{"Type":"Movie","ProviderIds":{"Tmdb":"43"}},{"Type":"Movie","ProviderIds":{"Tmdb":"42"}}],"TotalRecordCount":3})).unwrap();
    let result = refresh_mdb().unwrap();
    assert_eq!(result["fetched"], 1);
    assert_eq!(result["errors"][0]["title"], "movie/43");
    assert_eq!(state_doc("fe:mdb-cursor", Value::Null).unwrap(), 2);
    store_doc("test:metadata",&json!({"Items":[{},{"Id":DELETED,"Type":"Movie","ProviderIds":{"Tmdb":"42"}},{"Id":ACCOUNT,"Type":"Movie","ProviderIds":{"Tmdb":"42"}}],"TotalRecordCount":4})).unwrap();
    let report = refresh_metadata().unwrap();
    assert_eq!(report["queued"], 1);
    assert_eq!(report["errors"], json!(["offset 0", DELETED]));
    assert_eq!(state_doc("fe:metadata-offset", Value::Null).unwrap(), 3);
}

#[test]
fn watched_cleanup_skips_stale_link_before_valid_request() {
    feed_fixture();
    configure(
        json!({"JellyseerrEnabled":true,"JellyseerrUrls":"http://seerr:5055","JellyseerrApiKey":"seerr-secret","FerrofinRemoveWatchedRequests":true}),
    );
    for name in ["test:stale", "test:pages"] {
        store_doc(name, &json!(true)).unwrap();
    }
    store_doc("test:watched",&json!({"type":"movie","media":{"mediaType":"movie","tmdbId":42,"status":5},"status":2,"id":9,"requestedBy":{"id":42},"is4k":false})).unwrap();
    store_doc(
        "test:library",
        &json!({"Items":[{"Type":"Movie","ProviderIds":{"Tmdb":"42"},"UserData":{"Played":true}}]}),
    )
    .unwrap();
    let result = remove_watched_requests().unwrap();
    assert_eq!(result["removed"], 1);
    assert_eq!(result["errors"][0]["request"], 8);
}

#[test]
fn only_static_assets_receive_browser_cache_lifetimes() {
    let mut req = request("/script");
    req.query = format!("v={}", env!("CARGO_PKG_VERSION"));
    let cached = |r: &PluginRequest| {
        handle(r)
            .headers
            .iter()
            .any(|(k, v)| k == "cache-control" && v.contains("immutable"))
    };
    assert!(cached(&req));
    req.path = "/bundle.js".into();
    assert!(cached(&req));
    req.path = "/public-config".into();
    assert!(!cached(&req));
}

#[test]
fn new_reviews_can_be_written_alongside_a_full_legacy_document() {
    feed_fixture();
    let key = "movie:24";
    let old = json!({key:{(DELETED):{"content":"x".repeat(512*1024-100)}}});
    store_doc(LEGACY_REVIEWS, &old).unwrap();
    let path = "/reviews/movie/24";
    parse(handle(&as_account(post(
        path,
        json!({"content":"hello","rating":4}),
    ))));
    let all = all_reviews().unwrap();
    assert_eq!(all[key][ACCOUNT]["content"], "hello");
    assert!(all[key][DELETED]["content"].is_string());
    assert_eq!(state_doc(LEGACY_REVIEWS, Value::Null).unwrap(), old);
    let mut del = as_account(user(path));
    del.method = "DELETE".into();
    parse(handle(&del));
    assert!(all_reviews().unwrap()[key][ACCOUNT].is_null());
}

#[test]
fn browse_cache_does_not_authorize_writes_or_cross_accounts() {
    let client = Seerr {
        base: "http://seerr:5055",
        key: "seerr-secret",
    };
    assert_eq!(client.browse_link(ACCOUNT).unwrap().unwrap().0, 42);
    store_doc("test:unlinked", &json!(true)).unwrap();
    assert!(client.linked(ACCOUNT).unwrap().is_none());
    assert!(client.browse_link(DELETED).unwrap().is_none());
    assert_eq!(client.browse_link(ACCOUNT).unwrap(), Some((42, None)));
}

#[test]
fn bad_actor_does_not_stop_history_or_guard() {
    feed_fixture();
    configure(
        json!({"ActivityFeedEnabled":true,"ActivityFeedPlaybackHistory":true,"ActivityFeedShowWatched":true,"SpoilerBlurEnabled":true}),
    );
    store_doc("test:actors",&json!([{"Id":"broken","Policy":{"IsDisabled":false}},{"Id":ACCOUNT,"Policy":{"IsDisabled":false,"IsAdministrator":true}}])).unwrap();
    let activity = refresh_activity().unwrap();
    assert_eq!(activity["usersFailed"], 1);
    assert_eq!(activity["updated"], 1);
    let report = guard_run(false, false).unwrap();
    assert_eq!(report["UsersFailed"], 1);
    assert_eq!(report["UsersAffected"], 1);
}

#[test]
fn failed_mdb_lookup_spends_the_last_available_call() {
    feed_fixture();
    configure(
        json!({"MdblistApiKey":"test","MdblistRatingsEnabled":true,"MdblistRatingsFetchEnabled":true}),
    );
    store_doc("test:quota", &json!(401)).unwrap();
    store_doc("test:mdb-page",&json!({"Items":[{"Type":"Movie","ProviderIds":{"Tmdb":"43"}},{"Type":"Movie","ProviderIds":{"Tmdb":"42"}}],"TotalRecordCount":2})).unwrap();
    let result = refresh_mdb().unwrap();
    assert_eq!(result["next"], 1);
    assert_eq!(result["fetched"], 0);
    assert_eq!(result["errors"].as_array().unwrap().len(), 1);
    host::set_state("test:mdb-page", None).unwrap();
    assert_eq!(refresh_mdb().unwrap()["fetched"], 1);
}
