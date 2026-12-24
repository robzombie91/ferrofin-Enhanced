// Project only display fields. Never forward another account's UserData or paths.
fn activity_item(row: &Value) -> Value {
    json!({"Id":row["Id"],"Name":row["Name"],"Type":row["Type"],
        "SeriesName":row["SeriesName"],"SeasonNumber":row["ParentIndexNumber"],
        "EpisodeNumber":row["IndexNumber"],"SeriesId":row["SeriesId"],
        "HasPrimaryImage":row["ImageTags"]["Primary"].is_string(),
        "HasThumbImage":row["ImageTags"]["Thumb"].is_string(),
        "SeriesHasPrimaryImage":row["SeriesPrimaryImageTag"].is_string(),
        "SeriesHasThumbImage":row["SeriesThumbImageTag"].is_string()})
}

fn activity_rows(uid: &str, key: &str, filter: &str, limit: usize) -> Result<Vec<Value>, u16> {
    let path =
        format!("Items?UserId={uid}&Recursive=true&EnableUserData=true&{filter}&Limit={limit}");
    let mut page: Value =
        serde_json::from_slice(&local_request(&path, key, None)?).map_err(|_| 502u16)?;
    page["Items"].as_array_mut().map(std::mem::take).ok_or(502)
}

// Only keep a bounded set of confirmed timestamps and progress. Display
// metadata and actor visibility are resolved again for each feed request.
fn remember_playback(uid: &str, id: &str) -> Result<(), u16> {
    let rows = activity_rows(uid, &saved_key()?, &format!("Ids={id}"), 1)?;
    let Some(row) = rows
        .iter()
        .find(|r| r["Id"].as_str().is_some_and(|v| compat::same_user(v, id)))
    else {
        return Ok(());
    };
    let key = format!("fe:played:{uid}");
    let mut log = state_doc(&key, json!([]))?;
    record_activity(&mut log, row, id)?;
    store_doc(&key, &log)
}

fn record_activity(log: &mut Value, row: &Value, id: &str) -> Result<(), u16> {
    let data = &row["UserData"];
    let Some(time) = data["LastPlayedDate"].as_str().and_then(utc_ms) else {
        return Ok(());
    };
    if time > now_ms() + 60000 {
        return Ok(());
    }
    let (complete, progress) = activity_progress(row);
    let events = log.as_array_mut().ok_or(500u16)?;
    events.retain(|e| e["id"] != id || e["time"] != time);
    events.insert(
        0,
        json!({"id":id,"time":time,"complete":complete,"progress":progress}),
    );
    events.sort_by_key(|e| std::cmp::Reverse(e["time"].as_u64()));
    events.truncate(100);
    Ok(())
}

fn refresh_activity() -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["ActivityFeedEnabled"] != true
        || cfg["ActivityFeedShowWatched"] != true
        || cfg["ActivityFeedPlaybackHistory"] != true
    {
        return Err(409);
    }
    let key = saved_key()?;
    let mut updated = 0;
    let mut failed = 0;
    for user in local_list("Users", &key)? {
        if user["Policy"]["IsDisabled"] != false {
            continue;
        }
        let result = (|| -> Result<(), u16> {
            let id = item_id(user["Id"].as_str().ok_or(502u16)?)?;
            let state = format!("fe:played:{id}");
            let mut log = state_doc(&state, json!([]))?;
            let before = log.clone();
            for row in activity_rows(
                &id,
                &key,
                "IncludeItemTypes=Movie,Episode,Video&SortBy=DatePlayed&SortOrder=Descending",
                100,
            )? {
                let item = item_id(row["Id"].as_str().ok_or(502u16)?)?;
                record_activity(&mut log, &row, &item)?;
            }
            if before != log {
                store_doc(&state, &log)?;
                updated += 1;
            }
            Ok(())
        })();
        if result.is_err() {
            failed += 1;
        }
    }
    Ok(json!({"updated":updated,"usersFailed":failed}))
}

fn activity_progress(row: &Value) -> (bool, f64) {
    let data = &row["UserData"];
    let pos = data["PlaybackPositionTicks"].as_u64().unwrap_or(0);
    let complete = data["Played"] == true && pos == 0;
    let progress = match row["RunTimeTicks"].as_u64() {
        _ if complete => 1.,
        Some(n) if n > 0 => (pos as f64 / n as f64).min(1.),
        _ => 0.,
    };
    (complete, progress)
}

