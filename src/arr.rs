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
const HISTORY_PAGE: usize = 200;

#[derive(Default)]
struct HistoryStream {
    total: Option<u64>,
    next: usize,
    rows: std::vec::IntoIter<Value>,
    selected: Vec<Value>,
    failed: bool,
}

impl HistoryStream {
    fn refill(&mut self, service: &str, instance: &Value) -> Result<(), u16> {
        if self.failed || self.rows.len() > 0 || self.total.is_some_and(|n| self.next as u64 >= n) {
            return Ok(());
        }
        let includes = if service == "Sonarr" {
            "includeSeries=true&includeEpisode=true"
        } else {
            "includeMovie=true"
        };
        let page = self.next / HISTORY_PAGE + 1;
        let path = format!("/api/v3/history?{includes}&pageSize={HISTORY_PAGE}&sortKey=date&sortDirection=descending&page={page}");
        let mut data = upstream_get(
            instance["Url"].as_str().unwrap_or(""),
            instance["ApiKey"].as_str().unwrap_or(""),
            &path,
        )?;
        let count = data["totalRecords"].as_u64().ok_or(502u16)?;
        if self.total.is_some_and(|n| n != count)
            || data["page"].as_u64().is_some_and(|p| p != page as u64)
        {
            return Err(502);
        }
        let records = data["records"].as_array_mut().ok_or(502u16)?;
        let offset = (page - 1) * HISTORY_PAGE;
        let expected = count.saturating_sub(offset as u64).min(HISTORY_PAGE as u64);
        if records.len() as u64 != expected {
            return Err(502);
        }
        self.total = Some(count);
        self.rows = std::mem::take(records).into_iter();
        if self.next > offset {
            self.rows.nth(self.next - offset - 1);
        }
        Ok(())
    }
}

// Seek directly for one server. For several, merge descending streams with
// one page buffered per instance and only refill the stream we consumed.
fn history_streams(
    sources: &[(&str, Value)],
    skip: usize,
    take: usize,
) -> Result<Vec<HistoryStream>, u16> {
    let mut streams: Vec<_> = sources.iter().map(|_| HistoryStream::default()).collect();
    let skip = if let [only] = streams.as_mut_slice() {
        only.next = skip;
        0
    } else {
        skip
    };
    for index in 0..skip.checked_add(take).ok_or(400u16)? {
        for (stream, (service, instance)) in streams.iter_mut().zip(sources) {
            if stream.refill(service, instance).is_err() {
                stream.failed = true;
            }
        }
        let Some(stream) = streams
            .iter_mut()
            .rev()
            .filter(|s| s.rows.len() > 0)
            .max_by(|a, b| {
                a.rows.as_slice()[0]["date"]
                    .as_str()
                    .cmp(&b.rows.as_slice()[0]["date"].as_str())
            })
        else {
            break;
        };
        let row = stream.rows.next().unwrap();
        stream.next = stream.next.checked_add(1).ok_or(400u16)?;
        if index >= skip {
            stream.selected.push(row);
        }
    }
    Ok(streams)
}

fn arr_pages(instance: &Value, suffix: &str, feed: &str) -> Result<Vec<Value>, u16> {
    let mut rows = vec![];
    let mut total = None;
    for page in 1..=50 {
        let path = if page == 1 {
            suffix.to_owned()
        } else {
            format!("{suffix}&page={page}")
        };
        let mut data = upstream_get(
            instance["Url"].as_str().unwrap_or(""),
            instance["ApiKey"].as_str().unwrap_or(""),
            &path,
        )?;
        if feed == "calendar" {
            return data.as_array_mut().map(std::mem::take).ok_or(502);
        }
        let count = data["totalRecords"].as_u64();
        if page > 1 && (count != total || data["page"].as_u64().is_some_and(|p| p != page)) {
            return Err(502);
        }
        total = count;
        let records = data["records"].as_array_mut().ok_or(502u16)?;
        let empty = records.is_empty();
        rows.append(records);
        if rows.len() > 10000 {
            return Err(413);
        }
        if count.is_none_or(|n| n <= rows.len() as u64) {
            return Ok(rows);
        }
        if empty {
            return Err(502);
        }
    }
    Err(413)
}

