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
        if !old.is_null()
            && !value.is_null()
            && std::mem::discriminant(old) != std::mem::discriminant(value)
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
            if name.is_empty() || name.chars().count() > 60 {
                return Err("name");
            }
            let mut item = json!({"name":name,"id":format!("{seq:012x}")});
            let mut skipped = json!([]);
            if profiles {
                let filters = body["filters"].as_str().unwrap_or_default().trim();
                if filters.is_empty()
                    || filters.len() > 4000
                    || filters.contains(['#', '?'])
                    || !filters.contains('=')
                {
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
        for filters in ["a=1", "a=2"] {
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
        assert_eq!(store["list"][0]["filters"], "a=2");
    }
}
