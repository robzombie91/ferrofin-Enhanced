// Deletion is confined to approved, available Seerr requests. A request must
// still match the plan after all local and remote library checks.
fn watched_identity(request: &Value) -> Option<Value> {
    let media = &request["media"];
    let status = if request["is4k"].as_bool()? {
        "status4k"
    } else {
        "status"
    };
    let kind = request["type"].as_str()?;
    if request["status"] != 2
        || media[status] != 5
        || !matches!(kind, "tv" | "movie")
        || media["mediaType"] != kind
    {
        return None;
    }
    let mut seasons = std::collections::BTreeSet::new();
    if kind == "tv" {
        for row in request["seasons"].as_array()? {
            if row["status"] != 2 || !seasons.insert(row["seasonNumber"].as_u64()?) {
                return None;
            }
        }
        if seasons.is_empty() || seasons.len() > 100 {
            return None;
        }
    }
    let positive = |v: &Value| v.as_u64().filter(|i| *i > 0);
    Some(
        json!({"request":positive(&request["id"])?,"user":positive(&request["requestedBy"]["id"])?,"tmdb":positive(&media["tmdbId"])?,"kind":kind,"seasons":seasons,"is4k":request["is4k"]}),
    )
}

fn season_watched(rows: &[Value], series: &str, season: u64, count: u64) -> bool {
    if count == 0 || count > 5000 {
        return false;
    }
    let seen: std::collections::BTreeSet<_> = rows
        .iter()
        .filter(|row| {
            row["UserData"]["Played"] == true
                && row["Type"] == "Episode"
                && row["IsMissing"] != true
                && row["LocationType"] != "Virtual"
                && row["ParentIndexNumber"] == season
                && row["SeriesId"]
                    .as_str()
                    .is_some_and(|s| compat::same_user(series, s))
        })
        .filter_map(|row| row["IndexNumber"].as_u64())
        .collect();
    (1..=count).all(|episode| seen.contains(&episode))
}

fn request_watched(client: &Seerr, uid: &str, identity: &Value) -> Result<bool, u16> {
    let movie = identity["kind"] == "movie";
    let kind = if movie { "Movie" } else { "Series" };
    let tmdb = identity["tmdb"].as_u64().ok_or(409u16)?;
    let rows = viewer_items(
        uid,
        &format!("IncludeItemTypes={kind}&AnyProviderIdEquals=Tmdb.{tmdb}"),
    )?;
    let mut matches = rows.iter().filter(|r| {
        r["Type"] == kind
            && r["ProviderIds"]["Tmdb"]
                .as_str()
                .and_then(|v| v.parse::<u64>().ok())
                == Some(tmdb)
    });
    if movie {
        return Ok(matches.any(|r| {
            r["UserData"]["Played"] == true
                && r["IsMissing"] != true
                && r["LocationType"] != "Virtual"
        }));
    }
    let Some(series) = matches.next() else {
        return Ok(false);
    };
    if matches.next().is_some() {
        return Ok(false);
    }
    let id = item_id(series["Id"].as_str().ok_or(409u16)?)?;
    let details = client.send(&format!("tv/{tmdb}"), None, None)?;
    if details["id"] != tmdb {
        return Ok(false);
    }
    let episodes = viewer_items(
        uid,
        &format!("IncludeItemTypes=Episode&ParentId={id}&IsMissing=false"),
    )?;
    for season in identity["seasons"].as_array().ok_or(409u16)? {
        let mut matching = details["seasons"]
            .as_array()
            .ok_or(502u16)?
            .iter()
            .filter(|s| s["seasonNumber"] == *season);
        let Some(count) = matching.next().and_then(|s| s["episodeCount"].as_u64()) else {
            return Ok(false);
        };
        if matching.next().is_some()
            || !season_watched(&episodes, &id, season.as_u64().ok_or(409u16)?, count)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn remove_watched_requests() -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["JellyseerrEnabled"] != true || cfg["FerrofinRemoveWatchedRequests"] != true {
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
    let accounts = client.complete_list(None, false)?;
    let users = accounts["results"].as_array().ok_or(502u16)?;
    let requests = client.complete_list(None, true)?;
    let mut removed = 0;
    let mut errors = vec![];
    for row in requests["results"].as_array().ok_or(502u16)? {
        let Some(identity) = watched_identity(row) else {
            continue;
        };
        let Some(raw) = users
            .iter()
            .find(|u| u["id"] == identity["user"])
            .and_then(|u| u["jellyfinUserId"].as_str())
        else {
            continue;
        };
        let Ok(uid) = item_id(raw) else {
            continue;
        };
        if cfg["JellyseerrImportBlockedUsers"]
            .as_str()
            .unwrap_or_default()
            .split([',', '\r', '\n'])
            .any(|v| compat::same_user(&uid, v.trim()))
        {
            continue;
        }
        if users
            .iter()
            .filter(|u| {
                u["jellyfinUserId"]
                    .as_str()
                    .is_some_and(|s| compat::same_user(s, &uid))
            })
            .count()
            != 1
        {
            continue;
        }
        let result = (|| -> Result<bool, u16> {
            if !unrestricted_viewer(&uid)? || !request_watched(&client, &uid, &identity)? {
                return Ok(false);
            }
            let path = format!("request/{}", identity["request"]);
            if watched_identity(&client.send(&path, None, None)?).as_ref() != Some(&identity) {
                return Ok(false);
            }
            client.call("DELETE", &path, None, None)?;
            Ok(true)
        })();
        match result {
            Ok(true) => removed += 1,
            Ok(false) => (),
            Err(code) => errors.push(json!({"request":identity["request"],"status":code})),
        }
    }
    Ok(json!({"removed":removed,"errors":errors}))
}
