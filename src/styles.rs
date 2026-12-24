use crate::resources;
use serde_json::{json, Value};

pub fn active(c: &Value) -> bool {
    c["TagStylesEnabled"] == true && matches!(c["TagStyleTarget"].as_str(), Some("web" | "both"))
}

fn valid_rgb(value: &str) -> bool {
    let Some((name, args)) = value.strip_suffix(')').and_then(|s| s.split_once('(')) else {
        return false;
    };
    let parts = args.split(',').map(str::trim).collect::<Vec<_>>();
    let count = match name {
        "rgb" => 3,
        "rgba" => 4,
        _ => return false,
    };
    parts.len() == count
        && parts.iter().enumerate().all(|(i, v)| {
            let (number, max) = if let Some(n) = v.strip_suffix('%') {
                (n, 100.)
            } else {
                (*v, if i == 3 { 1. } else { 255. })
            };
            number.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && number
                    .parse::<f64>()
                    .is_ok_and(|n| (0.0..=max).contains(&n))
        })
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
            let rgb = valid_rgb(s);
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
        .or_else(|| {
            c["TagStylePreset"]
                .as_str()
                .filter(|v| cat["palettes"].get(*v).is_some())
        })
        .unwrap_or("default");
    result["preset"] = json!(preset);
    for (group, labels) in cat["groups"].as_object().unwrap() {
        let selected = if choice.is_some() {
            preset
        } else {
            doc["groupPresets"][group]
                .as_str()
                .filter(|v| cat["palettes"].get(*v).is_some())
                .unwrap_or(preset)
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
    fn pinned_quality_palette_and_css_validation() {
        let cfg =
            json!({"TagStylesEnabled":true,"TagStyleTarget":"both","TagStylePreset":"outline"});
        let view = web(&cfg, "");
        assert_eq!(view["quality"]["4K"]["color"], "#1e88e5");
        assert_eq!(view["quality"]["ATMOS"]["border"], "#2e7d32");
        assert_eq!(view["quality"]["HDR10"]["color"], "#ef6c00");
        assert!(valid_rgb("rgba(255, 10, 25%, 0.1)"));
        assert!(!valid_rgb("rgba(1,2,3,2)"));
        assert!(!valid_rgb("rgb(999,0,0)"));
    }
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
