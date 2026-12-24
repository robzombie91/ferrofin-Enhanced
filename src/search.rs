fn local_items(ids: &[String]) -> Result<Vec<Value>, u16> {
    fetch_local_items(ids, "ProviderIds")
}
fn progress_items(ids: &[String]) -> Result<Vec<Value>, u16> {
    fetch_local_items(ids, "ProviderIds,ParentId,MediaSources")
}
fn fetch_local_items(ids: &[String], fields: &str) -> Result<Vec<Value>, u16> {
    if ids.is_empty() || ids.len() > 200 {
        return Err(400);
    }
    let ids = ids
        .iter()
        .map(|id| item_id(id))
        .collect::<Result<Vec<_>, _>>()?;
    let path = format!(
        "Items?Recursive=true&Fields={fields}&Ids={}&Limit={}",
        ids.join(","),
        ids.len()
    );
    let mut doc: Value =
        serde_json::from_slice(&local_request(&path, &saved_key()?, None)?).map_err(|_| 502u16)?;
    let mut items = std::mem::take(doc["Items"].as_array_mut().ok_or(502u16)?);
    items.retain(|i| {
        i["Id"]
            .as_str()
            .is_some_and(|s| ids.iter().any(|id| compat::same_user(id, s)))
    });
    Ok(items)
}
fn local_item(id: &str) -> Result<Value, u16> {
    local_items(&[id.to_string()])?.pop().ok_or(404)
}
struct SearchInstance {
    name: String,
    url: String,
    key: String,
}
impl SearchInstance {
    fn get(&self, path: &str) -> Result<Value, u16> {
        upstream_get(&self.url, &self.key, &format!("/api/v3/{path}"))
    }
    fn write(&self, method: &str, path: &str, body: Value) -> Result<Value, u16> {
        let reply = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
            method: method.into(),
            url: format!("{}/api/v3/{path}", self.url),
            headers: vec![
                ("X-Api-Key".into(), self.key.clone()),
                ("Content-Type".into(), "application/json".into()),
            ],
            body: Some(serde_json::to_vec(&body).unwrap()),
        })
        .map_err(|_| 502u16)?;
        if !(200..300).contains(&reply.status) {
            return Err(502);
        }
        Ok(serde_json::from_slice(&reply.body).unwrap_or(Value::Null))
    }
    fn choices(&self) -> Result<Value, u16> {
        let profiles = self.get("qualityprofile")?;
        let folders = self.get("rootfolder")?;
        let profiles: Vec<_> = profiles
            .as_array()
            .ok_or(502u16)?
            .iter()
            .map(|p| json!({"id":p["id"],"name":p["name"]}))
            .collect();
        let folders: Vec<_> = folders
            .as_array()
            .ok_or(502u16)?
            .iter()
            .map(|f| json!({"path":f["path"],"freeSpace":f["freeSpace"]}))
            .collect();
        Ok(json!({"qualityProfiles":profiles,"rootFolders":folders}))
    }
}
fn arr_search(req: &PluginRequest, user: &str, action: &str) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    let cfg = compat::config(&host::get_config());
    if cfg["ArrSearchEnabled"] != true {
        return Err(403);
    }
    let manage = cfg["ArrSearchManageEnabled"] == true;
    if matches!(action, "monitor" | "add" | "add-options") && !manage {
        return Err(403);
    }
    let body = match (req.method.as_str(), action) {
        ("GET", "context" | "add-options" | "status" | "releases") => {
            json!({"itemId":services::param(&req.query,"itemId"),"instanceName":services::param(&req.query,"instanceName")})
        }
        ("POST", "auto" | "monitor" | "add" | "grab") => request_json(req, 16384)?,
        _ => return Err(405),
    };
    let id = item_id(body["itemId"].as_str().ok_or(400u16)?)?;
    let item = local_item(&id)?;
    let kind = match item["Type"].as_str() {
        Some("Movie") => "movie",
        Some("Series") => "series",
        Some("Season") => "season",
        Some("Episode") => "episode",
        _ => return Err(400),
    };
    let movie = kind == "movie";
    let season = if kind == "season" {
        item["IndexNumber"].as_u64()
    } else {
        item["ParentIndexNumber"].as_u64()
    };
    let episode = item["IndexNumber"].as_u64();
    if matches!(kind, "episode" | "season") && season.is_none() {
        return Err(400);
    }
    let parent = if matches!(kind, "season" | "episode") {
        local_item(item["SeriesId"].as_str().ok_or(404u16)?)?
    } else {
        item.clone()
    };
    let (service, resource, field, provider) = if movie {
        ("Radarr", "movie", "tmdbId", "Tmdb")
    } else {
        ("Sonarr", "series", "tvdbId", "Tvdb")
    };
    let external = parent["ProviderIds"][provider]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or(404u16)?;
    let mut instances = vec![];
    for i in services::instances(&cfg, service)
        .ok_or(500u16)?
        .into_iter()
        .filter(|i| i["Enabled"] != false)
        .take(8)
    {
        let name = i["Name"].as_str().unwrap_or(service).to_owned();
        let url = i["Url"]
            .as_str()
            .and_then(services::base)
            .ok_or(400u16)?
            .to_owned();
        let key = provider_key(&i, "ApiKey")?.to_owned();
        if instances.iter().any(|x: &SearchInstance| x.name == name) {
            return Err(409);
        }
        instances.push(SearchInstance { name, url, key });
    }
    // Allow concurrent searches without retaining an unbounded listing per title.
    let slot = u128::from_str_radix(&id, 16).map_err(|_| 400u16)? % 8;
    let cache = format!("fe:release:{user}:{slot}");
    let mut listing = if action == "grab" {
        state_doc(&cache, json!({}))?
    } else {
        json!({})
    };
    let chosen = if action == "grab" {
        listing["instanceName"].as_str().map(str::to_owned)
    } else {
        body["instanceName"].as_str().map(str::to_owned)
    };
    let mut targets = vec![];
    let mut errors = vec![];
    let mut addable = vec![];
    let mut dispatched = vec![];
    let mut rows = vec![];
    let app = service.to_lowercase();
    for inst in &instances {
        if let Some(name) = &chosen {
            if name != &inst.name {
                continue;
            }
        } else if !matches!(action, "context" | "status" | "auto") {
            return Err(400);
        }
        let name = &inst.name;
        let result = inst.get(&format!("{resource}?{field}={external}"));
        let Some(list) = result.as_ref().ok().and_then(Value::as_array) else {
            errors.push(json!({"instanceName":name,"reason":"Lookup failed"}));
            continue;
        };
        let revision = format!("{}:{external}", inst.url);
        if body["revision"].as_str().is_some_and(|r| r != revision) {
            return Err(409);
        }
        let mut matches = list.iter().filter(|x| x[field].as_u64() == Some(external));
        let first = matches.next();
        if matches.next().is_some() {
            return Err(409);
        }
        let Some(found) = first else {
            if !matches!(kind, "movie" | "series") {
                continue;
            }
            addable.push(name);
            if matches!(action, "add-options" | "add") {
                let mut options = inst.choices()?;
                if action == "add-options" {
                    options["instanceName"] = json!(name);
                    options["service"] = json!(app);
                    options["revision"] = json!(revision);
                    if movie {
                        options["minimumAvailabilityOptions"] =
                            json!(["announced", "inCinemas", "released"])
                    }
                    return Ok(options);
                }
                let profile = body["qualityProfileId"].as_u64().ok_or(400u16)?;
                let root = body["rootFolderPath"].as_str().ok_or(400u16)?;
                if !options["qualityProfiles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["id"] == profile)
                    || !options["rootFolders"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|f| f["path"] == root)
                {
                    return Err(400);
                }
                let lookup = if movie {
                    format!("movie/lookup/tmdb?tmdbId={external}")
                } else {
                    format!("series/lookup?term=tvdb:{external}")
                };
                let mut data = inst.get(&lookup)?;
                if let Some(a) = data.as_array() {
                    data = a
                        .iter()
                        .find(|x| x[field] == external)
                        .cloned()
                        .ok_or(404u16)?
                }
                if data[field] != external {
                    return Err(409);
                }
                data["qualityProfileId"] = json!(profile);
                data["rootFolderPath"] = json!(root);
                data["monitored"] = json!(body["monitored"] != false);
                let search = body["searchOnAdd"] != false;
                if movie {
                    data["minimumAvailability"] = json!(body["minimumAvailability"]
                        .as_str()
                        .filter(|s| matches!(*s, "announced" | "inCinemas" | "released"))
                        .unwrap_or("released"));
                    data["addOptions"] = json!({"searchForMovie":search});
                } else {
                    if let Some(t) = body["seriesType"]
                        .as_str()
                        .filter(|s| matches!(*s, "standard" | "anime" | "daily"))
                    {
                        data["seriesType"] = json!(t)
                    }
                    data["addOptions"] = json!({"searchForMissingEpisodes":search});
                }
                let added = inst.write("POST", resource, data)?;
                return Ok(json!({"ok":true,"arrId":added["id"]}));
            }
            continue;
        };
        let arr_id = found["id"].as_u64().ok_or(502u16)?;
        let mut episode_id = None;
        let mut tracked = found;
        let episodes;
        if kind == "episode" {
            episodes = inst.get(&format!(
                "episode?seriesId={arr_id}&seasonNumber={}",
                season.unwrap()
            ))?;
            tracked = episodes
                .as_array()
                .ok_or(502u16)?
                .iter()
                .find(|e| {
                    e["seasonNumber"].as_u64() == season
                        && e["episodeNumber"].as_u64() == episode
                        && episode.is_some()
                })
                .ok_or(404u16)?;
            episode_id = Some(tracked["id"].as_u64().ok_or(502u16)?);
        } else if kind == "season" {
            tracked = found["seasons"]
                .as_array()
                .ok_or(502u16)?
                .iter()
                .find(|s| s["seasonNumber"].as_u64() == season)
                .ok_or(404u16)?;
        }
        targets.push(json!({"instanceName":name,"revision":revision,"service":app,"monitored":tracked["monitored"],"hasFile":tracked["hasFile"]==true,
            "episodeCount":tracked["statistics"]["episodeCount"],"episodeFileCount":tracked["statistics"]["episodeFileCount"]}));
        match action {
            "context" => {}
            "status" => {
                let queue = inst.get("queue?pageSize=1000&includeEpisode=true")?;
                for r in queue["records"].as_array().ok_or(502u16)? {
                    if r[if movie { "movieId" } else { "seriesId" }] != arr_id
                        || episode_id.is_some_and(|n| r["episodeId"] != n)
                        || (kind == "season" && r["episode"]["seasonNumber"].as_u64() != season)
                    {
                        continue;
                    }
                    let progress = r["size"]
                        .as_f64()
                        .filter(|s| *s > 0.)
                        .and_then(|s| r["sizeleft"].as_f64().map(|left| 100. * (1. - left / s)));
                    rows.push(json!({"instanceName":name,"revision":revision,"service":app,"status":r["status"],"progress":progress,"timeRemaining":r["timeleft"],
                    "totalSize":r["size"],"sizeRemaining":r["sizeleft"],"quality":r["quality"]["quality"]["name"],"releaseTitle":r["title"],"seasonNumber":r["episode"]["seasonNumber"],"episodeNumber":r["episode"]["episodeNumber"]}));
                }
            }
            "auto" => {
                let command = match kind {
                    "movie" => json!({"name":"MoviesSearch","movieIds":[arr_id]}),
                    "series" => json!({"name":"SeriesSearch","seriesId":arr_id}),
                    "season" => {
                        json!({"name":"SeasonSearch","seriesId":arr_id,"seasonNumber":season})
                    }
                    _ => json!({"name":"EpisodeSearch","episodeIds":[episode_id]}),
                };
                if inst.write("POST", "command", command.clone()).is_ok() {
                    dispatched.push(json!({"instanceName":name,"commandName":command["name"]}))
                } else {
                    errors.push(json!({"instanceName":name,"reason":"Search was not acknowledged","outcomeUnknown":true}))
                }
            }
            "monitor" => {
                let monitored = body["monitored"].as_bool().ok_or(400u16)?;
                match kind {
                    "movie" => inst.write(
                        "PUT",
                        "movie/editor",
                        json!({"movieIds":[arr_id],"monitored":monitored}),
                    )?,
                    "series" => inst.write(
                        "PUT",
                        "series/editor",
                        json!({"seriesIds":[arr_id],"monitored":monitored}),
                    )?,
                    "episode" => inst.write(
                        "PUT",
                        "episode/monitor",
                        json!({"episodeIds":[episode_id],"monitored":monitored}),
                    )?,
                    _ => {
                        let mut series = inst.get(&format!("series/{arr_id}"))?;
                        if series[field] != external {
                            return Err(409);
                        }
                        let target = series["seasons"]
                            .as_array_mut()
                            .ok_or(409u16)?
                            .iter_mut()
                            .find(|s| s["seasonNumber"].as_u64() == season)
                            .ok_or(409u16)?;
                        target["monitored"] = json!(monitored);
                        inst.write("PUT", &format!("series/{arr_id}"), series)?
                    }
                };
                dispatched.push(json!({"instanceName":name}))
            }
            "releases" => {
                let query = match kind {
                    "movie" => format!("movieId={arr_id}"),
                    "season" => format!("seriesId={arr_id}&seasonNumber={}", season.unwrap()),
                    "episode" => format!("episodeId={}", episode_id.unwrap()),
                    _ => return Err(400),
                };
                let releases = inst.get(&format!("release?{query}"))?;
                let now = now_ms();
                listing = json!({"instanceName":name,"revision":revision,"itemId":id,"arrId":arr_id,"season":season,"episode":episode_id,"expires":now+300000,"keys":{}});
                for (n, r) in releases
                    .as_array()
                    .ok_or(502u16)?
                    .iter()
                    .take(150)
                    .enumerate()
                {
                    if !r["guid"].is_string() || !r["indexerId"].is_u64() {
                        continue;
                    }
                    let key = format!("{now}-{n}");
                    listing["keys"][&key] = json!({"guid":r["guid"],"indexerId":r["indexerId"]});
                    let mut row = json!({"key":key,"quality":r["quality"]["quality"]["name"],"languages":r["languages"].as_array().into_iter().flatten().filter_map(|l|l["name"].as_str()).collect::<Vec<_>>()});
                    for k in [
                        "title",
                        "size",
                        "indexer",
                        "customFormatScore",
                        "ageHours",
                        "protocol",
                        "releaseGroup",
                        "seeders",
                        "leechers",
                        "rejections",
                    ] {
                        row[k] = r[k].clone()
                    }
                    rows.push(row)
                }
                store_doc(&cache, &listing)?;
                return Ok(json!({"instanceName":name,"service":app,"releases":rows}));
            }
            "grab" => {
                let key = body["key"].as_str().ok_or(400u16)?;
                if listing["arrId"] != arr_id
                    || listing["season"] != json!(season)
                    || listing["episode"] != json!(episode_id)
                    || listing["revision"] != revision
                    || listing["itemId"] != id
                    || listing["expires"].as_u64().unwrap_or(0) <= now_ms()
                {
                    return Err(410);
                }
                let entry = listing["keys"].get(key).ok_or(410u16)?;
                host::set_state(&cache, None).map_err(|_| 507u16)?;
                inst.write("POST", "release", entry.clone())?;
                return Ok(json!({"ok":true}));
            }
            _ => return Err(409),
        }
    }
    match action {
        "context" => Ok(
            json!({"kind":kind,"service":app,"name":item["Name"],"seasonNumber":season,"episodeNumber":if kind=="episode"{episode}else{None},"hasIdentity":true,
            "serviceConfigured":!instances.is_empty(),"supportsInteractive":kind!="series","canManage":manage,"targets":targets,"addableInstances":addable,"resolutionComplete":errors.is_empty(),"errors":errors}),
        ),
        "status" => Ok(
            json!({"items":rows,"targets":targets,"errors":errors,"isComplete":errors.is_empty()}),
        ),
        "auto" | "monitor" if !dispatched.is_empty() || !errors.is_empty() => {
            Ok(json!({"dispatched":dispatched,"errors":errors}))
        }
        _ => Err(404),
    }
}
