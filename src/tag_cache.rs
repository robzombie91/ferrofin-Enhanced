const TAG_INDEX: &str = "fe:tag-index";

fn tag_projection(row: &Value, stamp: u64, cfg: &Value) -> Result<Value, u16> {
    let mut entry = json!({"Id":item_id(row["Id"].as_str().ok_or(502u16)?)?,"LastUpdated":stamp,"TmdbId":row["ProviderIds"]["Tmdb"],
        "EpisodeNumber":row["IndexNumber"],"SeasonNumber":row["ParentIndexNumber"],
        "StreamData":{"ItemName":row["Name"],"RunTimeTicks":row["RunTimeTicks"],"Streams":[],"Sources":[]}});
    for field in [
        "Name",
        "Type",
        "SeriesId",
        "ParentId",
        "IndexNumber",
        "Genres",
        "OfficialRating",
        "CommunityRating",
        "CriticRating",
        "PremiereDate",
        "DateCreated",
        "Status",
        "ProductionYear",
        "Tags",
    ] {
        if !row[field].is_null() {
            entry[field] = row[field].clone();
        }
    }
    mdb_tag_ratings(&mut entry, cfg);
    let mut sources = vec![];
    let mut streams = vec![];
    for source in row["MediaSources"].as_array().into_iter().flatten() {
        let Some(id) = source["Id"].as_str().filter(|id| !id.is_empty()) else {
            continue;
        };
        let mut info = json!({"Id":id});
        for key in [
            "Container",
            "Bitrate",
            "Size",
            "RunTimeTicks",
            "VideoType",
            "Video3DFormat",
        ] {
            if !source[key].is_null() {
                info[key] = source[key].clone();
            }
        }
        let nested = source["MediaStreams"].as_array().filter(|v| !v.is_empty());
        if let Some(list) = nested.or_else(|| {
            if sources.is_empty() {
                row["MediaStreams"].as_array()
            } else {
                None
            }
        }) {
            streams.extend(list.iter().map(|stream| tag_stream(stream, Some(id))));
        }
        sources.push(info);
    }
    if sources.is_empty() {
        streams.extend(
            row["MediaStreams"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|stream| tag_stream(stream, None)),
        );
    }
    entry["StreamData"]["Streams"] = Value::Array(streams);
    entry["StreamData"]["Sources"] = Value::Array(sources);
    Ok(entry)
}

fn tag_stream(stream: &Value, source: Option<&str>) -> Value {
    let mut s = json!({});
    if let Some(id) = source {
        s["SourceId"] = json!(id);
    }
    for k in [
        "Type",
        "Codec",
        "BitRate",
        "Level",
        "CodecTag",
        "IsInterlaced",
        "RealFrameRate",
        "AverageFrameRate",
        "ColorTransfer",
        "ColorPrimaries",
        "IsAnamorphic",
        "RefFrames",
        "DvProfile",
        "DvLevel",
        "Language",
        "Width",
        "Height",
        "Channels",
        "ChannelLayout",
        "VideoRange",
        "VideoRangeType",
        "BitDepth",
        "Profile",
        "IsDefault",
        "IsHearingImpaired",
        "IsForced",
        "IsExternal",
        "DisplayTitle",
    ] {
        if !stream[k].is_null() {
            s[k] = stream[k].clone();
        }
    }
    s
}

fn tag_exclusions(cfg: &Value) -> Result<std::collections::BTreeSet<String>, u16> {
    if cfg["TagCacheExcludeLibraries"] != true {
        return Ok(Default::default());
    }
    cfg["TagCacheExcludedLibraryIds"]
        .as_str()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(item_id)
        .collect()
}

fn tag_scope_matches(cfg: &Value, index: &Value) -> bool {
    tag_exclusions(cfg).is_ok_and(|ids| {
        index["excluded"] == json!(ids) || (ids.is_empty() && index["excluded"].is_null())
    })
}

fn tag_roots(key: &str, excluded: &std::collections::BTreeSet<String>) -> Result<Vec<String>, u16> {
    if excluded.is_empty() {
        return Ok(vec![String::new()]);
    }
    let folders: Vec<Value> =
        serde_json::from_slice(&local_request("Library/VirtualFolders", key, None)?)
            .map_err(|_| 502u16)?;
    let mut roots = std::collections::BTreeSet::new();
    for folder in folders {
        let id = item_id(folder["ItemId"].as_str().ok_or(502u16)?)?;
        if !excluded.contains(&id) {
            roots.insert(format!("&ParentId={id}"));
        }
    }
    Ok(roots.into_iter().collect())
}

