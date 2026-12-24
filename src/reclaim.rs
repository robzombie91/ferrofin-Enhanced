fn version_at_least(raw: &str, patch: u32) -> bool {
    let mut numbers = raw
        .trim_start_matches('v')
        .split('.')
        .map(|s| s.parse::<u32>());
    matches!((numbers.next(),numbers.next(),numbers.next()),(Some(Ok(a)),Some(Ok(b)),Some(Ok(c))) if (a,b,c)>=(0,6,patch))
}
fn reclaim_version(client: &Cleanup) -> Result<String, u16> {
    let doc = client.call("openapi.json", None)?;
    let raw = doc["info"]["version"].as_str().ok_or(502u16)?;
    if !version_at_least(raw, 15) {
        return Err(409);
    }
    Ok(raw.into())
}

fn reclaim_media(client: &Cleanup, item: &Value, kind: &str) -> Result<Value, u16> {
    let tmdb = item["ProviderIds"]["Tmdb"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or(409u16)?;
    let list = if kind == "movie" { "movies" } else { "series" };
    let doc = client.call(&format!("api/v1/{list}?tmdb_id={tmdb}&per_page=5"), None)?;
    let rows = doc["items"].as_array().ok_or(502u16)?;
    if doc["total_pages"].as_u64().unwrap_or(1) > 1
        || doc["total"]
            .as_u64()
            .is_some_and(|n| n != rows.len() as u64)
    {
        return Err(409);
    }
    let id = item["Id"].as_str().ok_or(409u16)?;
    let mut matched = rows.iter().filter(|media| {
        let links = linked_ids(&media["media_server_items"], "source_item_id");
        links.iter().any(|s| compat::same_user(s, id))
            || media["versions"].as_array().into_iter().flatten().any(|v| {
                v["service_item_id"]
                    .as_str()
                    .is_some_and(|s| compat::same_user(s, id))
            })
    });
    let media = matched.next().ok_or(409u16)?;
    if matched.next().is_some() {
        return Err(409);
    }
    if media["tmdb_id"] != tmdb && media["tmdb_id"] != item["ProviderIds"]["Tmdb"] {
        return Err(409);
    }
    number(&media["id"])?;
    Ok(media.clone())
}
fn copies(media: &Value) -> Result<Vec<Value>, u16> {
    let mut out = vec![];
    if !media["copies"].is_null() {
        for c in media["copies"].as_array().ok_or(502u16)? {
            let id = number(&c["arr_config_id"])?;
            out.push(json!({"id":id,"name":c["name"].as_str().map(str::to_owned).unwrap_or_else(||format!("Sonarr {id}"))}));
        }
    }
    Ok(out)
}
fn active_requester(client: &Cleanup, user: &str) -> Result<bool, u16> {
    let users = reclaim_users(client)?;
    let accounts = linked_accounts(&users, user);
    Ok(accounts.len() == 1 && accounts[0]["is_active"] == true)
}

// A season is resolved through its parent series. Only the linked user's
// proxy identity goes to the web API, never the service's bearer credential.
fn reclaim_season(
    client: &Cleanup,
    user: &str,
    series: u64,
    season: u64,
) -> Result<(u64, (String, String)), u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["ReclaimerrUserRequests"] != true {
        return Err(403);
    }
    let header = cfg["ReclaimerrUserHeader"].as_str().ok_or(403u16)?.trim();
    if !matches!(
        header.to_ascii_lowercase().as_str(),
        "remote-user"
            | "x-remote-user"
            | "x-forwarded-user"
            | "x-auth-request-user"
            | "x-authentik-username"
    ) {
        return Err(400);
    }
    let users = reclaim_users(client)?;
    let accounts = linked_accounts(&users, &item_id(user)?);
    if accounts.len() != 1 || accounts[0]["is_active"] != true {
        return Err(403);
    }
    let name = accounts[0]["username"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 256
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@._-+".contains(&b))
        })
        .ok_or(403u16)?;
    let identity = (header.to_string(), name.to_string());
    let data = external_json(
        format!("{}/api/media/series/{series}/seasons", client.base),
        vec![identity.clone()],
        None,
    )?;
    let mut matches = data
        .as_array()
        .ok_or(502u16)?
        .iter()
        .filter(|s| s["season_number"] == season);
    let id = number(&matches.next().ok_or(409u16)?["id"])?;
    if matches.next().is_some() {
        return Err(409);
    }
    Ok((id, identity))
}

