use serde_json::{json, Value};

fn binary(mime: &str, body: Vec<u8>) -> PluginResponse {
    let mut reply = response(200, body);
    reply.headers[0].1 = mime.into();
    reply
}
fn static_asset(req: &PluginRequest, mime: &str, body: Vec<u8>) -> PluginResponse {
    let mut reply = binary(mime, body);
    let policy = if services::param(&req.query, "v").as_deref() == Some(env!("CARGO_PKG_VERSION")) {
        "private, max-age=31536000, immutable"
    } else {
        "private, max-age=3600"
    };
    reply
        .headers
        .retain(|(name, _)| !name.eq_ignore_ascii_case("cache-control"));
    reply.headers.push(("cache-control".into(), policy.into()));
    reply
}
fn json_response(value: Value) -> PluginResponse {
    response(200, serde_json::to_vec(&value).unwrap())
}

const POLICY: &str = "je:settings-policy";

fn policy() -> Result<Value, u16> {
    host::get_state(POLICY).map_or(Ok(json!({})), |bytes| {
        serde_json::from_slice(&bytes).map_err(|_| 500)
    })
}

fn hidden_defaults(cfg: &Value, selection: Option<&[Value]>) -> Value {
    let defaults: Value = serde_json::from_str(include_str!("../defaults.json")).unwrap();
    let mut out = json!({});
    for (field, default) in defaults.as_object().unwrap() {
        if let Some(key) = field.strip_prefix("HiddenContentDefault") {
            if selection.is_none_or(|list| list.iter().any(|v| v == field)) {
                out[key] = json!(cfg[field].as_bool().unwrap_or(default == true));
            }
        }
    }
    out
}