fn cache_index() -> Result<Value, u16> {
    state_doc(TAG_INDEX, json!({"entries":0,"pages":0,"lastModified":0}))
}
fn clear_generation(version: u64) {
    for n in 0..256 {
        let key = format!("fe:tags:{version}:{n}");
        if host::get_state(&key).is_none() {
            break;
        }
        let _ = host::set_state(&key, None);
    }
}
fn build_tags() -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["TagCacheServerMode"] != true {
        return Err(400);
    }
    if cfg["SpoilerBlurEnabled"] == true {
        return Err(409);
    }
    let key = saved_key()?;
    let excluded = tag_exclusions(&cfg)?;
    let roots = tag_roots(&key, &excluded)?;
    let previous = cache_index()?;
    let old = previous["lastModified"].as_u64().ok_or(500u16)?;
    let version = now_ms().max(
        previous["stamp"]
            .as_u64()
            .unwrap_or(old)
            .max(old)
            .saturating_add(1),
    );
    let budget = cfg["TagCacheBudgetMiB"].as_u64().unwrap_or(2).clamp(1, 16) as usize * 1024 * 1024;
    let mut leaving = std::collections::BTreeMap::new();
    if cfg["StatusTagsLeaving"] == true {
        if let Ok(client) = Cleanup::new(&cfg) {
            for m in leaving_snapshot(&client, &cfg, false)?["items"]
                .as_array()
                .ok_or(502u16)?
            {
                if let Some(id) = m["id"].as_str() {
                    leaving
                        .entry(id.to_owned())
                        .or_insert(json!({"DeleteAt":m["deleteAt"]}));
                }
            }
        }
    }
    let result = (|| {
        let mut seen = std::collections::BTreeSet::new();
        let mut entries = serde_json::Map::new();
        let mut page_bytes = 2;
        let mut bytes = 0;
        let mut pages = 0;
        let mut requests = 0;
        let mut flush = |entries: &mut serde_json::Map<String, Value>| -> Result<(), u16> {
            if pages >= 256 {
                return Err(413);
            }
            let data = Value::Object(std::mem::take(entries));
            bytes += serde_json::to_vec(&data).unwrap().len();
            if bytes > budget {
                return Err(413);
            }
            store_doc(&format!("fe:tags:{version}:{pages}"), &data)?;
            pages += 1;
            Ok(())
        };
        for root in roots {
            let mut start = 0;
            loop {
                requests += 1;
                if requests > 320 {
                    return Err(413);
                }
                let path=format!("Items?Recursive=true&IncludeItemTypes=Movie,Series,Season,Episode,Video,BoxSet&Fields=MediaSources,MediaStreams,Genres,ProviderIds,ParentId,DateCreated,Tags&SortBy=SortName{root}&StartIndex={start}&Limit=100");
                let doc: Value = serde_json::from_slice(&local_request(&path, &key, None)?)
                    .map_err(|_| 502u16)?;
                let rows = doc["Items"].as_array().ok_or(502u16)?;
                for row in rows {
                    let mut entry = tag_projection(row, version, &cfg)?;
                    let id = entry["Id"].as_str().ok_or(502u16)?.to_owned();
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    if let Some(info) = [
                        Some(id.clone()),
                        row["SeasonId"].as_str().and_then(|x| item_id(x).ok()),
                        row["SeriesId"].as_str().and_then(|x| item_id(x).ok()),
                    ]
                    .into_iter()
                    .flatten()
                    .filter_map(|key| leaving.get(&key))
                    .min_by_key(|v| v["DeleteAt"].as_u64().unwrap_or(u64::MAX))
                    {
                        entry["Leaving"] = info.clone();
                    }
                    let size = serde_json::to_vec(&entry).unwrap().len() + id.len() + 4;
                    if entries.len() == 100 || page_bytes + size > 512 * 1024 {
                        if entries.is_empty() {
                            return Err(413);
                        }
                        flush(&mut entries)?;
                        page_bytes = 2;
                    }
                    page_bytes += size;
                    entries.insert(id, entry);
                }
                start += rows.len();
                if doc["TotalRecordCount"]
                    .as_u64()
                    .map_or(rows.len() < 100, |total| total <= start as u64)
                {
                    break;
                }
                if rows.is_empty() {
                    return Err(502);
                }
            }
        }
        flush(&mut entries)?;
        let count = seen.len();
        let summary = json!({"entries":count,"pages":pages,"lastModified":version,"excluded":excluded,"message":format!("Cached {count} items.")});
        store_doc(TAG_INDEX, &summary)?;
        Ok(summary)
    })();
    if result.is_err() {
        clear_generation(version);
    } else if old != 0 {
        clear_generation(old);
    }
    result
}
// Keep small metadata-only updates beside the immutable pages. Moving an
// item between libraries, deleting one, or filling the patch triggers a rebuild.
fn patch_tags(summary: &Value, cfg: &Value) -> Result<Value, u16> {
    let Some(ids) = summary["changed"].as_array() else {
        return build_tags();
    };
    if ids.is_empty()
        || ids.len() > 80
        || !tag_exclusions(cfg)?.is_empty()
        || cfg["StatusTagsLeaving"] == true
    {
        return build_tags();
    }
    let ids = ids
        .iter()
        .map(|v| item_id(v.as_str().ok_or(500u16)?))
        .collect::<Result<Vec<_>, _>>()?;
    let version = summary["lastModified"].as_u64().ok_or(500u16)?;
    let mut existing = std::collections::BTreeSet::new();
    for page in 0..summary["pages"].as_u64().ok_or(500u16)? {
        if existing.len() == ids.len() {
            break;
        }
        let original = state_doc(&format!("fe:tags:{version}:{page}"), Value::Null)?;
        for id in &ids {
            if original[id].is_object() {
                existing.insert(id.as_str());
            }
        }
    }
    if existing.len() != ids.len() {
        return build_tags();
    }
    let rows = fetch_local_items(
        &ids,
        "MediaSources,MediaStreams,Genres,ProviderIds,ParentId,DateCreated,Tags",
    )?;
    let stamp = now_ms().max(summary["stamp"].as_u64().unwrap_or(version) + 1);
    let mut updated = summary.clone();
    for row in rows {
        let entry = tag_projection(&row, stamp, cfg)?;
        let id = entry["Id"].as_str().ok_or(502u16)?.to_owned();
        if !existing.remove(id.as_str()) {
            return build_tags();
        }
        updated["patch"][id] = entry;
    }
    if !existing.is_empty() || serde_json::to_vec(&updated).unwrap().len() > 128 * 1024 {
        return build_tags();
    }
    updated["stamp"] = json!(stamp);
    updated.as_object_mut().unwrap().remove("dirty");
    updated.as_object_mut().unwrap().remove("changed");
    store_doc(TAG_INDEX, &updated)?;
    Ok(updated)
}

