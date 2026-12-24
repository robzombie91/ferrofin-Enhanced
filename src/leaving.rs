include!("reclaim.rs");

const DAY: u64 = 86_400_000;
// Parse the UTC timestamps emitted by the integrations and browser date picker.
fn utc_ms(s: &str) -> Option<u64> {
    let s = s.strip_suffix('Z').or_else(|| s.strip_suffix("+00:00"))?;
    let (base, frac) = s.split_once('.').unwrap_or((s, ""));
    if !base.is_ascii() || base.len() != 19 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parse = |i: usize, j: usize| base.get(i..j)?.parse::<u64>().ok();
    let (y, m, d, h, min, sec) = (
        parse(0, 4)?,
        parse(5, 7)?,
        parse(8, 10)?,
        parse(11, 13)?,
        parse(14, 16)?,
        parse(17, 19)?,
    );
    if !(1970..=2200).contains(&y)
        || !(1..=12).contains(&m)
        || !(1..=31).contains(&d)
        || h > 23
        || min > 59
        || sec > 59
    {
        return None;
    }
    let leap = |n: u64| {
        u64::from(n.is_multiple_of(4) && (!n.is_multiple_of(100) || n.is_multiple_of(400)))
    };
    let days = (1970..y).map(|n| 365 + leap(n)).sum::<u64>()
        + [31, 28 + leap(y), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][..m as usize - 1]
            .iter()
            .sum::<u64>()
        + d
        - 1;
    let ms = days * DAY
        + (h * 3600 + min * 60 + sec) * 1000
        + format!("{frac}000")[..3].parse::<u64>().ok()?;
    (&iso_date(ms)[..19] == base).then_some(ms)
}
fn future(v: &Value) -> Result<String, u16> {
    let now = now_ms();
    let ms = v
        .as_str()
        .and_then(utc_ms)
        .filter(|n| *n > now && *n <= now + 3650 * DAY)
        .ok_or(400u16)?;
    Ok(iso_date(ms))
}
struct Cleanup<'a> {
    base: &'a str,
    token: &'a str,
    reclaim: bool,
}
impl<'a> Cleanup<'a> {
    fn new(cfg: &'a Value) -> Result<Self, u16> {
        let reclaim = cfg["ReclaimerrEnabled"] == true;
        if !reclaim && cfg["LeavingSoonMaintainerrEnabled"] != true {
            return Err(404);
        }
        let base = cfg[if reclaim {
            "ReclaimerrUrl"
        } else {
            "LeavingSoonMaintainerrUrl"
        }]
        .as_str()
        .and_then(services::base)
        .ok_or(503u16)?;
        let token = provider_key(
            cfg,
            if reclaim {
                "ReclaimerrToken"
            } else {
                "LeavingSoonMaintainerrApiKey"
            },
        )?;
        Ok(Self {
            base,
            token,
            reclaim,
        })
    }
    fn name(&self) -> &'static str {
        if self.reclaim {
            "reclaimerr"
        } else {
            "maintainerr"
        }
    }
    fn call(&self, path: &str, body: Option<Value>) -> Result<Value, u16> {
        let mut headers = vec![("Content-Type".into(), "application/json".into())];
        if path != "openapi.json" {
            headers.push(if self.reclaim {
                ("Authorization".into(), format!("Bearer {}", self.token))
            } else {
                ("X-Api-Key".into(), self.token.into())
            });
        }
        let write = body.is_some();
        let reply = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
            method: if write { "POST" } else { "GET" }.into(),
            url: format!("{}/{path}", self.base),
            headers,
            body: body.map(|v| serde_json::to_vec(&v).unwrap()),
        })
        .map_err(|_| 502u16)?;
        match reply.status {
            200..=299 if write && reply.body.is_empty() => Ok(Value::Null),
            200..=299 => {
                let data: Value = serde_json::from_slice(&reply.body).map_err(|_| 502u16)?;
                if data["success"] == false
                    || data
                        .get("error")
                        .is_some_and(|v| !v.is_null() && v != false)
                {
                    return Err(502);
                }
                Ok(data)
            }
            400..=499 => Err(reply.status),
            _ => Err(502),
        }
    }
    fn pages(&self, path: &str) -> Result<Vec<Value>, u16> {
        let join = if path.contains('?') { '&' } else { '?' };
        let mut rows = vec![];
        for n in 1..=40 {
            let page = self.call(&format!("api/v1/{path}{join}per_page=100&page={n}"), None)?;
            rows.extend(page["items"].as_array().ok_or(502u16)?.iter().cloned());
            if page["total_pages"].as_u64().unwrap_or(n) <= n {
                return Ok(rows);
            }
        }
        Err(413)
    }
    fn members(&self) -> Result<Vec<Value>, u16> {
        let mut result = vec![];
        if self.reclaim {
            for r in self.pages("leaving-soon")? {
                let owner = match (r["source"].as_str(), r["state"].as_str()) {
                    (Some("candidate"), Some("scheduled" | "eligible" | "postponed")) => {
                        r["candidate_id"].as_i64().filter(|n| *n > 0)
                    }
                    (Some("manual" | "delete_request"), Some("scheduled" | "running")) => r
                        ["scheduled_deletion_id"]
                        .as_i64()
                        .filter(|n| *n > 0)
                        .map(|n| -n),
                    _ => None,
                };
                let Some(owner) = owner else { continue };
                let Some(at) = r["delete_at"].as_str().and_then(utc_ms) else {
                    continue;
                };
                if !matches!(
                    r["scope"].as_str(),
                    Some("series" | "season" | "movie" | "version")
                ) {
                    continue;
                }
                let mut ids = linked_ids(&r["media_server_items"], "source_item_id");
                if r["media_type"] == "movie" {
                    ids.extend(linked_ids(&r["media_server_items"], "source_media_id"));
                }
                ids.sort();
                ids.dedup();
                for id in ids {
                    result.push(json!({"id":id,"owner":owner,"deleteAt":at,"versionOnly":r["scope"]=="version","size":r["size_bytes"]}));
                }
            }
        } else {
            for c in self.collections()? {
                let owner = number(&c["id"])?;
                let delay = c["deleteAfterDays"].as_u64().filter(|d| *d <= 36500);
                for page in 1..=40 {
                    let doc = self.call(
                        &format!("api/collections/media/{owner}/content/{page}?size=500"),
                        None,
                    )?;
                    let rows = doc["items"].as_array().ok_or(502u16)?;
                    for row in rows {
                        let Some(id) = ["mediaServerId", "jellyfinId", "plexId"]
                            .iter()
                            .find_map(|k| row[*k].as_str().and_then(|s| item_id(s).ok()))
                        else {
                            continue;
                        };
                        let at = row["addDate"]
                            .as_str()
                            .and_then(utc_ms)
                            .zip(delay)
                            .map(|(t, d)| t + d * DAY);
                        result.push(json!({"id":id,"owner":owner,"name":c["title"],"deleteAt":at}));
                    }
                    if doc["totalSize"]
                        .as_u64()
                        .map_or(rows.len() < 500, |n| page * 500 >= n)
                    {
                        break;
                    }
                    if page == 40 || rows.is_empty() {
                        return Err(502);
                    }
                }
            }
        }
        result.sort_by_key(|v| v["deleteAt"].as_u64().unwrap_or(u64::MAX));
        Ok(result)
    }
    fn collections(&self) -> Result<Vec<Value>, u16> {
        let data = self.call("api/collections", None)?;
        let rows = data
            .as_array()
            .or_else(|| {
                ["data", "items", "collections", "results"]
                    .iter()
                    .find_map(|k| data[*k].as_array())
            })
            .ok_or(502u16)?;
        Ok(rows
            .iter()
            .filter(|v| {
                v["isActive"] != false
                    && (v["arrAction"].is_null()
                        || matches!(v["arrAction"].as_u64(), Some(0 | 1 | 2 | 5)))
            })
            .cloned()
            .collect())
    }
}
fn number(v: &Value) -> Result<u64, u16> {
    v.as_u64()
        .filter(|n| *n > 0 && *n <= i32::MAX as u64)
        .ok_or(400)
}
fn linked_ids(v: &Value, key: &str) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["source_service"] == "jellyfin")
        .filter_map(|r| item_id(r[key].as_str()?).ok())
        .collect()
}
fn leaving_names(cfg: &Value) -> std::collections::BTreeSet<String> {
    cfg["LeavingSoonCollections"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(20)
        .map(str::to_lowercase)
        .collect()
}

fn collection_members(
    user: &str,
    names: &std::collections::BTreeSet<String>,
) -> Result<(Vec<Value>, usize), u16> {
    let mut found = std::collections::BTreeSet::new();
    let mut members = std::collections::BTreeSet::new();
    for row in viewer_items(user, "IncludeItemTypes=BoxSet")? {
        let name = row["Name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if row["Type"] != "BoxSet" || !names.contains(&name) || !found.insert(name) {
            continue;
        }
        let id = item_id(row["Id"].as_str().ok_or(502u16)?)?;
        for child in viewer_query(user, &format!("ParentId={id}"), false)? {
            if let Some(id) = child["Id"].as_str().and_then(|v| item_id(v).ok()) {
                members.insert(id);
                if members.len() > 20000 {
                    return Err(413);
                }
            }
        }
    }
    Ok((
        members
            .into_iter()
            .map(|id| json!({"id":id,"deleteAt":null,"versionOnly":false}))
            .collect(),
        found.len(),
    ))
}

const LEAVING_CACHE: &str = "fe:leaving-members";

// Cache only provider facts. The caller's own library lookup still runs on
// every list read. Mutations and membership checks always bypass this copy.
fn leaving_snapshot(client: &Cleanup, cfg: &Value, force: bool) -> Result<Value, u16> {
    let now = now_ms();
    let period = cfg["LeavingSoonRefreshHours"]
        .as_u64()
        .unwrap_or(6)
        .clamp(1, 168)
        * 3600000;
    let source = source_id(client);
    if !force {
        let stored = state_doc(LEAVING_CACHE, Value::Null)?;
        if stored["source"] == source
            && stored["provider"] == client.name()
            && stored["items"].is_array()
            && stored["updated"]
                .as_u64()
                .is_some_and(|t| t <= now && now - t < period)
        {
            return Ok(stored);
        }
    }
    let rows = client.members()?;
    let snapshot = json!({"source":source,"provider":client.name(),"items":rows,"updated":now});
    if let Err(code) = store_doc(LEAVING_CACHE, &snapshot) {
        if force {
            return Err(code);
        }
    }
    Ok(snapshot)
}
fn refresh_leaving() -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    let client = Cleanup::new(&cfg)?;
    if client.reclaim {
        reclaim_version(&client)?;
    }
    let data = leaving_snapshot(&client, &cfg, true)?;
    Ok(json!({"items":data["items"].as_array().unwrap().len()}))
}

