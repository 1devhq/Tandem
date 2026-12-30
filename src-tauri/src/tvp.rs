//! Tandem Visual Protocol (TVP) persistence + Desktop Awareness (on-demand screenshots,
//! window-relative anchors, and click-through desktop overlay window).
use crate::{
    chat::{id, now, Res},
    store::Store,
    Terminals,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    process::Command,
    sync::Arc,
};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewUrl, WebviewWindowBuilder};

pub fn migrate(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS tvp_items(
            id TEXT PRIMARY KEY,
            workspace TEXT NOT NULL,
            plane INTEGER NOT NULL CHECK(plane IN (1, 2)),
            kind TEXT NOT NULL,
            author TEXT NOT NULL,
            title TEXT NOT NULL,
            color TEXT NOT NULL,
            window_anchor TEXT,
            payload TEXT NOT NULL,
            visible INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        ) STRICT;
        CREATE INDEX IF NOT EXISTS tvp_by_project ON tvp_items(workspace, plane, updated_at);",
    )
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowAnchor {
    pub owner: String,
    pub title: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TvpItem {
    pub id: String,
    pub workspace: String,
    pub plane: u8,
    pub kind: String,
    pub author: String,
    pub title: String,
    pub color: String,
    pub window_anchor: Option<WindowAnchor>,
    pub payload: Value,
    pub visible: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotResult {
    pub data_url: String,
    pub bytes: usize,
    pub mode: String,
    pub captured_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopWindowsResponse {
    pub windows: Vec<WindowAnchor>,
    pub notice: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TvpDrawArgs {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub plane: Option<u8>,
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub window_anchor: Option<WindowAnchor>,
    #[serde(default = "default_payload_obj")]
    pub payload: Value,
    #[serde(default = "default_true")]
    pub visible: bool,
}

fn default_payload_obj() -> Value {
    json!({})
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum TvpToolRequest {
    List {
        #[serde(default)]
        plane: Option<u8>,
    },
    Draw(TvpDrawArgs),
    Batch {
        #[serde(default, rename = "clearOwnPlane")]
        clear_own_plane: Option<u8>,
        items: Vec<TvpDrawArgs>,
    },
    Clear {
        #[serde(default)]
        plane: Option<u8>,
        #[serde(default, rename = "itemId")]
        item_id: Option<String>,
    },
    Windows,
}

fn validate_draw_args(args: &TvpDrawArgs) -> Res<()> {
    let plane = args.resolved_plane();
    if !valid_kind(plane, &args.kind) {
        return Err(format!(
            "Unsupported TVP plane {plane} kind '{}'.",
            args.kind
        ));
    }
    if args.title.len() > 256 || args.title.chars().any(char::is_control) {
        return Err("TVP title must be <= 256 bytes with no control chars.".into());
    }
    if let Some(ref c) = args.color {
        if !c.trim().is_empty() && !valid_color(c) {
            return Err("Invalid TVP color value.".into());
        }
    }
    if !args.payload.is_object() {
        return Err("TVP payload must be a JSON object.".into());
    }
    if args.kind == "freehand" {
        validate_point_list(&args.payload, "points", 2, 512)?;
    }
    if args.kind == "cursor" && args.payload.get("path").is_some() {
        validate_point_list(&args.payload, "path", 2, 128)?;
    }
    let encoded = serde_json::to_string(&args.payload).map_err(|_| "Invalid TVP payload.")?;
    if encoded.len() > 65_536 {
        return Err("Agent TVP payload exceeds 64 KiB safety limit.".into());
    }
    Ok(())
}

impl TvpToolRequest {
    pub fn validate(&self) -> Res<()> {
        match self {
            Self::Windows => Ok(()),
            Self::List { plane } | Self::Clear { plane, .. } => {
                if let Some(p) = plane {
                    if *p != 1 && *p != 2 {
                        return Err("TVP plane must be 1 or 2.".into());
                    }
                }
                Ok(())
            }
            Self::Draw(args) => validate_draw_args(args),
            Self::Batch {
                clear_own_plane,
                items,
            } => {
                if let Some(p) = clear_own_plane {
                    if *p != 1 && *p != 2 {
                        return Err("TVP clearOwnPlane must be 1 or 2.".into());
                    }
                }
                if items.is_empty() || items.len() > 32 {
                    return Err("tvp_batch items must contain 1 to 32 entries.".into());
                }
                for item in items {
                    validate_draw_args(item)?;
                }
                Ok(())
            }
        }
    }
}

impl TvpDrawArgs {
    pub fn resolved_plane(&self) -> u8 {
        if let Some(p) = self.plane {
            return p;
        }
        if valid_kind(2, &self.kind) {
            2
        } else {
            1
        }
    }
}

fn extract_point_xy(pt: &Value) -> Res<(f64, f64)> {
    let coords = if let Some(arr) = pt.as_array() {
        if arr.len() != 2 {
            return Err("Each point array must have [x, y].".into());
        }
        (arr[0].as_f64(), arr[1].as_f64())
    } else if let Some(obj) = pt.as_object() {
        (
            obj.get("x").and_then(Value::as_f64),
            obj.get("y").and_then(Value::as_f64),
        )
    } else {
        return Err("Each point must be [x, y] or {x, y}.".into());
    };
    match coords {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok((x, y)),
        _ => Err("Point coordinates must be finite numbers.".into()),
    }
}

fn validate_point_list(payload: &Value, field: &str, min: usize, max: usize) -> Res<()> {
    let points = payload
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("TVP payload requires {field} (array of [x, y] pairs)."))?;
    if points.len() < min || points.len() > max {
        return Err(format!(
            "TVP payload.{field} must contain {min} to {max} points."
        ));
    }
    for pt in points {
        let _ = extract_point_xy(pt)?;
    }
    Ok(())
}

fn apply_agent_draw_item(
    db: &Store,
    ws: &str,
    author: &str,
    args: &TvpDrawArgs,
    existing_items: &[TvpItem],
) -> Res<TvpItem> {
    if let Some(ref existing_id) = args.id {
        if let Some(existing) = existing_items.iter().find(|i| i.id == *existing_id) {
            if existing.author != author {
                return Err(format!(
                    "Cannot modify TVP item owned by '{}'. Create your own item instead.",
                    existing.author
                ));
            }
        }
    }
    let plane = args.resolved_plane();
    let resolved_id = match args.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => Some(explicit.to_string()),
        None if plane == 1 && args.kind == "cursor" => Some(format!("cursor:{author}")),
        None => None,
    };
    let title = if args.title.trim().is_empty() {
        format!("{author} {}", args.kind)
    } else {
        args.title.trim().to_string()
    };
    let mut payload = args.payload.clone();
    // If cursor specifies path without explicit x/y, sync x/y to the final waypoint.
    if plane == 1 && args.kind == "cursor" {
        if let Some(last_pt) = payload
            .get("path")
            .and_then(Value::as_array)
            .and_then(|arr| arr.last())
            .and_then(|pt| extract_point_xy(pt).ok())
        {
            if let Some(obj) = payload.as_object_mut() {
                obj.entry("x").or_insert_with(|| json!(last_pt.0));
                obj.entry("y").or_insert_with(|| json!(last_pt.1));
            }
        }
    }
    db.upsert_tvp(
        ws,
        resolved_id,
        plane,
        args.kind.clone(),
        author.to_string(),
        title,
        args.color.clone(),
        args.window_anchor.clone(),
        payload,
        args.visible,
    )
}

pub fn handle_agent_tvp_call(
    db: &Store,
    ws: &str,
    author: &str,
    req: &TvpToolRequest,
    notify: &dyn Fn(),
) -> Res<String> {
    req.validate()?;
    match req {
        TvpToolRequest::List { plane } => {
            let items: Vec<Value> = db
                .list_tvp(ws)?
                .into_iter()
                .filter(|item| plane.is_none_or(|p| item.plane == p))
                .take(60)
                .map(|item| {
                    json!({
                        "id": item.id,
                        "plane": item.plane,
                        "kind": item.kind,
                        "author": item.author,
                        "title": item.title,
                        "color": item.color,
                        "visible": item.visible,
                        "windowAnchor": item.window_anchor,
                        "payload": item.payload,
                    })
                })
                .collect();
            let out = json!({ "count": items.len(), "items": items }).to_string();
            Ok(out)
        }
        TvpToolRequest::Draw(args) => {
            let existing = db.list_tvp(ws)?;
            let item = apply_agent_draw_item(db, ws, author, args, &existing)?;
            notify();
            Ok(json!({
                "ok": true,
                "id": item.id,
                "plane": item.plane,
                "kind": item.kind,
                "author": item.author,
                "title": item.title,
                "color": item.color,
            })
            .to_string())
        }
        TvpToolRequest::Batch {
            clear_own_plane,
            items,
        } => {
            if let Some(p) = clear_own_plane {
                let _ = db.delete_tvp_for_author(ws, author, Some(*p), None)?;
            }
            let existing = db.list_tvp(ws)?;
            let mut ids = Vec::with_capacity(items.len());
            for args in items {
                let saved = apply_agent_draw_item(db, ws, author, args, &existing)?;
                ids.push(saved.id);
            }
            notify();
            Ok(json!({
                "ok": true,
                "count": ids.len(),
                "ids": ids,
            })
            .to_string())
        }
        TvpToolRequest::Clear { plane, item_id } => {
            let deleted = db.delete_tvp_for_author(ws, author, *plane, item_id.as_deref())?;
            notify();
            Ok(json!({ "ok": true, "deleted": deleted, "author": author }).to_string())
        }
        TvpToolRequest::Windows => {
            let res = enumerate_desktop_windows();
            Ok(serde_json::to_string(&res).unwrap_or_else(|_| "{\"windows\":[]}".into()))
        }
    }
}

fn db_err(e: rusqlite::Error) -> String {
    format!("TVP database error: {e}")
}

fn valid_kind(plane: u8, kind: &str) -> bool {
    match plane {
        1 => matches!(
            kind,
            "cursor" | "rect" | "arrow" | "label" | "freehand" | "highlight"
        ),
        2 => matches!(
            kind,
            "bar_chart" | "line_chart" | "metric_grid" | "graph" | "infographic" | "dashboard"
        ),
        _ => false,
    }
}

fn valid_color(color: &str) -> bool {
    let c = color.trim();
    c.len() <= 32
        && !c.is_empty()
        && c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"#(),.% -".contains(&b))
}

fn default_color_for_author(author: &str) -> &'static str {
    match author {
        "codex" => "#58a6ff",
        "gemini" => "#56d364",
        "claude" => "#f0a875",
        _ => "#c084fc",
    }
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

impl Store {
    pub fn list_tvp(&self, ws: &str) -> Res<Vec<TvpItem>> {
        let db = self.connection()?;
        let mut stmt = db
            .prepare(
                "SELECT id,workspace,plane,kind,author,title,color,window_anchor,payload,visible,created_at,updated_at
                 FROM tvp_items WHERE workspace=? ORDER BY updated_at DESC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([ws], |r| {
                let anchor_raw: Option<String> = r.get(7)?;
                let payload_raw: String = r.get(8)?;
                let visible_int: i64 = r.get(9)?;
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, u8>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    anchor_raw,
                    payload_raw,
                    visible_int != 0,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                ))
            })
            .map_err(db_err)?;
        let mut items = Vec::new();
        for row in rows {
            let (id, workspace, plane, kind, author, title, color, anchor_raw, payload_raw, visible, created_at, updated_at) =
                row.map_err(db_err)?;
            let window_anchor = anchor_raw
                .as_deref()
                .and_then(|s| serde_json::from_str::<WindowAnchor>(s).ok());
            let payload = serde_json::from_str(&payload_raw).unwrap_or(Value::Null);
            items.push(TvpItem {
                id,
                workspace,
                plane,
                kind,
                author,
                title,
                color,
                window_anchor,
                payload,
                visible,
                created_at,
                updated_at,
            });
        }
        Ok(items)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_tvp(
        &self,
        ws: &str,
        item_id: Option<String>,
        plane: u8,
        kind: String,
        author: String,
        title: String,
        color: Option<String>,
        window_anchor: Option<WindowAnchor>,
        payload: Value,
        visible: bool,
    ) -> Res<TvpItem> {
        if !valid_kind(plane, &kind) {
            return Err(format!("Unsupported TVP plane {plane} kind '{kind}'."));
        }
        let author = author.trim().to_string();
        if author.is_empty() || author.len() > 128 || author.chars().any(char::is_control) {
            return Err("Invalid TVP author.".into());
        }
        let title = title.trim().to_string();
        if title.len() > 256 {
            return Err("TVP title must be <= 256 bytes.".into());
        }
        let color = color
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| default_color_for_author(&author).into());
        if !valid_color(&color) {
            return Err("Invalid TVP color value.".into());
        }
        let payload_str = serde_json::to_string(&payload).map_err(|_| "Cannot encode TVP payload.")?;
        if payload_str.len() > 131_072 {
            return Err("TVP payload exceeds 128 KiB safety limit.".into());
        }
        let anchor_str = window_anchor
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| "Cannot encode window anchor.")?;
        let ts = now();
        let actual_id = item_id.filter(|s| !s.trim().is_empty()).unwrap_or_else(id);
        let db = self.connection()?;
        db.execute(
            "INSERT INTO tvp_items(id,workspace,plane,kind,author,title,color,window_anchor,payload,visible,created_at,updated_at)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET
                plane=excluded.plane,
                kind=excluded.kind,
                author=excluded.author,
                title=excluded.title,
                color=excluded.color,
                window_anchor=excluded.window_anchor,
                payload=excluded.payload,
                visible=excluded.visible,
                updated_at=excluded.updated_at
             WHERE tvp_items.workspace=excluded.workspace",
            params![
                actual_id,
                ws,
                plane,
                kind,
                author,
                title,
                color,
                anchor_str,
                payload_str,
                if visible { 1 } else { 0 },
                ts,
                ts,
            ],
        )
        .map_err(db_err)?;
        Ok(TvpItem {
            id: actual_id,
            workspace: ws.into(),
            plane,
            kind,
            author,
            title,
            color,
            window_anchor,
            payload,
            visible,
            created_at: ts.clone(),
            updated_at: ts,
        })
    }

    pub fn delete_tvp(&self, ws: &str, item_id: &str) -> Res<()> {
        let db = self.connection()?;
        db.execute(
            "DELETE FROM tvp_items WHERE workspace=? AND id=?",
            params![ws, item_id],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn clear_tvp_plane(&self, ws: &str, plane: u8) -> Res<()> {
        let db = self.connection()?;
        db.execute(
            "DELETE FROM tvp_items WHERE workspace=? AND plane=?",
            params![ws, plane],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn delete_tvp_for_author(
        &self,
        ws: &str,
        author: &str,
        plane: Option<u8>,
        item_id: Option<&str>,
    ) -> Res<usize> {
        let db = self.connection()?;
        let changed = match (item_id, plane) {
            (Some(id), _) => db.execute(
                "DELETE FROM tvp_items WHERE workspace=? AND author=? AND id=?",
                params![ws, author, id],
            ),
            (None, Some(p)) => db.execute(
                "DELETE FROM tvp_items WHERE workspace=? AND author=? AND plane=?",
                params![ws, author, p],
            ),
            (None, None) => db.execute(
                "DELETE FROM tvp_items WHERE workspace=? AND author=?",
                params![ws, author],
            ),
        }
        .map_err(db_err)?;
        Ok(changed)
    }
}

fn check_ws(project: &State<'_, Arc<Terminals>>, ws: &str) -> Res<()> {
    if project.workspace().as_deref() != Some(ws) {
        return Err("Project changed. Refresh Visuals.".into());
    }
    Ok(())
}

pub fn notify_tvp_change<R: Runtime>(app: &AppHandle<R>, ws: &str) {
    let payload = json!({ "workspace": ws });
    let _ = app.emit_to("main", "tvp-changed", &payload);
    let _ = app.emit_to("tvp-overlay", "tvp-changed", &payload);
}

fn notify_tvp<R: Runtime>(app: &AppHandle<R>, ws: &str) {
    notify_tvp_change(app, ws);
}

#[tauri::command]
pub async fn list_tvp_items(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
) -> Res<Vec<TvpItem>> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || db.list_tvp(&workspace))
        .await
        .map_err(|_| "TVP worker failed.".to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn upsert_tvp_item<R: Runtime>(
    app: AppHandle<R>,
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    id: Option<String>,
    plane: u8,
    kind: String,
    author: String,
    title: String,
    color: Option<String>,
    window_anchor: Option<WindowAnchor>,
    payload: Value,
    visible: Option<bool>,
) -> Res<TvpItem> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    let ws_notify = workspace.clone();
    let item = tauri::async_runtime::spawn_blocking(move || {
        db.upsert_tvp(
            &workspace,
            id,
            plane,
            kind,
            author,
            title,
            color,
            window_anchor,
            payload,
            visible.unwrap_or(true),
        )
    })
    .await
    .map_err(|_| "TVP worker failed.".to_string())??;
    notify_tvp(&app, &ws_notify);
    Ok(item)
}

#[tauri::command]
pub async fn delete_tvp_item<R: Runtime>(
    app: AppHandle<R>,
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    item_id: String,
) -> Res<()> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    let ws_notify = workspace.clone();
    tauri::async_runtime::spawn_blocking(move || db.delete_tvp(&workspace, &item_id))
        .await
        .map_err(|_| "TVP worker failed.".to_string())??;
    notify_tvp(&app, &ws_notify);
    Ok(())
}

#[tauri::command]
pub async fn clear_tvp_plane<R: Runtime>(
    app: AppHandle<R>,
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    plane: u8,
) -> Res<()> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    let ws_notify = workspace.clone();
    tauri::async_runtime::spawn_blocking(move || db.clear_tvp_plane(&workspace, plane))
        .await
        .map_err(|_| "TVP worker failed.".to_string())??;
    notify_tvp(&app, &ws_notify);
    Ok(())
}

#[tauri::command]
pub async fn capture_screenshot(mode: Option<String>) -> Res<ScreenshotResult> {
    let mode = mode.unwrap_or_else(|| "full".into());
    if !matches!(mode.as_str(), "full" | "window" | "selection") {
        return Err("Capture mode must be 'full', 'window', or 'selection'.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let tmp = std::env::temp_dir().join(format!("tandem-shot-{}.png", id()));
        let mut cmd = screenshot_command(&mode, &tmp)?;
        let status = cmd.status().map_err(|_| "Desktop screenshot tool unavailable.")?;
        if !status.success() || !tmp.is_file() {
            let _ = std::fs::remove_file(&tmp);
            return Err("Screenshot cancelled, unavailable, or blocked by desktop permissions.".into());
        }
        let bytes = std::fs::read(&tmp)
            .map_err(|_| "Unable to read captured screenshot.".to_string());
        let _ = std::fs::remove_file(&tmp);
        let bytes = bytes?;
        if bytes.is_empty() || bytes.len() > 12 * 1024 * 1024 {
            return Err("Captured screenshot is empty or exceeds the 12 MiB safety cap.".into());
        }
        let data_url = format!("data:image/png;base64,{}", encode_base64(&bytes));
        Ok(ScreenshotResult {
            data_url,
            bytes: bytes.len(),
            mode,
            captured_at: now(),
        })
    })
    .await
    .map_err(|_| "Screenshot worker failed.".to_string())?
}

fn screenshot_command(mode: &str, path: &std::path::Path) -> Res<Command> {
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("/usr/sbin/screencapture");
        cmd.arg("-x");
        match mode { "window" => { cmd.arg("-w"); }, "selection" => { cmd.arg("-i"); }, _ => {} }
        cmd.arg(path);
        Ok(cmd)
    }
    #[cfg(target_os = "linux")]
    {
        let paths = crate::discovery::paths();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
        // Use desktop-owned screenshot tools. No fallback that bypasses a denied capture.
        if desktop.contains("kde") {
            if let Some(exe) = crate::discovery::executable_by_name("spectacle", &paths) {
                let mut cmd = Command::new(exe);
                cmd.args(["-b", "-n", match mode { "window" => "-a", "selection" => "-r", _ => "-f" }, "-o"]).arg(path);
                return Ok(cmd);
            }
        }
        if let Some(exe) = crate::discovery::executable_by_name("gnome-screenshot", &paths) {
            let mut cmd = Command::new(exe);
            match mode { "window" => { cmd.arg("-w"); }, "selection" => { cmd.arg("-a"); }, _ => {} }
            cmd.arg("-f").arg(path);
            return Ok(cmd);
        }
        if let Some(exe) = crate::discovery::executable_by_name("spectacle", &paths) {
            let mut cmd = Command::new(exe);
            cmd.args(["-b", "-n", match mode { "window" => "-a", "selection" => "-r", _ => "-f" }, "-o"]).arg(path);
            return Ok(cmd);
        }
        Err("Install your desktop screenshot utility (Spectacle or gnome-screenshot). Some Wayland compositors may require manual screenshot import.".into())
    }
    #[cfg(windows)]
    {
        let _ = (mode, path);
        Err("Windows screenshot capture is not implemented yet. Import an image manually.".into())
    }
}

