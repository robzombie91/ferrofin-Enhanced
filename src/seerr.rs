// Route allowlist. Never forward an arbitrary URL, caller identity or request headers.
struct Seerr<'a> {
    base: &'a str,
    key: &'a str,
}
impl Seerr<'_> {
    fn send(&self, route: &str, account: Option<u64>, body: Option<Value>) -> Result<Value, u16> {
        self.call(
            if body.is_some() { "POST" } else { "GET" },
            route,
            account,
            body,
        )
    }
    fn call(
        &self,
        method: &str,
        route: &str,
        account: Option<u64>,
        body: Option<Value>,
    ) -> Result<Value, u16> {
        let mut headers = vec![
            ("X-Api-Key".into(), self.key.into()),
            ("Content-Type".into(), "application/json".into()),
        ];
        if let Some(id) = account {
            headers.push(("X-Api-User".into(), id.to_string()))
        }
        let response = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
            method: method.into(),
            url: format!("{}/api/v1/{route}", self.base),
            headers,
            body: body.map(|b| serde_json::to_vec(&b).unwrap()),
        })
        .map_err(|_| 502u16)?;
        match response.status {
            204 => Ok(json!({"success":true})),
            200..=299 => serde_json::from_slice(&response.body).map_err(|_| 502),
            400..=499 => Err(response.status),
            _ => Err(502),
        }
    }
    // Seerr can cap take below the requested value. Advance by the number
    // actually received and refuse shifting or repeated pages for identity reads.
    fn complete_list(&self, account: Option<u64>, requests: bool) -> Result<Value, u16> {
        let mut rows = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut total = None;
        for _ in 0..100 {
            let skip = rows.len();
            let route = if requests {
                format!("request?take=500&skip={skip}&sort=added&filter=all")
            } else if skip == 0 {
                "user?take=1000".into()
            } else {
                format!("user?take=1000&skip={skip}")
            };
            let mut page = self.send(&route, account, None)?;
            let count = page["pageInfo"]["results"].as_u64().ok_or(502u16)?;
            if count > 20000 {
                return Err(413);
            }
            if total.replace(count).is_some_and(|old| old != count) {
                return Err(502);
            }
            for row in page["results"].as_array_mut().ok_or(502u16)?.drain(..) {
                let id = row["id"].as_u64().filter(|n| *n > 0).ok_or(502u16)?;
                if !seen.insert(id) {
                    return Err(502);
                }
                rows.push(row);
            }
            if rows.len() as u64 == count {
                page["results"] = Value::Array(rows);
                return Ok(page);
            }
            if rows.len() == skip || rows.len() as u64 > count {
                return Err(502);
            }
        }
        Err(413)
    }
    // Only cache the numeric link for catalog browsing. Never reuse a
    // permissions snapshot for management, account data or mutations.
    fn browse_link(&self, user: &str) -> Result<Option<(u64, Option<u64>)>, u16> {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (self.base, self.key, user).hash(&mut hash);
        let digest = hash.finish();
        let slot = format!("fe:seerr-link:{}", digest % 32);
        let now = now_ms();
        if let Ok(entry) = state_doc(&slot, Value::Null) {
            if entry["digest"] == digest
                && entry["user"] == user
                && entry["expires"].as_u64().is_some_and(|t| t > now)
            {
                if let Some(id) = entry["id"].as_u64().filter(|id| *id > 0) {
                    return Ok(Some((id, None)));
                }
            }
        }
        let link = self.linked(user)?;
        if let Some((id, _)) = link {
            let _ = store_doc(
                &slot,
                &json!({"digest":digest,"user":user,"id":id,"expires":now+15000}),
            );
        }
        Ok(link)
    }
    fn linked(&self, user: &str) -> Result<Option<(u64, Option<u64>)>, u16> {
        let list = self.complete_list(None, false)?;
        let mut matches = list["results"]
            .as_array()
            .ok_or(502u16)?
            .iter()
            .filter(|u| {
                u["jellyfinUserId"]
                    .as_str()
                    .is_some_and(|s| compat::same_user(user, s))
            });
        let first = matches
            .next()
            .and_then(|row| Some((row["id"].as_u64()?, row["permissions"].as_u64())));
        if matches.next().is_some() {
            return Err(409);
        }
        Ok(first)
    }
}

