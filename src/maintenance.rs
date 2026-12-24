const MAINTENANCE: &str = "fe:maintenance";

fn maintenance_state() -> Result<Value, u16> {
    let mut state = state_doc(MAINTENANCE, json!({"IsActive":false}))?;
    if state["deadline"].as_u64().is_some_and(|ms| now_ms() >= ms) {
        state = json!({"IsActive":false})
    }
    Ok(state)
}
fn maintenance(req: &PluginRequest) -> Result<Value, u16> {
    if !req.is_admin {
        return Err(403);
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/MaintenanceMode/Status") => {
            let mut state = maintenance_state()?;
            state["ServerLocalTime"] = json!(&iso_date(now_ms())[11..16]);
            state["ServerUtcOffset"] = json!("+00:00");
            return Ok(state);
        }
        ("POST", "/MaintenanceMode/Enable") => {
            let v = request_json(req, 32768)?;
            if v["action"] != "none" {
                return Err(501);
            }
            let mins = v["durationMinutes"]
                .as_u64()
                .filter(|m| *m <= 525600)
                .ok_or(400u16)?;
            let now = now_ms();
            let deadline = (mins != 0).then_some(now + mins * 60000);
            let state = json!({"IsActive":true,"Message":v["message"].as_str().ok_or(400u16)?,
                "NotificationMessage":v["notificationMessage"].as_str().unwrap_or(""),"Action":"none","Source":"manual",
                "StartedAt":iso_date(now),"EndsAt":deadline.map(iso_date),"deadline":deadline});
            store_doc(MAINTENANCE, &state)?;
        }
        ("POST", "/MaintenanceMode/Disable") => {
            host::set_state(MAINTENANCE, None).map_err(|_| 507u16)?
        }
        _ => return Err(405),
    }
    Ok(json!({"success":true}))
}