fn maintain_owner(client: &Cleanup, id: &str, ty: &str) -> Result<u64, u16> {
    let collections = client.collections()?;
    let rules = client.call("api/rules", None)?;
    let groups = rules
        .as_array()
        .or_else(|| {
            ["data", "items", "results"]
                .iter()
                .find_map(|k| rules[*k].as_array())
        })
        .ok_or(502u16)?;
    let manual: std::collections::BTreeSet<_> = groups
        .iter()
        .filter(|g| g["useRules"] == false)
        .filter_map(|g| {
            g["collectionId"]
                .as_u64()
                .or_else(|| g["collection"]["id"].as_u64())
        })
        .collect();
    let mut settings = std::collections::BTreeMap::new();
    let mut candidates = vec![];
    for row in collections {
        let owner = number(&row["id"])?;
        let off = manual.contains(&owner);
        settings.insert(
            owner,
            row[if ty == "movie" {
                "radarrSettingsId"
            } else {
                "sonarrSettingsId"
            }]
            .as_u64(),
        );
        if !off && row["manualCollection"] != true {
            continue;
        }
        let type_name = row["type"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let kind = match (type_name.as_str(), row["type"].as_u64()) {
            ("movie" | "movies", _) | (_, Some(1)) => "movie",
            ("show" | "shows" | "tv" | "series", _) | (_, Some(2)) => "show",
            ("season" | "seasons", _) | (_, Some(3)) => "season",
            _ => continue,
        };
        if kind != ty {
            continue;
        }
        if let Some(raw) = row["libraryId"].as_str().filter(|s| !s.is_empty()) {
            let library = item_id(raw)?;
            let path = format!("Items?Recursive=true&ParentId={library}&Ids={id}&Limit=1");
            let data: Value = serde_json::from_slice(&local_request(&path, &saved_key()?, None)?)
                .map_err(|_| 502u16)?;
            if !data["Items"]
                .as_array()
                .ok_or(502u16)?
                .iter()
                .any(|i| i["Id"].as_str().is_some_and(|s| compat::same_user(s, id)))
            {
                continue;
            }
            candidates.push((owner, off, Some(library)));
        } else if row["libraryId"].is_null() {
            candidates.push((owner, off, None));
        }
    }
    if candidates.iter().any(|c| c.2.is_some()) {
        candidates.retain(|c| c.2.is_some());
    }
    if let Some(first) = candidates.first() {
        if candidates.iter().any(|c| c.2 != first.2) {
            return Err(409);
        }
        if first.2.is_some() && candidates.iter().any(|c| c.1) {
            candidates.retain(|c| c.1);
        }
    }
    match candidates.as_slice() {
        [(owner, _, _)] => Ok(*owner),
        [(_, _, Some(_)), ..] if candidates.len() <= 8 => {
            let (service, resource, field, provider) = if ty == "movie" {
                ("Radarr", "movie", "tmdbId", "Tmdb")
            } else {
                ("Sonarr", "series", "tvdbId", "Tvdb")
            };
            let mut item = local_item(id)?;
            if ty == "season" {
                item = local_item(item["SeriesId"].as_str().ok_or(409u16)?)?;
            }
            let external = item["ProviderIds"][provider]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0)
                .ok_or(409u16)?;
            let servers = client.call(
                &format!("api/settings/{}", service.to_ascii_lowercase()),
                None,
            )?;
            let configured =
                services::instances(&compat::config(&host::get_config()), service).ok_or(409u16)?;
            let mut winner = None;
            for (owner, _, _) in candidates {
                let sid = settings[&owner].ok_or(409u16)?;
                let mut matches = servers
                    .as_array()
                    .ok_or(502u16)?
                    .iter()
                    .filter(|s| s["id"] == sid);
                let server = matches.next().ok_or(409u16)?;
                if matches.next().is_some() {
                    return Err(409);
                }
                // Probe only saved destinations using Enhanced's own credentials.
                let base = server["url"]
                    .as_str()
                    .and_then(services::base)
                    .ok_or(409u16)?;
                let mut instances = configured.iter().filter(|i| {
                    i["Enabled"] != false
                        && i["Url"].as_str().and_then(services::base) == Some(base)
                });
                let instance = instances.next().ok_or(409u16)?;
                if instances.next().is_some() {
                    return Err(409);
                }
                let data = upstream_get(
                    base,
                    provider_key(instance, "ApiKey")?,
                    &format!("/api/v3/{resource}?{field}={external}"),
                )?;
                if data
                    .as_array()
                    .ok_or(502u16)?
                    .iter()
                    .any(|v| v[field] == external)
                    && winner.replace(owner).is_some()
                {
                    return Err(409);
                }
            }
            winner.ok_or(409)
        }
        _ => Err(409),
    }
}

