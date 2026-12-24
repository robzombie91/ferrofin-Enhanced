// Both the dashboard's language chips and the metadata provider use these names.
// The lookup tables are bundled, so no language codes leave the server.
fn language_names(code: &str, table: &Value, prefix: &str) -> Option<(String, Option<String>)> {
    if code.len() > 32 {
        return None;
    }
    let code = code.trim().replace('_', "-").to_ascii_lowercase();
    let mut parts = code.split('-');
    let base = table["language"].get(parts.next()?)?.as_str()?;
    let mut qualifiers = vec![];
    let mut region = false;
    for part in parts {
        let field = match part.len() {
            4 if qualifiers.is_empty() => "script",
            2 | 3 if !region => {
                region = true;
                "region"
            }
            _ => return None,
        };
        qualifiers.push(table[field].get(part)?.as_str()?);
    }
    let base = format!("{prefix}{base}");
    let variant = (!qualifiers.is_empty()).then(|| format!("{base} ({})", qualifiers.join(", ")));
    Some((base, variant))
}

fn audio_names(req: &PluginRequest) -> Result<Value, u16> {
    if req.method != "GET" {
        return Err(405);
    }
    let cfg = compat::config(&host::get_config());
    if cfg["AudioLanguageTagSyncEnabled"] != true {
        return Ok(json!({}));
    }
    let prefix = tag_prefix(&cfg, "AudioLanguageTagPrefix")?;
    let table: Value = serde_json::from_str(include_str!("../port/languages.json")).unwrap();
    let codes = services::param(&req.query, "codes")
        .or_else(|| Some(String::new()))
        .filter(|s| s.len() <= 4096)
        .ok_or(400u16)?;
    let mut result = json!({});
    for code in codes
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 16)
        .take(50)
    {
        if let Some((base, variant)) = language_names(code, &table, prefix) {
            result[code] = json!({"baseTag":base,"variantTag":variant});
        }
    }
    Ok(result)
}

fn tag_prefix<'a>(cfg: &'a Value, field: &str) -> Result<&'a str, u16> {
    if cfg[field].as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(if field == "AudioLanguageTagPrefix" {
            "JE Language: "
        } else {
            "JE Arr Tag: "
        });
    }
    cfg[field]
        .as_str()
        .filter(|v| !v.trim().is_empty() && v.len() <= 80 && clean_label(v))
        .ok_or(400)
}
fn clean_label(label: &str) -> bool {
    !label
        .chars()
        .any(|c| c.is_control() || matches!(c, '|' | '<' | '>'))
}

type NativeTags = std::collections::BTreeMap<String, String>;
fn insert_label(tags: &mut NativeTags, label: String) {
    if label.len() <= 180 && clean_label(&label) && tags.len() < 128 {
        tags.entry(label.to_lowercase()).or_insert(label);
    }
}

fn collect_audio(row: &Value, table: &Value, prefix: &str, tags: &mut NativeTags) {
    for source in std::iter::once(row).chain(row["MediaSources"].as_array().into_iter().flatten()) {
        for stream in source["MediaStreams"].as_array().into_iter().flatten() {
            if stream["Type"] != "Audio" {
                continue;
            }
            if let Some((base, variant)) = stream["Language"]
                .as_str()
                .and_then(|s| language_names(s, table, prefix))
            {
                insert_label(tags, base);
                if let Some(value) = variant {
                    insert_label(tags, value);
                }
            }
        }
    }
}

