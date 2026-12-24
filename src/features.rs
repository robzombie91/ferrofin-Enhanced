include!("metadata.rs");
include!("auto_requests.rs");
include!("watched_requests.rs");
include!("events.rs");
include!("tag_cache.rs");
include!("leaving.rs");
include!("jobs.rs");
include!("extras.rs");
include!("search.rs");
include!("providers.rs");
include!("maintenance.rs");
include!("personal.rs");
include!("arr.rs");
include!("seerr.rs");
include!("server_api.rs");
include!("quality.rs");
include!("catchup.rs");

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn item_id(raw: &str) -> Result<String, u16> {
    let id = raw.replace('-', "").to_ascii_lowercase();
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(id)
    } else {
        Err(400)
    }
}
fn request_json(req: &PluginRequest, max: usize) -> Result<Value, u16> {
    if !req.headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("content-type")
            && v.split(';')
                .next()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(415);
    }
    let bytes = req.body.as_deref().unwrap_or_default();
    if bytes.len() > max {
        return Err(413);
    }
    serde_json::from_slice(bytes).map_err(|_| 400)
}
fn state_doc(key: &str, initial: Value) -> Result<Value, u16> {
    host::get_state(key).map_or(Ok(initial), |b| serde_json::from_slice(&b).map_err(|_| 500))
}
const PERSONAL_DOCUMENT_LIMIT: usize = 256 * 1024;
const PERSONAL_TOTAL_LIMIT: usize = 1024 * 1024;

// Count the actual documents so older installs need no quota migration and
// failed writes cannot leave a separate usage counter out of sync.
fn check_personal_size(key: &str, size: usize) -> Result<(), u16> {
    let Some(user) = key
        .strip_prefix("je:")
        .and_then(|s| s.split_once(':').map(|p| p.0))
        .or_else(|| key.strip_prefix("fe:guard:"))
    else {
        return Ok(());
    };
    if host::get_state(key).is_some_and(|old| old.len() > size) {
        return Ok(());
    }
    if size > PERSONAL_DOCUMENT_LIMIT {
        return Err(413);
    }
    let mut aliases = std::collections::BTreeSet::from([user.to_owned()]);
    if let Ok(id) = item_id(user) {
        aliases.insert(format!(
            "{}-{}-{}-{}-{}",
            &id[..8],
            &id[8..12],
            &id[12..16],
            &id[16..20],
            &id[20..]
        ));
        aliases.insert(id);
    }
    let mut total = size;
    for uid in aliases {
        let names = compat::DOCS.iter().map(|(_, file)| *file).chain([
            "ddd-triggers.json",
            "media-tags/presets",
            "discovery-filter-profiles",
        ]);
        for other in names
            .map(|name| format!("je:{uid}:{name}"))
            .chain([format!("fe:guard:{uid}")])
        {
            if other != key {
                total += host::get_state(&other).map_or(0, |v| v.len());
                if total > PERSONAL_TOTAL_LIMIT {
                    return Err(413);
                }
            }
        }
    }
    Ok(())
}