fn encode_param(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn seerr_read(route: &str, query: &str, uid: u64, admin: bool) -> Result<String, u16> {
    let number = |s: &str| !s.is_empty() && s.len() <= 10 && s.bytes().all(|c| c.is_ascii_digit());
    let parts = route.split('/').collect::<Vec<_>>();
    let mut params = vec![];
    let mut keys = vec!["page", "language"];
    let path = match parts.as_slice() {
        ["search"] => {
            keys.push("query");
            route.to_string()
        }
        ["movie" | "tv" | "collection" | "person", id] if number(id) => route.to_string(),
        ["tv", id, "season", n] if number(id) && number(n) => route.to_string(),
        ["movie" | "tv", id, "similar" | "recommendations"]
        | ["movie", id, "ratingscombined"]
        | ["tv", id, "ratings"]
        | ["person", id, "combined_credits"]
            if number(id) =>
        {
            route.to_string()
        }
        ["filters", "languages"] => "languages".into(),
        ["filters", "certifications", kind @ ("movie" | "tv")] => format!("certifications/{kind}"),
        ["filters", "watchproviders", kind @ ("movie" | "tv")] => {
            let region = services::param(query, "watchRegion")
                .or_else(|| services::param(query, "region"))
                .unwrap_or_else(|| "US".into());
            params.push(format!("watchRegion={}", encode_param(&region)));
            format!(
                "watchproviders/{}",
                if *kind == "movie" { "movies" } else { "tv" }
            )
        }
        ["discover", "movies" | "tv" | "trending"]
        | ["discover", "movies" | "tv", "upcoming"]
        | ["discover", "genreslider", "movie" | "tv"] => route.to_string(),
        ["discover", kind @ ("tv" | "movies"), attr @ ("genre" | "network" | "studio" | "keyword"), id]
            if number(id) =>
        {
            let filter = if *attr == "keyword" { "keywords" } else { attr };
            params.push(format!("{filter}={id}"));
            format!("discover/{kind}")
        }
        ["watchlist"] => "discover/watchlist".into(),
        ["quota"] => format!("user/{uid}/quota"),
        ["issue" | "request"] if admin => {
            keys.extend(["take", "skip", "filter", "sort", "mediaId"]);
            route.into()
        }
        ["issue", id] if admin && number(id) => route.into(),
        ["sonarr" | "radarr"] if admin => format!("service/{route}"),
        ["sonarr" | "radarr", id] | ["sonarr", "lookup", id] if admin && number(id) => {
            format!("service/{route}")
        }
        ["overrideRule"] if admin => route.into(),
        _ => return Err(404),
    };
    if path.starts_with("discover/") {
        keys.extend([
            "sortBy",
            "primaryReleaseDateGte",
            "primaryReleaseDateLte",
            "firstAirDateGte",
            "firstAirDateLte",
            "genre",
            "studio",
            "network",
            "excludeGenre",
            "excludeKeywords",
            "watchMonetizationTypes",
            "originalLanguage",
            "voteAverageGte",
            "voteAverageLte",
            "voteCountGte",
            "voteCountLte",
            "watchRegion",
            "watchProviders",
            "keywords",
            "withRuntimeGte",
            "withRuntimeLte",
            "certification",
            "certificationCountry",
            "year",
        ]);
    }
    for k in keys {
        if params.iter().any(|p| p.starts_with(&format!("{k}="))) {
            continue;
        }
        if let Some(value) = services::param(query, k) {
            if value.len() > 512 {
                return Err(400);
            }
            if matches!(k, "page" | "take" | "skip") && !number(&value) {
                return Err(400);
            }
            params.push(format!("{k}={}", encode_param(&value)));
        }
    }
    Ok(if params.is_empty() {
        path
    } else {
        format!("{path}?{}", params.join("&"))
    })
}

fn seerr_request(req: &PluginRequest, user: &str, route: &str) -> Result<Value, u16> {
    if route == "import-self" {
        if req.method != "POST" {
            return Err(405);
        }
        request_json(req, 1024)?;
        return auto_import_seerr(Some(user));
    }
    if route == "trigger-recently-added-scan" {
        if !req.is_admin {
            return Err(403);
        }
        if req.method != "POST" {
            return Err(405);
        }
        let url = services::param(&req.query, "url").ok_or(400u16)?;
        let base = services::base(&url).ok_or(400u16)?;
        let key = req
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("X-Arr-ApiKey"))
            .map(|(_, v)| v.trim())
            .filter(|s| !s.is_empty() && s.len() <= 512 && s.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or(400u16)?;
        let answer = Seerr { base, key }.send(
            "settings/jobs/jellyfin-recently-added-scan/run",
            None,
            Some(json!({})),
        )?;
        if !answer.is_object() || answer["success"] == false || !answer["error"].is_null() {
            return Err(502);
        }
        return Ok(json!({"ok":true}));
    }
    let config = compat::config(&host::get_config());
    let status = req.method == "GET" && matches!(route, "status" | "user-status");
    let base = config["JellyseerrUrls"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .and_then(services::base);
    let key = config["JellyseerrApiKey"]
        .as_str()
        .unwrap_or_default()
        .trim();
    if config["JellyseerrEnabled"] != true || base.is_none() || key.is_empty() {
        return if status {
            Ok(json!({"active":false,"userFound":false,"reason":"disabled"}))
        } else {
            Err(503)
        };
    }
    let client = Seerr {
        base: base.unwrap(),
        key,
    };
    if matches!(route, "permission-audit" | "import-users") {
        return seerr_accounts(req, &client, &config, route);
    }
    if status && route == "status" {
        return Ok(json!({"active":client.send("status",None,None).is_ok()}));
    }
    let blocked = config["JellyseerrImportBlockedUsers"]
        .as_str()
        .unwrap_or_default()
        .split([',', '\r', '\n'])
        .any(|s| compat::same_user(user, s.trim()));
    if blocked || (!req.is_admin && !unrestricted_viewer(user)?) {
        return if status {
            Ok(json!({"active":true,"userFound":false,"reason":"blocked"}))
        } else {
            Err(403)
        };
    }
    let browse = req.method == "GET"
        && !req.is_admin
        && !req.path.starts_with("/arr/")
        && (route == "search" || route.starts_with("discover/"));
    let link = if browse {
        client.browse_link(user)?
    } else {
        client.linked(user)?
    };
    let Some((uid, permissions)) = link else {
        return if status {
            Ok(json!({"active":true,"userFound":false,"reason":"unlinked"}))
        } else {
            Err(403)
        };
    };
    if req.path.starts_with("/arr/requests") {
        if permissions.is_some_and(|p| p & (2 | 16) == 0) {
            return Err(403);
        }
        return request_management(req, &client, uid);
    }
    // Permission bits follow the pinned JellyseerrPermission enum.
    let has = |mask: u64| permissions.is_some_and(|p| p & (2 | mask) != 0);
    let advanced = (req.is_admin && permissions.is_none()) || has(16 | 8192);
    let assign = req.is_admin && has(8) && has(16);
    let manage_issues = (req.is_admin && permissions.is_none()) || has(1048576);
    let view_issues = manage_issues || has(2097152);
    if status {
        let approve=permissions.map(|_|json!({"movie":has(16|128|256),"tv":has(16|128|512),"movie4k":has(16|32768|65536),"tv4k":has(16|32768|131072)}));
        return Ok(
            json!({"active":true,"userFound":true,"jellyseerrUserId":uid.to_string(),"reason":"linked","canRequestAdvanced":advanced,"canSetRequestUser":assign,"autoApprove":approve}),
        );
    }
    if req.method == "GET" {
        if req.is_admin && route == "user" {
            let list = client.complete_list(Some(uid), false)?;
            return Ok(
                json!({"results":list["results"].as_array().ok_or(502u16)?.iter().map(|u|json!({"id":u["id"],"displayName":u["displayName"],"username":u["username"]})).collect::<Vec<_>>()}),
            );
        }
        if req.is_admin && matches!(route, "settings/sonarr" | "settings/radarr") {
            let mut servers = client.send(route, Some(uid), None)?;
            redact_seerr(&mut servers, true);
            return Ok(servers);
        }
        if route == "streaming-region" {
            for (path, source, who) in [
                (format!("user/{uid}/settings/main"), "user", Some(uid)),
                ("settings/main".to_string(), "global", None),
            ] {
                if let Ok(data) = client.send(&path, who, None) {
                    if let Some(region) = data["streamingRegion"].as_str().filter(|s| s.len() == 2)
                    {
                        return Ok(json!({"region":region,"source":source}));
                    }
                }
            }
            return Ok(json!({"region":null,"source":"none"}));
        }
        if route == "movie-collections" {
            let ids = services::param(&req.query, "ids").ok_or(400u16)?;
            let mut results = json!({});
            for raw in ids.split(',').take(5) {
                let id = raw.parse::<u32>().map_err(|_| 400u16)?;
                if let Ok(data) = client.send(&format!("movie/{id}"), Some(uid), None) {
                    results[raw] = data["collection"].clone();
                }
            }
            return Ok(json!({"results":results}));
        }
        if route == "settings/partial-requests" {
            let settings = client.send("settings/main", None, None)?;
            return Ok(
                json!({"partialRequestsEnabled":settings["partialRequestsEnabled"]==true,"enableSpecialEpisodes":settings["enableSpecialEpisodes"]==true}),
            );
        }
        let issue_read = view_issues && (route == "issue" || route.starts_with("issue/"));
        let target = seerr_read(
            route,
            &req.query,
            uid,
            if route == "issue" || route.starts_with("issue/") {
                issue_read
            } else {
                req.is_admin
            },
        )?;
        let mut result = client.send(&target, Some(uid), None)?;
        redact_seerr(&mut result, req.is_admin);
        return Ok(result);
    }
    if req.method != "POST" {
        return Err(405);
    }
    let mut body = request_json(req, 32768)?;
    let fields = body.as_object_mut().ok_or(400u16)?;
    let parts = route.split('/').collect::<Vec<_>>();
    let target = match parts.as_slice() {
        ["request"] | ["request", "tv", _, "seasons"] => {
            fields.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "mediaId" | "mediaType" | "seasons" | "tvdbId" | "is4k"
                ) || (assign && k == "userId")
                    || (advanced
                        && matches!(
                            k.as_str(),
                            "serverId" | "profileId" | "rootFolder" | "tags" | "languageProfileId"
                        ))
            });
            let id = body["mediaId"].as_u64().filter(|n| *n > 0).ok_or(400u16)?;
            let kind = body["mediaType"].as_str().ok_or(400u16)?;
            if !matches!(kind, "tv" | "movie")
                || (parts.len() == 4 && (kind != "tv" || parts[2] != id.to_string()))
            {
                return Err(400);
            }
            if body.get("is4k").is_some_and(|v| !v.is_boolean()) {
                return Err(400);
            }
            if body["is4k"] == true
                && permissions.is_some()
                && !has(1024 | if kind == "tv" { 4096 } else { 2048 })
            {
                return Err(403);
            }
            if let Some(seasons) = body.get("seasons") {
                if kind != "tv"
                    || (seasons != "all"
                        && !seasons.as_array().is_some_and(|a| {
                            !a.is_empty()
                                && a.len() <= 500
                                && a.iter().all(|v| v.as_u64().is_some_and(|n| n <= 9999))
                        }))
                {
                    return Err(400);
                }
            }
            if permissions.is_some() && !has(32 | if kind == "tv" { 524288 } else { 262144 }) {
                return Err(403);
            }
            if let Some(target) = body.get("userId") {
                let target = target.as_u64().filter(|id| *id > 0).ok_or(400u16)?;
                let accounts = client.complete_list(Some(uid), false)?;
                if !accounts["results"]
                    .as_array()
                    .ok_or(502u16)?
                    .iter()
                    .any(|account| account["id"] == target)
                {
                    return Err(409);
                }
            }
            if body["is4k"] == true
                && config[if kind == "tv" {
                    "JellyseerrEnable4KTvRequests"
                } else {
                    "JellyseerrEnable4KRequests"
                }] != true
            {
                return Err(403);
            }
            "request".to_owned()
        }
        ["watchlist"] if config["AddRequestedMediaToWatchlist"] == true => {
            fields.retain(|k, _| matches!(k.as_str(), "tmdbId" | "mediaType"));
            route.into()
        }
        ["issue"] if config["JellyseerrShowReportButton"] == true => {
            if !req.is_admin && permissions.is_some() && !has(1048576 | 4194304) {
                return Err(403);
            }
            fields.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "mediaId" | "issueType" | "problemSeason" | "problemEpisode" | "message"
                )
            });
            route.into()
        }
        ["issue", id, "comment"] if manage_issues && id.parse::<u32>().is_ok() => {
            fields.retain(|k, _| k == "message");
            route.into()
        }
        ["issue", id, "status"] if manage_issues && id.parse::<u32>().is_ok() => {
            let status = body["status"]
                .as_str()
                .filter(|s| matches!(*s, "open" | "resolved"))
                .ok_or(400u16)?;
            let path = format!("issue/{id}/{status}");
            body = json!({});
            path
        }
        _ => return Err(403),
    };
    let pending = if target == "request"
        && body.get("userId").is_none_or(|v| v == uid)
        && config["SpoilerBlurEnabled"] == true
        && config["SpoilerAutoEnableOnSeerrRequest"] == true
        && config[if body["mediaType"] == "movie" {
            "SpoilerAutoEnableMovies"
        } else {
            "SpoilerAutoEnableSeries"
        }] == true
    {
        Some(format!(
            "{}:{}",
            body["mediaType"].as_str().ok_or(400u16)?,
            body["mediaId"]
        ))
    } else {
        None
    };
    let mut result = client.send(&target, Some(uid), Some(body))?;
    // A successful remote request must never be retried because local state is full.
    if let Some(tmdb) = pending.filter(|_| result["id"].as_u64().is_some_and(|n| n > 0)) {
        if let Ok((key, mut doc)) = guard_doc(user) {
            doc["PendingTmdb"][tmdb] = json!({});
            let _ = store_doc(&key, &doc);
        }
    }
    redact_seerr(&mut result, req.is_admin);
    Ok(result)
}
fn redact_seerr(v: &mut Value, admin: bool) {
    match v {
        Value::Object(m) => {
            m.retain(|k, _| {
                !matches!(
                    k.to_ascii_lowercase().as_str(),
                    "apikey" | "password" | "token" | "accesstoken" | "email" | "pushsubscription"
                ) && (admin
                    || !matches!(
                        k.as_str(),
                        "requestedBy"
                            | "modifiedBy"
                            | "createdBy"
                            | "user"
                            | "users"
                            | "downloadStatus"
                            | "downloadStatus4k"
                    ))
            });
            for item in m.values_mut() {
                redact_seerr(item, admin)
            }
        }
        Value::Array(a) => {
            for item in a {
                redact_seerr(item, admin)
            }
        }
        _ => {}
    }
}

