fn external_json(
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Value>,
) -> Result<Value, u16> {
    let ddd = url.starts_with("https://www.doesthedogdie.com/api/v3/");
    let reply = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
        url,
        method: if body.is_some() { "POST" } else { "GET" }.into(),
        headers,
        body: body.map(|b| serde_json::to_vec(&b).unwrap()),
    })
    .map_err(|_| 502u16)?;
    if ddd {
        let read = |name: &str| {
            reply
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .and_then(|(_, v)| v.parse::<u64>().ok())
        };
        let remaining = read("x-ratelimit-remaining-month");
        let limit = read("x-ratelimit-limit-month");
        let minute = read("x-ratelimit-remaining-minute");
        if remaining.is_some() || limit.is_some() || minute.is_some() {
            let _ = store_doc(
                "fe:ddd-usage",
                &json!({"RemainingMonth":remaining,"LimitMonth":limit,"RemainingMinute":minute,"UpdatedAt":iso_date(now_ms())}),
            );
        }
    }
    match reply.status {
        200..=299 => serde_json::from_slice(&reply.body).map_err(|_| 502),
        400 | 403 | 404 | 422 | 429 => Err(reply.status),
        _ => Err(502),
    }
}
fn provider_key<'a>(cfg: &'a Value, name: &str) -> Result<&'a str, u16> {
    cfg[name]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 2048 && s.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or(503)
}
fn logo(req: &PluginRequest, file: &str) -> Result<PluginResponse, u16> {
    if req.method != "GET" {
        return Err(405);
    }
    let (stem, ext) = file.split_once('.').ok_or(404u16)?;
    if !valid_id(stem) || !matches!(ext, "jpg" | "jpeg" | "png" | "webp") {
        return Err(404);
    }
    let reply = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
        method: "GET".into(),
        url: format!("https://image.tmdb.org/t/p/w92/{file}"),
        headers: vec![],
        body: None,
    })
    .map_err(|_| 502u16)?;
    if reply.status != 200 || reply.body.len() > 512 * 1024 {
        return Err(404);
    }
    Ok(binary(
        branding::mime(&reply.body).ok_or(415u16)?,
        reply.body,
    ))
}
fn language_code(s: &str) -> bool {
    let (main, region) = s.split_once('-').map_or((s, None), |(a, b)| (a, Some(b)));
    (2..=3).contains(&main.len())
        && main.bytes().all(|c| c.is_ascii_alphabetic())
        && region.is_none_or(|r| {
            (2..=8).contains(&r.len()) && r.bytes().all(|c| c.is_ascii_alphanumeric())
        })
}

// Preserve separators outside the translated text. Limit chunks by UTF-16
// length as in the client, without cutting a Unicode scalar in half.
fn review_chunks(mut text: &str) -> Vec<(&str, &str)> {
    let mut chunks = vec![];
    while !text.is_empty() {
        let mut length = 0;
        let mut boundary = 0;
        let mut cut = text.len();
        for (pos, c) in text.char_indices() {
            if c == '\n' {
                cut = pos;
                break;
            }
            length += c.len_utf16();
            if length > 2000 {
                cut = if boundary == 0 { pos } else { boundary };
                break;
            }
            if c.is_whitespace() {
                boundary = pos;
            }
        }
        let (piece, rest) = text.split_at(cut);
        let next = rest.trim_start();
        chunks.push((piece, &rest[..rest.len() - next.len()]));
        text = next;
    }
    chunks
}
// Bounded slots for public provider data only. Never cache account or usage responses.
fn cached_public(
    scope: &str,
    identity: &str,
    ttl: u64,
    fetch: impl FnOnce() -> Result<Value, u16>,
) -> Result<Value, u16> {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    identity.hash(&mut hash);
    let digest = hash.finish();
    let key = format!("fe:public:{scope}:{}", digest % 16);
    let now = now_ms();
    if let Ok(entry) = state_doc(&key, Value::Null) {
        if entry["digest"] == digest && entry["expires"].as_u64().is_some_and(|v| v > now) {
            return Ok(entry["data"].clone());
        }
    }
    let data = fetch()?;
    if !data.is_null() && serde_json::to_vec(&data).unwrap().len() <= 16384 {
        let _ = store_doc(
            &key,
            &json!({"digest":digest,"expires":now+ttl,"data":data}),
        );
    }
    Ok(data)
}

