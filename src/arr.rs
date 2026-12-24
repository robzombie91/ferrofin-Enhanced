// Browser feeds share a common item projection. Do not expose tracker URLs,
// download client paths or the raw instance configuration.
fn arr_feed(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    if req.method != "GET" {
        return Err(405);
    }
    let cfg = compat::config(&host::get_config());
    let param = |key| services::param(&req.query, key).unwrap_or_default();
    if req.path == "/arr/series-slug" {
        let id = param("tvdbId")
            .parse::<u64>()
            .ok()
            .filter(|i| *i > 0)
            .ok_or(400u16)?;
        let data = services::matches(&cfg, "Sonarr", id, upstream_get);
        let slug = data["matches"][0]["titleSlug"].as_str().ok_or(404u16)?;
        return Ok(json!({"titleSlug":slug}));
    }
    let feed = req.path.trim_start_matches("/arr/");
    arr_rows(&cfg, feed, &req.query)
}
fn arr_rows(cfg: &Value, feed: &str, query: &str) -> Result<Value, u16> {
    let param = |key| services::param(query, key).unwrap_or_default();
    let mut items = vec![];
    let mut errors = vec![];
    let mut start = String::new();
    let mut end = String::new();
    if feed == "calendar" {
        start = param("start");
        end = param("end");
        for date in [&start, &end] {
            if !(10..=32).contains(&date.len())
                || !date
                    .bytes()
                    .all(|c| c.is_ascii_digit() || b"-T:.Z+".contains(&c))
            {
                return Err(400);
            }
        }
        if start >= end {
            return Err(400);
        }
    }
    for service in ["Sonarr", "Radarr"] {
        let tv = service == "Sonarr";
        let includes = if tv {
            "includeSeries=true&includeEpisode=true"
        } else {
            "includeMovie=true"
        };
        let suffix = match feed {
            "calendar" => format!(
                "/api/v3/calendar?{includes}&unmonitored=true&start={}&end={}",
                encode_param(&start),
                encode_param(&end)
            ),
            "queue" => format!("/api/v3/queue?{includes}&pageSize=1000"),
            "history" => format!(
                "/api/v3/history?{includes}&pageSize=200&sortKey=date&sortDirection=descending"
            ),
            _ => return Err(404),
        };
        for instance in services::instances(cfg, service)
            .ok_or(500u16)?
            .into_iter()
            .filter(|i| i["Enabled"] != false)
            .take(8)
        {
            let name = instance["Name"].as_str().unwrap_or(service);
            let data = upstream_get(
                instance["Url"].as_str().unwrap_or(""),
                instance["ApiKey"].as_str().unwrap_or(""),
                &suffix,
            );
            let Some(list) = data.as_ref().ok().and_then(|v| {
                if feed == "calendar" {
                    v.as_array()
                } else {
                    v["records"].as_array()
                }
            }) else {
                errors.push(json!({"source":service,"instanceName":name,"message":"Service unavailable or invalid response"}));
                continue;
            };
            for row in list {
                let title = if tv {
                    &row["series"]
                } else if feed == "calendar" {
                    row
                } else {
                    &row["movie"]
                };
                let episode = if feed == "calendar" {
                    row
                } else {
                    &row["episode"]
                };
                let id = row["id"].to_string();
                let size = row["size"].as_f64().unwrap_or(0.);
                let remaining = row["sizeleft"].as_f64().unwrap_or(size);
                let progress = if size > 0. {
                    (100. * (1. - remaining / size)).clamp(0., 100.)
                } else {
                    0.
                };
                let subtitle = if tv {
                    format!(
                        "S{:02}E{:02} - {}",
                        episode["seasonNumber"].as_u64().unwrap_or(0),
                        episode["episodeNumber"].as_u64().unwrap_or(0),
                        episode["title"].as_str().unwrap_or("")
                    )
                } else {
                    title["year"]
                        .as_u64()
                        .map(|y| y.to_string())
                        .unwrap_or_default()
                };
                let image = |kind| {
                    title["images"]
                        .as_array()?
                        .iter()
                        .find(|i| i["coverType"] == kind)?["remoteUrl"]
                        .as_str()
                        .filter(|s| s.starts_with("https://"))
                };
                let mut item = json!({"id":id,"source":service,"instanceName":name,"title":title["title"].as_str().unwrap_or("Unknown"),"subtitle":subtitle,
                    "type":if tv{"Series"}else{"Movie"},"tmdbId":title["tmdbId"],"tvdbId":title["tvdbId"],"imdbId":title["imdbId"],"episodeTvdbId":episode["tvdbId"],
                    "seasonNumber":episode["seasonNumber"],"episodeNumber":episode["episodeNumber"],"episodeTitle":episode["title"],"seriesId":row["seriesId"],
                    "hasFile":row["hasFile"],"monitored":row["monitored"],"posterUrl":image("poster"),"backdropUrl":image("fanart")});
                if feed == "calendar" {
                    let dates: &[(&str, &str)] = if tv {
                        &[("airDateUtc", "Episode")]
                    } else {
                        &[
                            ("inCinemas", "CinemaRelease"),
                            ("physicalRelease", "PhysicalRelease"),
                            ("digitalRelease", "DigitalRelease"),
                        ]
                    };
                    for (field, kind) in dates {
                        if let Some(date) = row[*field].as_str().filter(|s| {
                            s.len() >= 10
                                && s.is_ascii()
                                && s[..10] >= start[..10]
                                && s[..10] <= end[..10]
                        }) {
                            item["id"] = json!(format!("{service}-{name}-{id}-{kind}"));
                            item["releaseDate"] = json!(date);
                            item["releaseType"] = json!(kind);
                            items.push(item.clone())
                        }
                    }
                } else {
                    item["progress"] = json!(progress);
                    for (target, source) in [
                        ("status", "status"),
                        ("totalSize", "size"),
                        ("sizeRemaining", "sizeleft"),
                        ("timeRemaining", "timeleft"),
                        ("eventType", "eventType"),
                        ("date", "date"),
                    ] {
                        item[target] = row[source].clone();
                    }
                    items.push(item)
                }
            }
        }
    }
    if feed == "calendar" {
        return Ok(json!({"events":items,"errors":errors}));
    }
    if feed == "history" {
        items.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
        let take = param("take").parse::<usize>().unwrap_or(20).clamp(1, 50);
        let skip = param("skip").parse::<usize>().unwrap_or(0);
        let pages = items.len().div_ceil(take);
        return Ok(
            json!({"items":items.into_iter().skip(skip).take(take).collect::<Vec<_>>(),"totalPages":pages,"visible":true,"errors":errors}),
        );
    }
    Ok(json!({"items":items,"errors":errors}))
}