const TAG_EPOCH: &str = "fe:tag-epoch";

fn viewer_tag_mode(cfg: &Value, admin: bool) -> bool {
    cfg["TagCacheServerMode"] == true
        && cfg["TagCacheViewerMode"] == true
        && tag_exclusions(cfg).is_ok()
        && (!admin || cfg["SpoilerBlurEnabled"] == true)
}

fn viewer_config(req: &PluginRequest, cfg: &Value) -> Value {
    let mut out = client_config(cfg, req.is_authenticated, req.is_admin);
    if req.is_authenticated && viewer_tag_mode(cfg, req.is_admin) {
        out["TagCacheServerMode"] = json!(req
            .user_id
            .as_deref()
            .is_some_and(|id| unrestricted_viewer(id) == Ok(true)));
    }
    out
}

// A viewer's pages are created from their scoped library, never copied from an
// administrator page. The web client owns the persistent per-account cache.
fn viewer_tags(req: &PluginRequest, user: &str, cfg: &Value) -> Result<Value, u16> {
    use std::hash::{Hash, Hasher};
    let uid = item_id(user)?;
    if !unrestricted_viewer(&uid)? {
        return Err(403);
    }
    let now = now_ms();
    let epoch = state_doc(TAG_EPOCH, json!(0))?.as_u64().ok_or(500u16)?;
    let version = epoch.max(now / 3600000 * 3600000);
    let guarded = cfg["SpoilerBlurEnabled"] == true;
    let guard = if guarded {
        guard_doc(user)?.1
    } else {
        Value::Null
    };
    let mut digest = std::collections::hash_map::DefaultHasher::new();
    let key = saved_key()?;
    let roots = tag_roots(&key, &tag_exclusions(cfg)?)?;
    (&uid, guard.to_string(), version, &roots).hash(&mut digest);
    let revision = format!("viewer-{:x}", digest.finish());
    let mut items = json!({});
    let mut next = None;
    if !roots.is_empty() && services::param(&req.query, "since").is_none() {
        // Numeric cursors never carry a caller-selected library ID.
        let cursor = services::param(&req.query, "after")
            .unwrap_or_else(|| "0".into())
            .parse::<u64>()
            .ok()
            .ok_or(400u16)?;
        let root_index = usize::try_from(cursor / 100000).map_err(|_| 400u16)?;
        let root = roots.get(root_index).ok_or(400u16)?;
        let start = cursor % 100000;
        let path=format!("Items?UserId={uid}&Recursive=true{root}&IncludeItemTypes=Movie,Series,Season,Episode,Video,BoxSet&Fields=MediaSources,MediaStreams,Genres,ProviderIds,ParentId,DateCreated,Tags&EnableUserData=true&SortBy=SortName&StartIndex={start}&Limit=50");
        let data: Value = serde_json::from_slice(&local_request(&path, &saved_key()?, None)?)
            .map_err(|_| 502u16)?;
        let batch = data["Items"].as_array().ok_or(502u16)?;
        for row in batch {
            let id = item_id(row["Id"].as_str().ok_or(502u16)?)?;
            if guarded {
                let protected = |group: &str, key: &str| {
                    guard[group]
                        .as_object()
                        .is_some_and(|m| m.keys().any(|k| compat::same_user(k, key)))
                };
                if protected("Movies", &id)
                    || protected("Series", &id)
                    || protected("Collections", &id)
                    || matches!(row["Type"].as_str(), Some("Season" | "Episode"))
                        && row["SeriesId"]
                            .as_str()
                            .is_none_or(|s| protected("Series", s))
                {
                    continue;
                }
            }
            items[&id] = tag_projection(row, version, cfg)?;
        }
        let end = start + batch.len() as u64;
        if data["TotalRecordCount"]
            .as_u64()
            .map_or(batch.len() >= 50, |n| n > end)
        {
            if batch.is_empty() {
                return Err(502);
            }
            if end >= 100000 {
                return Err(413);
            }
            next = Some((root_index as u64 * 100000 + end).to_string());
        } else if root_index + 1 < roots.len() {
            next = Some(((root_index + 1) * 100000).to_string());
        }
    }
    Ok(
        json!({"items":items,"timestamp":version,"version":version,"filterRevision":revision,"next":next,"servedAt":now,"removed":[]}),
    )
}