fn translation(req: &PluginRequest, cfg: &Value) -> Result<Value, u16> {
    if cfg["ReviewTranslationEnabled"] != true {
        return Err(403);
    }
    let base = cfg["ReviewTranslationUrl"]
        .as_str()
        .and_then(services::base)
        .ok_or(503u16)?;
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/translate/languages") => {
            let list = cached_public("languages", base, 3600000, || {
                external_json(format!("{base}/languages"), vec![], None)
            })?;
            let languages = list.as_array().ok_or(502u16)?;
            let targets = languages
                .iter()
                .find(|row| row["code"] == "en")
                .and_then(|row| row["targets"].as_array());
            let codes: Vec<_> = if let Some(t) = targets {
                t.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| language_code(s))
                    .collect()
            } else {
                languages
                    .iter()
                    .filter_map(|l| l["code"].as_str())
                    .filter(|s| language_code(s))
                    .collect()
            };
            Ok(json!({"languages":codes}))
        }
        ("POST", "/translate") => {
            let data = request_json(req, 131072)?;
            let text = data["text"]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.encode_utf16().count() <= 20000)
                .ok_or(400u16)?
                .replace("\r\n", "\n");
            let target = data["target"]
                .as_str()
                .filter(|s| language_code(s))
                .ok_or(400u16)?;
            let source = match data.get("source") {
                None => "en",
                Some(v) => v
                    .as_str()
                    .filter(|s| *s == "auto" || language_code(s))
                    .ok_or(400u16)?,
            };
            if source.eq_ignore_ascii_case(target) {
                return Ok(json!({"text":text}));
            }
            let chunks = review_chunks(&text);
            let pieces: Vec<_> = chunks
                .iter()
                .map(|(s, _)| *s)
                .filter(|s| !s.trim().is_empty())
                .collect();
            let mut body = json!({"q":pieces,"source":source,"target":target,"format":"text"});
            if let Ok(key) = provider_key(cfg, "ReviewTranslationApiKey") {
                body["api_key"] = json!(key);
            }
            let reply = match external_json(
                format!("{base}/translate"),
                json_headers(),
                Some(body.clone()),
            ) {
                Err(400 | 422) if source == "auto" => {
                    body["source"] = json!("en");
                    external_json(format!("{base}/translate"), json_headers(), Some(body))?
                }
                result => result?,
            };
            let translated = &reply["translatedText"];
            let lines = translated
                .as_array()
                .map_or(std::slice::from_ref(translated), Vec::as_slice);
            if lines.len() != pieces.len() {
                return Err(502);
            }
            let mut parts = lines.iter();
            let mut out = String::new();
            for (s, separator) in chunks {
                out.push_str(if s.trim().is_empty() {
                    s
                } else {
                    parts.next().and_then(Value::as_str).ok_or(502u16)?
                });
                out.push_str(separator);
            }
            Ok(json!({"text":out}))
        }
        _ => Err(405),
    }
}
fn json_headers() -> Vec<(String, String)> {
    vec![
        ("Content-Type".into(), "application/json".into()),
        ("Accept".into(), "application/json".into()),
    ]
}
fn anime_title(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ā' => 'a',
            'é' | 'ē' => 'e',
            'ī' => 'i',
            'ō' => 'o',
            'ū' => 'u',
            '０'..='９' | 'ａ'..='ｚ' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn anime_match(req: &PluginRequest, cfg: &Value) -> Result<Option<u32>, u16> {
    let year = services::param(&req.query, "year")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| (1900..=2200).contains(n))
        .ok_or(400u16)?;
    let formats: &[&str] = match services::param(&req.query, "kind").as_deref() {
        None | Some("movie") => &["MOVIE"],
        Some("series") => &["TV", "TV_SHORT", "ONA", "OVA"],
        _ => return Err(400),
    };
    let mut terms = Vec::new();
    for key in ["title", "original"] {
        if let Some(text) = services::param(&req.query, key) {
            let term = text.trim();
            if term.is_empty()
                || term.len() > 512
                || term.chars().any(char::is_control)
                || anime_title(term).is_empty()
            {
                return Err(400);
            }
            if !terms
                .iter()
                .any(|t: &String| anime_title(t) == anime_title(term))
            {
                terms.push(term.to_owned());
            }
        }
    }
    if terms.is_empty() {
        return Err(400);
    }
    match anime_candidates(&terms, year, formats)? {
        AnimeCandidates::Unique(id) => return Ok(Some(id)),
        AnimeCandidates::Ambiguous => return Ok(None),
        AnimeCandidates::Missing => {}
    }
    // A regional release can have a different name AND year. Use
    // only the movie already identified by the library, never a fuzzy TMDB hit.
    let Some(id) = services::param(&req.query, "tmdbId")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| *v > 0)
    else {
        return Ok(None);
    };
    let Some(key) = cfg["TMDB_API_KEY"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    else {
        return Ok(None);
    };
    let series = formats != ["MOVIE"];
    let ty = if series { "tv" } else { "movie" };
    let movie = tmdb_fetch(&format!("{ty}/{id}"), key)?;
    if movie["id"] != id || movie["original_language"] != "ja" || movie["adult"] == true {
        return Ok(None);
    }
    let original_year = movie[if series {
        "first_air_date"
    } else {
        "release_date"
    }]
    .as_str()
    .and_then(|date| date.get(..4))
    .and_then(|v| v.parse::<u64>().ok())
    .filter(|n| (1900..=2200).contains(n))
    .unwrap_or(year);
    let mut aliases = Vec::new();
    for field in if series {
        ["original_name", "name"]
    } else {
        ["original_title", "title"]
    } {
        let Some(alias) = movie[field]
            .as_str()
            .map(str::trim)
            .filter(|s| s.len() <= 512 && !anime_title(s).is_empty())
        else {
            continue;
        };
        let same = |t: &String| anime_title(t) == anime_title(alias);
        if !aliases.iter().any(same) && (year != original_year || !terms.iter().any(same)) {
            aliases.push(alias.to_owned());
        }
    }
    match anime_candidates(&aliases, original_year, formats)? {
        AnimeCandidates::Unique(id) => Ok(Some(id)),
        _ => Ok(None),
    }
}

