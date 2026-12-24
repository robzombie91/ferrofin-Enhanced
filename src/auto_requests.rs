// Only playback events backed by a library item may initiate an automatic request.
// A fresh dashboard opt-in is required even if the old C# setting is present.
fn next_movie(parts: &[Value], current: u64, today: &str, released_only: bool) -> Option<u64> {
    let mut films = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for part in parts {
        let id = part["id"].as_u64().filter(|n| *n > 0)?;
        if !seen.insert(id) {
            return None;
        }
        let date = part["release_date"].as_str().unwrap_or_default();
        if date.len() != 10 || utc_ms(&format!("{date}T00:00:00Z")).is_none() {
            continue;
        }
        films.push((date, id, part["adult"] == true));
    }
    films.sort_unstable();
    let pos = films.iter().position(|f| f.1 == current)?;
    let (date, id, adult) = *films.get(pos + 1)?;
    if adult
        || (released_only && date > today)
        || films[pos].0 == date
        || films.get(pos + 2).is_some_and(|f| f.0 == date)
    {
        return None;
    }
    Some(id)
}
fn advance_season(
    rows: &[Value],
    series: &str,
    season: u64,
    episode: u64,
    total: u64,
    cfg: &Value,
) -> bool {
    if season == 0
        || episode == 0
        || episode > total
        || total > 5000
        || total - episode
            > cfg["AutoSeasonRequestThresholdValue"]
                .as_u64()
                .unwrap_or(2)
                .clamp(1, 20)
    {
        return false;
    }
    cfg["AutoSeasonRequestRequireAllWatched"] != true
        || episode == 1
        || season_watched(rows, series, season, episode - 1)
}
fn auto_request(cfg: &Value, event: &Value, name: &str) -> Result<(), u16> {
    let movie = cfg["FerrofinAutoMovieRequests"] == true;
    let season = cfg["FerrofinAutoSeasonRequests"] == true;
    if cfg["JellyseerrEnabled"] != true
        || !(movie || season)
        || !event["Item"]["ExtraType"].is_null()
    {
        return Ok(());
    }
    let uid = item_id(event["UserId"].as_str().ok_or(400u16)?)?;
    let id = item_id(event["ItemId"].as_str().ok_or(400u16)?)?;
    if !event["Item"]["Id"]
        .as_str()
        .is_some_and(|v| compat::same_user(v, &id))
    {
        return Ok(());
    }
    let start = name == "PlaybackStart";
    let trigger = cfg["AutoMovieRequestTriggerType"]
        .as_str()
        .unwrap_or("OnMinutesWatched");
    let mut movie_due = movie && start && matches!(trigger, "Both" | "OnStart");
    if movie && matches!(trigger, "Both" | "OnMinutesWatched") {
        let session = event["SessionId"]
            .as_str()
            .filter(|s| valid_id(s))
            .ok_or(400u16)?;
        // Cap per-account timers even if a client leaves without a stop.
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        session.hash(&mut hasher);
        let key = format!("fe:movie-timer:{uid}:{}", hasher.finish() % 8);
        let now = now_ms();
        let position = event["PositionTicks"].as_u64().unwrap_or(0);
        if start {
            store_doc(
                &key,
                &json!({"session":session,"item":id,"at":now,"position":position}),
            )?;
        } else {
            let timer = state_doc(&key, Value::Null)?;
            if timer["session"] == session && timer["item"] == id {
                let elapsed = now.saturating_sub(timer["at"].as_u64().unwrap_or(now));
                let minutes = cfg["AutoMovieRequestMinutesWatched"]
                    .as_u64()
                    .unwrap_or(20)
                    .clamp(1, 180);
                movie_due = elapsed >= minutes * 60000
                    && elapsed < 86400000
                    && position.saturating_sub(timer["position"].as_u64().unwrap_or(position))
                        >= minutes * 600000000;
                if movie_due || name == "PlaybackStopped" {
                    host::set_state(&key, None).map_err(|_| 507u16)?;
                }
            }
        }
    }
    if !(movie_due || season && name != "PlaybackProgress") {
        return Ok(());
    }
    if cfg["JellyseerrImportBlockedUsers"]
        .as_str()
        .unwrap_or_default()
        .split([',', '\r', '\n'])
        .any(|s| compat::same_user(&uid, s.trim()))
        || !unrestricted_viewer(&uid)?
    {
        return Ok(());
    }
    let rows = viewer_items(&uid, &format!("Ids={id}"))?;
    let Some(item) = rows.iter().find(|row| {
        row["Id"]
            .as_str()
            .is_some_and(|v| compat::same_user(v, &id))
    }) else {
        return Ok(());
    };
    let is_movie = match item["Type"].as_str() {
        Some("Movie") if movie_due => true,
        Some("Episode") if season && name != "PlaybackProgress" => false,
        _ => return Ok(()),
    };
    let client = Seerr {
        base: cfg["JellyseerrUrls"]
            .as_str()
            .and_then(|v| v.lines().map(str::trim).find(|s| !s.is_empty()))
            .and_then(services::base)
            .ok_or(503u16)?,
        key: provider_key(cfg, "JellyseerrApiKey")?,
    };
    let Some((account, Some(perms))) = client.linked(&uid)? else {
        return Ok(());
    };
    if perms & (2 | 32 | if is_movie { 262144 } else { 524288 }) == 0 {
        return Ok(());
    }
    let tmdb = |v: &Value| {
        v["ProviderIds"]["Tmdb"]
            .as_str()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|n| *n > 0)
            .ok_or(404u16)
    };
    let request = if is_movie {
        let current = tmdb(item)?;
        let key = provider_key(cfg, "TMDB_API_KEY")?;
        let movie = tmdb_fetch(&format!("movie/{current}"), key)?;
        let Some(collection) = movie["belongs_to_collection"]["id"].as_u64() else {
            return Ok(());
        };
        if movie["id"] != current {
            return Err(409);
        }
        let data = tmdb_fetch(&format!("collection/{collection}"), key)?;
        if data["id"] != collection {
            return Err(409);
        }
        let Some(next) = next_movie(
            data["parts"].as_array().ok_or(502u16)?,
            current,
            &iso_date(now_ms())[..10],
            cfg["AutoMovieRequestCheckReleaseDate"] != false,
        ) else {
            return Ok(());
        };
        if viewer_items(
            &uid,
            &format!("IncludeItemTypes=Movie&AnyProviderIdEquals=Tmdb.{next}"),
        )?
        .iter()
        .any(|r| r["Type"] == "Movie" && tmdb(r) == Ok(next))
        {
            return Ok(());
        }
        let detail = client.send(&format!("movie/{next}"), Some(account), None)?;
        if detail["id"] != next
            || detail["adult"] == true
            || !(detail["mediaInfo"].is_null() || detail["mediaInfo"]["status"] == 1)
        {
            return Ok(());
        }
        let mut body = json!({"mediaType":"movie","mediaId":next});
        match cfg["AutoMovieRequestQualityMode"].as_str() {
            Some("custom") => {
                if perms & (2 | 16 | 8192) == 0 {
                    return Ok(());
                }
                body["serverId"] = json!(cfg["AutoMovieRequestCustomServerId"]
                    .as_u64()
                    .ok_or(409u16)?);
                body["profileId"] = json!(cfg["AutoMovieRequestCustomProfileId"]
                    .as_u64()
                    .filter(|v| *v > 0)
                    .ok_or(409u16)?);
                if cfg["AutoMovieRequestCustomRootFolder"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                {
                    body["rootFolder"] = cfg["AutoMovieRequestCustomRootFolder"].clone();
                }
            }
            Some("original") if perms & (2 | 16 | 8192) != 0 => {
                let old = client.send(&format!("movie/{current}"), Some(account), None)?;
                if let Some(r) = old["mediaInfo"]["requests"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|r| {
                        r["requestedBy"]["id"] == account
                            && r["status"] == 2
                            && r["profileId"].is_u64()
                            && r["serverId"].is_u64()
                    })
                {
                    if r["is4k"] != true || cfg["AutoMovieRequestFallbackOn4k"] == false {
                        for k in ["serverId", "profileId", "is4k"] {
                            if !r[k].is_null() {
                                body[k] = r[k].clone();
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        body
    } else {
        let series = item_id(item["SeriesId"].as_str().ok_or(404u16)?)?;
        let n = item["ParentIndexNumber"]
            .as_u64()
            .filter(|n| *n > 0 && *n < 9999)
            .ok_or(404u16)?;
        let ep = item["IndexNumber"].as_u64().ok_or(404u16)?;
        let shows = viewer_items(&uid, &format!("Ids={series}"))?;
        let Some(show) = shows.iter().find(|r| {
            r["Type"] == "Series"
                && r["Id"]
                    .as_str()
                    .is_some_and(|s| compat::same_user(s, &series))
        }) else {
            return Ok(());
        };
        let external = tmdb(show)?;
        let data = client.send(&format!("tv/{external}"), Some(account), None)?;
        if data["id"] != external
            || data["mediaInfo"]["status"] == 5
            || data["mediaInfo"]["requests"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| {
                    matches!(r["status"].as_u64(), Some(1 | 2))
                        && r["seasons"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|s| s["seasonNumber"] == n + 1)
                })
        {
            return Ok(());
        }
        let seasons = data["seasons"].as_array().ok_or(502u16)?;
        let count = |v: u64| {
            seasons
                .iter()
                .find(|s| s["seasonNumber"] == v)
                .and_then(|s| s["episodeCount"].as_u64())
                .unwrap_or(0)
        };
        if count(n + 1) == 0
            || data["mediaInfo"]["seasons"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|s| s["seasonNumber"] == n + 1 && s["status"] != 1)
        {
            return Ok(());
        }
        let rows = viewer_items(
            &uid,
            &format!("IncludeItemTypes=Episode&ParentId={series}&IsMissing=false"),
        )?;
        if rows.iter().any(|r| {
            r["ParentIndexNumber"] == n + 1
                && r["SeriesId"]
                    .as_str()
                    .is_some_and(|s| compat::same_user(s, &series))
        }) {
            return Ok(());
        }
        if !advance_season(&rows, &series, n, ep, count(n), cfg) {
            return Ok(());
        }
        json!({"mediaType":"tv","mediaId":external,"seasons":[n+1]})
    };
    let marker = format!(
        "{}:{}:{}",
        request["mediaType"], request["mediaId"], request["seasons"]
    );
    let key = format!("fe:auto-requests:{uid}");
    let now = now_ms();
    let mut recent = state_doc(&key, json!({}))?;
    let map = recent.as_object_mut().ok_or(500u16)?;
    map.retain(|_, t| t.as_u64().is_some_and(|t| t > now));
    if map.contains_key(&marker) || map.len() >= 64 {
        return Ok(());
    }
    map.insert(marker, json!(now + 86400000));
    store_doc(&key, &recent)?;
    // Reuse the interactive request validation, linked identity and spoiler guard.
    let req = PluginRequest {
        method: "POST".into(),
        path: "/jellyseerr/request".into(),
        query: String::new(),
        is_admin: false,
        is_authenticated: true,
        user_id: Some(uid.clone()),
        headers: json_headers(),
        body: Some(serde_json::to_vec(&request).unwrap()),
    };
    seerr_request(&req, &uid, "request")?;
    Ok(())
}