fn tag_cache(req: &PluginRequest, user: &str, suffix: &str) -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if req.method == "GET" && compat::same_user(user, suffix) && viewer_tag_mode(&cfg, req.is_admin)
    {
        return viewer_tags(req, user, &cfg);
    }
    if !req.is_admin {
        return Err(403);
    }
    let enabled = cfg["TagCacheServerMode"] == true
        && cfg["SpoilerBlurEnabled"] != true
        && tag_exclusions(&cfg).is_ok();
    let mut summary = cache_index()?;
    match (req.method.as_str(), suffix) {
        ("GET", "summary") => {
            summary.as_object_mut().unwrap().remove("patch");
            summary["enabled"] = json!(enabled);
            summary["idle"] = json!(summary["pages"] == 0);
            summary["rebuilding"] = json!(false);
            return Ok(summary);
        }
        ("POST", "rebuild") => return build_tags(),
        ("GET", target) if compat::same_user(user, target) => {}
        _ => return Err(403),
    }
    if !enabled || summary["pages"] == 0 || !tag_scope_matches(&cfg, &summary) {
        return Err(404);
    }
    if summary["dirty"] == true {
        summary = patch_tags(&summary, &cfg)?;
    }
    let version = summary["lastModified"].as_u64().ok_or(500u16)?;
    let pages = summary["pages"].as_u64().ok_or(500u16)?;
    let cursor = services::param(&req.query, "after")
        .unwrap_or_else(|| "0".into())
        .parse::<u64>()
        .ok()
        .filter(|n| *n < pages)
        .ok_or(400u16)?;
    let since = services::param(&req.query, "since").and_then(|s| s.parse::<u64>().ok());
    let stamp = summary["stamp"].as_u64().unwrap_or(version);
    let patch = summary["patch"].as_object();
    let items = if let Some(since) = since.filter(|n| *n >= version && *n <= stamp) {
        let mut delta = json!({});
        for (id, entry) in patch.into_iter().flatten() {
            if entry["LastUpdated"].as_u64().is_some_and(|n| n > since) {
                delta[id] = entry.clone();
            }
        }
        delta
    } else {
        let mut data = state_doc(&format!("fe:tags:{version}:{cursor}"), Value::Null)?;
        if !data.is_object() {
            return Err(409);
        }
        for (id, entry) in patch.into_iter().flatten() {
            if data.get(id).is_some() {
                data[id] = entry.clone();
            }
        }
        data
    };
    let next = (since.is_none_or(|n| n < version || n > stamp) && cursor + 1 < pages)
        .then(|| (cursor + 1).to_string());
    Ok(
        json!({"items":items,"timestamp":stamp,"version":version,"filterRevision":version.to_string(),"next":next,"servedAt":now_ms(),"removed":[]}),
    )
}