fn arr_links(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    if req.method != "GET" {
        return Err(405);
    }
    let cfg = compat::config(&host::get_config());
    let mut result = json!({"movies":{},"series":{}});
    let mut count = 0;
    for (param, name, target) in [
        ("tmdbIds", "Radarr", "movies"),
        ("tvdbIds", "Sonarr", "series"),
    ] {
        for id in services::param(&req.query, param)
            .unwrap_or_default()
            .split(',')
            .filter_map(|s| s.parse::<u64>().ok())
            .filter(|i| *i > 0)
        {
            count += 1;
            if count > 12 {
                return Err(400);
            }
            result[target][id.to_string()] = services::matches(&cfg, name, id, upstream_get);
        }
    }
    if count == 0 {
        return Err(400);
    }
    Ok(result)
}

fn arr_progress(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    let cfg = compat::config(&host::get_config());
    if cfg["ArrSearchEnabled"] != true {
        return Err(404);
    }
    if req.path == "/arr/progress/arrival" {
        if req.method != "GET" {
            return Err(405);
        }
        return arrival(&req.query);
    }
    let (ids, single) = match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/arr/progress/rev") => (vec![], false),
        ("POST", "/arr/progress") => {
            let body = request_json(req, 16384)?;
            let ids = body["ids"]
                .as_array()
                .filter(|a| !a.is_empty() && a.len() <= 200)
                .ok_or(400u16)?;
            (
                ids.iter()
                    .map(|s| item_id(s.as_str().unwrap_or_default()))
                    .collect::<Result<Vec<_>, _>>()?,
                false,
            )
        }
        ("GET", p) if p.starts_with("/arr/progress/item/") => (
            vec![item_id(p.trim_start_matches("/arr/progress/item/"))?],
            true,
        ),
        _ => return Err(404),
    };
    let result = arr_rows(&cfg, "queue", "")?;
    let queue = result["items"].as_array().ok_or(502u16)?;
    if queue.is_empty() && result["errors"].as_array().is_some_and(|e| !e.is_empty()) {
        return Err(502);
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&result.to_string(), &mut hasher);
    let rev = format!("{:x}", std::hash::Hasher::finish(&hasher));
    let next = cfg["DownloadsPollIntervalSeconds"]
        .as_u64()
        .unwrap_or(30)
        .clamp(10, 300);
    let mut rows = vec![];
    if !ids.is_empty() && (single || !queue.is_empty()) {
        let items = local_items(&ids)?;
        for item in items {
            let kind = item["Type"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let id = item_id(item["Id"].as_str().ok_or(502u16)?)?;
            let (provider, field) = match kind.as_str() {
                "movie" => ("Tmdb", "tmdbId"),
                "series" => ("Tvdb", "tvdbId"),
                "episode" => ("Tvdb", "episodeTvdbId"),
                _ => continue,
            };
            let external = item["ProviderIds"][provider]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|i| *i > 0);
            let entry = queue.iter().find(|r| {
                external.is_some()
                    && r[field].as_u64() == external
                    && ((kind == "movie") == (r["source"] == "Radarr"))
            });
            let ready = item["IsPlaceHolder"] != true
                && item["LocationType"] != "Virtual"
                && item["RunTimeTicks"].as_u64().is_some_and(|n| n > 0);
            let progress = entry.map(|r| {
                let mode = match r["status"].as_str() {
                    Some("paused") => "paused",
                    Some("completed") => "almost",
                    Some("delay") => "delayed",
                    _ => "pct",
                };
                json!({"id":id,"mode":mode,"pct":r["progress"],"upgrade":ready})
            });
            if single {
                let key = external.map(|n| format!("{kind}:{n}"));
                return Ok(
                    json!({"id":id,"key":key,"kind":kind,"progress":progress,"ready":ready,"rev":rev,"next":next,"parentId":item["ParentId"]}),
                );
            }
            if let Some(p) = progress {
                rows.push(p)
            }
        }
    }
    if single {
        return Err(404);
    }
    Ok(json!({"items":rows,"rev":rev,"next":next}))
}

