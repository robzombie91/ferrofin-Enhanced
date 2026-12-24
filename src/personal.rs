fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
// UTC dates for the browser's Date.parse and the existing bookmark format.
fn iso_date(ms: u64) -> String {
    let seconds = ms / 1000;
    let mut days = seconds / 86400;
    let mut year = 1970u64;
    let leap = |y: u64| {
        u64::from(y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400)))
    };
    while days >= 365 + leap(year) {
        days -= 365 + leap(year);
        year += 1
    }
    let mut month = 1;
    for length in [31, 28 + leap(year), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1
    }
    format!(
        "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        days + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
        ms % 1000
    )
}
fn bookmark_edit(req: &PluginRequest, user: &str, id: &str) -> Result<Value, u16> {
    let mut doc = read_document(user, "bookmark.json", req.is_admin)?;
    let items = doc["Bookmarks"].as_object_mut().ok_or(409u16)?;
    let reply = match req.method.as_str() {
        "POST" if id == "add" => {
            let payload = request_json(req, 8192)?;
            let mut entry = json!({});
            for field in [
                "ItemId",
                "Name",
                "Label",
                "MediaType",
                "SeasonNumber",
                "EpisodeNumber",
                "Timestamp",
                "TmdbId",
                "TvdbId",
                "SyncedFrom",
            ] {
                let camel = format!("{}{}", field[..1].to_ascii_lowercase(), &field[1..]);
                let v = payload.get(field).unwrap_or(&payload[camel]);
                if v.is_object() || v.is_array() {
                    return Err(400);
                }
                entry[field] = v.clone();
            }
            if !entry["ItemId"].as_str().is_some_and(valid_id)
                || !entry["Timestamp"].as_f64().is_some_and(|t| t >= 0.)
            {
                return Err(400);
            }
            let now = now_ms();
            let mut id = format!("Bm_{now}");
            while items.contains_key(&id) {
                id.push('_')
            }
            entry["CreatedAt"] = json!(iso_date(now));
            entry["UpdatedAt"] = entry["CreatedAt"].clone();
            items.insert(id.clone(), entry);
            json!({"success":true,"id":id})
        }
        "DELETE" if valid_id(id) => {
            items.remove(id).ok_or(404u16)?;
            json!({"success":true,"removed":true})
        }
        _ => return Err(405),
    };
    store_doc(&format!("je:{user}:bookmark.json"), &doc)?;
    Ok(reply)
}

fn home_hide(req: &PluginRequest, user: &str, raw: &str, scope: &str) -> Result<Value, u16> {
    let id = item_id(raw)?;
    let storage = format!("je:{user}:hidden-content.json");
    let first = host::get_state(&storage).is_none();
    let mut doc = read_document(user, "hidden-content.json", req.is_admin)?;
    let items = doc["Items"].as_object_mut().ok_or(409u16)?;
    let key = items
        .keys()
        .find(|k| compat::same_user(k, &id))
        .cloned()
        .unwrap_or(id);
    let result = match req.method.as_str() {
        "POST" => {
            let item = items.entry(&key).or_insert_with(
                || json!({"ItemId":key,"Name":"","HiddenAt":iso_date(now_ms()),"HideScope":scope}),
            );
            if !item.is_object() {
                return Err(409);
            }
            item["HideScope"] = json!(match item["HideScope"].as_str() {
                Some("nextup" | "continuewatching" | "homesections")
                    if item["HideScope"] != scope =>
                    "homesections",
                Some(s) if s == scope => scope,
                _ => "global",
            });
            let reply = json!({"success":true,"key":key,"entry":item});
            if first && doc["Settings"].is_object() {
                doc["Settings"]["Enabled"] = json!(true)
            }
            reply
        }
        "DELETE" => {
            let entry = items.get_mut(&key).ok_or(404u16)?;
            if entry["HideScope"] == scope {
                items.remove(&key);
            } else if entry["HideScope"] == "homesections" {
                entry["HideScope"] = json!(if scope == "nextup" {
                    "continuewatching"
                } else {
                    "nextup"
                })
            } else {
                return Err(404);
            }
            json!({"success":true})
        }
        _ => return Err(405),
    };
    let key = format!("je:{user}:hidden-content.json");
    doc["__feRevision"] = if first {
        policy()?["hidden"]["rev"].clone()
    } else {
        state_doc(&key, json!({}))?["__feRevision"].clone()
    };
    store_doc(&key, &doc)?;
    Ok(result)
}

