use crate::resources;
use serde_json::{json, Value};

const USER: &str = "je-media-tags-user";
const PRESET: &str = "je-media-tags-preset";

fn fields() -> Vec<&'static str> {
    serde_json::from_str(include_str!("../tag-fields.json")).unwrap()
}

pub fn export(current: &Value) -> Value {
    let mut settings = json!({});
    for field in fields() {
        if let Some(value) = current.get(field) {
            settings[field] = value.clone();
        }
    }
    json!({"v":1,"kind":USER,"settings":settings})
}

pub fn preview(doc: &Value, current: &Value) -> Result<Value, &'static str> {
    if doc["v"] != 1 {
        return Err("version");
    }
    if doc["kind"] != USER && doc["kind"] != PRESET {
        return Err("kind");
    }
    let defaults: Value =
        serde_json::from_slice(resources::required("@defaults")).map_err(|_| "defaults")?;
    let mut imported = json!({});
    let mut changes = vec![];
    let mut skipped = vec![];
    let names = fields();
    for (field, value) in doc["settings"].as_object().ok_or("settings")? {
        if !names.contains(&field.as_str()) {
            skipped.push(json!({"field":field,"reason":"unknown"}));
            continue;
        }
        let old = &current[field];
        let expected = &defaults[field];
        let invalid = if field.ends_with("TagOrder") {
            !value.as_u64().is_some_and(|n| (1..=12).contains(&n))
        } else if field.ends_with("TagsPosition") {
            !matches!(
                value.as_str(),
                Some("top-left" | "top-right" | "bottom-left" | "bottom-right")
            )
        } else {
            match field.as_str() {
                "TagGroupOrder" | "RatingTagsSources" if !value.is_null() => {
                    !value.as_array().is_some_and(|a| {
                        a.len() <= 64
                            && a.iter().all(|x| {
                                x.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 100)
                            })
                    })
                }
                "TagLayouts" | "TagGroupScopes" | "TagGroupCaps" | "TagShapeOverrides" => {
                    !value.is_null() && !value.is_object()
                }
                "QualityAudioDisplayMode"
                | "QualityVideoCodecDisplayMode"
                | "QualityHdrDisplayMode" => !matches!(value.as_str(), Some("highest" | "all")),
                "QualityMinimumResolution" => {
                    !matches!(value.as_str(), Some("off" | "720p" | "1080p" | "4k"))
                }
                "SeriesQualityAggregation" => !matches!(
                    value.as_str(),
                    Some("representative" | "latest" | "best" | "shared" | "mixed")
                ),
                "LanguageTagsStyle" => !matches!(value.as_str(), Some("flags" | "codes")),
                "LanguageTagsCountBadge" => {
                    !matches!(value.as_str(), Some("off" | "only" | "both"))
                }
                "TagLayoutSettingsVersion" => !value.is_null() && !value.is_u64(),
                "RatingTagsMinScore" => !matches!(value.as_u64(), Some(0 | 5..=8)),
                "UseNativePosterTags" => !value.is_null() && !value.is_boolean(),
                _ => false,
            }
        };
        if invalid
            || (!expected.is_null()
                && std::mem::discriminant(expected) != std::mem::discriminant(value))
            || value.as_str().is_some_and(|s| s.len() > 65536)
            || (field == "TagStylePreset"
                && !value.is_null()
                && !matches!(
                    value.as_str(),
                    Some("default" | "glass" | "outline" | "dark" | "light" | "mono" | "poster")
                ))
        {
            skipped.push(json!({"field":field,"reason":"invalid"}));
            continue;
        }
        imported[field] = value.clone();
        if old != value {
            changes.push(json!({"field":field,"from":old,"to":value}))
        }
    }
    Ok(
        json!({"v":1,"kind":doc["kind"],"name":doc["name"],"description":doc["description"],"changes":changes,"imported":imported,"skipped":skipped}),
    )
}

fn valid_filters(filters: &str) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    filters.len() <= 4000
        && filters.split('&').all(|pair| {
            let Some((name, value)) = pair.split_once('=') else {
                return false;
            };
            matches!(
                name,
                "jeType"
                    | "jeSort"
                    | "jeReleased"
                    | "jeScore"
                    | "jeVotes"
                    | "jeRuntime"
                    | "jeRole"
                    | "jeGenres"
                    | "jeLanguage"
                    | "jeRating"
                    | "jeServices"
                    | "jeKeywords"
                    | "jeWithout"
                    | "jeWithoutGenres"
                    | "jeWithoutLanguage"
                    | "jeAny"
                    | "jeAll"
            ) && seen.insert(name)
                && (1..=2000).contains(&value.len())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"%._~:,/-!*'()".contains(&b))
        })
}

