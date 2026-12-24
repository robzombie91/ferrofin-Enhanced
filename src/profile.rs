use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub fn key(authenticated: bool, user: Option<&str>) -> Option<String> {
    let id = user?;
    (authenticated && !id.is_empty() && id.len() <= 128).then(|| format!("profile:{id}"))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    settings: Settings,
    bookmarks: BTreeMap<String, Bookmark>,
}

type Settings = BTreeMap<String, serde_json::Value>;

fn defaults() -> Settings {
    schema()
        .into_iter()
        .map(|(k, rule)| (k, rule[1].clone()))
        .collect()
}

fn schema() -> BTreeMap<String, Vec<serde_json::Value>> {
    let groups: BTreeMap<String, BTreeMap<String, Vec<serde_json::Value>>> =
        serde_json::from_str(include_str!("../web/settings.json")).expect("settings schema");
    groups.into_values().flatten().collect()
}

fn valid(settings: &Settings) -> bool {
    let rules = schema();
    let mut keys = std::collections::HashSet::new();
    for (key, value) in settings {
        let Some(rule) = rules.get(key) else {
            return false;
        };
        let ok = match &rule[1] {
            serde_json::Value::Bool(_) => value.is_boolean(),
            serde_json::Value::Number(_) => value.as_i64().is_some_and(|n| {
                (rule[2].as_i64().unwrap()..=rule[3].as_i64().unwrap()).contains(&n)
            }),
            _ => {
                let Some(s) = value.as_str() else {
                    return false;
                };
                match rule[2].as_str() {
                    Some("key") => {
                        s.is_empty()
                            || (s.len() == 1
                                && s.as_bytes()[0].is_ascii_alphanumeric()
                                && keys.insert(s.to_ascii_lowercase()))
                    }
                    Some("id") => s.is_empty() || valid_id(s),
                    Some("color") => {
                        s.len() == 7
                            && s.starts_with('#')
                            && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
                    }
                    Some("url") => {
                        s.is_empty()
                            || (s.len() <= 256
                                && (s.starts_with("https://") || s.starts_with("http://"))
                                && !s.contains(['@', '?', '#', '\\'])
                                && !s.chars().any(|c| c.is_whitespace() || c.is_control()))
                    }
                    _ => rule[2]
                        .as_array()
                        .is_some_and(|choices| choices.contains(value)),
                }
            }
        };
        if !ok {
            return false;
        }
    }
    let on = |k: &str| settings.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    (!on("randomButtonEnabled") || on("randomIncludeMovies") || on("randomIncludeShows"))
        && !(on("autoPauseEnabled") && on("autoPipEnabled"))
}

impl Profile {
    pub fn load(stored: Option<&[u8]>, config: &str) -> Result<Self, ()> {
        let mut profile = Self {
            settings: defaults(),
            ..Self::default()
        };
        if let Some(bytes) = stored {
            let old: Self = serde_json::from_slice(bytes).map_err(|_| ())?;
            profile.settings.extend(old.settings);
            profile.bookmarks = old.bookmarks;
            if !valid(&profile.settings) {
                return Err(());
            }
        } else if let Ok(config) = serde_json::from_str::<serde_json::Value>(config) {
            if let Ok(settings) = serde_json::from_value::<Settings>(config["Defaults"].clone()) {
                let mut merged = defaults();
                merged.extend(settings);
                if valid(&merged) {
                    profile.settings = merged;
                }
            }
        }
        Ok(profile)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Bookmark {
    item_id: String,
    name: String,
    timestamp: f64,
    label: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Change {
    Settings { settings: Settings },
    Save { id: String, bookmark: Bookmark },
    Delete { id: String },
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

impl Profile {
    pub fn apply(&mut self, body: &[u8]) -> Result<(), ()> {
        if body.len() > 8192 {
            return Err(());
        }
        match serde_json::from_slice(body).map_err(|_| ())? {
            Change::Settings { settings } => {
                let mut merged = defaults();
                merged.extend(self.settings.clone());
                merged.extend(settings);
                if !valid(&merged) {
                    return Err(());
                }
                self.settings = merged;
            }
            Change::Save { id, bookmark } => {
                if !valid_id(&id)
                    || !valid_id(&bookmark.item_id)
                    || !(0.0..=604800.0).contains(&bookmark.timestamp)
                    || bookmark.name.len() > 512
                    || bookmark.label.len() > 256
                    || (self.bookmarks.len() >= 200 && !self.bookmarks.contains_key(&id))
                {
                    return Err(());
                }
                self.bookmarks.insert(id, bookmark);
            }
            Change::Delete { id } => {
                self.bookmarks.remove(&id).ok_or(())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caller_required() {
        assert_eq!(key(false, Some("a")), None);
        assert_eq!(key(true, None), None);
        assert_ne!(key(true, Some("a")), key(true, Some("b")));
    }

    #[test]
    fn bookmark_round_trip() {
        let mut p = Profile::default();
        p.apply(br#"{"action":"save","id":"a","bookmark":{"itemId":"ab","timestamp":12.5,"name":"Film","label":"Scene"}}"#).unwrap();
        let mut restored: Profile =
            serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(restored.bookmarks["a"].timestamp, 12.5);
        restored.apply(br#"{"action":"delete","id":"a"}"#).unwrap();
        assert!(restored.bookmarks.is_empty());
    }

    #[test]
    fn reject_invalid_changes() {
        let mut p = Profile::default();
        assert!(p
            .apply(br#"{"action":"settings","settings":{"randomButtonEnabled":true}}"#)
            .is_err());
        assert!(p.apply(br#"{"action":"save","id":"b","bookmark":{"itemId":"ab","timestamp":-1,"name":"","label":""}}"#).is_err());
        assert!(p.bookmarks.is_empty());
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    #[test]
    fn old_profile_keeps_bookmarks_and_ignores_server_defaults() {
        let old=br#"{"settings":{"shortcuts":true},"bookmarks":{"b":{"itemId":"a","name":"Film","timestamp":1.0,"label":"Scene"}}}"#;
        let config = r#"{"Defaults":{"seekSeconds":25}}"#;
        let mut p = Profile::load(Some(old), config).unwrap();
        assert_eq!(p.settings["seekSeconds"], 10);
        p.apply(br#"{"action":"settings","settings":{"showYear":true}}"#)
            .unwrap();
        assert_eq!(p.settings["shortcuts"], true);
        assert_eq!(p.bookmarks["b"].label, "Scene");
        assert_eq!(
            Profile::load(None, config).unwrap().settings["seekSeconds"],
            25
        );
    }

    #[test]
    fn invalid_options_do_not_replace_valid_preferences() {
        let mut p = Profile::load(None, "{}").unwrap();
        for bad in [
            r#"{"panelKey":"J"}"#,
            r#"{"seekSeconds":0}"#,
            r#"{"seerrUrl":"javascript:alert(1)"}"#,
            r#"{"unknown":true}"#,
            r#"{"autoPipEnabled":true,"autoPauseEnabled":true}"#,
            r#"{"subtitleFont":"invalid"}"#,
        ] {
            let body = format!(r#"{{"action":"settings","settings":{bad}}}"#);
            assert!(p.apply(body.as_bytes()).is_err());
            assert_eq!(p.settings, defaults());
        }
        let body = serde_json::json!({"action":"settings","settings":defaults()});
        p.apply(&serde_json::to_vec(&body).unwrap()).unwrap();
    }
}