fn image64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(data.len().div_ceil(3) * 4);
    for bytes in data.chunks(3) {
        let value = (usize::from(bytes[0]) << 16)
            | (usize::from(*bytes.get(1).unwrap_or(&0)) << 8)
            | usize::from(*bytes.get(2).unwrap_or(&0));
        for i in 0..4 {
            encoded.push(if i > bytes.len() {
                '='
            } else {
                ALPHABET[(value >> (18 - i * 6)) & 63] as char
            });
        }
    }
    encoded
}
fn poster_preview(req: &PluginRequest, user: &str, id: &str) -> Result<PluginResponse, u16> {
    if !req.is_admin {
        return Err(403);
    }
    if req.method != "GET" {
        return Err(405);
    }
    if services::param(&req.query, "userId").is_some_and(|s| !compat::same_user(user, &s)) {
        return Err(403);
    }
    let id = item_id(id)?;
    let ty = services::param(&req.query, "imageType").unwrap_or_else(|| "Primary".into());
    let height = match ty.as_str() {
        "Thumb" => 360,
        "Primary" => 960,
        _ => return Err(400),
    };
    let rows = viewer_items(user, &format!("Ids={id}"))?;
    let row = rows
        .iter()
        .find(|r| r["Id"].as_str().is_some_and(|s| compat::same_user(s, &id)))
        .ok_or(404u16)?;
    let data = local_request(
        &format!("Items/{id}/Images/{ty}?MaxWidth=640&MaxHeight={height}&Format=Jpg"),
        &saved_key()?,
        None,
    )?;
    if data.len() > 1024 * 1024 {
        return Err(413);
    }
    let mime = branding::mime(&data).ok_or(415u16)?;
    let mut labels = Vec::new();
    if let Some(rating) = row["CommunityRating"].as_f64() {
        labels.push(format!("{rating:.1} / 10"));
    }
    if let Some(year) = row["ProductionYear"].as_u64() {
        labels.push(year.to_string());
    }
    if let Some(age) = row["OfficialRating"].as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 16
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" -+".contains(&b))
    }) {
        labels.push(age.to_owned());
    }
    if labels.is_empty() {
        return Err(422);
    }
    let label = labels.join("   ·   ");
    let image = image64(&data);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="{height}"><image width="640" height="{height}" preserveAspectRatio="xMidYMid slice" href="data:{mime};base64,{image}"/><rect x="16" y="16" width="608" height="52" rx="10" fill="#07121e" opacity=".88"/><text x="320" y="51" fill="white" text-anchor="middle" font-family="sans-serif" font-size="26">{label}</text></svg>"##
    );
    Ok(binary("image/svg+xml", svg.into_bytes()))
}
