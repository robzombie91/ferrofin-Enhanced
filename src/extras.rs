fn avatar(req: &PluginRequest) -> Result<PluginResponse, u16> {
    if req.method != "GET" {
        return Err(405);
    }
    let cfg = compat::config(&host::get_config());
    if cfg["JellyseerrEnabled"] != true {
        return Err(404);
    }
    let base = cfg["JellyseerrUrls"]
        .as_str()
        .and_then(|s| s.lines().map(str::trim).find(|s| !s.is_empty()))
        .and_then(services::base)
        .ok_or(503u16)?;
    let raw = services::param(&req.query, "path").ok_or(400u16)?;
    let path = raw
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_start_matches('/');
    if path.len() > 512
        || !["avatar/", "avatarproxy/", "api/v1/avatar/"]
            .iter()
            .any(|p| path.starts_with(p))
        || path.split('/').any(|s| {
            s.is_empty()
                || s.starts_with('.')
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        return Err(400);
    }
    let reply = host::http_fetch(&ferrofin::plugin::types::HttpRequest {
        url: format!("{base}/{path}"),
        method: "GET".into(),
        headers: vec![],
        body: None,
    })
    .map_err(|_| 502u16)?;
    if reply.status != 200 {
        return Err(502);
    }
    if reply.body.len() > 1024 * 1024 {
        return Err(413);
    }
    let mime = branding::mime(&reply.body).ok_or(415u16)?;
    Ok(binary(mime, reply.body))
}

fn awards(req: &PluginRequest) -> Result<Value, u16> {
    if req.method != "GET" {
        return Err(405);
    }
    if compat::config(&host::get_config())["ShowAwards"] != true {
        return Err(404);
    }
    let (ty, id) = req.path[8..].split_once('/').ok_or(400u16)?;
    let prop = match ty {
        "tv" => "P4983",
        "movie" => "P4947",
        "person" => "P4985",
        _ => return Err(400),
    };
    let id = id.parse::<u32>().ok().filter(|n| *n > 0).ok_or(400u16)?;
    // Keep provider cache space bounded even after thousands of detail views.
    let key = format!("fe:awards-v2:{}", id % 16);
    let cache = state_doc(&key, json!({}))?;
    if cache["kind"] == ty
        && cache["id"] == id
        && cache["expires"].as_u64().unwrap_or_default() > now_ms()
    {
        return Ok(cache["result"].clone());
    }
    let claims = if ty == "person" {
        "?film ?claim ?statement . OPTIONAL { ?statement pq:P1686 ?work }"
    } else {
        "{ ?film ?claim ?statement } UNION { ?person ?claim ?statement . ?statement pq:P1686 ?film }"
    };
    let query = format!(
        r#"SELECT DISTINCT ?award ?awardLabel ?result ?year ?personLabel ?workLabel WHERE {{
    ?film wdt:{prop} "{id}" .
    VALUES (?claim ?value ?result) {{(p:P166 ps:P166 "Won") (p:P1411 ps:P1411 "Nominated")}}
    {claims}
    ?statement ?value ?award .
    OPTIONAL {{ ?statement pq:P585 ?date . BIND(YEAR(?date) AS ?year) }}
    SERVICE wikibase:label {{ bd:serviceParam wikibase:language "en". }}
    }} ORDER BY DESC(?year) LIMIT 300"#
    );
    let data = external_json(
        format!(
            "https://query.wikidata.org/sparql?format=json&query={}",
            encode_param(&query)
        ),
        vec![(
            "User-Agent".into(),
            format!(
                "FerrofinEnhanced/{} (https://github.com/robzombie91/ferrofin-Enhanced)",
                env!("CARGO_PKG_VERSION")
            ),
        )],
        None,
    )?;
    let result = group_awards(
        data["results"]["bindings"].as_array().ok_or(502u16)?,
        ty == "person",
    )?;
    if serde_json::to_vec(&result).unwrap().len() < 32768 {
        let _ = store_doc(
            &key,
            &json!({"kind":ty,"id":id,"expires":now_ms()+86400000,"result":result}),
        );
    }
    Ok(result)
}

fn group_awards(bindings: &[Value], person: bool) -> Result<Value, u16> {
    let mut rows: Vec<Value> = vec![];
    let mut identities = std::collections::BTreeMap::new();
    for row in bindings {
        let Some(name) = row["awardLabel"]["value"]
            .as_str()
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let result = &row["result"]["value"];
        if result != "Won" && result != "Nominated" {
            continue;
        }
        let year = row["year"]["value"]
            .as_str()
            .and_then(|s| s.parse::<i32>().ok());
        let identity = row["award"]["value"].as_str().unwrap_or(name);
        let index = *identities.entry((identity, year)).or_insert_with(|| {
            rows.push(json!({"Name":name,"Result":result,"Year":year,"Recipients":[],"Works":[]}));
            rows.len() - 1
        });
        let entry = &mut rows[index];
        if result == "Won" {
            entry["Result"] = json!("Won");
        }
        let (label, field) = if person {
            ("workLabel", "Works")
        } else {
            ("personLabel", "Recipients")
        };
        if let Some(s) = row[label]["value"].as_str().filter(|s| !s.is_empty()) {
            let values = entry[field].as_array_mut().unwrap();
            if !values.iter().any(|v| v == s) {
                values.push(json!(s));
            }
        }
    }
    for entry in &mut rows {
        for field in ["Recipients", "Works"] {
            entry[field]
                .as_array_mut()
                .unwrap()
                .sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        }
    }
    rows.sort_by(|a, b| {
        b["Year"]
            .as_i64()
            .cmp(&a["Year"].as_i64())
            .then(a["Name"].as_str().cmp(&b["Name"].as_str()))
    });
    let wins = rows.iter().filter(|v| v["Result"] == "Won").count();
    Ok(
        json!({"Found":!rows.is_empty(),"Confirmed":true,"Wins":wins,"Nominations":rows.len()-wins,"Awards":rows}),
    )
}