fn review_id(kind: &str, id: &str) -> Result<String, u16> {
    let digits = |s: &str| !s.is_empty() && s.len() <= 10 && s.bytes().all(|c| c.is_ascii_digit());
    let mut parts = id.split(':');
    if !matches!(kind, "tv" | "movie")
        || !digits(parts.next().unwrap_or(""))
        || parts
            .next()
            .is_some_and(|s| !s.strip_prefix('s').is_some_and(digits))
        || parts
            .next()
            .is_some_and(|s| !s.strip_prefix('e').is_some_and(digits))
        || parts.next().is_some()
    {
        return Err(400);
    }
    Ok(format!("{kind}:{id}"))
}
const LEGACY_REVIEWS: &str = "fe:reviews";
const REVIEW_BUCKETS: usize = 8;

fn review_bucket(owner: &str) -> String {
    // The authenticated owner has already been normalized by item_id.
    let n = u8::from_str_radix(&owner[30..], 16).unwrap();
    format!("fe:reviews:{}", usize::from(n) % REVIEW_BUCKETS)
}

fn all_reviews() -> Result<Value, u16> {
    let mut doc = state_doc(LEGACY_REVIEWS, json!({}))?;
    for index in 0..REVIEW_BUCKETS {
        let bucket = state_doc(&format!("fe:reviews:{index}"), json!({}))?;
        for (title, reviews) in bucket.as_object().ok_or(500u16)? {
            for (owner, review) in reviews.as_object().ok_or(500u16)? {
                doc[title][owner] = review.clone();
            }
        }
    }
    Ok(doc)
}

