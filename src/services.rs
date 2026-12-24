use serde_json::{json, Value};

pub fn param(query: &str, key: &str) -> Option<String> {
    let raw = query.split('&').find_map(|part| {
        let (k, v) = part.split_once('=')?;
        (k == key).then_some(v)
    })?;
    if raw.len() > 4096 {
        return None;
    }
    let mut it = raw.bytes();
    let mut out = Vec::new();
    while let Some(c) = it.next() {
        out.push(match c {
            b'%' => {
                ((it.next()? as char).to_digit(16)? * 16 + (it.next()? as char).to_digit(16)?) as u8
            }
            b'+' => b' ',
            _ => c,
        });
    }
    String::from_utf8(out).ok()
}

pub fn base(url: &str) -> Option<&str> {
    let trimmed = url.trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    if authority.is_empty()
        || rest.contains("..")
        || rest.len() > 1024
        || !rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"./:_-[]".contains(&b))
    {
        return None;
    }
    Some(trimmed)
}

pub fn instances(config: &Value, service: &str) -> Option<Vec<Value>> {
    let raw = &config[format!("{service}Instances")];
    let mut list: Vec<Value> = if let Some(s) = raw.as_str() {
        serde_json::from_str(s).ok()?
    } else {
        serde_json::from_value(raw.clone()).ok()?
    };
    if list.is_empty() {
        let url = &config[format!("{service}Url")];
        if url.as_str().is_some_and(|v| !v.is_empty()) {
            list.push(json!({"Name":service,"Url":url,"ApiKey":config[format!("{service}ApiKey")],"Enabled":true,"UrlMappings":config[format!("{service}UrlMappings")]}));
        }
    }
    Some(list)
}

pub fn private(config: &Value, admin: bool) -> Value {
    let mut data = json!({});
    if !admin {
        return data;
    }
    for service in ["Sonarr", "Radarr", "Bazarr", "Shoko"] {
        for suffix in ["Url", "UrlMappings"] {
            let k = format!("{service}{suffix}");
            data[&k] = config[&k].clone();
        }
    }
    for service in ["Sonarr", "Radarr"] {
        let list = instances(config, service);
        data[format!("{service}InstancesCorrupt")] = json!(list.is_none());
        data[format!("{service}Instances")]=Value::Array(list.unwrap_or_default().iter().map(|item|json!({
            "Name":item["Name"].as_str().unwrap_or(service),"Url":item["Url"].as_str().unwrap_or_default(),
            "UrlMappings":item["UrlMappings"].as_str().unwrap_or_default(),"Enabled":item["Enabled"].as_bool().unwrap_or(true)
        })).collect());
    }
    data
}

pub fn matches(
    config: &Value,
    service: &str,
    id: u64,
    mut fetch: impl FnMut(&str, &str, &str) -> Result<Value, u16>,
) -> Value {
    let sonarr = service == "Sonarr";
    let field = if sonarr { "tvdbId" } else { "tmdbId" };
    let resource = if sonarr { "series" } else { "movie" };
    let suffix = format!("/api/v3/{resource}?{field}={id}");
    let mut matches = Vec::new();
    let mut errors = Vec::new();
    for instance in instances(config, service)
        .unwrap_or_default()
        .iter()
        .filter(|i| i["Enabled"] != false)
        .take(8)
    {
        let name = instance["Name"].as_str().unwrap_or(service);
        let key = instance["ApiKey"].as_str().unwrap_or_default();
        let url = instance["Url"].as_str().unwrap_or_default();
        let Ok(Value::Array(items)) = fetch(url, key, &suffix) else {
            errors.push(json!({"instanceName":name,"message":"Could not reach service"}));
            continue;
        };
        for item in items.iter().filter(|i| i[field].as_u64() == Some(id)) {
            matches.push(json!({"instanceName":name,"instanceUrl":url,"urlMappings":instance["UrlMappings"],
                "titleSlug":item["titleSlug"],"hasFile":item["hasFile"],"episodeFileCount":item["statistics"]["episodeFileCount"],
                "episodeCount":item["statistics"]["episodeCount"],"sizeOnDisk":item["statistics"]["sizeOnDisk"].as_u64().or(item["sizeOnDisk"].as_u64()),
                "rootFolderPath":item["rootFolderPath"]}));
        }
    }
    json!({"matches":matches,"errors":errors})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_links() {
        let c = json!({"SonarrInstances":r#"[{"Enabled":false},{"Name":"Series","ApiKey":"never-share","Url":"http://sonarr:8989"}]"#});
        assert_eq!(private(&c, false), json!({}));
        assert!(!private(&c, true).to_string().contains("never-share"));
        let result = matches(&c, "Sonarr", 123, |url, key, path| {
            assert_eq!(url, "http://sonarr:8989");
            assert_eq!(key, "never-share");
            assert_eq!(path, "/api/v3/series?tvdbId=123");
            Ok(json!([{"tvdbId":123,"titleSlug":"show"},{"tvdbId":124}]))
        });
        assert_eq!(result["matches"].as_array().unwrap().len(), 1);
        assert_eq!(result["matches"][0]["titleSlug"], "show");
        assert_eq!(
            param("url=http%3A%2F%2Fsonarr&v=2", "url").as_deref(),
            Some("http://sonarr")
        );
        assert!(base("http://user@server").is_none());
        assert!(base("file:///tmp").is_none());
        assert_eq!(base("http://sonarr:8989/"), Some("http://sonarr:8989"));
    }
}
