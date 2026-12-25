use crate::resources;
use serde_json::{json, Value};

pub const DOCS: [(&str, &str); 5] = [
    ("Settings", "settings.json"),
    ("Bookmark", "bookmark.json"),
    ("Shortcuts", "shortcuts.json"),
    ("Elsewhere", "elsewhere.json"),
    ("HiddenContent", "hidden-content.json"),
];

pub fn config(raw: &str) -> Value {
    let mut defaults: Value = serde_json::from_slice(resources::required("@defaults")).unwrap();
    if let Ok(Value::Object(saved)) = serde_json::from_str(raw) {
        defaults.as_object_mut().unwrap().extend(saved);
    }
    defaults
}

pub fn public(config: &Value, authenticated: bool) -> Value {
    let mut view = json!({});
    let fields: Vec<&str> = serde_json::from_str(include_str!("../public-fields.json")).unwrap();
    for field in fields {
        if !authenticated
            && !matches!(
                field,
                "EnableLoginImage"
                    | "EnableCustomSplashScreen"
                    | "SplashScreenImageUrl"
                    | "DefaultLanguage"
                    | "ToastDuration"
                    | "UseIcons"
                    | "IconStyle"
            )
        {
            continue;
        }
        if let Some(value) = config.get(field) {
            view[field] = value.clone();
        }
    }
    // Only an eligible administrator with a complete snapshot can enable server mode in client_config.
    view["TmdbEnabled"] = json!(
        authenticated
            && config["TMDB_API_KEY"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
    );
    view["TagStyleWebActive"] = json!(authenticated && crate::styles::active(config));
    view["TagCacheServerMode"] = json!(false);
    view["NativePosterTagsEnabled"] = json!(false);
    view
}

pub fn same_user(caller: &str, target: &str) -> bool {
    !caller.is_empty()
        && caller
            .replace('-', "")
            .eq_ignore_ascii_case(&target.replace('-', ""))
}

pub fn valid_doc(name: &str) -> bool {
    DOCS.iter().any(|(_, file)| *file == name)
        || matches!(name, "ddd-triggers.json" | "spoilerblur.json")
}

fn pascal(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

pub fn seed(file: &str, legacy: &Value) -> Value {
    match file {
        "bookmark.json" => {
            let mut out = json!({"Bookmarks":{}});
            if let Some(old) = legacy["bookmarks"].as_object() {
                for (id, mark) in old {
                    let mut entry = json!({});
                    for field in ["itemId", "name", "timestamp", "label"] {
                        entry[pascal(field)] = mark[field].clone();
                    }
                    out["Bookmarks"][id] = entry;
                }
            }
            out
        }
        "settings.json" => {
            let mut out = json!({});
            if let Some(old) = legacy["settings"].as_object() {
                for (key, item) in old {
                    if matches!(
                        key.as_str(),
                        "randomButtonEnabled"
                            | "randomIncludeMovies"
                            | "randomIncludeShows"
                            | "randomScopeCurrentContainer"
                            | "randomUnwatchedOnly"
                            | "randomSourceId"
                            | "autoPauseEnabled"
                            | "autoResumeEnabled"
                            | "autoPipEnabled"
                            | "longPress2xEnabled"
                            | "pauseScreenEnabled"
                            | "pauseScreenDelaySeconds"
                            | "showWatchProgress"
                            | "showAudioLanguages"
                            | "showFileSizes"
                            | "showItemBitrate"
                            | "showRatingInPlayer"
                            | "pipButtonEnabled"
                            | "jumpBackButtonEnabled"
                            | "ratingTagsEnabled"
                            | "genreTagsEnabled"
                            | "ageRatingTagsEnabled"
                            | "statusTagsEnabled"
                            | "tagsHideOnHover"
                            | "showResolutionTag"
                            | "showDynamicRangeTag"
                            | "showVideoCodecTag"
                            | "showAudioInfoTag"
                            | "autoSkipIntro"
                            | "autoSkipOutro"
                            | "autoSkipPreview"
                            | "autoSkipRecap"
                            | "autoSkipCommercial"
                    ) {
                        out[pascal(key)] = item.clone();
                    }
                }
                if [
                    "showResolutionTag",
                    "showVideoCodecTag",
                    "showAudioInfoTag",
                    "showDynamicRangeTag",
                ]
                .iter()
                .any(|k| old.get(*k) == Some(&Value::Bool(true)))
                {
                    out["QualityTagsEnabled"] = json!(true);
                }
            }
            out
        }
        "shortcuts.json" => json!({"Shortcuts":[]}),
        "hidden-content.json" => json!({"Items":{},"Settings":{}}),
        _ => json!({}),
    }
}

pub fn sanitize(name: &str, body: &[u8]) -> Option<Value> {
    let mut v: Value = serde_json::from_slice(body).ok()?;
    let fields = v.as_object_mut()?;
    fields.retain(|k, _| {
        !k.eq_ignore_ascii_case("isadmin")
            && !matches!(k.as_str(), "__proto__" | "constructor" | "prototype")
    });
    if name == "bookmark.json" && !v["Bookmarks"].is_object() {
        return None;
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn privacy() {
        let c = config(
            r#"{"SonarrApiKey":"secret","JellyseerrApiKey":"secret","TrustedUsers":"secret","Unknown":"secret","DefaultLanguage":"de"}"#,
        );
        for auth in [true, false] {
            let view = public(&c, auth);
            assert!(!view.to_string().contains("secret"));
            assert_eq!(view["DefaultLanguage"], "de");
        }
        assert!(same_user("ab-cd", "ABCD"));
        assert!(!same_user("ab-cd", "aaaa"));
        assert!(!valid_doc("../other"));
        assert_eq!(
            sanitize("settings.json", br#"{"IsAdmin":true,"isAdmin":true}"#).unwrap(),
            json!({})
        );
    }
    #[test]
    fn migration() {
        let old = json!({"bookmarks":{"b":{"itemId":"abc","timestamp":10}},"settings":{"autoPauseEnabled":true,"seerrUrl":"private"}});
        assert_eq!(
            seed("bookmark.json", &old)["Bookmarks"]["b"]["ItemId"],
            "abc"
        );
        assert_eq!(
            seed("settings.json", &old),
            json!({"AutoPauseEnabled":true})
        );
        assert!(config("{}")["Shortcuts"].as_array().unwrap().len() > 20);
    }
}

// Only copy fields that the original client treats as per-user settings.
// The caller must never be able to name an arbitrary key from server config.
pub fn user_defaults(config: &Value, selection: Option<&[Value]>) -> Value {
    let names: std::collections::BTreeMap<&str, &str> =
        serde_json::from_str(include_str!("../user-fields.json")).unwrap();
    let mut out = json!({});
    for (source, target) in names {
        if selection.is_some_and(|names| !names.iter().any(|n| n == source)) {
            continue;
        }
        if let Some(value) = config.get(source) {
            out[target] = value.clone();
        }
    }
    out
}

// Each field keeps only its latest forced value. Users receive it on next
// refresh, and can edit it again without a later refresh undoing the change.
pub fn advance(policy: &mut Value, values: Value) {
    let rev = policy["rev"].as_u64().unwrap_or_default() + 1;
    policy["rev"] = json!(rev);
    for (key, value) in values.as_object().unwrap() {
        policy["fields"][key] = json!({"rev":rev,"value":value});
    }
}
pub fn reconcile(data: &mut Value, policy: &Value, seen: u64) {
    if let Some(fields) = policy["fields"].as_object() {
        for (key, change) in fields {
            if change["rev"].as_u64().unwrap_or_default() > seen {
                data[key] = change["value"].clone();
            }
        }
    }
}
#[cfg(test)]
mod policy_tests {
    use super::*;
    #[test]
    fn selective_apply_preserves_personal_and_private_fields() {
        let cfg =
            config(r#"{"AutoPauseEnabled":true,"JellyseerrApiKey":"key","DefaultSubtitleSize":4}"#);
        let mut policy = json!({});
        let selected = json!(["DefaultSubtitleSize", "JellyseerrApiKey"]);
        advance(
            &mut policy,
            user_defaults(&cfg, selected.as_array().map(Vec::as_slice)),
        );
        let mut data = json!({"AutoPauseEnabled":false});
        reconcile(&mut data, &policy, 0);
        assert_eq!(
            data,
            json!({"AutoPauseEnabled":false,"SelectedFontSizePresetIndex":4})
        );
        data["SelectedFontSizePresetIndex"] = json!(1);
        reconcile(&mut data, &policy, 1);
        assert_eq!(data["SelectedFontSizePresetIndex"], 1);
        let defaults = user_defaults(&cfg, None);
        assert_eq!(defaults["EpisodePreviewEnabled"], true);
        assert_eq!(defaults["FranchisePreviewEnabled"], true);
        assert_eq!(defaults.as_object().unwrap().len(), 100);
    }
}