fn apply_defaults(req: &PluginRequest) -> PluginResponse {
    if !req.is_admin {
        return error(403);
    }
    if req.method != "POST" {
        return error(405);
    }
    let Ok(mut policy) = policy() else {
        return error(500);
    };
    let cfg = compat::config(&host::get_config());
    let body: Value =
        serde_json::from_slice(req.body.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
    let selection = body["properties"].as_array().map(Vec::as_slice);
    if req.path == "/apply-user-settings" && selection.is_none() {
        return error(400);
    }
    let values = compat::user_defaults(&cfg, selection);
    let hidden = hidden_defaults(&cfg, selection);
    let applied = values.as_object().unwrap().len() + hidden.as_object().unwrap().len();
    let names: Value = serde_json::from_str(include_str!("../user-fields.json")).unwrap();
    let unsupported: Vec<_> = selection
        .unwrap_or_default()
        .iter()
        .filter(|k| {
            k.as_str().is_some_and(|name| {
                names.get(name).is_none()
                    && !name
                        .strip_prefix("HiddenContentDefault")
                        .is_some_and(|k| hidden.get(k).is_some())
            })
        })
        .collect();
    compat::advance(&mut policy, values);
    if hidden != json!({}) {
        compat::advance(&mut policy["hidden"], hidden);
    }
    if host::set_state(POLICY, Some(&serde_json::to_vec(&policy).unwrap())).is_err() {
        return error(507);
    }
    json_response(json!({"applied":applied,"unsupported":unsupported}))
}

fn read_document(user: &str, file: &str, admin: bool) -> Result<Value, u16> {
    let key = format!("je:{user}:{file}");
    let stored = host::get_state(&key);
    let mut data = if let Some(bytes) = &stored {
        serde_json::from_slice(bytes).map_err(|_| 500u16)?
    } else {
        let old = host::get_state(&format!("profile:{user}"))
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        compat::seed(file, &old)
    };
    if file == "hidden-content.json" {
        if !data.is_object() || (!data["Settings"].is_null() && !data["Settings"].is_object()) {
            return Err(409);
        }
        let p = policy()?;
        let rev = p["hidden"]["rev"].as_u64().unwrap_or_default();
        let seen = data["__feRevision"].as_u64().unwrap_or_default();
        let mut settings = hidden_defaults(&compat::config(&host::get_config()), None);
        if let Some(current) = data["Settings"].as_object() {
            settings.as_object_mut().unwrap().extend(current.clone());
        }
        if stored.is_some() {
            compat::reconcile(&mut settings, &p["hidden"], seen);
        }
        if stored.is_some() && (data["Settings"] != settings || seen < rev) {
            data["Settings"] = settings.clone();
            data["__feRevision"] = json!(rev);
            let _ = store_doc(&key, &data);
        }
        if stored.is_none() {
            data["Settings"] = settings;
        }
        data.as_object_mut().unwrap().remove("__feRevision");
    }
    if file == "settings.json" {
        let policy = policy()?;
        let rev = policy["rev"].as_u64().unwrap_or_default();
        let seen = data["__feRevision"].as_u64().unwrap_or_default();
        if stored.is_none() {
            let mut initial = compat::user_defaults(&compat::config(&host::get_config()), None);
            initial
                .as_object_mut()
                .unwrap()
                .extend(data.as_object().unwrap().clone());
            // Applied fields take precedence over imported 0.2 preferences.
            if data.as_object().is_some_and(|fields| !fields.is_empty()) {
                compat::reconcile(&mut initial, &policy, seen);
            }
            data = initial;
        } else {
            compat::reconcile(&mut data, &policy, seen);
        }
        if stored.is_none() || seen < rev {
            data["__feRevision"] = json!(rev);
            // Retry on the next read if storage is full.
            let _ = store_doc(&key, &data);
        }
        data.as_object_mut().ok_or(500u16)?.remove("__feRevision");
        data["IsAdmin"] = json!(admin);
    }
    Ok(data)
}

fn user_document(req: &PluginRequest, user: &str, rest: &str) -> PluginResponse {
    let Some((target, file)) = rest.split_once('/') else {
        return error(404);
    };
    if !compat::same_user(user, target) {
        return error(403);
    }
    if file.starts_with("media-tags/") || file.starts_with("discovery-filter-profiles") {
        return portable_request(req, user, file);
    }
    if let Some(id) = file.strip_prefix("bookmark.json/") {
        return bookmark_edit(req, user, id).map_or_else(error, json_response);
    }
    if file == "spoilerblur.json" {
        return guard_document(req, user).map_or_else(error, json_response);
    }
    if !compat::valid_doc(file) {
        return error(404);
    }
    match req.method.as_str() {
        "GET" => match read_document(user, file, req.is_admin) {
            Ok(data) => json_response(data),
            Err(code) => error(code),
        },
        "POST" => {
            if !req.headers.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("content-type")
                    && v.split(';').next() == Some("application/json")
            }) {
                return error(415);
            }
            if req
                .body
                .as_ref()
                .is_some_and(|b| b.len() > PERSONAL_DOCUMENT_LIMIT)
            {
                return error(413);
            }
            let Some(mut data) = compat::sanitize(file, req.body.as_deref().unwrap_or_default())
            else {
                return error(400);
            };
            if matches!(file, "settings.json" | "hidden-content.json") {
                // Only a successful read can acknowledge a pending policy.
                let stored = host::get_state(&format!("je:{user}:{file}"))
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                let initial = if file == "hidden-content.json" && stored.is_none() {
                    match policy() {
                        Ok(p) => p["hidden"]["rev"].as_u64().unwrap_or_default(),
                        Err(code) => return error(code),
                    }
                } else {
                    0
                };
                data["__feRevision"] = json!(stored
                    .and_then(|v| v["__feRevision"].as_u64())
                    .unwrap_or(initial));
            }
            if let Err(code) = store_doc(&format!("je:{user}:{file}"), &data) {
                return error(code);
            }
            json_response(json!({"success":true}))
        }
        _ => error(405),
    }
}

include!("features.rs");

