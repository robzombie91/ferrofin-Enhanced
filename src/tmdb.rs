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
    let path = match parts.as_slice() {
        ["genres", kind @ ("movie" | "tv")] => {
            genres = true;
            format!("genre/{kind}/list")
        }
        ["movie" | "tv", id, "watch", "providers"] if number(id) => route.into(),
        ["tv", id, "season", season, "watch", "providers"] if number(id) && number(season) => {
            route.into()
        }
        // Ferrofin does not expose the original parental-rating evaluator.
        // Keep title-bearing results restricted to administrators.
        _ if !req.is_admin => return error(403),
        ["movie" | "tv", id] | ["movie", id, "release_dates"] if number(id) => route.into(),
        ["tv", id, "season", season] if number(id) && number(season) => route.into(),
        ["tv", id, "season", season, "episode", ep]
            if number(id) && number(season) && number(ep) =>
        {
            route.into()
        }
        ["movie" | "tv", id, "reviews"] if number(id) => {
            let page = services::param(&req.query, "page")
                .filter(|n| number(n))
                .unwrap_or("1".into());
            format!("{route}?language=en-US&page={page}")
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
    let cfg = compat::config(&host::get_config());
    let Some(key) = cfg["TMDB_API_KEY"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    else {
        return error(503);
    };
    match tmdb_fetch(&path, key) {
        Ok(mut v) if genres && v["genres"].is_array() => json_response(v["genres"].take()),
        Ok(_) if genres => error(502),
        Ok(v) => json_response(v),
        Err(status) => error(status),
    }
}
