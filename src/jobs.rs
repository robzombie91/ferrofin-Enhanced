// Only supply the user from the authenticated request or the local Users list.
fn viewer_items(uid: &str, filter: &str) -> Result<Vec<Value>, u16> {
    viewer_query(uid, filter, true)
}
fn viewer_query(uid: &str, filter: &str, recursive: bool) -> Result<Vec<Value>, u16> {
    let uid = item_id(uid)?;
    let key = saved_key()?;
    let mut rows = Vec::new();
    for _ in 0..100 {
        let path=format!("Items?UserId={uid}&Recursive={recursive}&EnableUserData=true&Fields=ProviderIds,ParentId,OfficialRating,CommunityRating&{filter}&StartIndex={}&Limit=200",rows.len());
        let doc: Value =
            serde_json::from_slice(&local_request(&path, &key, None)?).map_err(|_| 502u16)?;
        let batch = doc["Items"].as_array().ok_or(502u16)?;
        let total = doc["TotalRecordCount"].as_u64();
        rows.extend(batch.iter().cloned());
        if total.map_or(batch.len() < 200, |t| rows.len() as u64 >= t) {
            return Ok(rows);
        }
        if batch.is_empty() {
            return Err(502);
        }
    }
    Err(413)
}

fn guard_doc(user: &str) -> Result<(String, Value), u16> {
    let canonical = item_id(user).unwrap_or_else(|_| user.to_owned());
    let key = format!("fe:guard:{canonical}");
    let legacy = format!("fe:guard:{user}");
    let source = if host::get_state(&key).is_some() {
        &key
    } else {
        &legacy
    };
    let data = state_doc(
        source,
        json!({"Series":{},"Movies":{},"Collections":{},"PendingTmdb":{},"Prefs":{}}),
    );
    if let Ok(doc) = data {
        if ["Series", "Movies", "Collections", "PendingTmdb", "Prefs"]
            .iter()
            .all(|name| doc[*name].is_object())
            && doc.get("OptOut").is_none_or(Value::is_object)
        {
            return Ok((key, doc));
        }
    }
    let mut log = state_doc("fe:guard-errors", json!({}))?;
    log[&canonical] = json!({"userId":canonical,"userDisplay":canonical,"at":iso_date(now_ms()),"reason":"Invalid Spoiler Guard profile"});
    store_doc("fe:guard-errors", &log)?;
    Err(500)
}

fn guard_ops(req: &PluginRequest, user: &str, path: &str) -> Result<Value, u16> {
    if path.starts_with("health") {
        let mut events = state_doc("fe:guard-errors", json!({}))?;
        let records = events.as_object_mut().ok_or(500u16)?;
        if path == "health" && req.method == "GET" {
            let visible: Vec<_> = records
                .iter()
                .filter(|(id, _)| req.is_admin || compat::same_user(user, id))
                .map(|(_, v)| v)
                .collect();
            return Ok(json!({"healthy":visible.is_empty(),"corruptionEvents":visible}));
        }
        if req.method != "DELETE" {
            return Err(405);
        }
        let id = item_id(path.strip_prefix("health/").ok_or(400u16)?)?;
        if !req.is_admin && !compat::same_user(user, &id) {
            return Err(403);
        }
        records.remove(&id);
        store_doc("fe:guard-errors", &events)?;
        return Ok(json!({"success":true}));
    }
    if !req.is_admin {
        return Err(403);
    }
    let skip = services::param(&req.query, "skipStarted").is_some_and(|s| s == "true" || s == "1");
    match (req.method.as_str(), path) {
        ("GET", "apply-existing/status") => {
            state_doc("fe:guard-run", json!({"state":"Idle","completedRuns":0}))
        }
        ("GET", "apply-existing/preview") => guard_run(skip, false),
        ("POST", "apply-existing") => guard_run(skip, true),
        _ => Err(405),
    }
}