fn handle(req: &PluginRequest) -> PluginResponse {
    let path = req.path.as_str();
    if matches!(
        path,
        "/BrandingStatus"
            | "/BrandingImage"
            | "/UploadBrandingImage"
            | "/DeleteBrandingImage"
            | "/ElsewhereBrandingIcon"
    ) {
        return branding_request(req);
    }
    if req.path == "/quality-tag-images"
        || req.path.starts_with("/quality-tag-images/")
        || req.path.starts_with("/quality-tag-image/")
    {
        return quality_request(req).unwrap_or_else(error);
    }
    if let Some(file) = path.strip_prefix("/logo/w92/") {
        return logo(req, file).unwrap_or_else(error);
    }
    let version = env!("CARGO_PKG_VERSION");
    if req.method == "GET" {
        if let Some((mime, data)) = resources::asset(path) {
            return static_asset(req, mime, data.to_vec());
        }
        match path {
            "/cache-key" | "/version" => return binary("text/plain", version.as_bytes().to_vec()),
            "/bundle.js.map" => {
                return resources::source_map(&req.query)
                    .map_or_else(|| error(400), |bytes| response(200, bytes))
            }
            "/bundle.js" => {
                return resources::bundle(&req.query).map_or_else(
                    || error(400),
                    |body| static_asset(req, "application/javascript", body),
                )
            }
            "/public-config" => {
                return json_response(viewer_config(req, &compat::config(&host::get_config())))
            }
            _ => {}
        }
    }
    if !req.is_authenticated {
        return error(401);
    }
    let Some(user) = req.user_id.as_deref().filter(|s| !s.is_empty()) else {
        return error(403);
    };
    if req.method == "GET" && path.ends_with("Page") {
        if let Some((_, html, _)) =
            resources::pages().find(|(name, _, _)| Some(*name) == path.strip_prefix('/'))
        {
            return binary("text/html; charset=utf-8", html.to_vec());
        }
    }
    if let Some(reply) = feature_request(req, user) {
        return reply;
    }
    if let Some(route) = path.strip_prefix("/tmdb/") {
        return tmdb_request(req, route);
    }
    if matches!(path, "/apply-user-settings" | "/reset-all-users-settings") {
        return apply_defaults(req);
    }
    if let Some(rest) = path.strip_prefix("/user-settings/") {
        return user_document(req, user, rest);
    }
    if req.method != "GET" {
        return error(501);
    }
    match path {
        "/bootstrap" => {
            let config = compat::config(&host::get_config());
            let mut docs = json!({});
            for (key, file) in compat::DOCS {
                match read_document(user, file, req.is_admin) {
                    Ok(data) => docs[key] = data,
                    Err(code) => return error(code),
                }
            }
            let scripts: Value =
                serde_json::from_slice(resources::required("/js/component-scripts.json")).unwrap();
            let groups: Value =
                serde_json::from_slice(resources::required("/js/component-groups.json")).unwrap();
            json_response(
                json!({"Version":version,"UserId":user,"ActiveStreamsAllowed":streams_allowed(&config,user,req.is_admin),"PublicConfig":viewer_config(req,&config),
                "PrivateConfig":services::private(&config,req.is_admin),"HasPluginPages":false,"HasCustomTabs":false,"UserSettings":docs,
                "ComponentScripts":scripts,"ComponentGroups":groups["groups"]}),
            )
        }
        "/tag-styles/catalog" => {
            binary("application/json", resources::required("@styles").to_vec())
        }
        "/tag-styles" => json_response(styles::web(
            &compat::config(&host::get_config()),
            &req.query,
        )),
        "/private-config" => json_response(services::private(
            &compat::config(&host::get_config()),
            req.is_admin,
        )),
        "/arr/series-slugs"
        | "/arr/movie-instances"
        | "/arr/validate/sonarr"
        | "/arr/validate/radarr"
        | "/jellyseerr/validate" => service_request(req),

        "/usage/preview" => json_response(json!({"enabled":false})),
        "/host-compat" => json_response(json!({"pluginVersion":version,"host":"Ferrofin"})),
        _ => error(404),
    }
}

fn upstream_get(base: &str, key: &str, suffix: &str) -> Result<Value, u16> {
    let url = services::base(base).ok_or(400u16)?;
    if key.is_empty() || !key.bytes().all(|c| c.is_ascii_graphic()) {
        return Err(400);
    }
    let res = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
        method: "GET".into(),
        url: format!("{url}{suffix}"),
        headers: vec![
            ("X-Api-Key".into(), key.into()),
            ("Accept".into(), "application/json".into()),
        ],
        body: None,
    })
    .map_err(|_| 502u16)?;
    if !(200..300).contains(&res.status) {
        return Err(res.status);
    }
    serde_json::from_slice(&res.body).map_err(|_| 502)
}
fn service_request(req: &PluginRequest) -> PluginResponse {
    if !req.is_admin {
        return error(403);
    }
    let path = req.path.as_str();
    if path.ends_with("series-slugs") || path.ends_with("movie-instances") {
        let (name, param) = if path.ends_with("series-slugs") {
            ("Sonarr", "tvdbId")
        } else {
            ("Radarr", "tmdbId")
        };
        let Some(id) = services::param(&req.query, param)
            .and_then(|n| n.parse::<u64>().ok())
            .filter(|n| *n > 0)
        else {
            return error(400);
        };
        return json_response(services::matches(
            &compat::config(&host::get_config()),
            name,
            id,
            upstream_get,
        ));
    }
    let Some(url) = services::param(&req.query, "url") else {
        return error(400);
    };
    let Some((_, key)) = req
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("X-Arr-ApiKey"))
    else {
        return error(400);
    };
    let endpoint = if path == "/jellyseerr/validate" {
        "/api/v1/user?take=1"
    } else {
        "/api/v3/system/status"
    };
    match upstream_get(&url, key, endpoint) {
        Ok(data) if data.is_object() || data.is_array() => json_response(json!({"ok":true})),
        Err(401 | 403) => error(401),
        Err(400) => error(400),
        _ => error(502),
    }
}