// Identify saved instances only. A browser-supplied URL must never receive
// credentials belonging to a different endpoint.
fn identify_instance(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    if req.method != "GET" {
        return Err(405);
    }
    let url = services::param(&req.query, "url").ok_or(400u16)?;
    let base = services::base(&url).ok_or(400u16)?;
    let config = compat::config(&host::get_config());
    for name in ["Sonarr", "Radarr"] {
        for row in services::instances(&config, name).unwrap_or_default() {
            if row["Url"].as_str().and_then(services::base) != Some(base) {
                continue;
            }
            let key = provider_key(&row, "ApiKey")?;
            let info = upstream_get(base, key, "/api/v3/system/status")?;
            let app = info["appName"]
                .as_str()
                .filter(|s| matches!(*s, "Sonarr" | "Radarr"))
                .ok_or(502u16)?;
            return Ok(json!({"reachable":true,"service":app}));
        }
    }
    if config["JellyseerrUrls"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .any(|s| services::base(s.trim()) == Some(base))
    {
        let client = Seerr {
            base,
            key: provider_key(&config, "JellyseerrApiKey")?,
        };
        client.send("status", None, None)?;
        return Ok(json!({"reachable":true,"service":"Seerr"}));
    }
    Err(404)
}

fn arrival(query: &str) -> Result<Value, u16> {
    let old = item_id(&services::param(query, "itemId").ok_or(400u16)?)?;
    let key = services::param(query, "key").ok_or(400u16)?;
    let (kind, external) = key.split_once(':').ok_or(400u16)?;
    let id = external
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(400u16)?;
    let (ty, provider) = match kind {
        "movie" => ("Movie", "Tmdb"),
        "episode" => ("Episode", "Tvdb"),
        "series" => ("Series", "Tvdb"),
        _ => return Err(400),
    };
    let path=format!("Items?Recursive=true&Fields=ProviderIds&IncludeItemTypes={ty}&AnyProviderIdEquals={provider}.{id}&Limit=10");
    let doc: Value =
        serde_json::from_slice(&local_request(&path, &saved_key()?, None)?).map_err(|_| 502u16)?;
    let mut matches = doc["Items"]
        .as_array()
        .ok_or(502u16)?
        .iter()
        .filter(|i| {
            i["Type"] == ty
                && i["ProviderIds"][provider]
                    .as_str()
                    .and_then(|v| v.parse::<u64>().ok())
                    == Some(id)
                && i["IsPlaceHolder"] != true
                && i["LocationType"] != "Virtual"
                && (ty == "Series" || i["RunTimeTicks"].as_u64().is_some_and(|v| v > 0))
        })
        .filter_map(|i| item_id(i["Id"].as_str()?).ok())
        .filter(|n| n != &old);
    let successor = matches.next().filter(|_| matches.next().is_none());
    Ok(json!({"openItemId":successor}))
}