// Prepare the whole batch in memory so a bad entry cannot leave half a list.
pub fn import(store: &mut Value, profiles: bool, body: &Value) -> Result<Value, &'static str> {
    let mut copy = store.clone();
    if copy["list"].is_null() {
        copy["list"] = json!([]);
    }
    if copy["list"] != body["before"] {
        return Err("conflict");
    }
    let entries = body["entries"].as_array().ok_or("entries")?;
    if entries.len() > if profiles { 30 } else { 10 } {
        return Err("full");
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut skipped = vec![];
    for entry in entries {
        let name = entry["name"].as_str().ok_or("name")?.trim().to_lowercase();
        if !seen.insert(name.clone()) {
            return Err("duplicate");
        }
        let list = copy["list"].as_array_mut().ok_or("storage")?;
        let mut matches = list
            .iter()
            .enumerate()
            .filter(|(_, v)| v["name"].as_str().is_some_and(|n| n.to_lowercase() == name));
        let existing = matches.next().map(|(i, _)| i);
        if matches.next().is_some() {
            return Err("duplicate");
        }
        if existing.is_some() && body["replace"] != true {
            continue;
        }
        let old = existing.map(|i| list.remove(i));
        let result = edit(&mut copy, profiles, "POST", None, entry)?;
        if result["skipped"].as_array().is_some_and(|v| !v.is_empty()) {
            skipped.push(json!({"name":name,"fields":result["skipped"]}));
        }
        if let (Some(index), Some(old)) = (existing, old) {
            let list = copy["list"].as_array_mut().ok_or("storage")?;
            let mut new = list.pop().ok_or("storage")?;
            new["id"] = old["id"].clone();
            list.insert(index, new);
        }
    }
    if serde_json::to_vec(&copy).unwrap().len() > 512 * 1024 {
        return Err("full");
    }
    let response = json!({"list":copy["list"],"skipped":skipped});
    if body["apply"] == true {
        *store = copy;
    }
    Ok(response)
}

pub fn edit(
    store: &mut Value,
    profiles: bool,
    method: &str,
    id: Option<&str>,
    body: &Value,
) -> Result<Value, &'static str> {
    let max = if profiles { 30 } else { 10 };
    let seq = store["seq"].as_u64().unwrap_or(0) + 1;
    if store["list"].is_null() {
        store["list"] = json!([])
    }
    let list = store["list"].as_array_mut().ok_or("storage")?;
    match (method, id) {
        ("GET", None) if profiles => Ok(json!({"max":max,"profiles":list})),
        ("GET", None) => {
            let builtin: Value = serde_json::from_slice(resources::required("@presets")).unwrap();
            Ok(json!({"max":max,"builtIn":builtin,"offered":[],"mine":list}))
        }
        ("DELETE", Some(id)) => {
            let index = list
                .iter()
                .position(|item| item["id"] == id)
                .ok_or("missing")?;
            list.remove(index);
            Ok(json!({"success":true}))
        }
        ("POST", None) => {
            let name = body["name"].as_str().unwrap_or_default().trim();
            if name.is_empty()
                || name.encode_utf16().count() > 60
                || name.chars().any(char::is_control)
            {
                return Err("name");
            }
            let mut item = json!({"name":name,"id":format!("{seq:012x}")});
            let mut skipped = json!([]);
            if profiles {
                let filters = body["filters"].as_str().unwrap_or_default();
                if !valid_filters(filters) {
                    return Err("filters");
                }
                item["filters"] = json!(filters);
                if let Some(saved) = list.iter_mut().find(|x| {
                    x["name"]
                        .as_str()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                }) {
                    item["id"] = saved["id"].clone();
                    *saved = item.clone();
                    return Ok(json!({"profile":item}));
                }
            } else {
                let result = preview(body, &json!({}))?;
                if result["imported"].as_object().unwrap().is_empty() {
                    return Err("empty");
                }
                skipped = result["skipped"].clone();
                item["kind"] = json!(PRESET);
                item["v"] = json!(1);
                item["description"] = json!(body["description"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(240)
                    .collect::<String>());
                item["settings"] = result["imported"].clone();
            }
            if list.len() >= max {
                return Err("full");
            }
            list.push(item.clone());
            store["seq"] = json!(seq);
            if profiles {
                Ok(json!({"profile":item}))
            } else {
                Ok(json!({"preset":item,"skipped":skipped}))
            }
        }
        _ => Err("method"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preset_workflow() {
        let mut store = json!({});
        let data = edit(&mut store, false, "GET", None, &Value::Null).unwrap();
        assert_eq!(data["builtIn"].as_array().unwrap().len(), 3);
        let saved = edit(&mut store, false, "POST", None, &data["builtIn"][0]).unwrap();
        let id = saved["preset"]["id"].as_str().unwrap();
        assert_eq!(store["list"][0]["name"], "Cinephile");
        let plan = preview(&saved["preset"], &json!({"AutoPauseEnabled":true})).unwrap();
        assert!(plan["changes"].as_array().unwrap().len() > 5);
        edit(&mut store, false, "DELETE", Some(id), &Value::Null).unwrap();
        assert_eq!(store["list"], json!([]));
        let user = export(&json!({"JellyseerrApiKey":"private","ShowAudioInfoTag":true}));
        assert_eq!(user["settings"], json!({"ShowAudioInfoTag":true}));
    }
    #[test]
    fn profile_update() {
        let mut store = json!({});
        for filters in ["jeScore=1", "jeScore=2"] {
            edit(
                &mut store,
                true,
                "POST",
                None,
                &json!({"name":"Recent","filters":filters}),
            )
            .unwrap();
        }
        assert_eq!(store["list"].as_array().unwrap().len(), 1);
        assert_eq!(store["list"][0]["filters"], "jeScore=2");
    }
}
