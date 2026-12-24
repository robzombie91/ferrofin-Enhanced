fn catchup(req: &PluginRequest, user: &str) -> Result<Value, u16> {
    const LOG: &str = "fe:catchup";
    let cfg = compat::config(&host::get_config());
    if cfg["CatchUpEnabled"] != true || cfg["CatchUpLogEnabled"] != true {
        return Err(403);
    }
    let mut doc = state_doc(LOG, json!([]))?;
    let events = doc.as_array_mut().ok_or(500u16)?;
    if req.path == "/catchup/event" {
        if req.method != "POST" {
            return Err(405);
        }
        let v = request_json(req, 2048)?;
        let id = item_id(v["itemId"].as_str().ok_or(400u16)?)?;
        let action = v["action"].as_str().ok_or(400u16)?;
        if !matches!(
            action,
            "watched" | "dismiss" | "watchlist" | "open" | "undo"
        ) {
            return Err(400);
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| 500u16)?
            .as_millis() as u64;
        let seasons: Vec<_> = v["seasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n.is_u64() || **n == "all")
            .take(32)
            .collect();
        let name = v["itemName"]
            .as_str()
            .unwrap_or(&id)
            .chars()
            .take(160)
            .collect::<String>();
        events.insert(0,json!({"type":"swipe","user":user,"ts":now,"action":action,"ok":v["ok"]==true,"itemId":id,"itemName":name,
            "undoOf":v["undoOf"].as_str().unwrap_or("").chars().take(16).collect::<String>(),"seasons":seasons}));
        events.truncate(300);
        store_doc(LOG, &doc)?;
        return Ok(json!({"ok":true}));
    }
    if !req.is_admin {
        return Err(403);
    }
    if req.method != "GET" {
        return Err(405);
    }
    let mut users = std::collections::BTreeMap::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut undo = std::collections::BTreeMap::new();
    for e in events.iter() {
        let who = e["user"].as_str().ok_or(500u16)?;
        let id = e["itemId"].as_str().ok_or(500u16)?;
        let action = e["action"].as_str().ok_or(500u16)?;
        let stats = users.entry(who).or_insert_with(
            || json!({"user":who,"lastSeen":e["ts"],"watched":0,"dismiss":0,"watchlist":0}),
        );
        if e["ok"] != true {
            continue;
        }
        if action == "undo" {
            *undo
                .entry((who, id, e["undoOf"].as_str().unwrap_or("")))
                .or_insert(0usize) += 1;
            continue;
        }
        if let Some(n) = undo.get_mut(&(who, id, action)) {
            if *n > 0 {
                *n -= 1;
                continue;
            }
        }
        if action == "open" {
            continue;
        }
        stats[action] = json!(stats[action].as_u64().unwrap_or_default() + 1);
        let row = counts
            .entry((action, id))
            .or_insert_with(|| json!({"itemId":id,"name":e["itemName"],"count":0,"users":[]}));
        row["count"] = json!(row["count"].as_u64().unwrap() + 1);
        let names = row["users"].as_array_mut().unwrap();
        if !names.contains(&e["user"]) {
            names.push(e["user"].clone())
        }
    }
    if req.path == "/catchup/summary" {
        let top = |kind: &str| {
            let mut rows: Vec<_> = counts
                .iter()
                .filter(|((k, _), _)| *k == kind)
                .map(|(_, v)| v)
                .collect();
            rows.sort_by_key(|r| std::cmp::Reverse(r["count"].as_u64()));
            rows.truncate(10);
            rows
        };
        return Ok(
            json!({"users":users.values().collect::<Vec<_>>(),"topWatched":top("watched"),"topDismissed":top("dismiss"),"topWatchlisted":top("watchlist")}),
        );
    }
    if req.path != "/catchup/events" {
        return Err(404);
    }
    let param = |name| services::param(&req.query, name).unwrap_or_default();
    let who = param("user");
    let actions = param("action");
    let q = param("q").to_lowercase();
    let limit = param("limit").parse::<usize>().unwrap_or(300);
    let matches: Vec<_> = events
        .iter()
        .filter(|e| {
            (who.is_empty() || e["user"] == who)
                && (actions.is_empty() || actions.split(',').any(|a| e["action"] == a))
                && e["itemName"]
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&q)
        })
        .take(limit)
        .collect();
    Ok(json!({"users":users.keys().collect::<Vec<_>>(),"events":matches}))
}