enum AnimeCandidates {
    Missing,
    Unique(u32),
    Ambiguous,
}

fn anime_candidates(terms: &[String], year: u64, formats: &[&str]) -> Result<AnimeCandidates, u16> {
    let mut matched = None;
    for term in terms {
        let mut seen = std::collections::BTreeSet::new();
        for page_number in 1..=5 {
            let query="query($page:Int!,$term:String!,$formats:[MediaFormat],$after:FuzzyDateInt,$before:FuzzyDateInt){Page(page:$page,perPage:50){pageInfo{hasNextPage} media(search:$term,type:ANIME,format_in:$formats,startDate_greater:$after,startDate_lesser:$before,isAdult:false){id format startDate{year} title{english romaji native} synonyms}}}";
            let result = external_json(
                "https://graphql.anilist.co".into(),
                json_headers(),
                Some(
                    json!({"query":query,"variables":{"page":page_number,"term":term,"formats":formats,"after":year*10000-1,"before":(year+1)*10000}}),
                ),
            )?;
            let page = &result["data"]["Page"];
            if !result["errors"].is_null() || !page["pageInfo"]["hasNextPage"].is_boolean() {
                return Err(502);
            }
            let rows = page["media"].as_array().ok_or(502u16)?;
            if page["pageInfo"]["hasNextPage"] == true && rows.is_empty() {
                return Err(502);
            }
            for row in rows {
                if let Some(id) = row["id"].as_u64() {
                    if !seen.insert(id) {
                        return Err(502);
                    }
                }
                if !row["format"].as_str().is_some_and(|f| formats.contains(&f))
                    || row["startDate"]["year"] != year
                {
                    continue;
                }
                let names = &row["title"];
                let exact = [&names["english"], &names["romaji"], &names["native"]]
                    .into_iter()
                    .chain(row["synonyms"].as_array().into_iter().flatten())
                    .filter_map(Value::as_str)
                    .any(|name| anime_title(name) == anime_title(term));
                if !exact {
                    continue;
                }
                let id = row["id"]
                    .as_u64()
                    .filter(|id| (1..=i32::MAX as u64).contains(id))
                    .ok_or(502u16)? as u32;
                if matched.is_some_and(|other| other != id) {
                    return Ok(AnimeCandidates::Ambiguous);
                }
                matched = Some(id);
            }
            if page["pageInfo"]["hasNextPage"] == false {
                break;
            }
            if page_number == 5 {
                return Err(413);
            }
        }
    }
    Ok(matched.map_or(AnimeCandidates::Missing, AnimeCandidates::Unique))
}

