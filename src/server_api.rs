// Only server-selected routes on the local Ferrofin instance may receive this key.
const SERVER_KEY: &str = "fe:server-key";

fn saved_key() -> Result<String, u16> {
    host::get_state(SERVER_KEY)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or(503)
}

fn local_request(path: &str, key: &str, body: Option<Value>) -> Result<Vec<u8>, u16> {
    local_call(if body.is_some() { "POST" } else { "GET" }, path, key, body)
}

fn local_call(method: &str, path: &str, key: &str, body: Option<Value>) -> Result<Vec<u8>, u16> {
    if key.is_empty()
        || key.len() > 256
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
    {
        return Err(400);
    }
    let result = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
        method: method.into(),
        url: format!("http://127.0.0.1:8096/{path}"),
        headers: vec![
            (
                "Authorization".into(),
                format!("MediaBrowser Token=\"{key}\""),
            ),
            ("Content-Type".into(), "application/json".into()),
        ],
        body: body.map(|v| serde_json::to_vec(&v).unwrap()),
    })
    .map_err(|_| 502u16)?;
    match result.status {
        200..=299 => Ok(result.body),
        401 | 403 => Err(403),
        404 => Err(404),
        _ => Err(502),
    }
}

fn local_list(path: &str, key: &str) -> Result<Vec<Value>, u16> {
    serde_json::from_slice(&local_request(path, key, None)?).map_err(|_| 502)
}

fn api_credentials(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    match req.method.as_str() {
        "GET" => return Ok(json!({"configured":host::get_state(SERVER_KEY).is_some()})),
        "DELETE" => {
            if host::get_state(POLICY_LOG).is_some() {
                return Err(409);
            }
            host::set_state(SERVER_KEY, None).map_err(|_| 507u16)?;
            return Ok(json!({"configured":false}));
        }
        "POST" => {}
        _ => return Err(405),
    }
    let data = request_json(req, 2048)?;
    let key = match data["key"].as_str() {
        Some("") | None => saved_key()?,
        Some(k) => k.to_owned(),
    };
    local_list("Sessions", &key)?;
    if data["save"] == true {
        host::set_state(SERVER_KEY, Some(key.as_bytes())).map_err(|_| 507u16)?;
    }
    Ok(json!({"ok":true,"configured":host::get_state(SERVER_KEY).is_some()}))
}

fn streams_allowed(config: &Value, user: &str, admin: bool) -> bool {
    admin
        || (config["ActiveStreamsEnabled"] == true
            && (config["ActiveStreamsAllUsers"] == true
                || config["TrustedUsers"]
                    .as_str()
                    .unwrap_or_default()
                    .split([',', '\n', '\r'])
                    .any(|id| compat::same_user(user, id.trim()))))
}

fn stream_request(req: &PluginRequest, user: &str) -> Result<Value, u16> {
    if !req.is_admin
        && (req.path != "/active-streams/sessions"
            || !streams_allowed(&compat::config(&host::get_config()), user, false))
    {
        return Err(403);
    }
    let key = saved_key()?;
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/MaintenanceMode/Users") => {
            let users = local_list("Users", &key)?;
            Ok(Value::Array(
                users
                    .iter()
                    .filter(|u| u["Policy"]["IsAdministrator"] == false)
                    .map(|u| json!({"id":u["Id"],"username":u["Name"]}))
                    .collect(),
            ))
        }
        ("GET", "/active-streams/sessions") => {
            let mut sessions = local_list("Sessions", &key)?;
            sessions.retain(|s| s["NowPlayingItem"].is_object());
            if !req.is_admin {
                for session in &mut sessions {
                    *session = json!({"UserName":session["UserName"],"Client":session["Client"],
                    "NowPlayingItem":{"Name":"Playing"},"PlayState":{"IsPaused":session["PlayState"]["IsPaused"]}});
                }
            }
            Ok(Value::Array(sessions))
        }
        ("POST", "/active-streams/broadcast" | "/MaintenanceMode/Broadcast") => {
            let data = request_json(req, 8192)?;
            let text = data["text"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 2000)
                .ok_or(400u16)?;
            let header = data["header"].as_str().unwrap_or("Ferrofin");
            if header.len() > 200 {
                return Err(400);
            }
            let msg = json!({"Header":header,"Text":text,"TimeoutMs":data["timeoutMs"].as_u64().unwrap_or(10000).clamp(1000,120000)});
            let sessions = local_list("Sessions", &key)?;
            let mut sent = 0;
            let mut skipped = 0;
            let mut errors = vec![];
            for s in sessions {
                let Some(id) = s["Id"].as_str().filter(|id| valid_id(id)) else {
                    skipped += 1;
                    continue;
                };
                if !s["NowPlayingItem"].is_object() {
                    skipped += 1;
                    continue;
                }
                if let Err(code) =
                    local_request(&format!("Sessions/{id}/Message"), &key, Some(msg.clone()))
                {
                    errors.push(code);
                    skipped += 1;
                } else {
                    sent += 1
                }
            }
            Ok(json!({"sent":sent,"skipped":skipped,"errors":errors}))
        }
        _ => Err(405),
    }
}

