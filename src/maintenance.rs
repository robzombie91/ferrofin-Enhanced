const MAINTENANCE: &str = "fe:maintenance";

fn maintenance_state() -> Result<Value, u16> {
    let mut state = state_doc(MAINTENANCE, json!({"IsActive":false}))?;
    if state["deadline"].as_u64().is_some_and(|ms| now_ms() >= ms) {
        state = json!({"IsActive":false})
    }
    if state["IsActive"] != true {
        if let Some(window) = schedule(&compat::config(&host::get_config()), now_ms()) {
            return Ok(window);
        }
    }
    Ok(state)
}
const POLICY_LOG: &str = "fe:maintenance-policy";

fn maintenance_targets(cfg: &Value) -> Result<Vec<String>, u16> {
    let raw = cfg["MaintenanceModeAffectedUsers"].as_str().ok_or(400u16)?;
    if raw == "all" {
        return Ok(vec![]);
    }
    let ids: Vec<String> = serde_json::from_str(raw).map_err(|_| 400u16)?;
    if ids.is_empty() {
        return Err(400);
    }
    ids.iter().map(|id| item_id(id)).collect()
}

fn read_policy(uid: &str, key: &str) -> Result<Value, u16> {
    let mut account: Value =
        serde_json::from_slice(&local_request(&format!("Users/{uid}"), key, None)?)
            .map_err(|_| 502u16)?;
    if !account["Id"]
        .as_str()
        .is_some_and(|v| compat::same_user(v, uid))
        || !account["Policy"]["IsAdministrator"].is_boolean()
    {
        return Err(409);
    }
    Ok(account["Policy"].take())
}

fn write_policy(uid: &str, key: &str, policy: Value, flags: &Value) -> Result<(), u16> {
    local_request(&format!("Users/{uid}/Policy"), key, Some(policy.clone()))?;
    let saved = read_policy(uid, key)?;
    for field in ["IsDisabled", "EnableRemoteAccess"] {
        if flags[field].is_boolean() && saved[field] != policy[field] {
            return Err(409);
        }
    }
    Ok(())
}