fn request_management(req: &PluginRequest, client: &Seerr, uid: u64) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    let path = req.path.strip_prefix("/arr/requests").ok_or(404u16)?;
    let get = |route: &str| client.send(route, Some(uid), None);
    if req.method == "GET" && path == "/pending-count" {
        let counts = get("request/count")?;
        return Ok(json!({"count":counts["pending"],"canApprove":true}));
    }
    if req.method == "GET" && path.is_empty() {
        let numeric = |key| services::param(&req.query, key).and_then(|n| n.parse::<u32>().ok());
        let take = numeric("take").unwrap_or(20).clamp(1, 200);
        let skip = numeric("skip").unwrap_or(0);
        let filter = services::param(&req.query, "filter").unwrap_or_default();
        let mut url = format!("request?take={take}&skip={skip}");
        if !filter.is_empty() {
            url += &format!("&filter={}", encode_param(&filter))
        }
        let page = get(&url)?;
        let mut rows = vec![];
        for r in page["results"].as_array().ok_or(502u16)? {
            let media = &r["media"];
            let account = &r["requestedBy"];
            let kind = r["type"].as_str().unwrap_or("movie");
            let tmdb = media["tmdbId"].as_u64().unwrap_or(0);
            let title = media["title"]
                .as_str()
                .or(media["name"].as_str())
                .or(media["originalTitle"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{kind} #{tmdb}"));
            let status = match media["status"].as_u64() {
                Some(5) => "Available",
                Some(4) => "Partially Available",
                Some(3) => "Processing",
                _ if r["status"] == 3 => "Declined",
                _ if r["status"] == 2 => "Approved",
                _ => "Pending",
            };
            let poster = media["posterPath"]
                .as_str()
                .filter(|s| s.starts_with('/'))
                .map(|s| format!("https://image.tmdb.org/t/p/w300{s}"));
            rows.push(json!({"id":r["id"],"type":kind,"title":title,"posterUrl":poster,"tmdbId":tmdb,"tvdbId":media["tvdbId"],
                "mediaStatus":status,"requestStatus":r["status"],"requestedBy":account["displayName"].as_str().or(account["username"].as_str()).unwrap_or("Unknown"),
                "createdAt":r["createdAt"],"jellyfinMediaId":media["jellyfinMediaId"],"canRemove":true}));
        }
        return Ok(
            json!({"requests":rows,"totalPages":page["pageInfo"]["pages"],"totalResults":page["pageInfo"]["results"],"canApproveRequests":true}),
        );
    }
    let tail = path.strip_prefix('/').ok_or(404u16)?;
    let (raw, action) = tail.split_once('/').unwrap_or((tail, ""));
    let id = raw.parse::<u32>().ok().filter(|n| *n > 0).ok_or(400u16)?;
    let route = format!("request/{id}");
    match (req.method.as_str(), action) {
        ("GET", "options") | ("POST", "approve")
            if action == "options" || req.body.as_ref().is_some_and(|b| !b.is_empty()) =>
        {
            let r = get(&route)?;
            let seasons: Vec<_> = r["seasons"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["seasonNumber"].as_u64())
                .collect();
            let mut opts = json!({"serverId":r["serverId"],"profileId":r["profileId"],"rootFolder":r["rootFolder"],"languageProfileId":r["languageProfileId"],
                "userId":r["requestedBy"]["id"],"tags":r["tags"],"seasons":seasons});
            if action == "options" {
                for field in ["id", "type", "is4k", "status"] {
                    opts[field] = r[field].clone()
                }
                return Ok(opts);
            }
            let changes = request_json(req, 16384)?;
            if !changes.is_object() || r["status"] != 1 {
                return Err(409);
            }
            for field in [
                "serverId",
                "profileId",
                "rootFolder",
                "languageProfileId",
                "tags",
            ] {
                if !changes[field].is_null() {
                    opts[field] = changes[field].clone()
                }
            }
            opts["mediaType"] = r["type"].clone();
            if r["type"] != "tv" {
                opts.as_object_mut().unwrap().remove("seasons");
            }
            opts.as_object_mut().unwrap().retain(|_, v| !v.is_null());
            client.call("PUT", &route, Some(uid), Some(opts))?;
            client.call("POST", &format!("{route}/approve"), Some(uid), None)?;
        }
        ("POST", "approve" | "decline") => {
            client.call("POST", &format!("{route}/{action}"), Some(uid), None)?;
        }
        ("DELETE", "") => {
            client.call("DELETE", &route, Some(uid), None)?;
        }
        _ => return Err(405),
    }
    Ok(json!({"success":true}))
}

// Permission flags from the pinned Model/Jellyseerr/JellyseerrPermission.cs.
fn permission_issues(p: u64, cfg: &Value) -> Vec<&'static str> {
    let mut issues = vec![];
    if p & 2 != 0 {
        return issues;
    }
    let requests = p & (32 | 262144 | 524288) != 0;
    if !requests {
        issues.push("Cannot make requests");
    }
    for (name, mask, issue) in [
        (
            "JellyseerrEnable4KRequests",
            1024 | 2048,
            "Cannot request 4K movies",
        ),
        (
            "JellyseerrEnable4KTvRequests",
            1024 | 4096,
            "Cannot request 4K TV",
        ),
        (
            "DownloadsPageEnabled",
            16384 | 16,
            "Can only see own requests",
        ),
        (
            "JellyseerrShowReportButton",
            4194304 | 1048576,
            "Cannot report issues",
        ),
        (
            "JellyseerrShowIssueIndicator",
            2097152 | 1048576,
            "Cannot view issues from others",
        ),
    ] {
        if cfg[name] == true && p & mask == 0 {
            issues.push(issue);
        }
    }
    if requests && cfg["JellyseerrShowAdvanced"] == true && p & 8192 == 0 {
        issues.push("Advanced request options are hidden");
    }
    issues
}