fn audio_tags(id: &str, series: bool, cfg: &Value) -> Result<NativeTags, u16> {
    let prefix = tag_prefix(cfg, "AudioLanguageTagPrefix")?;
    let table: Value = serde_json::from_str(include_str!("../port/languages.json")).unwrap();
    let mut tags = NativeTags::new();
    if !series {
        for row in fetch_local_items(&[id.to_owned()], "MediaSources,MediaStreams")? {
            if row["Type"] == "Movie" {
                collect_audio(&row, &table, prefix, &mut tags);
            }
        }
        return Ok(tags);
    }
    let key = saved_key()?;
    let mut start = 0;
    for _ in 0..40 {
        let path=format!("Items?ParentId={id}&Recursive=true&IncludeItemTypes=Episode&Fields=MediaSources,MediaStreams&StartIndex={start}&Limit=50&EnableTotalRecordCount=true");
        let page: Value =
            serde_json::from_slice(&local_request(&path, &key, None)?).map_err(|_| 502u16)?;
        let rows = page["Items"].as_array().ok_or(502u16)?;
        for row in rows {
            if row["Type"] == "Episode"
                && row["SeriesId"]
                    .as_str()
                    .is_some_and(|v| compat::same_user(v, id))
            {
                collect_audio(row, &table, prefix, &mut tags);
            }
        }
        start += rows.len();
        if page["TotalRecordCount"]
            .as_u64()
            .map_or(rows.len() < 50, |n| n <= start as u64)
        {
            return Ok(tags);
        }
        if rows.is_empty() {
            return Err(502);
        }
    }
    Err(413)
}

fn arr_labels(instance: &Value, series: bool, external: u64) -> Result<Vec<String>, u16> {
    let (resource, field) = if series {
        ("series", "tvdbId")
    } else {
        ("movie", "tmdbId")
    };
    let url = instance["Url"]
        .as_str()
        .and_then(services::base)
        .ok_or(400u16)?;
    let key = provider_key(instance, "ApiKey")?;
    let result = upstream_get(url, key, &format!("/api/v3/{resource}?{field}={external}"))?;
    let mut rows = result
        .as_array()
        .ok_or(502u16)?
        .iter()
        .filter(|v| v[field] == external);
    let Some(row) = rows.next() else {
        return Ok(vec![]);
    };
    if rows.next().is_some() {
        return Err(409);
    }
    let ids = row["tags"].as_array().ok_or(502u16)?;
    if ids.is_empty() {
        return Ok(vec![]);
    }
    // Arr tag numbers are local to one instance. Never share a dictionary across servers.
    let labels = cached_public("arr-labels", &format!("{url}\n{key}"), 300000, || {
        let data = upstream_get(url, key, "/api/v3/tag")?;
        Ok(Value::Array(
            data.as_array()
                .ok_or(502u16)?
                .iter()
                .map(|t| json!({"id":t["id"],"label":t["label"]}))
                .collect(),
        ))
    })?;
    let labels = labels.as_array().ok_or(502u16)?;
    let mut out = vec![];
    for id in ids {
        if !id.as_u64().is_some_and(|n| n > 0) {
            return Err(502);
        }
        let mut matches = labels.iter().filter(|t| t["id"] == *id);
        let Some(tag) = matches.next() else {
            continue;
        };
        if matches.next().is_some() {
            return Err(409);
        }
        if let Some(s) = tag["label"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.push(s.to_owned());
        }
    }
    Ok(out)
}