fn arrival_facts(item: &Value, kind: &str, id: &str) -> Result<Value, u16> {
    if matches!(kind, "series" | "season") {
        let doc:Value=serde_json::from_slice(&local_request(&format!("Items?ParentId={id}&Recursive=true&IncludeItemTypes=Episode&IsMissing=false&Limit=1&EnableTotalRecordCount=true"),&saved_key()?,None)?).map_err(|_|502u16)?;
        return Ok(json!({"readyEpisodes":doc["TotalRecordCount"].as_u64()}));
    }
    let mut versions = item["MediaSources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            s["Id"]
                .as_str()
                .map(|source| (source, s["Size"].as_u64(), s["RunTimeTicks"].as_u64()))
        })
        .collect::<Vec<_>>();
    if versions.is_empty() {
        return Ok(json!({}));
    }
    versions.sort_unstable();
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&versions, &mut hash);
    Ok(json!({"versions":versions.len(),"fp":format!("{:x}",std::hash::Hasher::finish(&hash))}))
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
    let take = param("take").parse::<usize>().unwrap_or(20).clamp(1, 50);
    let skip = param("skip").parse::<usize>().unwrap_or(0);
    let mut total = 0u64;
    let mut sources = vec![];
    for service in ["Sonarr", "Radarr"] {
        for instance in services::instances(cfg, service)
            .ok_or(500u16)?
            .into_iter()
            .filter(|i| i["Enabled"] != false)
            .take(8)
        {
            sources.push((service, instance));
        }
    }
    let mut history = if feed == "history" {
        history_streams(&sources, skip, take)?.into_iter()
    } else {
        Vec::new().into_iter()
    };
    for (service, instance) in sources {
        let tv = service == "Sonarr";
        let includes = if tv {
            "includeSeries=true&includeEpisode=true"
        } else {
            "includeMovie=true"
        };
        let name = instance["Name"].as_str().unwrap_or(service);
        let result = if let Some(stream) = history.next() {
            total = total.saturating_add(stream.total.unwrap_or_default());
            if stream.failed {
                Err(502)
            } else {
                Ok(stream.selected)
            }
        } else {
            let suffix = match feed {
                "calendar" => format!(
                    "/api/v3/calendar?{includes}&unmonitored=true&start={}&end={}",
                    encode_param(&start),
                    encode_param(&end)
                ),
                "queue" => format!("/api/v3/queue?{includes}&pageSize=1000"),
                _ => return Err(404),
            };
            arr_pages(&instance, &suffix, feed)
        };
        let Ok(list) = result else {
            errors.push(json!({"source":service,"instanceName":name,"message":"Service unavailable or invalid response"}));
            continue;
        };
        for row in &list {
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
    if feed == "calendar" {
        return Ok(json!({"events":items,"errors":errors}));
    }
    if feed == "history" {
        items.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
        let pages = total.div_ceil(take as u64);
        return Ok(json!({"items":items,"totalPages":pages,"visible":true,"errors":errors}));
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
        let items = if single {
            progress_items(&ids)?
        } else {
            local_items(&ids)?
        };
        for item in items {
            let kind = item["Type"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let id = item_id(item["Id"].as_str().ok_or(502u16)?)?;
            let (provider, field) = match kind.as_str() {
                "movie" => ("Tmdb", "tmdbId"),
                "series" | "season" => ("Tvdb", "tvdbId"),
                "episode" => ("Tvdb", "episodeTvdbId"),
                _ => continue,
            };
            let series = if kind == "season" {
                item["SeriesId"]
                    .as_str()
                    .and_then(|v| item_id(v).ok())
                    .map(|uid| local_item(&uid))
                    .transpose()?
            } else {
                None
            };
            let external = series.as_ref().unwrap_or(&item)["ProviderIds"][provider]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|i| *i > 0);
            let matching = queue.iter().filter(|r| {
                external.is_some()
                    && r[field].as_u64() == external
                    && (kind != "season"
                        || item["IndexNumber"].is_u64() && r["seasonNumber"] == item["IndexNumber"])
                    && ((kind == "movie") == (r["source"] == "Radarr"))
            });
            // Prefer active transfers, then the furthest along. Do not depend on server order.
            let entry = matching.max_by_key(|row| {
                let rank = match row["status"].as_str() {
                    Some("completed") => 4,
                    Some("downloading") => 3,
                    Some("paused") => 2,
                    _ => 1,
                };
                (
                    rank,
                    (row["progress"].as_f64().unwrap_or(0.) * 1000.) as u64,
                )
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
                let key = external
                    .filter(|_| kind != "season")
                    .map(|n| format!("{kind}:{n}"));
                let mut detail = json!({"id":id,"key":key,"kind":kind,"progress":progress,"ready":ready,"rev":rev,"next":next,"parentId":item["ParentId"]});
                let facts = arrival_facts(&item, &kind, &id)?;
                detail
                    .as_object_mut()
                    .unwrap()
                    .extend(facts.as_object().unwrap().clone());
                return Ok(detail);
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