fn seerr_accounts(
    req: &PluginRequest,
    client: &Seerr,
    cfg: &Value,
    route: &str,
) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    let import = match (req.method.as_str(), route) {
        ("POST", "import-users") => true,
        ("GET", "permission-audit") => false,
        _ => return Err(405),
    };
    let mut accounts = std::collections::BTreeMap::new();
    for record in local_list("Users", &saved_key()?)? {
        let id = item_id(record["Id"].as_str().ok_or(502u16)?)?;
        accounts.insert(id, record["Name"].clone());
    }
    if import {
        for blocked in cfg["JellyseerrImportBlockedUsers"]
            .as_str()
            .ok_or(400u16)?
            .split([',', '\r', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            accounts.remove(&item_id(blocked)?);
        }
        if accounts.is_empty() {
            return Err(400);
        }
        let now = now_ms();
        let last = state_doc("fe:seerr-import", json!(0))?
            .as_u64()
            .unwrap_or_default();
        if now.saturating_sub(last) < 30000 {
            return Err(429);
        }
        store_doc("fe:seerr-import", &json!(now))?;
        let ids = accounts.keys().collect::<Vec<_>>();
        let added = client.send(
            "user/import-from-jellyfin",
            None,
            Some(json!({"jellyfinUserIds":ids})),
        )?;
        return Ok(
            json!({"success":true,"usersImported":added.as_array().ok_or(502u16)?.len(),"totalUsers":accounts.len(),"errors":[]}),
        );
    }
    let list = client.complete_list(None, false)?;
    let rows = list["results"].as_array().ok_or(502u16)?;
    if list["pageInfo"]["results"]
        .as_u64()
        .is_some_and(|n| n > rows.len() as u64)
    {
        return Err(502);
    }
    let mut audit = vec![];
    for (id, name) in accounts {
        let linked = rows.iter().find(|r| {
            r["jellyfinUserId"]
                .as_str()
                .is_some_and(|v| compat::same_user(v, &id))
        });
        let permissions = linked.and_then(|r| r["permissions"].as_u64());
        let issues = match permissions {
            Some(p) => permission_issues(p, cfg),
            None if linked.is_some() => vec!["Seerr permissions unavailable"],
            None => vec!["Not linked to a Seerr account"],
        };
        audit.push(json!({"jellyfinUsername":name,"jellyfinUserId":id,"linked":linked.is_some(),"permissions":permissions,"issues":issues}));
    }
    Ok(Value::Array(audit))
}