#[cfg(target_os = "macos")]
pub fn enumerate_desktop_windows() -> DesktopWindowsResponse {
    let script = r#"
const se = Application('System Events');
const out = [];
for (const proc of se.applicationProcesses.whose({ visible: true })()) {
  const owner = proc.name();
  try {
    for (const win of proc.windows()) {
      const pos = win.position();
      const sz = win.size();
      out.push({ owner, title: win.name() || owner, x: pos[0], y: pos[1], width: sz[0], height: sz[1] });
    }
  } catch (e) {}
}
JSON.stringify(out.slice(0, 40));
"#;
    let output = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", script])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let raw = String::from_utf8_lossy(&out.stdout);
            let windows = serde_json::from_str::<Vec<WindowAnchor>>(raw.trim()).unwrap_or_default();
            DesktopWindowsResponse {
                windows,
                notice: None,
            }
        }
        _ => DesktopWindowsResponse {
            windows: vec![],
            notice: Some(
                "Window enumeration requires macOS Accessibility/Automation permission for Tandem. You can still enter or use manual anchors."
                    .into(),
            ),
        },
    }
}

#[cfg(target_os = "linux")]
pub fn enumerate_desktop_windows() -> DesktopWindowsResponse {
    if std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland")) {
        return DesktopWindowsResponse { windows: vec![], notice: Some("Wayland does not expose global window geometry portably. Use manual anchors.".into()) };
    }
    let paths = crate::discovery::paths();
    if let Some(exe) = crate::discovery::executable_by_name("wmctrl", &paths) {
        if let Ok(output) = Command::new(exe).args(["-l", "-G", "-x"]).output() {
            if output.status.success() {
                let windows = String::from_utf8_lossy(&output.stdout).lines().filter_map(parse_x11_window).take(40).collect();
                return DesktopWindowsResponse { windows, notice: None };
            }
        }
    }
    DesktopWindowsResponse { windows: vec![], notice: Some("Window enumeration needs an X11 session and wmctrl. Manual anchors remain available.".into()) }
}
#[cfg(target_os = "linux")]
fn parse_x11_window(line: &str) -> Option<WindowAnchor> {
    let mut parts = line.split_whitespace();
    parts.next()?; // window ID
    parts.next()?; // desktop
    let x = parts.next()?.parse::<i32>().ok()? as f64;
    let y = parts.next()?.parse::<i32>().ok()? as f64;
    let width = parts.next()?.parse::<u32>().ok()? as f64;
    let height = parts.next()?.parse::<u32>().ok()? as f64;
    let owner = parts.next()?.to_string();
    parts.next()?; // machine
    let title = parts.collect::<Vec<_>>().join(" ");
    if width == 0.0 || height == 0.0 { return None; }
    Some(WindowAnchor { owner, title, x, y, width, height })
}
#[cfg(all(test, target_os = "linux"))]
#[test]
fn parses_x11_geometry() {
    let window = parse_x11_window("0x02400001 0 -10 20 800 600 terminal.Terminal host A terminal").unwrap();
    assert_eq!((window.x, window.y, window.width, window.height), (-10.0, 20.0, 800.0, 600.0));
    assert_eq!(window.title, "A terminal");
    assert!(parse_x11_window("invalid").is_none());
}
#[cfg(windows)]
pub fn enumerate_desktop_windows() -> DesktopWindowsResponse {
    DesktopWindowsResponse { windows: vec![], notice: Some("Use manual window anchors on Windows.".into()) }
}