fn reclaim_target(client: &Cleanup, item: &Value, kind: &str) -> Result<Value, u16> {
    if item["Type"] != "Season" {
        return reclaim_media(client, item, kind);
    }
    let parent = local_item(&item_id(item["SeriesId"].as_str().ok_or(409u16)?)?)?;
    if parent["Type"] != "Series" {
        return Err(409);
    }
    reclaim_media(client, &parent, "series")
}

fn pending_request(
    rows: &[Value],
    kind: &str,
    media_id: &Value,
    uid: &str,
    season: Option<u64>,
) -> Option<&'static str> {
    let mut existing = None;
    for row in rows {
        if row["status"] != "pending" || row["media_type"] != kind || row["media_id"] != *media_id {
            continue;
        }
        if let Some(n) = season {
            if row["target_scope"] != "season" || row["season_number"] != n {
                continue;
            }
        } else if row["target_scope"]
            .as_str()
            .is_some_and(|scope| scope != kind)
        {
            continue;
        }
        if linked_ids(&row["requested_by_media_identities"], "source_user_id")
            .iter()
            .any(|id| compat::same_user(uid, id))
        {
            return Some("mine");
        }
        existing = Some("other");
    }
    existing
}

fn reclaim_action(
    client: &Cleanup,
    item: &Value,
    kind: &str,
    member: Option<&Value>,
    route: &str,
    body: &Value,
    user: &str,
) -> Result<Option<&'static str>, u16> {
    if matches!(route, "mark" | "request") {
        if member.is_some() {
            return Err(409);
        }
        let media = reclaim_target(client, item, kind)?;
        let season = if item["Type"] == "Season" {
            Some(item["IndexNumber"].as_u64().ok_or(409u16)?)
        } else {
            None
        };
        let linked = season
            .map(|n| reclaim_season(client, user, number(&media["id"])?, n))
            .transpose()?;
        let mut payload = json!({"media_type":kind,"media_id":media["id"]});
        if let Some((id, _)) = &linked {
            payload["season_id"] = json!(id);
        }
        if route == "request" {
            let uid = item_id(user)?;
            if !active_requester(client, &uid)? {
                return Err(403);
            }
            let pending = client.pages("delete-requests?status=pending")?;
            if let Some(owner) = pending_request(&pending, kind, &media["id"], &uid, season) {
                return Ok(Some(owner));
            }
            payload["requester"] = json!({"source_service":"jellyfin","source_user_id":uid});
            payload["reason"] = json!(body["reason"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(500)
                .collect::<String>());
            if let Some((_, identity)) = linked {
                payload.as_object_mut().unwrap().remove("requester");
                let mut headers = json_headers();
                headers.push(identity);
                external_json(
                    format!("{}/api/delete-requests", client.base),
                    headers,
                    Some(payload),
                )?;
            } else {
                client.call("api/v1/delete-requests", Some(payload))?;
            }
            return Ok(None);
        }
        payload["scheduled_at"] = json!(future(&body["date"])?);
        if kind == "series" {
            let available = copies(&media)?;
            if let Some(ids) = body["copyIds"].as_array() {
                if ids.is_empty()
                    || ids
                        .iter()
                        .any(|id| !available.iter().any(|c| c["id"] == *id))
                {
                    return Err(409);
                }
                payload["arr_config_ids"] = json!(ids);
            } else if available.len() > 1 && body["allCopies"] != true {
                return Err(409);
            }
        } else {
            let versions = media["versions"].as_array().ok_or(409u16)?;
            let source = body["mediaSourceId"].as_str().filter(|s| !s.is_empty());
            let mut candidates = versions.iter().filter(|v| {
                source.map_or(versions.len() == 1, |s| {
                    v["service_media_id"]
                        .as_str()
                        .is_some_and(|v| compat::same_user(s, v))
                })
            });
            let version = candidates.next().ok_or(409u16)?;
            if candidates.next().is_some() {
                return Err(409);
            }
            payload["movie_version_id"] = json!(number(&version["id"])?);
        }
        client.call("api/v1/scheduled-deletions", Some(payload))?;
        return Ok(None);
    }
    let row = member.ok_or(409u16)?;
    let owner = row["owner"].as_i64().ok_or(409u16)?;
    let (base, undo) = if owner > 0 {
        (format!("api/v1/candidates/{owner}"), "protect")
    } else {
        (
            format!("api/v1/scheduled-deletions/{}", owner.unsigned_abs()),
            "cancel",
        )
    };
    if route == "unmark" {
        client.call(
            &format!("{base}/{undo}"),
            Some(if owner > 0 {
                json!({"reason":"Kept from Ferrofin"})
            } else {
                json!({})
            }),
        )?;
    } else if route == "postpone" {
        let date = if !body["date"].is_null() {
            future(&body["date"])?
        } else if !body["days"].is_null() {
            let days = body["days"]
                .as_u64()
                .filter(|n| (1..=3650).contains(n))
                .ok_or(400u16)?;
            future(&json!(iso_date(
                row["deleteAt"].as_u64().ok_or(409u16)? + days * DAY
            )))?
        } else if owner > 0 {
            client.call(
                &format!("{base}/reset-timer"),
                Some(json!({"reason":"Reset from Ferrofin"})),
            )?;
            return Ok(None);
        } else {
            return Err(400);
        };
        if owner > 0 {
            client.call(
                &format!("{base}/postpone"),
                Some(json!({"until":date,"reason":"Postponed from Ferrofin"})),
            )?;
        } else {
            client.call(
                &format!("{base}/reschedule"),
                Some(json!({"scheduled_at":date})),
            )?;
        }
    } else {
        return Err(405);
    }
    Ok(None)
}

