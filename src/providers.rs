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
        if remaining.is_some() || limit.is_some() {
            let _ = store_doc(
                "fe:ddd-usage",
                &json!({"RemainingMonth":remaining,"LimitMonth":limit}),
            );
        }
    }
    match reply.status {
        200..=299 => serde_json::from_slice(&reply.body).map_err(|_| 502),
        404 | 429 => Err(reply.status),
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
            let list = external_json(format!("{base}/languages"), vec![], None)?;
            let codes: Vec<_> = list
                .as_array()
                .ok_or(502u16)?
                .iter()
                .filter_map(|i| i["code"].as_str())
                .collect();
            Ok(json!({"languages":codes}))
        }
        ("POST", "/translate") => {
            let data = request_json(req, 65536)?;
            let text = data["text"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 32000)
                .ok_or(400u16)?;
            let target = data["target"]
                .as_str()
                .filter(|s| s.len() <= 16 && valid_id(s))
                .ok_or(400u16)?;
            let mut body = json!({"q":text,"source":"auto","target":target,"format":"text"});
            if let Ok(key) = provider_key(cfg, "ReviewTranslationApiKey") {
                body["api_key"] = json!(key)
            }
            let reply = external_json(format!("{base}/translate"), json_headers(), Some(body))?;
            Ok(json!({"text":reply["translatedText"].as_str().ok_or(502u16)?}))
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
fn anilist(req: &PluginRequest) -> Result<Value, u16> {
    let id = services::param(&req.query, "anilistId")
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or(400u16)?;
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
    Ok(json!({"Reviews":reviews}))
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
    let path = if account {
        "user".into()
    } else {
        let (kind, id) = title_pair(route)?;
        format!("tmdb/{}/{id}", if kind == "tv" { "show" } else { "movie" })
    };
    let data = external_json(
        format!(
            "https://api.mdblist.com/{path}?apikey={}",
            encode_param(key)
        ),
        vec![],
        None,
    )?;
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
        .map(|r| {
            json!({"Source":r["source"],"Value":r["value"],"Score":r["score"],"Votes":r["votes"],
            "Url":r["url"].as_str().filter(|s|s.starts_with("https://"))})
        })
        .collect();
    if let Some(score) = data["score"].as_f64() {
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
    let Some(item) = search.as_array().ok_or(502u16)?.iter().find(|i| {
        i["itemTypeName"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(kind))
    }) else {
        return Ok(json!({"Found":false,"Confirmed":true}));
    };
    let item_id = item["id"].as_u64().ok_or(502u16)?;
    let detail = get(&format!("items/{item_id}"))?;
    let topics: Vec<_> = detail["topicItemStats"]
        .as_array()
        .ok_or(502u16)?
        .iter()
        .filter_map(|s| {
            let yes = s["yesSum"].as_u64().unwrap_or_default();
            let no = s["noSum"].as_u64().unwrap_or_default();
            (yes > 0 || no > 0)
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
            mdblist(req, &cfg, p.strip_prefix("/mdblist-ratings/").unwrap())
        }
        _ if req.method != "GET" => Err(405),
        "/anilist/reviews"
            if cfg["ShowAnilistReviews"] == true
                && (req.is_admin || unrestricted_viewer(user)?) =>
        {
            anilist(req)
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
            warnings(&cfg, &p[5..])
        }
        _ => Err(403),
    }
}
