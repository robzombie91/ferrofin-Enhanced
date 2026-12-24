// Addition passes cannot remove a title. Only the separate reconciliation
// task can act on the intersection saved by a previous complete read.
#[derive(Clone, Copy, PartialEq)]
enum WatchPass {
    Import,
    Export,
    AddBoth,
    Remove,
}
type WatchTitle = (&'static str, u64);
type WatchSet = std::collections::BTreeSet<WatchTitle>;

fn watch_title(row: &Value) -> Option<WatchTitle> {
    let kind = match row["mediaType"].as_str()? {
        "movie" => "Movie",
        "tv" => "Series",
        _ => return None,
    };
    Some((kind, row["tmdbId"].as_u64().filter(|v| *v > 0)?))
}
fn watch_remote(client: &Seerr, id: u64, strict: bool) -> Result<WatchSet, u16> {
    let mut titles = WatchSet::new();
    let mut expected = None;
    for page in 1..=1000 {
        let doc = client.send(&format!("user/{id}/watchlist?page={page}"), Some(id), None)?;
        let rows = doc["results"].as_array().ok_or(502u16)?;
        let pages = doc["totalPages"].as_u64();
        let total = doc["totalResults"].as_u64();
        if strict && (doc["page"] != page || pages.is_none() || total.is_none()) {
            return Err(502);
        }
        if doc.get("page").is_some() && doc["page"] != page {
            return Err(502);
        }
        if expected.is_some_and(|v| v != (pages, total)) {
            return Err(502);
        }
        expected = Some((pages, total));
        for row in rows {
            if !titles.insert(watch_title(row).ok_or(502u16)?) {
                return Err(502);
            }
        }
        if pages.is_some_and(|n| n < page && !(n == 0 && page == 1 && rows.is_empty())) {
            return Err(502);
        }
        if pages.map_or(rows.len() < 20, |n| n <= page) {
            if total.is_some_and(|n| n != titles.len() as u64) {
                return Err(502);
            }
            return Ok(titles);
        }
        if rows.is_empty() {
            return Err(502);
        }
    }
    Err(413)
}

fn watch_library(uid: &str, ids: Option<&[String]>) -> Result<Vec<Value>, u16> {
    let Some(ids) = ids else {
        return viewer_items(uid, "IncludeItemTypes=Movie,Series");
    };
    let mut rows = vec![];
    for batch in ids.chunks(80) {
        rows.extend(
            viewer_items(
                uid,
                &format!("IncludeItemTypes=Movie,Series&Ids={}", batch.join(",")),
            )?
            .into_iter()
            .filter(|r| {
                r["Id"]
                    .as_str()
                    .is_some_and(|id| batch.iter().any(|v| compat::same_user(id, v)))
            }),
        );
    }
    Ok(rows)
}

fn sync_watchlist() -> Result<Value, u16> {
    sync_pass(WatchPass::AddBoth, None)
}

#[derive(Default)]
struct WatchCounts {
    processed: usize,
    added: usize,
    exported: usize,
    removed_local: usize,
    removed_remote: usize,
    failed: usize,
}

fn sync_pass(pass: WatchPass, ids: Option<&[String]>) -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    let inbound =
        cfg["SyncJellyseerrWatchlist"] == true || cfg["AddRequestedMediaToWatchlist"] == true;
    let outbound = cfg["SyncJellyfinWatchlistToSeerr"] == true;
    if cfg["JellyseerrEnabled"] != true
        || !(inbound || outbound)
        || (pass == WatchPass::Import && !inbound)
        || (pass == WatchPass::Export && !outbound)
    {
        return Err(409);
    }
    let client = Seerr {
        base: cfg["JellyseerrUrls"]
            .as_str()
            .and_then(|s| s.lines().map(str::trim).find(|s| !s.is_empty()))
            .and_then(services::base)
            .ok_or(503u16)?,
        key: provider_key(&cfg, "JellyseerrApiKey")?,
    };
    let accounts = client.complete_list(None, false)?;
    let users = accounts["results"].as_array().ok_or(502u16)?;
    if accounts["pageInfo"]["results"]
        .as_u64()
        .is_some_and(|n| n > users.len() as u64)
    {
        return Err(502);
    }
    let key = saved_key()?;
    let mut counts = WatchCounts::default();
    for u in local_list("Users", &key)? {
        let uid = item_id(u["Id"].as_str().ok_or(502u16)?)?;
        if u["Policy"]["IsDisabled"] == true
            || cfg["JellyseerrImportBlockedUsers"]
                .as_str()
                .ok_or(400u16)?
                .split([',', '\n', '\r'])
                .any(|v| compat::same_user(&uid, v.trim()))
        {
            continue;
        }
        let mut linked = users.iter().filter(|r| {
            r["jellyfinUserId"]
                .as_str()
                .is_some_and(|s| compat::same_user(s, &uid))
        });
        let Some(id) = linked
            .next()
            .and_then(|r| r["id"].as_u64())
            .filter(|n| *n > 0)
        else {
            continue;
        };
        if linked.next().is_some()
            || users.iter().filter(|r| r["id"] == id).count() != 1
            || !matches!(unrestricted_viewer(&uid), Ok(true))
        {
            counts.failed += 1;
            continue;
        }
        let account = WatchAccount {
            cfg: &cfg,
            client: &client,
            key: &key,
            id,
            uid: &uid,
        };
        if account.run(pass, ids, &mut counts).is_err() {
            counts.failed += 1;
        }
    }
    let errors = if counts.failed > 0 {
        vec![format!("{} accounts or items skipped", counts.failed)]
    } else {
        vec![]
    };
    Ok(
        json!({"success":counts.failed==0,"itemsProcessed":counts.processed,"itemsAdded":counts.added,"itemsExported":counts.exported,"removedFromFerrofin":counts.removed_local,"removedFromSeerr":counts.removed_remote,"errors":errors}),
    )
}