fn source_id(client: &Cleanup) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    client.base.hash(&mut h);
    format!("{:016x}", h.finish())
}
fn grace(client: &Cleanup) -> Result<u64, u16> {
    client.call("api/v1/delete-requests/approval-options", None)?
        ["delete_request_grace_period_days"]
        .as_u64()
        .ok_or(502)
}
fn request_list(client: &Cleanup, admin: bool, user: &str, response: &mut Value) {
    let mut mine = vec![];
    let mut pending = vec![];
    let Ok(rows) = client.pages("delete-requests") else {
        response["requestsUnavailable"] = json!(true);
        return;
    };
    for r in rows {
        let own = linked_ids(&r["requested_by_media_identities"], "source_user_id")
            .iter()
            .any(|s| compat::same_user(s, user));
        if !own && !admin {
            continue;
        }
        let mut dto = json!({"id":r["id"],"title":r["media_title"],"year":r["media_year"],"mediaType":r["media_type"],"scope":r["target_scope"],"status":r["status"],"note":r["reason"],"createdAt":r["created_at"],"requestedBy":r["requested_by_username"],"itemId":linked_ids(&r["media_server_items"],"source_item_id").first(),"seasonNumber":r["season_number"],"episodeNumber":r["episode_number"],"versionResolution":r["version_resolution"],"versionSize":r["version_size"],"scheduledAt":r["scheduled_at"],"adminNotes":r["admin_notes"]});
        if !admin {
            dto["adminNotes"] = Value::Null;
        }
        if admin && r["status"] == "pending" {
            pending.push(dto.clone());
        }
        if own {
            mine.push(dto);
        }
    }
    if admin {
        response["source"] = json!(source_id(client));
        response["graceDays"] = json!(grace(client).ok());
    }
    response["mine"] = json!(mine);
    response["requests"] = json!(pending);
}
fn reclaim_admin(
    client: &Cleanup,
    req: &PluginRequest,
    route: &str,
    cfg: &Value,
    version: &str,
) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    match (req.method.as_str(), route) {
        ("GET", "user-audit") | ("POST", "import-users") => {
            reclaim_accounts(client, req, cfg, version)
        }
        ("GET", "overview") => {
            let mut held = vec![];
            let mut problems = vec![];
            for (path, kind) in [
                ("candidates?auto_delete_state=blocked", "candidate"),
                ("scheduled-deletions", "schedule"),
            ] {
                let Ok(rows) = client.pages(path) else {
                    problems.push(format!("Could not read {kind} holds."));
                    continue;
                };
                for row in rows {
                    let state = row.get("auto_delete_state").unwrap_or(&row["state"]);
                    if state != "blocked" && state != "failed" {
                        continue;
                    }
                    let target = row.get("target").unwrap_or(&row);
                    let reasons:Vec<_>=row["auto_delete_blockers"].as_array().into_iter().flatten().filter(|b|b["code"].is_string()).map(|b|json!({"code":b["code"],"seasonNumber":b["season_number"],"episodeNumber":b["episode_number"]})).collect();
                    held.push(json!({"kind":kind,"title":target["title"],"year":target["year"],"state":state,"itemId":linked_ids(&target["media_server_items"],"source_item_id").first(),"scope":target["scope"],"seasonNumber":target["season_number"],"episodeNumber":target["episode_number"],"size":target.get("size_bytes").unwrap_or(&target["estimated_space_bytes"]),"error":row["last_error"],"reasons":reasons}));
                }
            }
            let removed = removal_history(client).unwrap_or_else(|_| {
                problems.push("Could not read recent removals.".into());
                vec![]
            });
            Ok(json!({"held":held,"removed":removed,"problems":problems}))
        }
        ("POST", p) if p.starts_with("requests/") => {
            let (id, action) = p[9..].split_once('/').ok_or(400u16)?;
            let id = id.parse::<u32>().ok().filter(|v| *v > 0).ok_or(400u16)?;
            if !matches!(action, "approve" | "deny") {
                return Err(400);
            }
            let body = request_json(req, 8192)?;
            if body["source"] != source_id(client) {
                return Err(409);
            }
            let rows = client.pages("delete-requests?status=pending")?;
            if !rows
                .iter()
                .any(|r| r["id"] == id && r["status"] == "pending")
            {
                return Err(409);
            }
            let mut payload = json!({"admin_notes":body["note"].as_str()});
            if action == "approve" {
                match body["when"].as_str() {
                    Some("default") if body["graceDays"] == grace(client)? => {}
                    Some("date") => payload["scheduled_at"] = json!(future(&body["date"])?),
                    Some("now") => payload["scheduled_at"] = Value::Null,
                    _ => return Err(409),
                }
            }
            client.call(
                &format!("api/v1/delete-requests/{id}/{action}"),
                Some(payload),
            )?;
            Ok(json!({"id":id,"approved":action=="approve"}))
        }
        _ => Err(405),
    }
}
fn reclaim_users(client: &Cleanup) -> Result<Vec<Value>, u16> {
    let mut all = vec![];
    for offset in (0..20000).step_by(1000) {
        let data = client.call(&format!("api/v1/users?limit=1000&offset={offset}"), None)?;
        let rows = data.as_array().ok_or(502u16)?;
        all.extend(rows.iter().cloned());
        if rows.len() < 1000 {
            return Ok(all);
        }
    }
    Err(413)
}
fn linked_accounts<'a>(rows: &'a [Value], uid: &str) -> Vec<&'a Value> {
    rows.iter()
        .filter(|u| {
            linked_ids(&u["media_identities"], "source_user_id")
                .iter()
                .any(|id| compat::same_user(uid, id))
        })
        .collect()
}
fn reclaim_accounts(
    client: &Cleanup,
    req: &PluginRequest,
    cfg: &Value,
    version: &str,
) -> Result<Value, u16> {
    let users = local_list("Users", &saved_key()?)?;
    let linked = reclaim_users(client)?;
    let mut audit = vec![];
    let mut eligible = std::collections::BTreeMap::new();
    for u in users {
        let id = item_id(u["Id"].as_str().ok_or(502u16)?)?;
        let matches = linked_accounts(&linked, &id);
        let issues = match matches.as_slice() {
            [] => {
                eligible.insert(id.clone(), u["Name"].clone());
                vec!["No linked account"]
            }
            [a] if a["is_active"] == true => vec![],
            [_] => vec!["Inactive account"],
            _ => vec!["Multiple accounts"],
        };
        audit.push(json!({"jellyfinUsername":u["Name"],"jellyfinUserId":id,"admin":u["Policy"]["IsAdministrator"],"linked":!matches.is_empty(),"reclaimerrUsername":matches.first().map(|a|&a["username"]),"issues":issues,"checked":true}));
    }
    if req.method == "GET" {
        return Ok(
            json!({"version":version,"requestsEnabled":cfg["ReclaimerrUserRequests"],"issues":[],"users":audit,"notes":["Checks account links and active status only."]}),
        );
    }
    let body = request_json(req, 8192)?;
    let perms = body["permissions"].as_array().ok_or(400u16)?;
    let pages = body["pages"].as_array().ok_or(400u16)?;
    if perms.iter().any(|p| {
        !matches!(
            p.as_str(),
            Some(
                "request"
                    | "auto_approve"
                    | "manage_requests"
                    | "manage_protection"
                    | "manage_reclaim"
            )
        )
    }) || pages.is_empty()
        || pages.iter().any(|p| {
            !matches!(
                p.as_str(),
                Some(
                    "dashboard"
                        | "movies"
                        | "series"
                        | "requests"
                        | "protected"
                        | "candidates"
                        | "duplicates"
                        | "calendar"
                        | "storage"
                        | "history"
                        | "settings"
                )
            )
        })
    {
        return Err(400);
    }
    let list = client.call("api/v1/users/import-from-media-server/providers", None)?;
    let mut providers = list
        .as_array()
        .ok_or(502u16)?
        .iter()
        .filter(|v| v["service_type"] == "jellyfin");
    let server = number(&providers.next().ok_or(409u16)?["service_config_id"])?;
    if providers.next().is_some() {
        return Err(409);
    }
    let mut payload = json!({"service_config_id":server,"role":"user","permissions":perms,"use_default_page_access":false,"allowed_pages":pages});
    let preview = client.call(
        "api/v1/users/import-from-media-server?preview=true",
        Some(payload.clone()),
    )?;
    let mut selection = vec![];
    let mut revisions = json!({});
    let mut review = vec![];
    let mut skipped = vec![];
    for row in preview["rows"].as_array().ok_or(502u16)? {
        let raw = row["source_user_id"].as_str().ok_or(502u16)?;
        let Some(name) = eligible.get(&item_id(raw)?) else {
            continue;
        };
        match row["status"].as_str() {
            Some("ready_to_create") => {
                let revision = row["revision"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or(409u16)?;
                selection.push(raw);
                revisions[raw] = json!(revision);
            }
            Some("ready_to_link" | "needs_review") => review.push(name),
            _ => skipped.push(name),
        }
    }
    let mut created = vec![];
    if !selection.is_empty() {
        payload["source_user_ids"] = json!(selection);
        payload["expected_revisions"] = revisions;
        let done = client.call(
            "api/v1/users/import-from-media-server?preview=false",
            Some(payload),
        )?;
        for row in done["rows"].as_array().ok_or(502u16)? {
            let raw = row["source_user_id"].as_str().ok_or(502u16)?;
            if !selection.contains(&raw) {
                continue;
            }
            let name = eligible.get(&item_id(raw)?).ok_or(502u16)?;
            if row["status"] == "created" {
                created.push(name);
            } else {
                skipped.push(name);
            }
        }
    }
    Ok(
        json!({"created":created,"alreadyLinked":audit.len()-eligible.len(),"needsReview":review,"skipped":skipped}),
    )
}

fn removal_history(client: &Cleanup) -> Result<Vec<Value>, u16> {
    let since = encode_param(&iso_date(now_ms().saturating_sub(30 * DAY)));
    let mut out = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for action in ["deleted", "moved"] {
        let event = format!("candidate.{action}");
        let mut cursor = String::new();
        for _ in 0..25 {
            let data = client.call(
                &format!(
                    "api/v1/events?limit=200&event_type={event}&occurred_after={since}{cursor}"
                ),
                None,
            )?;
            for row in data["items"].as_array().ok_or(502u16)? {
                if row["type"] != event {
                    continue;
                }
                let p = &row["payload"];
                let field = |name: &str| p.get(name).unwrap_or(&p["candidate"][name]);
                let (Some(at), Some(title)) =
                    (row["occurred_at"].as_str(), field("title").as_str())
                else {
                    continue;
                };
                if !seen.insert((title.to_owned(), at.to_owned(), action)) {
                    continue;
                }
                out.push(json!({"id":row["id"],"title":title,"action":action,"at":at,"mediaType":field("media_type"),"seasonNumber":field("season_number"),"episodeNumber":field("episode_number"),"version":!field("movie_version_id").is_null()}));
            }
            if data["has_more"] != true {
                break;
            }
            let next = data["next_cursor"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 1024)
                .ok_or(502u16)?;
            cursor = format!("&cursor={}", encode_param(next));
        }
    }
    out.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    out.truncate(50);
    Ok(out)
}
