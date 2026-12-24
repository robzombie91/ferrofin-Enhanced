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
            name == "Jellyfin Enhanced",
        )
    })
}

pub fn bundle(query: &str) -> Option<Vec<u8>> {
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
            out.extend_from_slice(required(path));
            out.extend_from_slice(b"\n},\n");
        }
        if ids.is_none() {
            out.extend_from_slice(b"];\n")
        } else {
            out.extend_from_slice(b"]};\n")
        }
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
        assert_eq!(links, ["Jellyfin Enhanced"]);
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