fn store_doc(key: &str, value: &Value) -> Result<(), u16> {
    let data = serde_json::to_vec(value).unwrap();
    check_personal_size(key, data.len())?;
    if data.len() > 512 * 1024 {
        return Err(413);
    }
    host::set_state(key, Some(&data)).map_err(|_| 507)
}
// Full state imports and interactive edits share the same viewer-scoped store.
fn guard_document(req: &PluginRequest, user: &str) -> Result<Value, u16> {
    let (key, mut state) = guard_doc(user)?;
    if req.method == "GET" {
        return Ok(state);
    }
    if req.method != "POST" {
        return Err(405);
    }
    let body = request_json(req, 512 * 1024)?;
    let fields = body.as_object().ok_or(400u16)?;
    for (group, list) in fields {
        if !matches!(
            group.as_str(),
            "Series" | "Movies" | "Collections" | "OptOut" | "Prefs" | "PendingTmdb"
        ) {
            return Err(400);
        }
        let entries = list.as_object().ok_or(400u16)?;
        if entries.len() > 1000 {
            return Err(413);
        }
        let mut clean = json!({});
        for (raw, entry) in entries {
            let id = match group.as_str() {
                "Prefs" if valid_id(raw) && (entry.is_boolean() || entry.is_null()) => raw.clone(),
                "Prefs" => return Err(400),
                "PendingTmdb" => {
                    let (ty, n) = raw.split_once(':').ok_or(400u16)?;
                    if !matches!(ty, "movie" | "tv") || !n.parse::<u32>().is_ok_and(|n| n > 0) {
                        return Err(400);
                    }
                    raw.clone()
                }
                _ => item_id(raw)?,
            };
            if clean.get(&id).is_some() {
                return Err(409);
            }
            clean[id] = entry.clone();
        }
        state[group] = clean;
    }
    store_doc(&key, &state)?;
    Ok(json!({"success":true}))
}
fn spoilers(req: &PluginRequest, user: &str, path: &str) -> Result<Value, u16> {
    if path.starts_with("apply-existing") || path.starts_with("health") {
        return guard_ops(req, user, path);
    }
    let (key, mut data) = guard_doc(user)?;
    let method = req.method.as_str();
    match (method, path) {
        ("GET", "series") => {
            data.as_object_mut().unwrap().remove("OptOut");
            return Ok(data);
        }
        ("GET", "user-prefs") => return Ok(data["Prefs"].clone()),
        ("POST", "user-prefs") => {
            let prefs = request_json(req, 8192)?;
            for (name, v) in prefs.as_object().ok_or(400u16)? {
                if !name.starts_with(|c: char| c.is_ascii_uppercase())
                    || !valid_id(name)
                    || !(v.is_boolean() || v.is_null())
                {
                    return Err(400);
                }
            }
            data["Prefs"] = prefs;
            store_doc(&key, &data)?;
            return Ok(json!({"prefs":data["Prefs"]}));
        }
        _ => {}
    }
    let parts = path.split('/').collect::<Vec<_>>();
    let (kind, id) = match parts.as_slice() {
        ["series", id] => ("Series", item_id(id)?),
        ["movies", id] => ("Movies", item_id(id)?),
        ["collections", id] => ("Collections", item_id(id)?),
        ["pending", t @ ("movie" | "tv"), id] if id.parse::<u32>().is_ok_and(|n| n > 0) => {
            ("PendingTmdb", format!("{t}:{id}"))
        }
        _ => return Err(404),
    };
    let response = match method {
        "POST" => {
            if let Some(map) = data.get_mut("OptOut").and_then(Value::as_object_mut) {
                map.remove(&id);
            }
            data[kind][&id] = json!({});
            if kind == "PendingTmdb" {
                json!({"promoted":"pending"})
            } else {
                json!({"success":true})
            }
        }
        "DELETE" => {
            if data[kind]
                .as_object_mut()
                .ok_or(500u16)?
                .remove(&id)
                .is_some()
                && matches!(kind, "Series" | "Movies")
            {
                data["OptOut"][&id] = json!(true);
            }
            json!({"success":true,"removedFrom":kind})
        }
        _ => return Err(405),
    };
    store_doc(&key, &data)?;
    Ok(response)
}

fn updates(req: &PluginRequest, user: &str) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    let version = env!("CARGO_PKG_VERSION");
    let key = format!("fe:seen:{user}");
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/whats-new") => {
            let mut settings = json!({});
            let seen = state_doc(&key, Value::Null)?;
            if seen.is_null() {
                for id in [
                    "feServerKey",
                    "activeStreamsEnabled",
                    "spoilerBlurEnabled",
                    "catchUpEnabled",
                ] {
                    settings[id] = json!("0.4.0");
                }
            }
            if seen != version {
                for id in [
                    "tagCacheServerMode",
                    "ReclaimerrEnabled",
                    "LeavingSoonMaintainerrEnabled",
                    "maintenanceScheduleEnabled",
                ] {
                    settings[id] = json!(version);
                }
            }
            Ok(json!({"pluginVersion":version,"newSettings":settings}))
        }
        ("POST", "/whats-new/dismiss") => {
            store_doc(&key, &json!(version))?;
            Ok(json!({"ok":true}))
        }
        _ => Err(405),
    }
}