#[tauri::command]
pub async fn list_desktop_windows() -> Res<DesktopWindowsResponse> {
    tauri::async_runtime::spawn_blocking(enumerate_desktop_windows)
        .await
        .map_err(|_| "Window enumeration worker failed.".to_string())
}

#[tauri::command]
pub async fn get_tvp_overlay_state<R: Runtime>(app: AppHandle<R>) -> bool {
    app.get_webview_window("tvp-overlay").is_some()
}

#[tauri::command]
pub async fn toggle_tvp_overlay<R: Runtime>(
    app: AppHandle<R>,
    open: bool,
) -> Res<bool> {
    if !open {
        if let Some(win) = app.get_webview_window("tvp-overlay") {
            let _ = win.close();
        }
        return Ok(false);
    }
    if let Some(win) = app.get_webview_window("tvp-overlay") {
        let _ = win.show();
        let _ = win.set_ignore_cursor_events(true);
        return Ok(true);
    }
    let (pos_x, pos_y, width, height) = match app.primary_monitor().ok().flatten() {
        Some(mon) => {
            let scale = mon.scale_factor().max(1.0);
            let pos = mon.position();
            let size = mon.size();
            (
                pos.x as f64 / scale,
                pos.y as f64 / scale,
                (size.width as f64 / scale).max(800.0),
                (size.height as f64 / scale).max(600.0),
            )
        }
        None => (0.0, 0.0, 1440.0, 900.0),
    };
    let overlay = WebviewWindowBuilder::new(
        &app,
        "tvp-overlay",
        WebviewUrl::App("index.html?overlay=1".into()),
    )
    .title("Tandem Visual Overlay")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .visible_on_all_workspaces(true)
    .shadow(false)
    .resizable(false)
    .skip_taskbar(true)
    .focused(false)
    .position(pos_x, pos_y)
    .inner_size(width, height);
    let overlay = if let Some(dir) = crate::portable::data_dir() {
        #[cfg(not(target_os = "macos"))]
        let overlay = overlay.data_directory(dir.join("webview-overlay"));
        #[cfg(target_os = "macos")]
        let overlay = overlay.incognito(true);
        overlay
    } else {
        overlay
    };
    let overlay = overlay.build()
        .map_err(|e| format!("Unable to open visual overlay window: {e}"))?;
    let _ = overlay.set_ignore_cursor_events(true);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn tvp_plane_one_and_two_persist_validate_and_encode_base64() {
        assert_eq!(encode_base64(b"Tandem!"), "VGFuZGVtIQ==");

        let db = Store::open(Path::new(":memory:")).unwrap();
        let anchor = WindowAnchor {
            owner: "Tandem".into(),
            title: "Main".into(),
            x: 100.0,
            y: 80.0,
            width: 1120.0,
            height: 760.0,
        };
        let p1 = db
            .upsert_tvp(
                "/proj",
                None,
                1,
                "cursor".into(),
                "gemini".into(),
                "Look at line 42".into(),
                None,
                Some(anchor.clone()),
                json!({"x": 0.42, "y": 0.35, "sourceRef": "src/App.svelte:42"}),
                true,
            )
            .unwrap();
        assert_eq!(p1.color, "#56d364");
        assert_eq!(p1.window_anchor, Some(anchor));

        let p2 = db
            .upsert_tvp(
                "/proj",
                None,
                2,
                "bar_chart".into(),
                "codex".into(),
                "Token Savings".into(),
                Some("#58a6ff".into()),
                None,
                json!({"bars": [{"label": "Full", "value": 420}, {"label": "Delta", "value": 60}]}),
                true,
            )
            .unwrap();
        assert_eq!(p2.plane, 2);

        // Reject invalid plane/kind combinations.
        assert!(db
            .upsert_tvp("/proj", None, 1, "bar_chart".into(), "gemini".into(), "bad".into(), None, None, json!({}), true)
            .is_err());

        let all = db.list_tvp("/proj").unwrap();
        assert_eq!(all.len(), 2);

        db.clear_tvp_plane("/proj", 1).unwrap();
        let after = db.list_tvp("/proj").unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].plane, 2);
    }

    #[test]
    fn agent_tvp_tools_draw_freehand_move_own_cursor_and_protect_other_authors() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let db = Store::open(Path::new(":memory:")).unwrap();
        let notifications = AtomicUsize::new(0);
        let notify = || {
            notifications.fetch_add(1, Ordering::Relaxed);
        };

        // User places a Gemini cursor and a Codex annotation.
        let gemini_cursor = db
            .upsert_tvp(
                "/proj",
                None,
                1,
                "cursor".into(),
                "gemini".into(),
                "Start here".into(),
                None,
                None,
                json!({"x": 0.2, "y": 0.2}),
                true,
            )
            .unwrap();
        let codex_note = db
            .upsert_tvp(
                "/proj",
                None,
                1,
                "label".into(),
                "codex".into(),
                "Codex note".into(),
                None,
                None,
                json!({"x": 0.7, "y": 0.7}),
                true,
            )
            .unwrap();

        // Gemini lists items and sees its cursor.
        let listed: Value = serde_json::from_str(
            &handle_agent_tvp_call(
                &db,
                "/proj",
                "gemini",
                &TvpToolRequest::List { plane: Some(1) },
                &notify,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(listed["count"], 2);

        // Gemini moves its own cursor by id and draws a freehand sketch.
        handle_agent_tvp_call(
            &db,
            "/proj",
            "gemini",
            &TvpToolRequest::Draw(TvpDrawArgs {
                id: Some(gemini_cursor.id.clone()),
                plane: Some(1),
                kind: "cursor".into(),
                title: "Drawing!".into(),
                color: None,
                window_anchor: None,
                payload: json!({"x": 0.55, "y": 0.45}),
                visible: true,
            }),
            &notify,
        )
        .unwrap();

        handle_agent_tvp_call(
            &db,
            "/proj",
            "gemini",
            &TvpToolRequest::Draw(TvpDrawArgs {
                id: None,
                plane: None,
                kind: "freehand".into(),
                title: "Smiley arc".into(),
                color: Some("#56d364".into()),
                window_anchor: None,
                payload: json!({"points": [[0.3, 0.5], [0.5, 0.65], [0.7, 0.5]], "strokeWidth": 4}),
                visible: true,
            }),
            &notify,
        )
        .unwrap();

        // Freehand with < 2 points is rejected.
        assert!(handle_agent_tvp_call(
            &db,
            "/proj",
            "gemini",
            &TvpToolRequest::Draw(TvpDrawArgs {
                id: None,
                plane: Some(1),
                kind: "freehand".into(),
                title: "Bad".into(),
                color: None,
                window_anchor: None,
                payload: json!({"points": [[0.5, 0.5]]}),
                visible: true,
            }),
            &notify,
        )
        .is_err());

        // Gemini cannot overwrite Codex's item.
        assert!(handle_agent_tvp_call(
            &db,
            "/proj",
            "gemini",
            &TvpToolRequest::Draw(TvpDrawArgs {
                id: Some(codex_note.id.clone()),
                plane: Some(1),
                kind: "label".into(),
                title: "Hijack".into(),
                color: None,
                window_anchor: None,
                payload: json!({"x": 0.1, "y": 0.1}),
                visible: true,
            }),
            &notify,
        )
        .is_err());

        // Batch draws cursor path + freehand + Plane 2 chart in ONE call with a single notify.
        let batch_res: Value = serde_json::from_str(
            &handle_agent_tvp_call(
                &db,
                "/proj",
                "gemini",
                &TvpToolRequest::Batch {
                    clear_own_plane: Some(1),
                    items: vec![
                        TvpDrawArgs {
                            id: None,
                            plane: Some(1),
                            kind: "cursor".into(),
                            title: "Gliding".into(),
                            color: None,
                            window_anchor: None,
                            payload: json!({"path": [[0.2, 0.2], [0.5, 0.45], [0.72, 0.65]]}),
                            visible: true,
                        },
                        TvpDrawArgs {
                            id: Some("batch-smile".into()),
                            plane: Some(1),
                            kind: "freehand".into(),
                            title: "Smile".into(),
                            color: Some("#facc15".into()),
                            window_anchor: None,
                            payload: json!({"points": [[0.4, 0.5], [0.5, 0.6], [0.6, 0.5]]}),
                            visible: true,
                        },
                        TvpDrawArgs {
                            id: Some("batch-chart".into()),
                            plane: Some(2),
                            kind: "bar_chart".into(),
                            title: "Speed".into(),
                            color: None,
                            window_anchor: None,
                            payload: json!({"x": 0.68, "y": 0.56, "w": 0.28, "bars": [{"label": "Fast", "value": 98}]}),
                            visible: true,
                        },
                    ],
                },
                &notify,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(batch_res["count"], 3);
        // Cursor without explicit x/y gets synced to final path waypoint.
        let cursor_saved = db
            .list_tvp("/proj")
            .unwrap()
            .into_iter()
            .find(|i| i.id == "cursor:gemini")
            .unwrap();
        assert_eq!(cursor_saved.payload["x"], json!(0.72));
        assert_eq!(cursor_saved.payload["y"], json!(0.65));

        // Gemini clears only its own items; Codex's note survives.
        let cleared: Value = serde_json::from_str(
            &handle_agent_tvp_call(
                &db,
                "/proj",
                "gemini",
                &TvpToolRequest::Clear {
                    plane: Some(1),
                    item_id: None,
                },
                &notify,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(cleared["deleted"], 2);
        let remaining = db.list_tvp("/proj").unwrap();
        assert_eq!(remaining.len(), 2); // codex's plane 1 note + gemini's plane 2 chart
        assert!(remaining.iter().any(|i| i.author == "codex"));
        assert_eq!(notifications.load(Ordering::Relaxed), 4);
    }
}
