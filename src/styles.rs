use crate::resources;
use serde_json::{json, Value};

pub fn active(c: &Value) -> bool {
    c["TagStylesEnabled"] == true && matches!(c["TagStyleTarget"].as_str(), Some("web" | "both"))
}

fn override_colors(out: &mut Value, entries: &Value) {
    for (from, to) in [
        ("background", "background"),
        ("border", "border"),
        ("text", "color"),
    ] {
        if let Some(s) = entries[from].as_str() {
            let hex = s.strip_prefix('#').is_some_and(|v| {
                matches!(v.len(), 3 | 4 | 6 | 8) && v.bytes().all(|c| c.is_ascii_hexdigit())
            });
            let rgb = s
                .strip_prefix("rgba(")
                .or_else(|| s.strip_prefix("rgb("))
                .and_then(|v| v.strip_suffix(')'))
                .is_some_and(|v| {
                    v.bytes()
                        .all(|b| b.is_ascii_digit() || b" ,.%".contains(&b))
                });
            if s.len() <= 48 && (hex || rgb || s == "transparent") {
                out[to] = json!(s);
            }
        }
    }
}

pub fn web(c: &Value, query: &str) -> Value {
    let mut result = json!({"v":2,"preset":"default","age":[],"posterGroups":[],"quality":{},"languageLabels":{},"rating":{},"status":{},"genre":{},"awards":{},"custom":{},"logos":{}});
    if !active(c) {
        return result;
    }
    let cat: Value = serde_json::from_slice(resources::required("@styles")).unwrap();
    let doc: Value =
        serde_json::from_str(c["TagStyleOverrides"].as_str().unwrap_or("")).unwrap_or(Value::Null);
    let choice = query
        .split('&')
        .find_map(|x| x.strip_prefix("preset="))
        .filter(|v| c["TagStylesAllowUserPreset"] == true && cat["palettes"].get(*v).is_some());
    let preset = choice
        .or_else(|| c["TagStylePreset"].as_str())
        .unwrap_or("default");
    result["preset"] = json!(preset);
    for (group, labels) in cat["groups"].as_object().unwrap() {
        let selected = if choice.is_some() {
            preset
        } else {
            doc["groupPresets"][group].as_str().unwrap_or(preset)
        };
        if selected == "poster" {
            result["posterGroups"]
                .as_array_mut()
                .unwrap()
                .push(json!(group))
        }
        let mut names: Vec<&str> = labels
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l["key"].as_str())
            .collect();
        if matches!(
            group.as_str(),
            "custom" | "genre" | "quality" | "language" | "ageRating"
        ) {
            names.push("*")
        }
        if group == "custom" {
            if let Some(map) = doc["labels"].as_object() {
                names.extend(
                    map.keys()
                        .filter_map(|k| k.strip_prefix("custom:"))
                        .filter(|v| {
                            v.len() <= 100
                                && !matches!(*v, "__proto__" | "constructor" | "prototype")
                        }),
                );
            }
        }
        for key in names {
            let name = format!("{group}:{key}");
            let mut colors = if matches!(selected, "default" | "poster") {
                json!({})
            } else {
                cat["palettes"][selected][&name].clone()
            };
            override_colors(&mut colors, &doc["groups"][group]);
            override_colors(&mut colors, &doc["labels"][&name]);
            if colors.as_object().is_none_or(|m| m.is_empty()) {
                continue;
            }
            match (group.as_str(), key) {
                ("ageRating", "*") => result["ageDefault"] = colors,
                ("ageRating", _) => {
                    if let Ok(i) = key.parse::<usize>() {
                        colors["ratings"] = cat["age"][i]["ratings"].clone();
                        result["age"].as_array_mut().unwrap().push(colors);
                    }
                }
                ("language", "*") => result["language"] = colors,
                ("language", _) => result["languageLabels"][key] = colors,
                _ => result[group][key] = colors,
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_overrides() {
        let mut cfg = json!({"TagStylesEnabled":true,"TagStyleTarget":"web","TagStylePreset":"dark",
           "TagStyleOverrides":r##"{"groups":{"rating":{"text":"#aabbcc"}},"labels":{"rating:critic":{"text":"#123456","border":"url(x)"}}}"##});
        let data = web(&cfg, "preset=light");
        assert_eq!(data["preset"], "dark");
        assert_eq!(data["rating"]["critic"]["color"], "#123456");
        assert_eq!(data["rating"]["community"]["color"], "#aabbcc");
        assert_ne!(data["rating"]["critic"]["border"], "url(x)");
        cfg["TagStylesAllowUserPreset"] = json!(true);
        assert_eq!(web(&cfg, "preset=light")["preset"], "light");
    }
}