include!("activity.rs");

fn feature_request(req: &PluginRequest, user: &str) -> Option<PluginResponse> {
    let result = match req.path.as_str() {
        "/audio-language-tags" => audio_names(req),
        "/activity" => activity_feed(req, user),
        p if p.starts_with("/tag-cache/") => {
            tag_cache(req, user, p.trim_start_matches("/tag-cache/"))
        }
        p if p.starts_with("/native-poster-tags/preview/") => {
            return Some(
                poster_preview(
                    req,
                    user,
                    p.trim_start_matches("/native-poster-tags/preview/"),
                )
                .unwrap_or_else(error),
            )
        }
        p if p.starts_with("/maintainerr/")
            || p.starts_with("/reclaimerr/")
            || p.starts_with("/leaving-soon/")
            || p.starts_with("/admin/leaving-soon") =>
        {
            cleanup_route(req, user)
        }
        p if p.starts_with("/awards/") => awards(req),
        "/jellyseerr/sync-watchlist" => {
            if !req.is_admin {
                Err(403)
            } else if req.method != "POST" {
                Err(405)
            } else {
                sync_watchlist()
            }
        }
        "/proxy/avatar" => return Some(avatar(req).unwrap_or_else(error)),
        p if p.starts_with("/jellyseerr/") && p != "/jellyseerr/validate" => {
            seerr_request(req, user, &p[12..])
        }
        "/arr/series-slug" | "/arr/queue" | "/arr/history" | "/arr/calendar" => arr_feed(req),
        p if p.starts_with("/reviews/") => reviews(req, user, &p[9..]),
        p if p.starts_with("/continue-watching/hide/") => home_hide(
            req,
            user,
            p.trim_start_matches("/continue-watching/hide/"),
            "continuewatching",
        ),
        p if p.starts_with("/next-up/hide/") => {
            home_hide(req, user, p.trim_start_matches("/next-up/hide/"), "nextup")
        }
        "/status-tags/trending" | "/translate" | "/translate/languages" | "/anilist/reviews" => {
            provider_request(req, user)
        }
        p if p.starts_with("/mdblist-ratings/") || p.starts_with("/ddd/") => {
            provider_request(req, user)
        }
        "/watch-providers" => providers(req),
        "/admin/media-tags/export" | "/admin/media-tags/preview" => admin_tags(req),
        "/MaintenanceMode/Status" | "/MaintenanceMode/Enable" | "/MaintenanceMode/Disable" => {
            maintenance(req)
        }
        "/MaintenanceMode/Broadcast" => stream_request(req, user),
        p if p == "/arr/requests" || p.starts_with("/arr/requests/") => {
            if req.is_admin {
                seerr_request(req, user, "requests")
            } else {
                Err(403)
            }
        }
        "/usage/fields" | "/usage/track" => usage(req),
        "/usage/preview" if req.method == "POST" => usage(req),
        "/arr/identify-url" => identify_instance(req),
        "/arr/links" => arr_links(req),
        p if p.starts_with("/arr/search/") => arr_search(req, user, &p[12..]),
        p if p == "/arr/progress" || p.starts_with("/arr/progress/") => arr_progress(req),
        "/admin/ferrofin-key" => api_credentials(req),
        "/active-streams/sessions" | "/active-streams/broadcast" | "/MaintenanceMode/Users" => {
            stream_request(req, user)
        }
        "/whats-new" | "/whats-new/dismiss" => updates(req, user),
        p if p.starts_with("/spoiler-blur/") => spoilers(req, user, &p[14..]),
        p if p.starts_with("/catchup/") => catchup(req, user),
        p if p.starts_with("/admin/hidden-content") => hidden_admin(req),
        _ => return None,
    };
    Some(result.map_or_else(error, json_response))
}