fn leaving_list(
    req: &PluginRequest,
    user: &str,
    cfg: &Value,
    client: Option<&Cleanup>,
    actions: bool,
    requests_supported: bool,
) -> Result<Value, u16> {
    let path = &req.path;

    let provider = client.map_or("collections", Cleanup::name);
    if req.method != "GET" {
        return Err(405);
    }
    if ["userId", "UserId"]
        .iter()
        .any(|key| services::param(&req.query, key).is_some_and(|s| !compat::same_user(user, &s)))
    {
        return Err(403);
    }
    let members = match client {
        Some(c) => leaving_snapshot(c, cfg, false)?["items"]
            .as_array_mut()
            .map(std::mem::take)
            .ok_or(502u16)?,
        None => collection_members(user, &leaving_names(cfg))?.0,
    };
    let mut items = vec![];
    let mut seen = std::collections::BTreeSet::new();
    let limit = services::param(&req.query, "limit")
        .or_else(|| services::param(&req.query, "Limit"))
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(usize::MAX);
    for chunk in members.chunks(80) {
        let ids = chunk
            .iter()
            .filter_map(|m| m["id"].as_str())
            .collect::<Vec<_>>()
            .join(",");
        let rows = viewer_items(user, &format!("Ids={ids}"))?;
        for m in chunk {
            let id = m["id"].as_str().ok_or(502u16)?;
            let Some(i) = rows
                .iter()
                .find(|i| i["Id"].as_str().is_some_and(|v| compat::same_user(v, id)))
            else {
                continue;
            };
            if !seen.insert(id)
                || cfg["LeavingSoonHideWatched"] == true && i["UserData"]["Played"] == true
            {
                continue;
            }
            if path.ends_with("/items") {
                let mut dto = json!({});
                for field in [
                    "Id",
                    "Type",
                    "Name",
                    "ProductionYear",
                    "ImageTags",
                    "UserData",
                    "SeriesName",
                    "SeriesId",
                    "ServerId",
                    "RunTimeTicks",
                    "IsFolder",
                    "MediaType",
                ] {
                    dto[field] = i[field].clone();
                }
                dto["DeleteAt"] = m["deleteAt"].clone();
                items.push(dto);
            } else {
                items.push(json!({"id":id,"name":i["Name"],"type":i["Type"],"year":i["ProductionYear"],"deleteAt":m["deleteAt"],"versionOnly":m["versionOnly"],"size":m["size"]}));
            }
            if items.len() >= limit {
                break;
            }
        }
        if items.len() >= limit {
            break;
        }
    }
    if path.ends_with("/items") {
        return Ok(json!({"Items":items,"TotalRecordCount":items.len()}));
    }
    let mut response = json!({"provider":provider,"admin":req.is_admin,"actions":actions,"items":items,"mine":[],"requests":[],"canRequest":false});
    if services::param(&req.query, "badges").as_deref() == Some("1") {
        return Ok(
            json!({"items":items.iter().map(|i|json!({"id":i["id"],"deleteAt":i["deleteAt"]})).collect::<Vec<_>>()}),
        );
    }
    if let Some(client) = client
        .filter(|_| requests_supported && (req.is_admin || cfg["ReclaimerrUserRequests"] == true))
    {
        let eligible = cfg["ReclaimerrUserRequests"] == true
            && active_requester(client, user).unwrap_or(false);
        response["canRequest"] = json!(eligible);
        if req.is_admin || eligible {
            request_list(client, req.is_admin, user, &mut response);
        }
    }
    Ok(response)
}

