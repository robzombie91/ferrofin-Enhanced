include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub fn get(path: &str) -> Option<(&'static str, &'static [u8])> {
    let i = ASSETS.binary_search_by_key(&path, |r| r.0).ok()?;
    let (_, mime, start, end) = ASSETS[i];
    Some((mime, &DATA[start..end]))
}

pub fn required(path: &str) -> &'static [u8] {
    get(path).expect("missing embedded asset").1
}

pub fn pages() -> impl Iterator<Item = (&'static str, &'static [u8], bool)> {
    PAGES.iter().map(|&name| {
        (
            name,
            required(&format!("@{name}")),
            name == "Ferrofin Enhanced",
        )
    })
}

pub fn bundle(query: &str) -> Option<Vec<u8>> {
    build_bundle(query, false)
}

pub fn source_map(query: &str) -> Option<Vec<u8>> {
    build_bundle(query, true)
}

fn build_bundle(query: &str, map: bool) -> Option<Vec<u8>> {
    let mut sections = Vec::new();
    let mut line = 0;
    let ids = query.split('&').find_map(|pair| pair.strip_prefix("g="));
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let names = ids.unwrap_or("").replace("%2C", ",").replace("%2c", ",");
    for group in names.split(',') {
        if !seen.insert(group) {
            continue;
        }
        let scripts: Vec<_> = MODULES
            .iter()
            .filter(|(id, _)| ids.is_none() || *id == group)
            .collect();
        if scripts.is_empty() {
            return None;
        }
        let count = scripts.len();
        if ids.is_none() {
            out.extend(
                format!("window.__JE_BUNDLE_TOTAL={count};window.__JE_BUNDLE_MODULES=[").bytes(),
            );
        } else {
            out.extend(format!("window.__JE_BUNDLES ||= Object.create(null);window.__JE_BUNDLES[{group:?}]={{total:{count},modules:[").bytes());
        }
        for (_, path) in scripts {
            out.extend_from_slice(b"function(){\n");
            let body = required(path);
            if map {
                let lines = body.iter().filter(|b| **b == b'\n').count();
                sections.push(serde_json::json!({"offset":{"line":line+1,"column":0},"map":{"version":3,"names":[],"sources":[path.trim_start_matches('/')],"mappings":format!("AAAA{}",";AACA".repeat(lines))}}));
                line += lines + 3;
            } else {
                out.extend_from_slice(body);
            }
            out.extend_from_slice(b"\n},\n");
        }
        line += 1;
        if ids.is_none() {
            out.extend_from_slice(b"];\n")
        } else {
            out.extend_from_slice(b"]};\n")
        }
    }
    if map {
        return serde_json::to_vec(
            &serde_json::json!({"version":3,"file":"bundle.js","sections":sections}),
        )
        .ok();
    }
    Some(out)
}

pub fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    if path == "/script" {
        return get("/js/plugin.js");
    }
    if path.starts_with("/fonts/") || path.starts_with("/locales/") {
        return get(&format!("/js{path}"));
    }
    if let Some(locale) = path.strip_prefix("/cdn/locales/") {
        return get(&format!("/js/locales/{locale}"));
    }
    // Browser URLs follow the original CDN service's logical names.
    // Resolve them to the bundled files, retaining their actual media types.
    let path = match path {
        "/cdn/anilist-static/icon.svg" | "/cdn/mdblist-logos/anilist.png" => {
            "/cdn/misc/anilist-icon.svg"
        }
        "/cdn/ddd-static/favicon.ico" => "/cdn/misc/ddd-favicon.ico",
        "/cdn/mdblist-static/favicon.ico" => "/cdn/misc/mdblist-favicon.ico",
        "/cdn/moonbase/moonfin-client" => "/cdn/misc/moonfin-client.png",
        "/cdn/ibb/fdbkXQdP/jellyseerr-poster-not-found.png" => {
            "/cdn/misc/jellyseerr-poster-not-found.png"
        }
        _ => path,
    };
    if let Some(id) = path.strip_prefix("/cdn/award-logos/") {
        if !id.is_empty()
            && id.len() <= 48
            && id.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
        {
            return get(&format!("{path}.svg")).or_else(|| get(&format!("{path}.png")));
        }
    }
    if !path.starts_with('/') {
        return None;
    }
    get(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dashboard_links_only_main_settings() {
        let links: Vec<_> = pages()
            .filter_map(|(name, _, in_menu)| in_menu.then_some(name))
            .collect();
        assert_eq!(links, ["Ferrofin Enhanced"]);
    }

    #[test]
    fn original_assets() {
        assert_eq!(pages().count(), 10);
        assert!(asset("/script").unwrap().1.len() > 50000);
        assert!(asset("/locales/en.json").is_some());
        assert!(asset("@defaults").is_none());
        assert!(asset("/fonts/materialsymbolsrounded-subset.woff2").is_some());
        let admin = std::str::from_utf8(required("/Configuration/page.js")).unwrap();
        assert!(admin.contains("ferrofinEnhancedPatch"));
        assert!(!admin.contains("f69e946a-4b3c"));
        assert!(MODULES.len() > 150);
        assert!(bundle("g=core%2Cplayer&v=1").unwrap().len() > 50000);
        assert!(bundle("g=unknown").is_none());
        assert!(bundle("g=core,core") == bundle("g=core"));
    }
}