fn guard_run(skip: bool, write: bool) -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["SpoilerBlurEnabled"] != true {
        return Err(409);
    }
    let start = now_ms();
    let parents = guard_parents(&cfg)?;
    let mut counts = [0usize; 2];
    let mut scoped = [
        std::collections::BTreeSet::new(),
        std::collections::BTreeSet::new(),
    ];
    let mut per = vec![];
    let (mut failed, mut watched, mut started, mut existing) = (0, 0, 0, 0);
    'accounts: for account in local_list("Users", &saved_key()?)? {
        let raw = account["Id"].as_str().unwrap_or_default();
        let Ok(uid) = item_id(raw) else {
            failed += 1;
            continue;
        };
        if account["Policy"]["IsDisabled"] == true {
            continue;
        }
        // An administrator key may see more than the viewer. Skip restricted accounts.
        if account["Policy"]["IsAdministrator"] != true
            && !unrestricted_viewer(&uid).unwrap_or(false)
        {
            failed += 1;
            continue;
        }
        let mut rows = std::collections::BTreeMap::new();
        for parent in &parents {
            let filter = if parent.is_empty() {
                String::new()
            } else {
                format!("&ParentId={parent}")
            };
            let Ok(batch) = viewer_items(&uid, &format!("IncludeItemTypes=Movie,Series{filter}"))
            else {
                failed += 1;
                continue 'accounts;
            };
            for row in batch {
                let Ok(id) = item_id(row["Id"].as_str().unwrap_or_default()) else {
                    failed += 1;
                    continue 'accounts;
                };
                rows.insert(id, row);
            }
        }
        let Ok((key, mut data)) = guard_doc(raw) else {
            failed += 1;
            continue;
        };
        let mut added = [0; 2];
        for (id, row) in rows {
            let (i, kind) = match row["Type"].as_str() {
                Some("Movie") if cfg["SpoilerAutoEnableMovies"] == true => (0, "Movies"),
                Some("Series") if cfg["SpoilerAutoEnableSeries"] == true => (1, "Series"),
                _ => continue,
            };
            scoped[i].insert(id.clone());
            if data[kind].get(&id).is_some() {
                existing += 1;
                continue;
            }
            let ud = &row["UserData"];
            if !ud["Played"].is_boolean() {
                failed += 1;
                continue 'accounts;
            }
            if ud["Played"] == true {
                watched += 1;
                continue;
            }
            if skip
                && (ud["PlaybackPositionTicks"].as_u64().unwrap_or(0) > 0
                    || ud["PlayedPercentage"].as_f64().unwrap_or(0.) > 0.)
            {
                started += 1;
                continue;
            }
            data[kind][id] = json!({});
            added[i] += 1;
        }
        if added == [0, 0] {
            continue;
        }
        if write && store_doc(&key, &data).is_err() {
            failed += 1;
            continue;
        }
        counts[0] += added[0];
        counts[1] += added[1];
        per.push(json!({"UserName":account["Name"],"Movies":added[0],"Series":added[1]}));
    }
    let report = json!({"MoviesArmed":counts[0],"SeriesArmed":counts[1],"MoviesInScope":scoped[0].len(),"SeriesInScope":scoped[1].len(),"SkipStarted":skip,"SkippedStarted":started,"SkippedWatched":watched,"AlreadyArmed":existing,"UsersAffected":per.len(),"PerUser":per,"UsersFailed":failed,"ElapsedMs":now_ms().saturating_sub(start)});
    if !write {
        return Ok(report);
    }
    let n = state_doc("fe:guard-run", json!({}))?["completedRuns"]
        .as_u64()
        .unwrap_or(0);
    store_doc(
        "fe:guard-run",
        &json!({"completedRuns":n+1,"state":"Idle","lastRun":report}),
    )?;
    Ok(json!({"success":true,"completedRuns":n,"taskId":"spoiler-apply","usersFailed":failed}))
}

include!("watchlist.rs");

fn guard_parents(cfg: &Value) -> Result<Vec<String>, u16> {
    let mut parents: Vec<_> = cfg["SpoilerAutoEnableLibraryIds"]
        .as_str()
        .ok_or(400u16)?
        .split([',', '\n', '\r'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(item_id)
        .collect::<Result<_, _>>()?;
    if parents.is_empty() {
        parents.push(String::new());
    }
    Ok(parents)
}