fn anilist(req: &PluginRequest, cfg: &Value) -> Result<Value, u16> {
    let id = if let Some(raw) = services::param(&req.query, "anilistId") {
        raw.parse::<u32>()
            .ok()
            .filter(|id| *id > 0 && *id <= i32::MAX as u32)
            .ok_or(400u16)?
    } else {
        let Some(id) = anime_match(req, cfg)? else {
            return Ok(json!({"Reviews":[]}));
        };
        id
    };
    let query="query($v:Int){Media(id:$v,type:ANIME){reviews(sort:RATING_DESC,perPage:10){nodes{summary score createdAt siteUrl user{name} body(asHtml:false)}}}}";
    let data = external_json(
        "https://graphql.anilist.co".into(),
        json_headers(),
        Some(json!({"query":query,"variables":{"v":id}})),
    )?;
    let reviews:Vec<_>=data["data"]["Media"]["reviews"]["nodes"].as_array().ok_or(502u16)?.iter().map(|r|{
        let created=r["createdAt"].as_u64().filter(|s|*s<253402300800).map(|s|iso_date(s*1000));
        json!({"Author":r["user"]["name"],"Content":r["body"],"Summary":r["summary"],"Score":r["score"],"CreatedAt":created,
            "Url":r["siteUrl"].as_str().filter(|s|s.starts_with("https://anilist.co/"))})
    }).collect();
    Ok(json!({"Reviews":reviews,"AniListId":id}))
}
fn mdblist(req: &PluginRequest, cfg: &Value, route: &str) -> Result<Value, u16> {
    let account = route == "account-status";
    if account && !req.is_admin {
        return Err(403);
    }
    if !account && cfg["MdblistRatingsEnabled"] != true {
        return Err(403);
    }
    let body = if account && req.method == "POST" {
        request_json(req, 4096)?
    } else if req.method == "GET" {
        Value::Null
    } else {
        return Err(405);
    };
    let key = provider_key(&body, "apiKey").or_else(|_| provider_key(cfg, "MdblistApiKey"))?;
    mdb_fetch(key, route)
}