fn hidden_key(raw: &str) -> Result<String, u16> {
    let id = item_id(raw)?;
    let dashed = format!(
        "{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..]
    );
    let compact = format!("je:{id}:hidden-content.json");
    if host::get_state(&compact).is_some() {
        Ok(compact)
    } else {
        Ok(format!("je:{dashed}:hidden-content.json"))
    }
}
fn hidden_admin(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin || compat::config(&host::get_config())["HiddenContentAdmin"] != true {
        return Err(403);
    }
    if req.path == "/admin/hidden-content-users" {
        if req.method != "GET" {
            return Err(405);
        }
        let mut users = vec![];
        for u in local_list("Users", &saved_key()?)? {
            let id = item_id(u["Id"].as_str().ok_or(502u16)?)?;
            let doc = state_doc(&hidden_key(&id)?, json!({}))?;
            users.push(json!({"userId":id,"userName":u["Name"],"count":doc["Items"].as_object().map_or(0,|m|m.len())}));
        }
        return Ok(json!({"users":users}));
    }
    let path = req
        .path
        .strip_prefix("/admin/hidden-content/")
        .ok_or(404u16)?;
    let (target, op) = path.split_once('/').unwrap_or((path, ""));
    let key = hidden_key(target)?;
    let mut doc = state_doc(&key, json!({"Items":{},"Settings":{}}))?;
    if req.method == "GET" && op.is_empty() {
        doc.as_object_mut().ok_or(409u16)?.remove("__feRevision");
        return Ok(json!({"hiddenContent":doc}));
    }
    if req.method != "POST" || !matches!(op, "hide" | "unhide") {
        return Err(405);
    }
    let payload = request_json(req, 65536)?;
    let mut added = 0;
    let items = doc["Items"].as_object_mut().ok_or(409u16)?;
    for entry in payload.as_array().ok_or(400u16)? {
        if op == "unhide" {
            items.remove(entry.as_str().ok_or(400u16)?);
            continue;
        }
        let id = match entry["itemId"].as_str() {
            Some(raw) if !raw.is_empty() => item_id(raw)?,
            _ => format!(
                "tmdb-{}",
                entry["tmdbId"]
                    .as_str()
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or(400u16)?
            ),
        };
        if !items.contains_key(&id) {
            let mut record = json!({});
            for field in [
                "itemId",
                "name",
                "type",
                "tmdbId",
                "posterPath",
                "seriesId",
                "seriesName",
                "seasonNumber",
                "episodeNumber",
                "hideScope",
                "hiddenAt",
            ] {
                let value = &entry[field];
                if value.is_array() || value.is_object() {
                    return Err(400);
                }
                record[format!("{}{}", field[..1].to_uppercase(), &field[1..])] = value.clone();
            }
            items.insert(id, record);
            added += 1;
        }
    }
    store_doc(&key, &doc)?;
    Ok(json!({"added":added}))
}

// Do not substitute a privileged key for parental or library restrictions.
fn unrestricted_viewer(user: &str) -> Result<bool, u16> {
    Ok(matches!(viewer_access(user)?, ViewerAccess::Unrestricted))
}

enum ViewerAccess {
    Unrestricted,
    RatingLimited,
    Restricted,
}

fn viewer_access(user: &str) -> Result<ViewerAccess, u16> {
    let id = item_id(user)?;
    let profile: Value =
        serde_json::from_slice(&local_request(&format!("Users/{id}"), &saved_key()?, None)?)
            .map_err(|_| 502u16)?;
    let p = &profile["Policy"];
    let base_access = profile["Id"]
        .as_str()
        .is_some_and(|s| compat::same_user(&id, s))
        && p["IsDisabled"] == false
        && p["EnableAllFolders"] == true
        && p["MaxParentalSubRating"].is_null()
        && (p["BlockedMediaFolders"].is_null()
            || p["BlockedMediaFolders"]
                .as_array()
                .is_some_and(Vec::is_empty))
        && ["BlockedTags", "AllowedTags", "BlockUnratedItems"]
            .iter()
            .all(|k| p[k].as_array().is_some_and(Vec::is_empty));
    // Ferrofin 1.6.1 omits optional limits when they are None.
    Ok(match (base_access, &p["MaxParentalRating"]) {
        (true, Value::Null) => ViewerAccess::Unrestricted,
        (true, n) if n.as_u64().is_some() => ViewerAccess::RatingLimited,
        _ => ViewerAccess::Restricted,
    })
}
