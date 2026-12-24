// The browser supplies an unsaved key only to the admin test. Runtime requests
// always use the stored secret and an explicitly supported TMDB v3 endpoint.
fn tmdb_fetch(path: &str, key: &str) -> Result<Value, u16> {
    let mut url = format!("https://api.themoviedb.org/3/{path}");
    let mut headers = vec![("Accept".into(), "application/json".into())];
    let key = key.trim();
    if key.is_empty() || key.len() > 4096 {
        return Err(400);
    }
    if key.len() == 32 && key.bytes().all(|c| c.is_ascii_hexdigit()) {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str("api_key=");
        url.push_str(key);
    } else {
        let token = key.strip_prefix("Bearer ").unwrap_or(key);
        if token.split('.').count() != 3
            || !token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err(401);
        }
        headers.push(("Authorization".into(), format!("Bearer {token}")));
    }
    let reply = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
        method: "GET".into(),
        url,
        headers,
        body: None,
    })
    .map_err(|_| 502u16)?;
    match reply.status {
        200 => serde_json::from_slice(&reply.body).map_err(|_| 502),
        401 | 403 => Err(401),
        404 | 429 => Err(reply.status),
        _ => Err(502),
    }
}

fn tmdb_request(req: &PluginRequest, route: &str) -> PluginResponse {
    if route == "validate" {
        if !req.is_admin {
            return error(403);
        }
        let candidate = match req.method.as_str() {
            "POST" => {
                if !req.headers.iter().any(|(k, v)| {
                    k.eq_ignore_ascii_case("content-type")
                        && v.split(';').next() == Some("application/json")
                }) {
                    return error(415);
                }
                let bytes = req.body.as_deref().unwrap_or_default();
                if bytes.len() > 8192 {
                    return error(413);
                }
                let Ok(data) = serde_json::from_slice::<Value>(bytes) else {
                    return error(400);
                };
                data["apiKey"].as_str().unwrap_or_default().to_owned()
            }
            // Older cached clients send GET. Test only the stored key here.
            "GET" => compat::config(&host::get_config())["TMDB_API_KEY"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            _ => return error(405),
        };
        return match tmdb_fetch("configuration", &candidate) {
            Ok(v) if v["images"].is_object() => json_response(json!({"ok":true})),
            Err(code @ (400 | 401 | 429)) => error(code),
            _ => error(502),
        };
    }
    if req.method != "GET" {
        return error(405);
    }
    let parts: Vec<_> = route.split('/').collect();
    let number = |s: &str| !s.is_empty() && s.len() <= 10 && s.bytes().all(|c| c.is_ascii_digit());
    let mut genres = false;
    let mut path: String = match parts.as_slice() {
        ["genres", kind @ ("movie" | "tv")] => {
            genres = true;
            format!("genre/{kind}/list")
        }
        ["movie" | "tv", id, "watch", "providers"] if number(id) => route.into(),
        ["tv", id, "season", season, "watch", "providers"] if number(id) && number(season) => {
            route.into()
        }
        ["movie" | "tv", id]
        | ["movie" | "tv", id, "alternative_titles" | "translations" | "external_ids" | "credits" | "videos"]
        | ["tv", id, "content_ratings"]
        | ["movie", id, "release_dates"]
            if number(id) =>
        {
            route.into()
        }
        ["tv", id, "season", season] if number(id) && number(season) => route.into(),
        ["tv", id, "season", season, "episode", ep]
            if number(id) && number(season) && number(ep) =>
        {
            route.into()
        }
        ["movie" | "tv", id, "reviews"] if number(id) => {
            let page = services::param(&req.query, "page").unwrap_or("1".into());
            let lang = services::param(&req.query, "language").unwrap_or("en-US".into());
            if !language_code(&lang) || !page.parse::<u32>().is_ok_and(|n| (1..=500).contains(&n)) {
                return error(400);
            }
            format!("{route}?language={lang}&page={page}")
        }
        ["search", "company" | "person" | "keyword"] => {
            let Some(term) =
                services::param(&req.query, "query").filter(|v| !v.is_empty() && v.len() <= 256)
            else {
                return error(400);
            };
            let encoded: String = term.bytes().map(|b| format!("%{b:02X}")).collect();
            format!("{route}?query={encoded}")
        }
        _ => return error(404),
    };
    if !parts.ends_with(&["reviews"]) {
        let mut add = |key: &str, value: &str| {
            path.push(if path.contains('?') { '&' } else { '?' });
            path.push_str(key);
            path.push('=');
            path.push_str(&encode_param(value));
        };
        if let Some(lang) = services::param(&req.query, "language") {
            if !language_code(&lang) {
                return error(400);
            }
            add("language", &lang);
        }
        if parts.first() == Some(&"search") {
            if let Some(page) = services::param(&req.query, "page") {
                if !page.parse::<u32>().is_ok_and(|v| (1..=500).contains(&v)) {
                    return error(400);
                }
                add("page", &page);
            }
        }
    }
    let providers = parts.ends_with(&["watch", "providers"]);
    let mut limited = false;
    if !genres && !providers && !req.is_admin {
        let Some(user) = req.user_id.as_deref() else {
            return error(403);
        };
        match viewer_access(user) {
            Ok(ViewerAccess::Unrestricted) => {}
            Ok(ViewerAccess::RatingLimited)
                if matches!(parts.as_slice(), ["tv", _])
                    && matches!(schedule_visible(req, user, parts[1]), Ok(true)) =>
            {
                limited = true
            }
            _ => return error(403),
        }
    }
    let cfg = compat::config(&host::get_config());
    let Some(key) = cfg["TMDB_API_KEY"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    else {
        return error(503);
    };
    match cached_public("tmdb", &format!("{path}:{key}"), 900000, || {
        tmdb_fetch(&path, key)
    }) {
        Ok(mut v) if genres && v["genres"].is_array() => json_response(v["genres"].take()),
        Ok(_) if genres => error(502),
        Ok(v) if limited => json_response(schedule_projection(&v)),
        Ok(v) => json_response(v),
        Err(status) => error(status),
    }
}

// Delegate the rating decision to Ferrofin's user-scoped /Items query.
// Bind the returned library series to the requested provider id.
fn schedule_visible(req: &PluginRequest, user: &str, tmdb: &str) -> Result<bool, u16> {
    let id = item_id(&services::param(&req.query, "scheduleItem").ok_or(403u16)?)?;
    let uid = item_id(user)?;
    let path=format!("Items?UserId={uid}&Recursive=true&Ids={id}&IncludeItemTypes=Series&Fields=ProviderIds&Limit=1");
    let result: Value =
        serde_json::from_slice(&local_request(&path, &saved_key()?, None)?).map_err(|_| 502u16)?;
    let row = &result["Items"][0];
    Ok(row["Type"] == "Series"
        && row["Id"]
            .as_str()
            .is_some_and(|s| compat::same_user(s, &id))
        && row["ProviderIds"]["Tmdb"] == tmdb
        && row["OfficialRating"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty()))
}

// Do not include plots, images, cast, or titles from external metadata.
fn schedule_projection(show: &Value) -> Value {
    let episode = |ep: &Value| {
        json!({"air_date":ep["air_date"],"season_number":ep["season_number"],
        "episode_number":ep["episode_number"],"episode_type":ep["episode_type"]})
    };
    let seasons:Vec<_>=show["seasons"].as_array().into_iter().flatten().map(|s|json!({
        "air_date":s["air_date"],"season_number":s["season_number"],"episode_count":s["episode_count"]
    })).collect();
    json!({"id":show["id"],"status":show["status"],"seasons":seasons,
        "last_episode_to_air":episode(&show["last_episode_to_air"]),
        "next_episode_to_air":episode(&show["next_episode_to_air"])})
}