struct WatchAccount<'a> {
    cfg: &'a Value,
    client: &'a Seerr<'a>,
    key: &'a str,
    id: u64,
    uid: &'a str,
}
impl WatchAccount<'_> {
    fn run(
        &self,
        pass: WatchPass,
        ids: Option<&[String]>,
        counts: &mut WatchCounts,
    ) -> Result<(), u16> {
        let cfg = self.cfg;
        let uid = self.uid;
        let id = self.id;
        let mode = cfg["WatchlistRemovalSync"].as_str().unwrap_or("off");
        let from_local = matches!(mode, "jellyfin" | "both");
        let from_remote = matches!(mode, "seerr" | "both");
        let removal = pass == WatchPass::Remove;
        let import = matches!(pass, WatchPass::Import | WatchPass::AddBoth);
        let export = matches!(pass, WatchPass::Export | WatchPass::AddBoth)
            && cfg["SyncJellyfinWatchlistToSeerr"] == true;
        let state = format!("fe:sync:{uid}");
        let mut memory = state_doc(&state, json!({}))?;
        let binding = json!([self.client.base, id, mode]);
        // Keep old one-way import timestamps, but never reuse a paired
        // baseline across a provider, user mapping or removal policy change.
        if memory["binding"] != binding {
            if !memory["binding"].is_null()
                && (memory["binding"][0] != self.client.base || memory["binding"][1] != id)
            {
                memory = json!({});
            }
            memory["binding"] = binding;
            memory["paired"] = json!({});
        }
        if !memory["paired"].is_object() {
            return Err(500);
        }
        let now = now_ms();
        let retention = cfg["WatchlistMemoryRetentionDays"]
            .as_u64()
            .unwrap_or(365)
            .clamp(1, 3650)
            * DAY;
        memory.as_object_mut().ok_or(500u16)?.retain(|k, v| {
            !k.contains(':')
                || v.as_u64()
                    .is_some_and(|when| now.saturating_sub(when) < retention)
        });
        let mut paired = memory["paired"].take();
        paired
            .as_object_mut()
            .ok_or(500u16)?
            .retain(|token, _| memory.get(token).is_some());
        memory["paired"] = paired;
        if removal && !(from_local || from_remote) {
            return store_doc(&state, &memory);
        }
        if export || removal {
            let me = self.client.send("auth/me", Some(id), None)?;
            if me["id"] != id {
                return Err(403);
            }
        }
        let remote = watch_remote(self.client, id, removal || export)?;
        let mut incoming = if import && cfg["SyncJellyseerrWatchlist"] == true {
            remote.clone()
        } else {
            WatchSet::new()
        };
        if import && cfg["AddRequestedMediaToWatchlist"] == true {
            let requests = self.client.complete_list(Some(id), true)?;
            for row in requests["results"].as_array().ok_or(502u16)? {
                if row["requestedBy"]["id"] == id {
                    if let Some(title) = watch_title(&row["media"]) {
                        incoming.insert(title);
                    }
                }
            }
        }
        let rows = watch_library(uid, ids)?;
        let mut library = std::collections::BTreeMap::<WatchTitle, Vec<&Value>>::new();
        for row in &rows {
            let kind = match row["Type"].as_str() {
                Some("Movie") => "Movie",
                Some("Series") => "Series",
                _ => continue,
            };
            let Some(tmdb) = row["ProviderIds"]["Tmdb"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0)
            else {
                continue;
            };
            library.entry((kind, tmdb)).or_default().push(row);
        }
        // Only unique, readable library matches participate. Missing items
        // and alternate versions never count as a user's removal.
        for (title @ (kind, tmdb), matches) in library {
            let token = format!("{kind}:{tmdb}");
            if !remote.contains(&title)
                && !incoming.contains(&title)
                && memory["paired"].get(&token).is_none()
                && !matches.iter().any(|row| row["UserData"]["Likes"] == true)
            {
                continue;
            }
            if matches.len() != 1 || !matches[0]["UserData"].is_object() {
                counts.failed += 1;
                continue;
            }
            let row = matches[0];
            let item = item_id(row["Id"].as_str().ok_or(502u16)?)?;
            let media = if kind == "Movie" { "movie" } else { "tv" };
            let local = row["UserData"]["Likes"] == true;
            let seerr = remote.contains(&title);
            let paired = memory["paired"][&token] == item;
            if !local && !seerr && !paired && !incoming.contains(&title) {
                continue;
            }
            counts.processed += 1;
            if removal {
                if local && seerr {
                    memory["paired"][&token] = json!(item);
                    memory[&token] = json!(now);
                    continue;
                }
                if !paired {
                    continue;
                }
                if local || seerr {
                    if (local && !from_remote) || (seerr && !from_local) {
                        continue;
                    }
                    // Confirm the current like separately, since some library
                    // projections omit Likes even when UserData is present.
                    let current: Value = serde_json::from_slice(&local_request(
                        &format!("UserItems/{item}/UserData?userId={uid}"),
                        self.key,
                        None,
                    )?)
                    .map_err(|_| 502u16)?;
                    // Ferrofin omits Likes when the value is null. Require the
                    // returned item identity and a full UserItemDataDto instead.
                    if !current["ItemId"]
                        .as_str()
                        .is_some_and(|v| compat::same_user(v, &item))
                        || !current["Played"].is_boolean()
                        || !(current["Likes"].is_null() || current["Likes"].is_boolean())
                        || (current["Likes"] == true) != local
                    {
                        counts.failed += 1;
                        continue;
                    }
                    if local {
                        let bytes = local_call(
                            "DELETE",
                            &format!("UserItems/{item}/Rating?userId={uid}"),
                            self.key,
                            None,
                        )?;
                        let saved: Value = serde_json::from_slice(&bytes).map_err(|_| 502u16)?;
                        if !saved["ItemId"]
                            .as_str()
                            .is_some_and(|v| compat::same_user(v, &item))
                            || !saved["Likes"].is_null()
                        {
                            return Err(502);
                        }
                        counts.removed_local += 1;
                    } else {
                        self.client.call(
                            "DELETE",
                            &format!("watchlist/{tmdb}?mediaType={media}"),
                            Some(id),
                            None,
                        )?;
                        counts.removed_remote += 1;
                    }
                }
                memory["paired"]
                    .as_object_mut()
                    .ok_or(500u16)?
                    .remove(&token);
                memory[&token] = json!(now);
                store_doc(&state, &memory)?;
                continue;
            }
            if local && !seerr && export && !(paired && from_remote) {
                let answer = self.client.send(
                    "watchlist",
                    Some(id),
                    Some(json!({"tmdbId":tmdb,"mediaType":media})),
                )?;
                if answer["tmdbId"] != tmdb || answer["mediaType"] != media {
                    return Err(502);
                }
                counts.exported += 1;
            }
            if !incoming.contains(&title) || paired && from_local && !local {
                continue;
            }
            if cfg["PreventWatchlistReAddition"] == true && memory.get(&token).is_some() {
                continue;
            }
            if !local {
                if row["UserData"]["Likes"] == false {
                    continue;
                }
                let bytes = local_request(
                    &format!("UserItems/{item}/Rating?userId={uid}&likes=true"),
                    self.key,
                    Some(json!({})),
                )?;
                let saved: Value = serde_json::from_slice(&bytes).map_err(|_| 502u16)?;
                if saved["Likes"] != true {
                    return Err(502);
                }
                counts.added += 1;
            }
            memory[token] = json!(now);
            store_doc(&state, &memory)?;
        }
        if ids.is_none() {
            store_doc(&state, &memory)?;
        }
        Ok(())
    }
}