// Only the flags actually changed are journalled. Restore against the latest full
// policy so edits to unrelated settings survive a maintenance window.
fn restore_policies() -> Result<(), u16> {
    let mut log = state_doc(POLICY_LOG, Value::Null)?;
    if log.is_null() {
        return Ok(());
    }
    let key = saved_key()?;
    let changes = log["changes"].as_object().ok_or(500u16)?.clone();
    let mut failure = None;
    for (uid, flags) in changes {
        let result = (|| {
            let uid = item_id(&uid)?;
            let mut policy = match read_policy(&uid, &key) {
                // A missing account has no policy to restore. A missing write
                // endpoint, however, must leave the journal intact.
                Err(404) => return Ok(()),
                result => result?,
            };
            let mut changed = false;
            for field in ["IsDisabled", "EnableRemoteAccess"] {
                if let Some(old) = flags[field].as_bool() {
                    if !policy[field].is_boolean() {
                        return Err(409);
                    }
                    if policy[field] != old {
                        policy[field] = json!(old);
                        changed = true;
                    }
                }
            }
            if changed {
                write_policy(&uid, &key, policy, &flags)?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                log["changes"].as_object_mut().unwrap().remove(&uid);
            }
            Err(code) => failure = Some(code),
        }
    }
    if let Some(code) = failure {
        log["complete"] = json!(false);
        store_doc(POLICY_LOG, &log)?;
        return Err(code);
    }
    host::set_state(POLICY_LOG, None).map_err(|_| 507u16)
}

fn reconcile_maintenance() -> Result<Value, u16> {
    let state = maintenance_state()?;
    if state["IsActive"] != true || state["Action"] == "none" {
        restore_policies()?;
        return Ok(json!({"restricted":0}));
    }
    let cfg = compat::config(&host::get_config());
    if cfg["MaintenancePolicyOptIn"] != true
        || (state["Source"] == "manual"
            && (cfg["MaintenanceModeAction"] != state["Action"]
                || state["Audience"] != cfg["MaintenanceModeAffectedUsers"]))
    {
        restore_policies()?;
        return Ok(json!({"restricted":0}));
    }
    let ids = match maintenance_targets(&cfg) {
        Ok(ids) => ids,
        Err(code) => {
            restore_policies()?;
            return Err(code);
        }
    };
    let target = json!([state["StartedAt"], state["Source"], state["Action"], ids]);
    let mut log = state_doc(POLICY_LOG, Value::Null)?;
    if log["target"] == target && log["complete"] == true {
        return Ok(json!({"restricted":log["changes"].as_object().map_or(0,|m|m.len())}));
    }
    restore_policies()?;
    let key = saved_key()?;
    let users = local_list("Users", &key)?;
    if !ids.iter().all(|id| {
        users.iter().any(|user| {
            user["Policy"]["IsAdministrator"] == false
                && user["Id"]
                    .as_str()
                    .is_some_and(|v| compat::same_user(v, id))
        })
    }) {
        return Err(409);
    }
    log = json!({"target":target,"changes":{},"complete":false});
    let mut seen = std::collections::BTreeSet::new();
    let result = (|| {
        for user in users {
            if user["Policy"]["IsAdministrator"] != false {
                continue;
            }
            let uid = item_id(user["Id"].as_str().ok_or(502u16)?)?;
            if (!ids.is_empty() && !ids.contains(&uid)) || !seen.insert(uid.clone()) {
                continue;
            }
            let mut policy = read_policy(&uid, &key)?;
            if policy["IsAdministrator"] != false {
                return Err(409);
            }
            let mut flags = json!({});
            for (action, field, value) in [
                ("disable_accounts", "IsDisabled", true),
                ("disable_remote", "EnableRemoteAccess", false),
            ] {
                if state["Action"] != action && state["Action"] != "both" {
                    continue;
                }
                let old = policy[field].as_bool().ok_or(409u16)?;
                if old != value {
                    flags[field] = json!(old);
                    policy[field] = json!(value);
                }
            }
            if flags == json!({}) {
                continue;
            }
            log["changes"][&uid] = flags;
            store_doc(POLICY_LOG, &log)?;
            write_policy(&uid, &key, policy, &log["changes"][&uid])?;
        }
        if !ids.is_empty() && !ids.iter().all(|id| seen.contains(id)) {
            return Err(409);
        }
        log["complete"] = json!(true);
        store_doc(POLICY_LOG, &log)
    })();
    if let Err(code) = result {
        restore_policies()?;
        return Err(code);
    }
    Ok(json!({"restricted":log["changes"].as_object().unwrap().len()}))
}

fn access_action(action: &Value) -> Result<&str, u16> {
    action
        .as_str()
        .filter(|a| matches!(*a, "none" | "both" | "disable_accounts" | "disable_remote"))
        .ok_or(400)
}
fn maintenance(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/MaintenanceMode/Status") => {
            let mut state = maintenance_state()?;
            let log = state_doc(POLICY_LOG, Value::Null)?;
            state["RestrictedAccounts"] = json!(log["changes"].as_object().map_or(0, |m| m.len()));
            state["RecoveryPending"] =
                json!(!log.is_null() && (log["complete"] != true || state["IsActive"] != true));
            state["ServerLocalTime"] = json!(&iso_date(now_ms())[11..16]);
            state["ServerUtcOffset"] = json!("+00:00");
            return Ok(state);
        }
        ("POST", "/MaintenanceMode/Enable") => {
            let v = request_json(req, 32768)?;
            let cfg = compat::config(&host::get_config());
            let action = access_action(&v["action"])?;
            if action != "none" {
                if cfg["MaintenancePolicyOptIn"] != true || cfg["MaintenanceModeAction"] != action {
                    return Err(409);
                }
                let ids = maintenance_targets(&cfg)?;
                let requested = v["affectedUserIds"]
                    .as_array()
                    .ok_or(400u16)?
                    .iter()
                    .map(|id| item_id(id.as_str().ok_or(400u16)?))
                    .collect::<Result<Vec<_>, u16>>()?;
                if ids != requested {
                    return Err(409);
                }
                saved_key()?;
            }
            let mins = v["durationMinutes"]
                .as_u64()
                .filter(|m| *m <= 525600)
                .ok_or(400u16)?;
            let now = now_ms();
            let deadline = (mins != 0).then_some(now + mins * 60000);
            let state = json!({"IsActive":true,"Message":v["message"].as_str().ok_or(400u16)?,
                "NotificationMessage":v["notificationMessage"].as_str().unwrap_or(""),"Action":action,"Source":"manual","Audience":cfg["MaintenanceModeAffectedUsers"],
                "StartedAt":iso_date(now),"EndsAt":deadline.map(iso_date),"deadline":deadline});
            store_doc(MAINTENANCE, &state)?;
            if let Err(code) = reconcile_maintenance() {
                host::set_state(MAINTENANCE, None).map_err(|_| 507u16)?;
                return Err(code);
            }
        }
        ("POST", "/MaintenanceMode/Disable") => {
            host::set_state(MAINTENANCE, None).map_err(|_| 507u16)?;
            reconcile_maintenance()?;
        }
        _ => return Err(405),
    }
    Ok(json!({"success":true}))
}

fn schedule(cfg: &Value, now: u64) -> Option<Value> {
    let action = access_action(&cfg["MaintenanceScheduleAction"]).ok()?;
    if cfg["MaintenanceScheduleEnabled"] != true
        || (action != "none" && cfg["MaintenancePolicyOptIn"] != true)
    {
        return None;
    }
    let clock = |field: &str| {
        let (h, m) = cfg[field].as_str()?.split_once(':')?;
        let h = h.parse::<u64>().ok()?;
        let m = m.parse::<u64>().ok()?;
        if h >= 24 || m >= 60 {
            return None;
        }
        Some((h * 60 + m) * 60000)
    };
    let start = clock("MaintenanceScheduleStart")?;
    let end = clock("MaintenanceScheduleEnd")?;
    let span = (end + DAY - start) % DAY;
    let elapsed = (now % DAY + DAY - start) % DAY;
    if elapsed >= span {
        return None;
    }
    let from = now.checked_sub(elapsed)?;
    Some(
        json!({"IsActive":true,"Source":"scheduled","Action":action,"Message":cfg["MaintenanceScheduleMessage"],"NotificationMessage":cfg["MaintenanceScheduleNotificationMessage"],"StartedAt":iso_date(from),"EndsAt":iso_date(from+span),"deadline":from+span}),
    )
}