fn mdb_fetch(key: &str, route: &str) -> Result<Value, u16> {
    let account = route == "account-status";
    let path = if account {
        "user".into()
    } else {
        let (kind, id) = title_pair(route)?;
        format!("tmdb/{}/{id}", if kind == "tv" { "show" } else { "movie" })
    };
    let data = match external_json(
        format!(
            "https://api.mdblist.com/{path}?apikey={}",
            encode_param(key)
        ),
        vec![],
        None,
    ) {
        Err(404) if !account => return Ok(json!({"Found":false,"Confirmed":true,"Ratings":[]})),
        other => other?,
    };
    if account {
        return Ok(
            json!({"RateLimit":data["rate_limit"],"RateLimitRemaining":data["rate_limit_remaining"],
            "RateLimitResetUnixSeconds":data["rate_limit_reset"],"IsSupporter":data["is_supporter"]}),
        );
    }
    let mut ratings: Vec<_> = data["ratings"]
        .as_array()
        .ok_or(502u16)?
        .iter()
        .filter(|r|r["source"].as_str().is_some_and(|s|!s.is_empty()))
        .map(|r| {
            let certified=if r["certified"].is_null(){None}else{Some(r["certified"]==true||r["certified"]==1)};
            json!({"Fresh":r["fresh"],"Certified":certified,"Source":r["source"],"Value":r["value"],"Score":r["score"],"Votes":r["votes"],
            "Url":r["url"].as_str().filter(|s|s.starts_with("https://"))})
        })
        .collect();
    if let Some(score) = data["score"]
        .as_f64()
        .filter(|_| !ratings.iter().any(|r| r["Source"] == "master"))
    {
        ratings.push(json!({"Source":"master","Value":score,"Score":score}))
    }
    Ok(json!({"Found":true,"Confirmed":true,"Ratings":ratings,"Ids":data["ids"]}))
}
fn title_pair(route: &str) -> Result<(&str, u32), u16> {
    let (kind, id) = route.split_once('/').ok_or(404u16)?;
    if !matches!(kind, "tv" | "movie") {
        return Err(404);
    }
    Ok((
        kind,
        id.parse::<u32>().ok().filter(|id| *id > 0).ok_or(400u16)?,
    ))
}
fn warning_match(search: &Value, kind: &str, id: u32) -> Result<Option<u64>, u16> {
    let mut found = None;
    for row in search.as_array().ok_or(502u16)? {
        let ty = row["itemTypeName"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !matches!(
            (kind, ty.as_str()),
            ("movie", "movie" | "film") | ("tv", "tv" | "series" | "tv show" | "tv series")
        ) {
            continue;
        }
        if ["tmdbId", "tmdb"].iter().any(|key| {
            let v = &row[*key];
            !v.is_null() && v.as_u64().or_else(|| v.as_str()?.parse().ok()) != Some(id.into())
        }) {
            continue;
        }
        let candidate = row["id"].as_u64().filter(|n| *n > 0).ok_or(502u16)?;
        if found.replace(candidate).is_some_and(|old| old != candidate) {
            return Err(409);
        }
    }
    Ok(found)
}

#[test]
fn warning_matches_require_unique_identity() {
    let mut rows = json!([{"id":1,"itemTypeName":"Movie"},{"id":2,"itemTypeName":"Series","tmdbId":"42"},{"id":3,"itemTypeName":"TV","tmdb":43}]);
    assert_eq!(warning_match(&rows, "tv", 42), Ok(Some(2)));
    rows[2]["tmdb"] = json!(42);
    assert_eq!(warning_match(&rows, "tv", 42), Err(409));
    rows[2]["id"] = json!(2);
    assert_eq!(warning_match(&rows, "tv", 42), Ok(Some(2)));
}

fn warnings(cfg: &Value, route: &str) -> Result<Value, u16> {
    let key = provider_key(cfg, "DoesTheDogDieApiKey")?;
    let get = |p: &str| {
        external_json(
            format!("https://www.doesthedogdie.com/api/v3/{p}"),
            vec![("X-API-KEY".into(), key.into())],
            None,
        )
    };
    if route == "usage" {
        get("items?tmdb=603")?;
        return state_doc("fe:ddd-usage", json!({}));
    }
    if route == "topics" {
        let topics = get("topics")?;
        let cats = get("topiccategories")?;
        let groups = get("topicsupercategories")?;
        let find = |list: &Value, id: &Value| {
            list.as_array()
                .and_then(|a| a.iter().find(|i| i["id"] == *id))
                .cloned()
                .unwrap_or_default()
        };
        let rows:Vec<_>=topics.as_array().ok_or(502u16)?.iter().map(|t|{
            let cat=find(&cats,&t["topicCategoryId"]);
            let group=find(&groups,&cat["topicSuperCategoryId"]);
            json!({"Id":t["id"],"Name":t["name"],"Category":cat["name"],"Group":group["shortName"]})
        }).collect();
        return Ok(json!({"Topics":rows}));
    }
    let (kind, id) = title_pair(route)?;
    let search = get(&format!("items?tmdb={id}"))?;
    let Some(item_id) = warning_match(&search, kind, id)? else {
        return Ok(json!({"Found":false,"Confirmed":true}));
    };
    let detail = get(&format!("items/{item_id}"))?;
    if !detail["id"].is_null() && detail["id"].as_u64() != Some(item_id) {
        return Err(502);
    }
    let topics: Vec<_> = detail["topicItemStats"]
        .as_array()
        .ok_or(502u16)?
        .iter()
        .filter_map(|s| {
            let yes = s["yesSum"].as_u64().unwrap_or_default();
            let no = s["noSum"].as_u64().unwrap_or_default();
            (s["topicId"].as_u64().is_some_and(|n| n > 0) && (yes > 0 || no > 0))
                .then(|| json!({"Yes":yes,"No":no,"Id":s["topicId"],"Name":s["topicName"]}))
        })
        .collect();
    Ok(
        json!({"Found":true,"Confirmed":true,"Topics":topics,"ItemId":item_id,"Name":detail["name"]}),
    )
}
fn trending(cfg: &Value) -> Result<Value, u16> {
    let key = provider_key(cfg, "TMDB_API_KEY")?;
    let data = tmdb_fetch("trending/all/day", key)?;
    let mut out = json!({"source":"tmdb-day","movies":{},"series":{}});
    for entry in data["results"].as_array().ok_or(502u16)? {
        let group = match entry["media_type"].as_str() {
            Some("movie") => "movies",
            Some("tv") => "series",
            _ => continue,
        };
        if let Some(id) = entry["id"].as_u64() {
            let rank = out[group].as_object().unwrap().len() + 1;
            out[group][id.to_string()] = json!(rank);
        }
    }
    Ok(out)
}
fn provider_request(req: &PluginRequest, user: &str) -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    match req.path.as_str() {
        "/translate" | "/translate/languages" => translation(req, &cfg),
        p if p.starts_with("/mdblist-ratings/") => {
            let route = &p["/mdblist-ratings/".len()..];
            if route == "account-status"
                || req.method != "GET"
                || cfg["MdblistRatingsEnabled"] != true
            {
                return mdblist(req, &cfg, route);
            }
            title_pair(route)?;
            let key = provider_key(&cfg, "MdblistApiKey")?;
            mdb_cached(key, route, false).map(|(data, _)| data)
        }
        _ if req.method != "GET" => Err(405),
        "/anilist/reviews"
            if cfg["ShowAnilistReviews"] == true
                && (req.is_admin || unrestricted_viewer(user)?) =>
        {
            anilist(req, &cfg)
        }
        "/status-tags/trending" if cfg["StatusTagsTrending"] == true => trending(&cfg),
        "/ddd/usage" => {
            if !req.is_admin {
                return Err(403);
            }
            provider_key(&cfg, "DoesTheDogDieApiKey")?;
            if services::param(&req.query, "refresh").as_deref() == Some("true") {
                warnings(&cfg, "usage")
            } else {
                state_doc("fe:ddd-usage", json!({}))
            }
        }
        p if p.starts_with("/ddd/") && cfg["DoesTheDogDieEnabled"] == true => {
            let route = &p[5..];
            if route != "topics" {
                title_pair(route)?;
            }
            let key = provider_key(&cfg, "DoesTheDogDieApiKey")?;
            cached_public("ddd", &format!("{route}:{key}"), 3600000, || {
                warnings(&cfg, route)
            })
        }
        _ => Err(403),
    }
}