fn admin_tags(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    let current = compat::config(&host::get_config());
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/admin/media-tags/export") => {
            let mut doc = portable::export(&current);
            doc["kind"] = json!("je-media-tags-admin");
            Ok(doc)
        }
        ("POST", "/admin/media-tags/preview") => {
            let mut doc = request_json(req, 512 * 1024)?;
            let kind = doc["kind"].clone();
            if kind == "je-media-tags-admin" {
                doc["kind"] = json!("je-media-tags-user")
            }
            let mut result = portable::preview(&doc, &current).map_err(|_| 400u16)?;
            result["kind"] = kind;
            Ok(result)
        }
        _ => Err(405),
    }
}

fn providers(req: &PluginRequest) -> Result<Value, u16> {
    if req.method != "GET" {
        return Err(405);
    }
    let cfg = compat::config(&host::get_config());
    let key = cfg["TMDB_API_KEY"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(503u16)?;
    let region = services::param(&req.query, "region")
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()))
        .ok_or(400u16)?
        .to_ascii_uppercase();
    let mut results = json!({});
    let items = services::param(&req.query, "items").ok_or(400u16)?;
    for raw in items.split(',').take(5) {
        let (kind, id) = raw.split_once(':').ok_or(400u16)?;
        if !matches!(kind, "movie" | "tv") || id.parse::<u32>().is_err() {
            return Err(400);
        }
        if results.get(raw).is_some() {
            continue;
        }
        if let Ok(v) = tmdb_fetch(&format!("{kind}/{id}/watch/providers"), key) {
            results[raw] = v["results"][&region]["flatrate"]
                .as_array()
                .map_or_else(|| json!([]), |v| json!(v));
        }
    }
    Ok(json!({"results":results}))
}

// Usage is local to this installation. No external reporting endpoint.
fn usage(req: &PluginRequest) -> Result<Value, u16> {
    const COUNTERS: &str = "fe:usage";
    let cfg = compat::config(&host::get_config());
    let mut counts = state_doc(COUNTERS, json!({}))?;
    if req.path == "/usage/track" {
        if req.method != "POST" {
            return Err(405);
        }
        if cfg["AnalyticsEnabled"] != true || cfg["AnalyticsShareUsageCounts"] != true {
            return Err(403);
        }
        let body = request_json(req, 512)?;
        let key = body["key"]
            .as_str()
            .filter(|s| {
                matches!(
                    *s,
                    "seerr.request_submitted" | "continue_watching.auto_removed"
                )
            })
            .ok_or(400u16)?;
        counts[key] = json!(counts[key].as_u64().unwrap_or_default().saturating_add(1));
        store_doc(COUNTERS, &counts)?;
        return Ok(json!({"ok":true}));
    }
    if !req.is_admin {
        return Err(403);
    }
    let flags: Vec<_> = cfg
        .as_object()
        .unwrap()
        .iter()
        .filter(|(name, value)| name.ends_with("Enabled") && value.is_boolean())
        .map(|(k, _)| k)
        .collect();
    if req.path == "/usage/fields" && req.method == "GET" {
        return Ok(json!(flags));
    }
    if req.method != "POST" {
        return Err(405);
    }
    let options = request_json(req, 4096)?;
    let mut payload = json!({"version":env!("CARGO_PKG_VERSION"),"localOnly":true});
    if options["shareFeatureFlags"] == true {
        for field in flags {
            payload["featureFlags"][field] = cfg[field].clone()
        }
    }
    if options["shareUsageCounts"] == true {
        payload["usageCounts"] = counts
    }
    if options["shareDataSizes"] == true {
        let total: usize = (0..REVIEW_BUCKETS)
            .map(|i| host::get_state(&format!("fe:reviews:{i}")).map_or(0, |b| b.len()))
            .sum();
        payload["dataBytes"][LEGACY_REVIEWS] =
            json!(total + host::get_state(LEGACY_REVIEWS).map_or(0, |b| b.len()));
        payload["dataBytes"]["fe:catchup"] =
            json!(host::get_state("fe:catchup").map_or(0, |b| b.len()));
    }
    Ok(json!({"Payload":payload}))
}