fn activity_feed(req: &PluginRequest, user: &str) -> Result<Value, u16> {
    if req.method != "GET" {
        return Err(405);
    }
    let cfg = compat::config(&host::get_config());
    if cfg["ActivityFeedEnabled"] != true {
        return Err(403);
    }
    let viewer = item_id(user)?;
    let trusted = cfg["TrustedUsers"]
        .as_str()
        .unwrap_or_default()
        .split([',', '\n', '\r'])
        .any(|id| compat::same_user(&viewer, id.trim()));
    let shared = req.is_admin
        || ((trusted || cfg["ActivityFeedOwnOnlyForNonAdmins"] == false)
            && unrestricted_viewer(&viewer)?);
    let offset = services::param(&req.query, "offset")
        .map(|v| v.parse::<usize>().ok().filter(|n| *n < 2000).ok_or(400u16))
        .transpose()?
        .unwrap_or(0);
    let limit = services::param(&req.query, "limit")
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(200)
        .clamp(1, 200);
    let key = saved_key()?;
    let actors = if shared {
        local_list("Users", &key)?
    } else {
        vec![json!({"Id":viewer,"Name":"You"})]
    };
    let mut authors = std::collections::BTreeMap::new();
    let mut items = Vec::new();
    for actor in actors {
        let id = item_id(actor["Id"].as_str().ok_or(502u16)?)?;
        let policy = &actor["Policy"];
        if !req.is_admin
            && id != viewer
            && (policy["IsHidden"] != false || policy["IsDisabled"] != false)
        {
            continue;
        }
        let name = actor["Name"].as_str().unwrap_or("User");
        authors.insert(id.clone(), name.to_owned());
        if cfg["ActivityFeedShowWatched"] == true {
            let history = if cfg["ActivityFeedPlaybackHistory"] == true {
                state_doc(&format!("fe:played:{id}"), json!([]))?
            } else {
                Value::Null
            };
            for row in activity_rows(
                &id,
                &key,
                "IncludeItemTypes=Movie,Episode,Video&SortBy=DatePlayed&SortOrder=Descending",
                (offset + limit + 1).min(2000),
            )? {
                let data = &row["UserData"];
                let Some(time) = data["LastPlayedDate"].as_str().and_then(utc_ms) else {
                    continue;
                };
                let (complete, progress) = activity_progress(&row);
                for e in history.as_array().into_iter().flatten() {
                    if e["time"].as_u64().is_some_and(|n| n < time)
                        && e["id"]
                            .as_str()
                            .zip(row["Id"].as_str())
                            .is_some_and(|(a, b)| compat::same_user(a, b))
                    {
                        items.push(json!({"ActivityType":"Watched","UserId":id,"UserName":name,"Item":activity_item(&row),"Timestamp":e["time"],"Completed":e["complete"],"Progress":e["progress"]}));
                    }
                }
                items.push(json!({"ActivityType":"Watched","UserId":id,"UserName":name,"Item":activity_item(&row),"Timestamp":time,"Completed":complete,"Progress":progress}));
            }
        }
        if cfg["ActivityFeedShowFavorited"] == true {
            for row in activity_rows(
                &id,
                &key,
                "IncludeItemTypes=Movie,Series,Episode,Video&IsFavorite=true",
                (offset + limit + 1).min(2000),
            )? {
                if row["UserData"]["IsFavorite"] != true {
                    continue;
                }
                // UserItemData has no timestamp for the favorite action.
                items.push(json!({"ActivityType":"Favorited","UserId":id,"UserName":name,"Item":activity_item(&row),"Timestamp":null}));
            }
        }
    }
    if shared && !req.is_admin {
        // Only display titles returned by an independent viewer-scoped lookup.
        let ids: std::collections::BTreeSet<_> = items
            .iter()
            .filter_map(|i| item_id(i["Item"]["Id"].as_str()?).ok())
            .collect();
        let mut visible = std::collections::BTreeMap::new();
        for batch in ids.into_iter().collect::<Vec<_>>().chunks(50) {
            for row in activity_rows(
                &viewer,
                &key,
                &format!("Ids={}", batch.join(",")),
                batch.len(),
            )? {
                if let Some(id) = row["Id"].as_str().and_then(|s| item_id(s).ok()) {
                    visible.insert(id, activity_item(&row));
                }
            }
        }
        items.retain_mut(|entry| {
            let Some(row) = entry["Item"]["Id"]
                .as_str()
                .and_then(|s| item_id(s).ok())
                .and_then(|id| visible.get(&id))
            else {
                return false;
            };
            entry["Item"] = row.clone();
            true
        });
    }
    if cfg["ActivityFeedShowReviewed"] == true && (req.is_admin || cfg["ShowUserReviews"] == true) {
        let reviews = all_reviews()?;
        if reviews.as_object().is_some_and(|m| !m.is_empty()) {
            let mut seen = std::collections::BTreeSet::new();
            for row in viewer_items(&viewer, "IncludeItemTypes=Movie,Series")? {
                let kind = match row["Type"].as_str() {
                    Some("Movie") => "movie",
                    Some("Series") => "tv",
                    _ => continue,
                };
                let Some(tmdb) = row["ProviderIds"]["Tmdb"].as_str() else {
                    continue;
                };
                let Ok(token) = review_id(kind, tmdb) else {
                    continue;
                };
                if !seen.insert(token.clone()) {
                    continue;
                }
                let Some(entries) = reviews[&token].as_object() else {
                    continue;
                };
                for (owner, review) in entries {
                    let Some(name) = authors.get(owner) else {
                        continue;
                    };
                    let Some(time) = review["updatedAt"].as_str().and_then(utc_ms) else {
                        continue;
                    };
                    items.push(json!({"ActivityType":"Reviewed","UserId":owner,"UserName":name,"Item":activity_item(&row),"Timestamp":time,"Rating":review["rating"],"Content":review["content"]}));
                }
            }
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item["Timestamp"].as_u64()));
    // Undated favorites would otherwise disappear on any busy server.
    let has_more = items.len() > offset + limit;
    if offset > 0 || services::param(&req.query, "offset").is_some() {
        items = items.into_iter().skip(offset).take(limit).collect();
    } else if items.len() > limit {
        let dated = items.partition_point(|entry| entry["Timestamp"].is_u64());
        let reserve = (items.len() - dated).min(limit / 5);
        if dated > limit - reserve {
            items.drain(limit - reserve..dated);
        }
        items.truncate(limit);
    }
    Ok(json!({"items":items,"nextOffset":(has_more && offset+limit<2000).then_some(offset+limit)}))
}