// A missing link only justifies creating an account after a complete lookup.
fn import_links(client: &Seerr) -> Result<std::collections::BTreeSet<String>, u16> {
    let list = client.complete_list(None, false)?;
    let rows = list["results"].as_array().ok_or(502u16)?;
    if list["pageInfo"]["results"].as_u64() != Some(rows.len() as u64) {
        return Err(502);
    }
    let mut links = std::collections::BTreeSet::new();
    for row in rows {
        if row["jellyfinUserId"].is_null() {
            continue;
        }
        let id = item_id(row["jellyfinUserId"].as_str().ok_or(502u16)?)?;
        if !links.insert(id) || row["id"].as_u64().unwrap_or_default() == 0 {
            return Err(502);
        }
    }
    Ok(links)
}

fn auto_import_seerr(viewer: Option<&str>) -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["JellyseerrEnabled"] != true || cfg["JellyseerrAutoImportUsers"] != true {
        return Err(409);
    }
    let client = Seerr {
        base: cfg["JellyseerrUrls"]
            .as_str()
            .and_then(|s| s.lines().map(str::trim).find(|s| !s.is_empty()))
            .and_then(services::base)
            .ok_or(503u16)?,
        key: provider_key(&cfg, "JellyseerrApiKey")?,
    };
    let mut candidates = std::collections::BTreeSet::new();
    let cooldown = if let Some(user) = viewer {
        let id = item_id(user)?;
        candidates.insert(id.clone());
        format!("fe:seerr-import:{id}")
    } else {
        for row in local_list("Users", &saved_key()?)? {
            if row["Policy"]["IsDisabled"] != true {
                candidates.insert(item_id(row["Id"].as_str().ok_or(502u16)?)?);
            }
        }
        "fe:seerr-import".into()
    };
    for blocked in cfg["JellyseerrImportBlockedUsers"]
        .as_str()
        .ok_or(400u16)?
        .split([',', '\r', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        candidates.remove(&item_id(blocked)?);
    }
    if candidates.is_empty() {
        return Ok(json!({"success":true,"usersImported":0}));
    }
    let now = now_ms();
    if now.saturating_sub(state_doc(&cooldown, json!(0))?.as_u64().ok_or(500u16)?) < 30000 {
        return Err(429);
    }
    let linked = import_links(&client)?;
    let mut ids = Vec::new();
    for id in candidates.difference(&linked) {
        if unrestricted_viewer(id)? {
            ids.push(id);
        }
    }
    // An empty selection must never be interpreted as a bulk import.
    if ids.is_empty() {
        return Ok(json!({"success":true,"usersImported":0}));
    }
    store_doc(&cooldown, &json!(now))?;
    let added = client.send(
        "user/import-from-jellyfin",
        None,
        Some(json!({"jellyfinUserIds":ids})),
    )?;
    if !added.is_array() {
        return Err(502);
    }
    let confirmed = import_links(&client)?;
    if !ids.iter().all(|id| confirmed.contains(*id)) {
        return Err(502);
    }
    Ok(json!({"success":true,"usersImported":ids.len()}))
}