// Direct-mapped slots bound the total state even on very large libraries.
// Foreground reads still work if the host cannot save the response.
fn mdb_slot(key: &str, route: &str) -> (String, u64) {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (key, route).hash(&mut hash);
    let digest = hash.finish();
    let slot = format!("fe:mdb:{}", digest % 128);
    (slot, digest)
}
fn mdb_cached(key: &str, route: &str, scheduled: bool) -> Result<(Value, bool), u16> {
    let (slot, digest) = mdb_slot(key, route);
    let cached = state_doc(&slot, Value::Null)?;
    let now = now_ms();
    if cached["digest"] == digest && cached["expires"].as_u64().is_some_and(|n| n > now) {
        return Ok((cached["data"].clone(), false));
    }
    let data = mdb_fetch(key, route)?;
    if serde_json::to_vec(&data).unwrap().len() <= 8192 {
        let ttl = if data["Found"] == true {
            7 * DAY
        } else {
            3 * DAY
        };
        let saved = store_doc(
            &slot,
            &json!({"digest":digest,"expires":now+ttl,"data":data}),
        );
        if scheduled {
            saved?;
        }
    }
    Ok((data, true))
}
fn refresh_mdb() -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if cfg["MdblistRatingsEnabled"] != true || cfg["MdblistRatingsFetchEnabled"] != true {
        return Err(409);
    }
    let local = saved_key()?;
    let key = provider_key(&cfg, "MdblistApiKey")?;
    let remaining = mdb_fetch(key, "account-status")?["RateLimitRemaining"]
        .as_u64()
        .ok_or(502u16)?;
    let reserve = cfg["MdblistFetchReserve"].as_u64().unwrap_or(400).max(1);
    let budget = remaining.saturating_sub(reserve).min(20);
    if budget == 0 {
        return Ok(json!({"fetched":0,"reserve":true}));
    }
    let cursor = "fe:mdb-cursor";
    let start = state_doc(cursor, json!(0))?.as_u64().unwrap_or(0);
    let path=format!("Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds&SortBy=SortName&StartIndex={start}&Limit=100");
    let data: Value =
        serde_json::from_slice(&local_request(&path, &local, None)?).map_err(|_| 502u16)?;
    let rows = data["Items"].as_array().ok_or(502u16)?;
    let mut next = start;
    let mut fetched = 0;
    let mut errors = vec![];
    for row in rows {
        // Failed requests may also consume the upstream quota.
        if fetched + errors.len() as u64 >= budget {
            break;
        }
        next += 1;
        let ty = match row["Type"].as_str() {
            Some("Movie") => "movie",
            Some("Series") => "tv",
            _ => continue,
        };
        let Some(id) = row["ProviderIds"]["Tmdb"]
            .as_str()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0)
        else {
            continue;
        };
        let route = format!("{ty}/{id}");
        match mdb_cached(key, &route, true) {
            Ok((_, false)) => continue,
            Ok((_, true)) => fetched += 1,
            Err(code) => errors.push(json!({"title":route,"status":code})),
        }
        store_doc(cursor, &json!(next))?;
    }
    if rows.is_empty()
        || data["TotalRecordCount"]
            .as_u64()
            .map_or(rows.len() < 100 && next == start + rows.len() as u64, |n| {
                next >= n
            })
    {
        next = 0;
    }
    store_doc(cursor, &json!(next))?;
    Ok(json!({"fetched":fetched,"next":next,"errors":errors}))
}

