// Ferrofin v1.6.1 forwards unfiltered LibraryUpdateInfo batches. Never
// project the event itself to a client or infer access from its item IDs.
fn plugin_event(name: &str, raw: &str) -> Result<(), u16> {
    let normal = standard_event(name, raw);
    if matches!(
        name,
        "PlaybackStart" | "PlaybackProgress" | "PlaybackStopped"
    ) {
        let cfg = compat::config(&host::get_config());
        if cfg["FerrofinAutoMovieRequests"] == true || cfg["FerrofinAutoSeasonRequests"] == true {
            let event = serde_json::from_str(raw).map_err(|_| 400u16)?;
            return normal.and(auto_request(&cfg, &event, name));
        }
    }
    normal
}
fn standard_event(name: &str, raw: &str) -> Result<(), u16> {
    if !matches!(name, "LibraryChanged" | "PlaybackStart" | "PlaybackStopped") {
        return Ok(());
    }
    let event: Value = serde_json::from_str(raw).map_err(|_| 400u16)?;
    let cfg = compat::config(&host::get_config());
    if name == "LibraryChanged" {
        let ids = |key: &str| {
            event[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| item_id(v.as_str()?).ok())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let mut added = ids("ItemsAdded");
        let removed = ids("ItemsRemoved");
        let mut changed = ids("ItemsUpdated");
        if !added.is_empty() || !removed.is_empty() || !changed.is_empty() {
            if cfg["TagCacheViewerMode"] == true {
                let epoch = state_doc(TAG_EPOCH, json!(0))?.as_u64().unwrap_or(0);
                store_doc(TAG_EPOCH, &json!(now_ms().max(epoch.saturating_add(1))))?;
            }
            let mut index = cache_index()?;
            if index["pages"].as_u64().unwrap_or(0) > 0 {
                let full = index["dirty"] == true && !index["changed"].is_array();
                changed.extend(
                    index["changed"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| item_id(v.as_str()?).ok()),
                );
                index["changed"] =
                    if full || !added.is_empty() || !removed.is_empty() || changed.len() > 80 {
                        Value::Null
                    } else {
                        json!(changed)
                    };
                index["dirty"] = json!(true);
                store_doc(TAG_INDEX, &index)?;
            }
        }
        added.retain(|id| !removed.contains(id));
        if added.is_empty() || host::get_state(SERVER_KEY).is_none() {
            return Ok(());
        }
        let added: Vec<_> = added.into_iter().collect();
        let guard = if cfg["SpoilerBlurEnabled"] == true {
            guard_additions(&cfg, &added)
        } else {
            Ok(())
        };
        let sync = if (cfg["SyncJellyseerrWatchlist"] == true
            || cfg["AddRequestedMediaToWatchlist"] == true)
            && cfg["JellyseerrEnabled"] == true
        {
            sync_pass(WatchPass::Import, Some(&added)).map(|_| ())
        } else {
            Ok(())
        };
        return guard.and(sync);
    }
    if cfg["AnalyticsEnabled"] == true
        && cfg["AnalyticsShareUsageCounts"] == true
        && host::get_state(SERVER_KEY).is_some()
    {
        // Statistics are optional and cannot prevent playback automations.
        let _ = resume_usage(&event, name == "PlaybackStopped");
    }
    if name == "PlaybackStopped" {
        if cfg["ActivityFeedEnabled"] == true
            && cfg["ActivityFeedShowWatched"] == true
            && cfg["ActivityFeedPlaybackHistory"] == true
        {
            let uid = item_id(event["UserId"].as_str().ok_or(400u16)?)?;
            let id = item_id(event["ItemId"].as_str().ok_or(400u16)?)?;
            if event["Item"]["Id"]
                .as_str()
                .is_some_and(|v| compat::same_user(v, &id))
            {
                remember_playback(&uid, &id)?;
            }
        }
        return Ok(());
    }
    let first = cfg["SpoilerBlurEnabled"] == true
        && cfg["SpoilerAutoEnableOnFirstPlay"] == true
        && cfg["SpoilerAutoEnableSeries"] == true;
    let remind = cfg["MaintenanceModeRemindOnPlayback"] == true;
    if !(first || remind) || host::get_state(SERVER_KEY).is_none() {
        return Ok(());
    }
    let user = item_id(event["UserId"].as_str().ok_or(400u16)?)?;
    let id = item_id(event["ItemId"].as_str().ok_or(400u16)?)?;
    if !event["Item"]["Id"]
        .as_str()
        .is_some_and(|s| compat::same_user(s, &id))
    {
        return Ok(());
    }
    let notice = if remind {
        playback_notice(&cfg, &user, &id, &event)
    } else {
        Ok(())
    };
    if first
        && event["PositionTicks"].as_i64().unwrap_or_default() == 0
        && unrestricted_viewer(&user)?
    {
        first_episode(&cfg, &user, &id)?;
    }
    notice
}

fn playback_notice(cfg: &Value, user: &str, id: &str, event: &Value) -> Result<(), u16> {
    let state = maintenance_state()?;
    if state["IsActive"] != true {
        return Ok(());
    }
    let affected = cfg["MaintenanceModeAffectedUsers"].as_str().ok_or(400u16)?;
    if affected != "all"
        && !serde_json::from_str::<Vec<String>>(affected)
            .map_err(|_| 400u16)?
            .iter()
            .any(|u| compat::same_user(u, user))
    {
        return Ok(());
    }
    let session = event["SessionId"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or(400u16)?;
    let now = now_ms();
    let mut sent = state_doc("fe:reminders", json!({}))?;
    let entries = sent.as_object_mut().ok_or(500u16)?;
    entries.retain(|_, v| v.as_u64().is_some_and(|t| now.saturating_sub(t) < 300000));
    if entries.contains_key(session) {
        return Ok(());
    }
    let key = saved_key()?;
    let account: Value =
        serde_json::from_slice(&local_request(&format!("Users/{user}"), &key, None)?)
            .map_err(|_| 502u16)?;
    if account["Policy"]["IsAdministrator"] != false
        || account["Policy"]["IsDisabled"] != false
        || !account["Id"]
            .as_str()
            .is_some_and(|s| compat::same_user(s, user))
    {
        return Ok(());
    }
    // A queued start can arrive after a device has changed users or items.
    if !local_list("Sessions", &key)?.iter().any(|s| {
        s["Id"] == session
            && s["UserId"]
                .as_str()
                .is_some_and(|v| compat::same_user(v, user))
            && s["NowPlayingItem"]["Id"]
                .as_str()
                .is_some_and(|v| compat::same_user(v, id))
    }) {
        return Ok(());
    }
    let template = state["NotificationMessage"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| state["Message"].as_str())
        .unwrap_or("Server maintenance");
    let left = state["deadline"]
        .as_u64()
        .map(|end| format!("{} min", end.saturating_sub(now).div_ceil(60000)))
        .unwrap_or_default();
    let text = template
        .replace("{countdown}", &left)
        .replace("{ends_at}", state["EndsAt"].as_str().unwrap_or(""));
    let msg = json!({"Header":"Server Maintenance","Text":text.chars().take(2000).collect::<String>(),"TimeoutMs":10000});
    local_request(&format!("Sessions/{session}/Message"), &key, Some(msg))?;
    entries.insert(session.into(), json!(now));
    store_doc("fe:reminders", &sent)
}

fn scoped_titles(cfg: &Value, uid: &str, ids: &[String]) -> Result<Vec<Value>, u16> {
    let mut out = vec![];
    for parent in guard_parents(cfg)? {
        let scope = if parent.is_empty() {
            String::new()
        } else {
            format!("&ParentId={parent}")
        };
        for batch in ids.chunks(80) {
            let rows = viewer_items(
                uid,
                &format!(
                    "Ids={}&IncludeItemTypes=Movie,Series{scope}",
                    batch.join(",")
                ),
            )?;
            out.extend(rows.into_iter().filter(|row| {
                row["Id"]
                    .as_str()
                    .is_some_and(|id| batch.iter().any(|v| compat::same_user(v, id)))
            }));
        }
    }
    Ok(out)
}
fn first_episode(cfg: &Value, uid: &str, id: &str) -> Result<(), u16> {
    let rows = viewer_items(uid, &format!("Ids={id}&IncludeItemTypes=Episode"))?;
    let Some(ep) = rows
        .iter()
        .find(|ep| ep["Id"].as_str().is_some_and(|v| compat::same_user(v, id)))
    else {
        return Ok(());
    };
    // SessionManager records the start (incrementing PlayCount) before publication.
    if ep["Type"] != "Episode"
        || ep["ParentIndexNumber"] != 1
        || ep["IndexNumber"] != 1
        || ep["UserData"]["Played"] != false
        || ep["UserData"]["PlayCount"] != 1
    {
        return Ok(());
    }
    let series = item_id(ep["SeriesId"].as_str().ok_or(502u16)?)?;
    let rows = scoped_titles(cfg, uid, std::slice::from_ref(&series))?;
    if !rows.iter().any(|row| {
        row["Type"] == "Series"
            && row["UserData"]["Played"] == false
            && row["UserData"]["PlayedPercentage"].as_f64().unwrap_or(0.) == 0.
    }) {
        return Ok(());
    }
    let (key, mut data) = guard_doc(uid)?;
    if data["Series"].get(&series).is_none() && data["OptOut"].get(&series).is_none() {
        data["Series"][series] = json!({});
        store_doc(&key, &data)?;
    }
    Ok(())
}

fn guard_additions(cfg: &Value, ids: &[String]) -> Result<(), u16> {
    let mut failed = false;
    for account in local_list("Users", &saved_key()?)? {
        let Some(raw) = account["Id"].as_str() else {
            continue;
        };
        if account["Policy"]["IsDisabled"] == true {
            continue;
        }
        let result = (|| -> Result<(), u16> {
            let uid = item_id(raw)?;
            let (key, mut data) = guard_doc(raw)?;
            if cfg["SpoilerAutoEnableOnLibraryAdd"] != true
                && data["PendingTmdb"].as_object().is_none_or(|p| p.is_empty())
            {
                return Ok(());
            }
            if account["Policy"]["IsAdministrator"] != true && !unrestricted_viewer(&uid)? {
                return Ok(());
            }
            let mut changed = false;
            for row in scoped_titles(cfg, &uid, ids)? {
                let (kind, media, flag) = match row["Type"].as_str() {
                    Some("Movie") => ("Movies", "movie", "SpoilerAutoEnableMovies"),
                    Some("Series") => ("Series", "tv", "SpoilerAutoEnableSeries"),
                    _ => continue,
                };
                if row["UserData"]["Played"] != false {
                    continue;
                }
                let id = item_id(row["Id"].as_str().ok_or(502u16)?)?;
                let pending = row["ProviderIds"]["Tmdb"]
                    .as_str()
                    .and_then(|v| v.parse::<u64>().ok())
                    .map(|v| format!("{media}:{v}"));
                let requested = pending.is_some_and(|p| {
                    data["PendingTmdb"]
                        .as_object_mut()
                        .and_then(|map| map.remove(&p))
                        .is_some()
                });
                changed |= requested;
                if !requested && (cfg["SpoilerAutoEnableOnLibraryAdd"] != true || cfg[flag] != true)
                {
                    continue;
                }
                if data[kind].get(&id).is_none() && data["OptOut"].get(&id).is_none() {
                    data[kind][id] = json!({});
                    changed = true;
                }
            }
            if changed {
                store_doc(&key, &data)?;
            }
            Ok(())
        })();
        failed |= result.is_err();
    }
    if failed {
        Err(502)
    } else {
        Ok(())
    }
}

// Count only a confirmed transition from resumable to finished. Never infer a
// removal from a stop alone, a manual hide, or a missing item.
fn resume_usage(event: &Value, stop: bool) -> Result<(), u16> {
    use std::hash::{Hash, Hasher};
    let uid = item_id(event["UserId"].as_str().ok_or(400u16)?)?;
    let id = item_id(event["ItemId"].as_str().ok_or(400u16)?)?;
    if !event["Item"]["Id"]
        .as_str()
        .is_some_and(|s| compat::same_user(s, &id))
    {
        return Ok(());
    }
    let session = event["SessionId"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or(400u16)?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (&uid, &id, session).hash(&mut hash);
    let digest = hash.finish();
    let key = format!("fe:resume:{}", digest % 64);
    if stop {
        let before = state_doc(&key, Value::Null)?;
        if before["digest"] != digest || before["expires"].as_u64().unwrap_or(0) <= now_ms() {
            return Ok(());
        }
        host::set_state(&key, None).map_err(|_| 507u16)?;
    }
    let filter = if stop {
        format!("Ids={id}")
    } else {
        format!("Ids={id}&Filters=IsResumable")
    };
    let rows = activity_rows(&uid, &saved_key()?, &filter, 1)?;
    let Some(row) = rows
        .iter()
        .find(|r| r["Id"].as_str().is_some_and(|s| compat::same_user(s, &id)))
    else {
        return Ok(());
    };
    let data = &row["UserData"];
    if !stop
        && data["Played"] == false
        && data["PlaybackPositionTicks"]
            .as_u64()
            .is_some_and(|n| n > 0)
    {
        store_doc(&key, &json!({"digest":digest,"expires":now_ms()+86400000}))?;
    } else if stop && data["Played"] == true && data["PlaybackPositionTicks"] == 0 {
        let mut counts = state_doc("fe:usage", json!({}))?;
        let field = "continue_watching.auto_removed";
        counts[field] = json!(counts[field].as_u64().unwrap_or_default().saturating_add(1));
        store_doc("fe:usage", &counts)?;
    }
    Ok(())
}