fn reviews(req: &PluginRequest, user: &str, path: &str) -> Result<Value, u16> {
    let cfg = compat::config(&host::get_config());
    if !req.is_admin && cfg["ShowUserReviews"] != true {
        return Err(403);
    }
    let viewer = item_id(user)?;
    let admin_path = path.starts_with("admin/");
    if admin_path && !req.is_admin {
        return Err(403);
    }
    let parts = path.split('/').collect::<Vec<_>>();
    if req.method == "GET" {
        let doc = all_reviews()?;
        let authors = if doc.as_object().is_some_and(|m| m.is_empty()) {
            vec![]
        } else {
            local_list("Users", &saved_key()?)?
        };
        let visible = |id: &str| -> Vec<Value> {
            doc[id]
                .as_object()
                .into_iter()
                .flat_map(|m| m.iter())
                .filter_map(|(owner, review)| {
                    let author = authors.iter().find(|a| {
                        a["Id"]
                            .as_str()
                            .is_some_and(|s| compat::same_user(owner, s))
                    });
                    if viewer != *owner && !req.is_admin {
                        let p = &author?["Policy"];
                        if (cfg["HideReviewsFromHiddenUsers"] == true && p["IsHidden"] != false)
                            || (cfg["HideReviewsFromDisabledUsers"] == true
                                && p["IsDisabled"] != false)
                        {
                            return None;
                        }
                    }
                    let mut entry = review.clone();
                    entry["userName"] =
                        json!(author.and_then(|a| a["Name"].as_str()).unwrap_or("User"));
                    Some(entry)
                })
                .collect()
        };
        return match parts.as_slice() {
            ["ratings"] => {
                let mut ratings = json!({});
                for raw in services::param(&req.query, "keys")
                    .unwrap_or_default()
                    .split(',')
                {
                    let Some((kind, id)) = raw.split_once(':') else {
                        continue;
                    };
                    if review_id(kind, id).is_err() {
                        continue;
                    }
                    if ratings.as_object().unwrap().len() >= 200 {
                        return Err(400);
                    }
                    let values: Vec<_> = visible(raw)
                        .iter()
                        .filter_map(|v| v["rating"].as_f64())
                        .collect();
                    ratings[raw] = if values.is_empty() {
                        Value::Null
                    } else {
                        json!({"average":values.iter().sum::<f64>()/values.len() as f64,"count":values.len()})
                    };
                }
                if ratings == json!({}) {
                    return Err(400);
                }
                Ok(json!({"ratings":ratings}))
            }
            ["admin", "all"] => {
                let query = |name| services::param(&req.query, name).unwrap_or_default();
                let offset = query("offset").parse::<usize>().unwrap_or(0);
                let limit = query("limit")
                    .parse::<usize>()
                    .unwrap_or(100)
                    .clamp(1, 1000);
                let owner = query("userId");
                let since = query("since");
                let mut rows: Vec<_> = doc
                    .as_object()
                    .unwrap()
                    .keys()
                    .flat_map(|k| visible(k))
                    .filter(|r| {
                        (owner.is_empty() || r["userId"] == owner)
                            && r["updatedAt"].as_str().unwrap_or("") >= since.as_str()
                    })
                    .collect();
                rows.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
                Ok(
                    json!({"total":rows.len(),"offset":offset,"limit":limit,"reviews":rows.into_iter().skip(offset).take(limit).collect::<Vec<_>>()}),
                )
            }
            [kind, id] => Ok(json!({"reviews":visible(&review_id(kind,id)?)})),
            _ => Err(404),
        };
    }
    let (owner, kind, id) = match parts.as_slice() {
        [kind, id] => (viewer, *kind, *id),
        ["admin", owner, kind, id] if req.is_admin => (item_id(owner)?, *kind, *id),
        _ => return Err(404),
    };
    let key = review_id(kind, id)?;
    // Keep existing reviews in place. Updates and deletions always touch
    // just one document, even when upgrading a full legacy store.
    let legacy = state_doc(LEGACY_REVIEWS, json!({}))?;
    let bucket_key = review_bucket(&owner);
    let bucket = state_doc(&bucket_key, json!({}))?;
    let (storage, mut doc, other) = if legacy[&key].get(&owner).is_some() {
        (LEGACY_REVIEWS, legacy, bucket)
    } else {
        (bucket_key.as_str(), bucket, legacy)
    };
    match req.method.as_str() {
        "POST" => {
            let body = request_json(req, 16384)?;
            let content = body["content"].as_str().unwrap_or("").trim();
            let rating = &body["rating"];
            if content.chars().count() > 2000
                || (content.is_empty() && rating.is_null())
                || (!rating.is_null()
                    && !rating
                        .as_f64()
                        .is_some_and(|n| (0.5..=5.).contains(&n) && (n * 2.).fract() == 0.))
            {
                return Err(400);
            }
            let now = iso_date(now_ms());
            let previous = serde_json::to_vec(&doc[&key][&owner]).unwrap().len();
            let created = doc[&key][&owner]["createdAt"].as_str().unwrap_or(&now);
            doc[&key][&owner] = json!({"userId":owner,"mediaType":kind,"tmdbId":id,"rating":rating,"content":content,"createdAt":created,"updatedAt":now});
            if serde_json::to_vec(&doc[&key][&owner]).unwrap().len() > previous {
                let mut bytes = 0;
                for source in [&doc, &other] {
                    for (title, entries) in source.as_object().ok_or(500u16)? {
                        if let Some(review) = entries.get(&owner) {
                            bytes += title.len()
                                + owner.len()
                                + serde_json::to_vec(review).unwrap().len();
                        }
                    }
                }
                if bytes > 128 * 1024 {
                    return Err(413);
                }
            }
        }
        "DELETE" => {
            let entries = doc[&key].as_object_mut().ok_or(404u16)?;
            entries.remove(&owner).ok_or(404u16)?;
            if entries.is_empty() {
                doc.as_object_mut().unwrap().remove(&key);
            }
        }
        _ => return Err(405),
    }
    store_doc(storage, &doc)?;
    Ok(json!({"success":true}))
}