fn portable_request(req: &PluginRequest, user: &str, file: &str) -> PluginResponse {
    let bytes = req.body.as_deref().unwrap_or_default();
    if bytes.len()
        > if file.ends_with("/import") {
            1024 * 1024
        } else {
            65536
        }
    {
        return error(413);
    }
    let body = if req.method == "POST" {
        if !req.headers.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("content-type")
                && v.split(';').next() == Some("application/json")
        }) {
            return error(415);
        }
        let Ok(doc) = serde_json::from_slice::<Value>(bytes) else {
            return error(400);
        };
        doc
    } else {
        Value::Null
    };
    if matches!(file, "media-tags/export" | "media-tags/preview") {
        let Ok(current) = read_document(user, "settings.json", req.is_admin) else {
            return error(500);
        };
        return match (file, req.method.as_str()) {
            ("media-tags/export", "GET") => json_response(portable::export(&current)),
            ("media-tags/preview", "POST") => portable::preview(&body, &current).map_or_else(
                |reason| response(400, json!({"error":reason}).to_string().into_bytes()),
                json_response,
            ),
            _ => error(405),
        };
    }
    let profiles = file.starts_with("discovery-filter-profiles");
    let name = if profiles {
        "discovery-filter-profiles"
    } else {
        "media-tags/presets"
    };
    let id = if name == file {
        None
    } else if let Some(id) = file.strip_prefix(&format!("{name}/")) {
        Some(id)
    } else {
        return error(404);
    };
    let key = format!("je:{user}:{name}");
    let Ok(mut data) = serde_json::from_slice(host::get_state(&key).as_deref().unwrap_or(b"{}"))
    else {
        return error(500);
    };
    if id == Some("import") {
        if req.method != "POST" {
            return error(405);
        }
        let result = match portable::import(&mut data, profiles, &body) {
            Ok(result) => result,
            Err("conflict") => return error(409),
            Err(reason) => return response(400, json!({"error":reason}).to_string().into_bytes()),
        };
        if body["apply"] == true {
            if let Err(code) = store_doc(&key, &data) {
                return error(code);
            }
        }
        return json_response(result);
    }
    let mut result = match portable::edit(&mut data, profiles, &req.method, id, &body) {
        Ok(result) => result,
        Err(reason) => return response(400, json!({"error":reason}).to_string().into_bytes()),
    };
    if req.method == "GET" && !profiles {
        if let Some(offered) = compat::config(&host::get_config())["TagOfferedPresets"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok())
        {
            result["offered"] = json!(offered
                .into_iter()
                .filter(|v| v["kind"] == "je-media-tags-preset")
                .take(20)
                .collect::<Vec<_>>());
        }
    }
    if req.method != "GET" {
        if let Err(code) = store_doc(&key, &data) {
            return error(code);
        }
    }
    json_response(result)
}

fn branding_request(req: &PluginRequest) -> PluginResponse {
    let path = req.path.as_str();
    if path == "/BrandingStatus" && req.method == "GET" {
        let mut data = json!({});
        for name in branding::SLOTS {
            data[name] = json!(host::get_state(&format!("brand:{name}")).is_some());
        }
        return json_response(data);
    }
    let name = if path == "/ElsewhereBrandingIcon" {
        "elsewhere-icon.png".into()
    } else {
        services::param(&req.query, "fileName").unwrap_or_default()
    };
    if !branding::SLOTS.contains(&name.as_str()) {
        return error(400);
    }
    let key = format!("brand:{name}");
    if matches!(path, "/BrandingImage" | "/ElsewhereBrandingIcon") && req.method == "GET" {
        let Some(bytes) = host::get_state(&key) else {
            return error(404);
        };
        return match branding::mime(&bytes) {
            Some(mime) => binary(mime, bytes),
            None => error(415),
        };
    }
    if !req.is_authenticated || !req.is_admin {
        return error(403);
    }
    if req.method != "POST" {
        return error(405);
    }
    let body = match path {
        "/UploadBrandingImage" => {
            let bytes = req.body.as_deref().unwrap_or_default();
            if branding::mime(bytes).is_none() {
                return response(
                    415,
                    br#"{"error":"Use PNG, JPEG, GIF, WebP or ICO."}"#.to_vec(),
                );
            }
            Some(bytes)
        }
        "/DeleteBrandingImage" => None,
        _ => return error(405),
    };
    if host::set_state(&key, body).is_err() {
        return error(507);
    }
    json_response(json!({"success":true}))
}

include!("tmdb.rs");
