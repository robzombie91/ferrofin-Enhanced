fn dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let le = |i| u32::from(b[i]) + (u32::from(b[i + 1]) << 8);
    let (w, h) = match branding::mime(b)? {
        "image/png" if b.len() >= 33 && b.get(12..16) == Some(b"IHDR") => (
            u32::from_be_bytes(b[16..20].try_into().ok()?),
            u32::from_be_bytes(b[20..24].try_into().ok()?),
        ),
        "image/webp" if b.len() >= 30 => match &b[12..16] {
            b"VP8X" => (
                1 + le(24) + (u32::from(b[26]) << 16),
                1 + le(27) + (u32::from(b[29]) << 16),
            ),
            b"VP8 " if b[23..26] == [157, 1, 42] => (le(26) & 16383, le(28) & 16383),
            b"VP8L" if b[20] == 47 => (
                1 + (le(21) & 16383),
                1 + (((le(22) >> 6) + (u32::from(b[24]) << 10)) & 16383),
            ),
            _ => return None,
        },
        _ => return None,
    };
    ((1..=1024).contains(&w) && (1..=512).contains(&h)).then_some((w, h))
}

type QualityLabel = (String, String, Option<usize>);
fn image_entry((label, category, rank): &QualityLabel, slug: &str, bytes: &[u8]) -> Value {
    let mut entry = json!({"Slug":slug,"Label":label,"Category":category,"Rank":rank,"Version":null,"Width":null,"Height":null});
    if let Some((w, h)) = dimensions(bytes) {
        entry["Width"] = json!(w);
        entry["Height"] = json!(h);
        entry["Version"] = json!(format!(
            "{:x}",
            bytes
                .iter()
                .fold(0u64, |n, b| n.wrapping_mul(31).wrapping_add(*b as u64))
        ));
    }
    entry
}
fn quality_labels() -> std::collections::BTreeMap<String, QualityLabel> {
    serde_json::from_slice(resources::required("@quality")).unwrap()
}
fn quality_list() -> Vec<Value> {
    quality_labels()
        .into_iter()
        .map(|(slug, label)| {
            let bytes = host::get_state(&format!("fe:quality:{slug}")).unwrap_or_default();
            image_entry(&label, &slug, &bytes)
        })
        .collect()
}
fn client_config(config: &Value, auth: bool, admin: bool) -> Value {
    let mut public = compat::public(config, auth);
    if let Ok(state) = maintenance_state() {
        public["MaintenanceModeEnabled"] = json!(state["IsActive"] == true);
        public["MaintenanceModeMessage"] = state["Message"].clone();
        public["MaintenanceModeEndsAt"] = state["EndsAt"].clone();
    }
    if auth {
        public["TagCacheServerMode"] = json!(
            admin
                && config["TagCacheServerMode"] == true
                && config["SpoilerBlurEnabled"] != true
                && cache_index().is_ok_and(|s| tag_scope_matches(config, &s)
                    && s["pages"].as_u64().unwrap_or_default() > 0)
        );
        if let Ok(client) = Cleanup::new(config) {
            public["LeavingSoonAvailable"] = json!(true);
            public["LeavingSoonProvider"] = json!(client.name());
            public["MaintainerrActionsAvailable"] =
                json!(admin && (client.reclaim || config["LeavingSoonMaintainerrActions"] == true));
            public["RemovalRequestsAvailable"] =
                json!(client.reclaim && config["ReclaimerrUserRequests"] == true);
        } else if !leaving_names(config).is_empty() {
            public["LeavingSoonAvailable"] = json!(true);
            public["LeavingSoonProvider"] = json!("collections");
            public["MaintainerrActionsAvailable"] = json!(false);
            public["RemovalRequestsAvailable"] = json!(false);
        }
        public["ArrProgressActive"] = json!(
            admin
                && config["ArrSearchEnabled"] == true
                && config["ArrStatusArtworkProgressEnabled"] == true
                && host::get_state(SERVER_KEY).is_some()
        );
        public["ReviewTranslationServer"] = json!(
            config["ReviewTranslationEnabled"] == true
                && config["ReviewTranslationUrl"]
                    .as_str()
                    .and_then(services::base)
                    .is_some()
        );
        let mut map = json!({});
        for entry in quality_list() {
            if let Some(label) = entry["Label"]
                .as_str()
                .filter(|_| entry["Version"].is_string())
            {
                map[label] = entry.clone();
            }
        }
        public["QualityTagImages"] = map;
    }
    public
}
fn quality_request(req: &PluginRequest) -> Result<PluginResponse, u16> {
    if let Some(slug) = req.path.strip_prefix("/quality-tag-image/") {
        if req.method != "GET" {
            return Err(405);
        }
        if !quality_labels().contains_key(slug) {
            return Err(404);
        }
        let data = host::get_state(&format!("fe:quality:{slug}")).ok_or(404u16)?;
        return Ok(binary(branding::mime(&data).ok_or(500u16)?, data));
    }
    if !req.is_authenticated || !req.is_admin {
        return Err(403);
    }
    if req.path == "/quality-tag-images" && req.method == "GET" {
        return Ok(json_response(
            json!({"Labels":quality_list(),"MaxFileBytes":1024*1024,"MaxWidth":1024,"MaxHeight":512}),
        ));
    }
    let slug = req
        .path
        .strip_prefix("/quality-tag-images/")
        .ok_or(405u16)?;
    let labels = quality_labels();
    let label = labels.get(slug).ok_or(404u16)?;
    let bytes = match req.method.as_str() {
        "POST" => {
            let b = req.body.as_deref().ok_or(400u16)?;
            if b.len() > 1024 * 1024 {
                return Err(413);
            }
            dimensions(b).ok_or(415u16)?;
            Some(b)
        }
        "DELETE" => None,
        _ => return Err(405),
    };
    host::set_state(&format!("fe:quality:{slug}"), bytes).map_err(|_| 507u16)?;
    Ok(json_response(image_entry(
        label,
        slug,
        bytes.unwrap_or_default(),
    )))
}