// Snapshot settings are independent of the native provider opt-in.
fn mdb_tag_ratings(entry: &mut Value, cfg: &Value) {
    if cfg["MdblistRatingsEnabled"] != true || cfg["MdblistRatingsAutoSyncEnabled"] != true {
        return;
    }
    mdb_scores(entry, cfg);
}
fn mdb_scores(entry: &mut Value, cfg: &Value) {
    if cfg["MdblistRatingsEnabled"] != true {
        return;
    }
    let Ok(key) = provider_key(cfg, "MdblistApiKey") else {
        return;
    };
    let kind = match entry["Type"].as_str() {
        Some("Movie") => "movie",
        Some("Series") => "tv",
        _ => return,
    };
    let Some(id) = entry["TmdbId"].as_str().and_then(|v| v.parse::<u32>().ok()) else {
        return;
    };
    let (slot, digest) = mdb_slot(key, &format!("{kind}/{id}"));
    let Ok(cached) = state_doc(&slot, Value::Null) else {
        return;
    };
    if cached["digest"] != digest || cached["expires"].as_u64().unwrap_or_default() <= now_ms() {
        return;
    }
    let Some(ratings) = cached["data"]["Ratings"].as_array() else {
        return;
    };
    for (field, scale) in [("CommunityRating", 10.), ("CriticRating", 1.)] {
        if cfg["MdblistRatingsOverwriteExisting"] != true && !entry[field].is_null() {
            continue;
        }
        for suffix in ["Source", "FallbackSource"] {
            let Some(source) = cfg[format!("Mdblist{field}{suffix}")]
                .as_str()
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if let Some(score) = ratings
                .iter()
                .find(|r| r["Source"] == source)
                .and_then(|r| r["Score"].as_f64())
                .filter(|v| (0.0..=100.0).contains(v))
            {
                entry[field] = json!(score / scale);
                break;
            }
        }
    }
}