fn unique_provider(ids: &[(String, String)], name: &str) -> Option<u64> {
    let mut found = None;
    for (_, v) in ids.iter().filter(|(k, _)| k.eq_ignore_ascii_case(name)) {
        let n = v.parse::<u64>().ok().filter(|n| *n > 0)?;
        if found.is_some_and(|prev| prev != n) {
            return None;
        }
        found = Some(n);
    }
    found
}
#[derive(Default)]
struct NativeOffer {
    tags: NativeTags,
    rating: Option<f64>,
    failed: bool,
}
fn native_offer(cfg: &Value, raw: &str, kind: &str, ids: &[(String, String)]) -> NativeOffer {
    let mut offer = NativeOffer::default();
    if cfg["FerrofinMetadataEnabled"] != true || !matches!(kind, "Movie" | "Series") {
        return offer;
    }
    let Ok(id) = item_id(raw) else {
        return offer;
    };
    let series = kind == "Series";
    if cfg["AudioLanguageTagSyncEnabled"] == true {
        match audio_tags(&id, series, cfg) {
            Ok(tags) => offer.tags = tags,
            Err(_) => offer.failed = true,
        }
    }
    if cfg["ArrTagsSyncEnabled"] == true {
        let service = if series { "Sonarr" } else { "Radarr" };
        if let Some(n) = unique_provider(ids, if series { "Tvdb" } else { "Tmdb" }) {
            let instances = services::instances(cfg, service);
            if let (Some(instances), Ok(prefix)) = (instances, tag_prefix(cfg, "ArrTagsPrefix")) {
                let filter: Vec<_> = cfg["ArrTagsSyncFilter"]
                    .as_str()
                    .unwrap_or_default()
                    .lines()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_lowercase)
                    .collect();
                for instance in instances.iter().filter(|v| v["Enabled"] != false).take(8) {
                    match arr_labels(instance, series, n) {
                        Ok(labels) => {
                            for label in labels {
                                if filter.is_empty() || filter.contains(&label.to_lowercase()) {
                                    insert_label(&mut offer.tags, format!("{prefix}{label}"));
                                }
                            }
                        }
                        Err(_) => offer.failed = true,
                    }
                }
            } else {
                offer.failed = true;
            }
        }
    }
    if cfg["FerrofinCommunityRating"] == true {
        if let Some(tmdb) = unique_provider(ids, "Tmdb") {
            let mut row = json!({"Type":kind,"TmdbId":tmdb.to_string()});
            mdb_scores(&mut row, cfg);
            offer.rating = row["CommunityRating"].as_f64();
        }
    }
    offer
}

// Queue only items with something to add. No POST /Items/{id} full-record edits.
// The server owns refresh mode, provider ordering and field locks.
fn refresh_metadata() -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["FerrofinMetadataEnabled"] != true {
        return Err(409);
    }
    let key = saved_key()?;
    let cursor = "fe:metadata-offset";
    let start = state_doc(cursor, json!(0))?.as_u64().ok_or(500u16)?;
    let path=format!("Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=Tags,ProviderIds,CommunityRating&SortBy=SortName&StartIndex={start}&Limit=10&EnableTotalRecordCount=true");
    let page: Value =
        serde_json::from_slice(&local_request(&path, &key, None)?).map_err(|_| 502u16)?;
    let rows = page["Items"].as_array().ok_or(502u16)?;
    let mut queued = 0;
    let mut errors = vec![];
    let mut next = start;
    for row in rows.iter().take(10) {
        next += 1;
        let Ok(id) = item_id(row["Id"].as_str().unwrap_or_default()) else {
            errors.push(format!("offset {}", next - 1));
            store_doc(cursor, &json!(next))?;
            continue;
        };
        let ids: Vec<_> = row["ProviderIds"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect();
        let offer = native_offer(&cfg, &id, row["Type"].as_str().unwrap_or_default(), &ids);
        let tags = row["Tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_lowercase)
            .collect::<std::collections::BTreeSet<_>>();
        let missing = offer.tags.keys().any(|k| !tags.contains(k))
            || offer.rating.is_some() && row["CommunityRating"].is_null();
        let mut failed = offer.failed;
        if missing {
            let path=format!("Items/{id}/Refresh?metadataRefreshMode=Default&imageRefreshMode=None&replaceAllMetadata=false&replaceAllImages=false&regenerateTrickplay=false");
            match local_call("POST", &path, &key, None) {
                Ok(_) => queued += 1,
                Err(_) => failed = true,
            }
        }
        if failed {
            errors.push(id);
        }
        store_doc(cursor, &json!(next))?;
    }
    if rows.is_empty()
        || page["TotalRecordCount"]
            .as_u64()
            .map_or(rows.len() < 10, |n| next >= n)
    {
        next = 0;
        store_doc(cursor, &json!(next))?;
    }
    Ok(json!({"queued":queued,"next":next,"errors":errors}))
}