fn cleanup_route(req: &PluginRequest, user: &str) -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    let path = req.path.as_str();
    let read = req.method == "GET";
    let home = if cfg["LeavingSoonHomeRow"] == true {
        "web"
    } else {
        "off"
    };
    let list = matches!(path, "/leaving-soon/items" | "/leaving-soon/list");
    let request = path == "/reclaimerr/request"
        || path.starts_with("/reclaimerr/item/") && !path.ends_with("/copies");
    if !req.is_admin && !(list || request && cfg["ReclaimerrUserRequests"] == true) {
        return Err(403);
    }
    if !req.is_admin && !unrestricted_viewer(user)? {
        return Err(403);
    }
    if Cleanup::new(&cfg).is_err() && (list || path.starts_with("/admin/leaving-soon")) {
        let names = leaving_names(&cfg);
        if !names.is_empty() {
            if list {
                return leaving_list(req, user, &cfg, None, false, false);
            }
            if !matches!(
                (path, req.method.as_str()),
                ("/admin/leaving-soon", "GET") | ("/admin/leaving-soon/refresh", "POST")
            ) {
                return Err(405);
            }
            let (rows, found) = collection_members(user, &names)?;
            return Ok(
                json!({"Configured":true,"Maintainerr":false,"Provider":"collections","Actions":false,"Collections":names.len(),"CollectionsFound":found,"Items":rows.len(),"Dated":0,"LastSuccess":now_ms(),"HomeRow":home,"LastError":null}),
            );
        }
    }
    if path == "/admin/leaving-soon" && read && Cleanup::new(&cfg).is_err() {
        return Ok(json!({"Configured":false,"Maintainerr":false}));
    }
    let client = Cleanup::new(&cfg)?;
    if !read && !path.starts_with("/admin/") {
        host::set_state(LEAVING_CACHE, None).map_err(|_| 507u16)?;
    }
    let version = if client.reclaim {
        reclaim_version(&client)?
    } else {
        String::new()
    };
    let requests_supported = client.reclaim && version_at_least(&version, 25);
    let actions = req.is_admin && (client.reclaim || cfg["LeavingSoonMaintainerrActions"] == true);
    if path.starts_with("/admin/leaving-soon") {
        if !matches!(
            (path, req.method.as_str()),
            ("/admin/leaving-soon", "GET") | ("/admin/leaving-soon/refresh", "POST")
        ) {
            return Err(405);
        }
        let snapshot = leaving_snapshot(&client, &cfg, !read)?;
        let rows = snapshot["items"].as_array().ok_or(502u16)?;
        let stamp = snapshot["updated"].as_u64().ok_or(502u16)?;
        return Ok(
            json!({"Configured":true,"Maintainerr":true,"Provider":client.name(),"Actions":actions,"Items":rows.len(),"Dated":rows.iter().filter(|r|r["deleteAt"].is_number()).count(),"LastSuccess":stamp,"NextRefresh":stamp+cfg["LeavingSoonRefreshHours"].as_u64().unwrap_or(6).clamp(1,168)*3600000,"HomeRow":home,"LastError":null}),
        );
    }
    if list {
        return leaving_list(req, user, &cfg, Some(&client), actions, requests_supported);
    }
    let route = path
        .strip_prefix(&format!("/{}/", client.name()))
        .ok_or(404u16)?;
    if client.reclaim
        && (matches!(route, "overview" | "user-audit" | "import-users")
            || route.starts_with("requests/"))
    {
        return reclaim_admin(&client, req, route, &cfg, &version);
    }
    if !actions && !request {
        return Err(403);
    }
    let mut body = Value::Null;
    let id = if read {
        let suffix = route.strip_prefix("item/").ok_or(405u16)?;
        item_id(suffix.strip_suffix("/copies").unwrap_or(suffix))?
    } else {
        if req.method != "POST" || !matches!(route, "mark" | "unmark" | "postpone" | "request") {
            return Err(405);
        }
        body = request_json(req, 8192)?;
        item_id(body["itemId"].as_str().ok_or(400u16)?)?
    };
    let visible = if req.is_admin {
        local_items(std::slice::from_ref(&id))?
    } else {
        viewer_items(user, &format!("Ids={id}"))?
    };
    let item = visible
        .into_iter()
        .find(|i| i["Id"].as_str().is_some_and(|s| compat::same_user(s, &id)))
        .ok_or(404u16)?;
    let kind = match item["Type"].as_str() {
        Some("Movie") => "movie",
        Some("Series") => "series",
        Some("Season") if !client.reclaim => "season",
        Some("Season") if cfg["ReclaimerrUserRequests"] == true => "series",
        _ => return Err(400),
    };
    if route.ends_with("/copies") {
        if !client.reclaim || !req.is_admin {
            return Err(403);
        }
        let media = reclaim_target(&client, &item, kind)?;
        return Ok(json!({"copies":copies(&media)?,"guess":null}));
    }
    let rows = client.members()?;
    let mut matches = rows.iter().filter(|m| m["id"] == id);
    let member = matches.next();
    if !read && matches.next().is_some() {
        return Err(409);
    }
    if !read {
        if client.reclaim {
            if route == "request"
                && (cfg["ReclaimerrUserRequests"] != true || !version_at_least(&version, 25))
            {
                return Err(403);
            }
            let existing = reclaim_action(&client, &item, kind, member, route, &body, user)?;
            if route == "request" {
                return Ok(
                    json!({"ItemId":id,"Supported":true,"Marked":false,"AlreadyRequested":existing}),
                );
            }
        } else {
            maintain_action(&client, &id, kind, member, route, &body)?;
        }
    }
    let current = if read {
        member.cloned()
    } else {
        client.members()?.into_iter().find(|v| v["id"] == id)
    };
    let state = current.unwrap_or_default();
    let can_request = requests_supported
        && cfg["ReclaimerrUserRequests"] == true
        && !state.is_object()
        && active_requester(&client, user).unwrap_or(false);
    Ok(
        json!({"ItemId":id,"Marked":state.is_object(),"Supported":true,"CollectionId":state["owner"],"CollectionName":state["name"],"DeleteAt":state["deleteAt"],"provider":client.name(),"admin":req.is_admin,"canRequest":can_request}),
    )
}

fn maintain_action(
    client: &Cleanup,
    id: &str,
    kind: &str,
    member: Option<&Value>,
    route: &str,
    body: &Value,
) -> Result<(), u16> {
    let ty = if kind == "series" { "show" } else { kind };
    let owner = if route == "mark" {
        if member.is_some()
            || body["mediaSourceId"]
                .as_str()
                .is_some_and(|s| !compat::same_user(id, s))
        {
            return Err(409);
        }
        maintain_owner(client, id, ty)?
    } else {
        number(&member.ok_or(409u16)?["owner"])?
    };
    match route{
        "mark"|"unmark"=>client.call("api/collections/media/add",Some(json!({"action":if route=="mark"{0}else{1},"mediaId":id,"context":{"id":id,"type":ty},"collectionId":owner})))?,
        "postpone"=>{
            let mut data=json!({"mediaId":id,"collectionId":owner});
            if !body["days"].is_null(){data["days"]=json!(body["days"].as_u64().filter(|d|(1..=3650).contains(d)).ok_or(400u16)?);}
            client.call("api/collections/media/postpone",Some(data))?
        }
        _=>return Err(405)
    };
    Ok(())
}
