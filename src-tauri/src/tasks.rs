//! Shared workspace task board with dependencies, review workflow, verification records,
//! and advisory/hard file reservations with heartbeat renewal and expiry.
use crate::{
    chat::{id, now, Res},
    store::Store,
    Terminals,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::sync::Arc;
use tauri::State;
use time::{format_description::well_known::Rfc3339, Duration, OffsetDateTime};

pub fn migrate(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS tasks(
            id TEXT PRIMARY KEY,
            workspace TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            document TEXT NOT NULL
        ) STRICT;
        CREATE INDEX IF NOT EXISTS tasks_by_project ON tasks(workspace, updated_at);
        CREATE TABLE IF NOT EXISTS file_reservations(
            id TEXT PRIMARY KEY,
            workspace TEXT NOT NULL,
            path TEXT NOT NULL,
            owner TEXT NOT NULL,
            task_id TEXT,
            lock_mode TEXT NOT NULL CHECK(lock_mode IN ('soft','hard')),
            reason TEXT NOT NULL,
            created_at TEXT NOT NULL,
            expires_at TEXT NOT NULL
        ) STRICT;
        CREATE INDEX IF NOT EXISTS reservations_by_project ON file_reservations(workspace, path);",
    )
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VerificationRecord {
    pub id: String,
    pub command: String,
    pub passed: bool,
    pub summary: String,
    pub actor: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskItem {
    pub id: String,
    pub workspace: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub priority: String,
    pub owner: Option<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    pub review_status: String,
    pub reviewer: Option<String>,
    #[serde(default)]
    pub review_notes: String,
    #[serde(default)]
    pub verifications: Vec<VerificationRecord>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileReservation {
    pub id: String,
    pub workspace: String,
    pub path: String,
    pub owner: String,
    pub task_id: Option<String>,
    pub lock_mode: String,
    pub reason: String,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReserveOutcome {
    pub reservation: FileReservation,
    pub conflicts: Vec<FileReservation>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskBoard {
    pub tasks: Vec<TaskItem>,
    pub reservations: Vec<FileReservation>,
}

fn db_err(e: rusqlite::Error) -> String {
    format!("Task board database error: {e}")
}

fn valid_status(s: &str) -> bool {
    matches!(s, "todo" | "in_progress" | "in_review" | "blocked" | "done")
}

fn valid_priority(s: &str) -> bool {
    matches!(s, "low" | "medium" | "high" | "urgent")
}

fn valid_review_status(s: &str) -> bool {
    matches!(s, "none" | "requested" | "approved" | "changes_requested")
}

fn valid_actor(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 128 && !t.chars().any(char::is_control)
}

pub fn normalize_relative_path(raw: &str) -> Res<String> {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty()
        || trimmed.len() > 512
        || trimmed.starts_with('/')
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
    {
        return Err("Provide a workspace-relative file path (no leading / or control chars).".into());
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("File path cannot traverse outside the workspace (.. is blocked).".into());
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return Err("Enter a workspace-relative file path.".into());
    }
    Ok(parts.join("/"))
}

fn expires_in(minutes: u32) -> String {
    let clamped = minutes.clamp(1, 240) as i64;
    (OffsetDateTime::now_utc() + Duration::minutes(clamped))
        .format(&Rfc3339)
        .expect("valid UTC timestamp")
}

impl TaskItem {
    fn validate(&self) -> Res<()> {
        if self.title.trim().is_empty() || self.title.len() > 256 {
            return Err("Task title must be 1–256 bytes.".into());
        }
        if self.description.len() > 8192 || self.review_notes.len() > 4096 {
            return Err("Task description or review notes exceed limits.".into());
        }
        if !valid_status(&self.status) {
            return Err("Invalid task status.".into());
        }
        if !valid_priority(&self.priority) {
            return Err("Invalid task priority.".into());
        }
        if !valid_review_status(&self.review_status) {
            return Err("Invalid review status.".into());
        }
        if let Some(o) = &self.owner {
            if !valid_actor(o) {
                return Err("Invalid task owner.".into());
            }
        }
        if let Some(r) = &self.reviewer {
            if !valid_actor(r) {
                return Err("Invalid reviewer.".into());
            }
        }
        if self.dependencies.len() > 32 || self.files.len() > 64 {
            return Err("Too many dependencies or files on one task.".into());
        }
        if self.dependencies.iter().any(|d| d == &self.id) {
            return Err("A task cannot depend on itself.".into());
        }
        for f in &self.files {
            normalize_relative_path(f)?;
        }
        Ok(())
    }

    fn patch(&mut self, patch: Map<String, Value>) -> Res<()> {
        let mut doc = serde_json::to_value(&*self).map_err(|_| "Cannot serialize task.")?;
        for (k, v) in patch {
            if matches!(
                k.as_str(),
                "id" | "workspace" | "createdAt" | "updatedAt" | "verifications"
            ) || doc.get(&k).is_none()
            {
                return Err(format!("Unsupported task field: {k}"));
            }
            doc[k] = v;
        }
        let mut next: Self =
            serde_json::from_value(doc).map_err(|_| "Invalid task patch field value.")?;
        next.files = next
            .files
            .into_iter()
            .map(|f| normalize_relative_path(&f))
            .collect::<Res<Vec<_>>>()?;
        next.validate()?;
        *self = next;
        Ok(())
    }
}

fn parse_task(doc: String) -> Res<TaskItem> {
    serde_json::from_str(&doc).map_err(|_| "Cannot parse stored task.".into())
}

fn list_tasks_tx(db: &Connection, ws: &str) -> Res<Vec<TaskItem>> {
    let mut stmt = db
        .prepare("SELECT document FROM tasks WHERE workspace=? ORDER BY updated_at DESC")
        .map_err(db_err)?;
    let rows = stmt.query_map([ws], |r| r.get::<_, String>(0)).map_err(db_err)?;
    rows.map(|r| parse_task(r.map_err(db_err)?)).collect()
}

fn has_dependency_cycle(tasks: &[TaskItem], start_id: &str, new_deps: &[String]) -> bool {
    let mut stack: Vec<String> = new_deps.to_vec();
    let mut visited = std::collections::HashSet::new();
    while let Some(cur) = stack.pop() {
        if cur == start_id {
            return true;
        }
        if !visited.insert(cur.clone()) {
            continue;
        }
        if let Some(t) = tasks.iter().find(|t| t.id == cur) {
            for dep in &t.dependencies {
                stack.push(dep.clone());
            }
        }
    }
    false
}

fn prune_expired(db: &Connection, ws: &str, now_ts: &str) -> Res<()> {
    db.execute(
        "DELETE FROM file_reservations WHERE workspace=? AND expires_at <= ?",
        params![ws, now_ts],
    )
    .map_err(db_err)?;
    Ok(())
}

fn list_reservations_tx(db: &Connection, ws: &str) -> Res<Vec<FileReservation>> {
    prune_expired(db, ws, &now())?;
    let mut stmt = db
        .prepare(
            "SELECT id,workspace,path,owner,task_id,lock_mode,reason,created_at,expires_at
             FROM file_reservations WHERE workspace=? ORDER BY path ASC, created_at ASC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([ws], |r| {
            Ok(FileReservation {
                id: r.get(0)?,
                workspace: r.get(1)?,
                path: r.get(2)?,
                owner: r.get(3)?,
                task_id: r.get(4)?,
                lock_mode: r.get(5)?,
                reason: r.get(6)?,
                created_at: r.get(7)?,
                expires_at: r.get(8)?,
            })
        })
        .map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

impl Store {
    pub fn task_board(&self, ws: &str) -> Res<TaskBoard> {
        let db = self.connection()?;
        let tasks = list_tasks_tx(&db, ws)?;
        let reservations = list_reservations_tx(&db, ws)?;
        Ok(TaskBoard {
            tasks,
            reservations,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_task(
        &self,
        ws: &str,
        title: String,
        description: String,
        priority: String,
        owner: Option<String>,
        dependencies: Vec<String>,
        files: Vec<String>,
    ) -> Res<TaskItem> {
        let normalized_files = files
            .into_iter()
            .filter(|f| !f.trim().is_empty())
            .map(|f| normalize_relative_path(&f))
            .collect::<Res<Vec<_>>>()?;
        let ts = now();
        let mut db = self.connection()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let existing = list_tasks_tx(&tx, ws)?;
        for dep in &dependencies {
            if !existing.iter().any(|t| &t.id == dep) {
                return Err(format!("Unknown dependency task: {dep}"));
            }
        }
        let task = TaskItem {
            id: id(),
            workspace: ws.into(),
            title: title.trim().into(),
            description,
            status: "todo".into(),
            priority: if priority.trim().is_empty() {
                "medium".into()
            } else {
                priority
            },
            owner: owner.and_then(|s| {
                let t = s.trim().to_string();
                (!t.is_empty()).then_some(t)
            }),
            dependencies,
            files: normalized_files,
            review_status: "none".into(),
            reviewer: None,
            review_notes: String::new(),
            verifications: vec![],
            created_at: ts.clone(),
            updated_at: ts,
        };
        task.validate()?;
        let doc = serde_json::to_string(&task).map_err(|_| "Cannot encode task.")?;
        tx.execute(
            "INSERT INTO tasks(id,workspace,updated_at,document) VALUES(?,?,?,?)",
            params![task.id, task.workspace, task.updated_at, doc],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(task)
    }

    pub fn update_task(
        &self,
        ws: &str,
        task_id: &str,
        patch: Map<String, Value>,
    ) -> Res<TaskItem> {
        let mut db = self.connection()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let all = list_tasks_tx(&tx, ws)?;
        let mut task = all
            .iter()
            .find(|t| t.id == task_id)
            .cloned()
            .ok_or("Task not found in this project.")?;
        task.patch(patch)?;
        for dep in &task.dependencies {
            if !all.iter().any(|t| &t.id == dep) {
                return Err(format!("Unknown dependency task: {dep}"));
            }
        }
        if has_dependency_cycle(&all, &task.id, &task.dependencies) {
            return Err("Dependency cycle detected. Choose acyclic dependencies.".into());
        }
        task.updated_at = now();
        let doc = serde_json::to_string(&task).map_err(|_| "Cannot encode task.")?;
        tx.execute(
            "UPDATE tasks SET updated_at=?, document=? WHERE workspace=? AND id=?",
            params![task.updated_at, doc, ws, task.id],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(task)
    }

    pub fn delete_task(&self, ws: &str, task_id: &str) -> Res<()> {
        let mut db = self.connection()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let deleted = tx
            .execute(
                "DELETE FROM tasks WHERE workspace=? AND id=?",
                params![ws, task_id],
            )
            .map_err(db_err)?;
        if deleted == 0 {
            return Err("Task not found in this project.".into());
        }
        tx.execute(
            "UPDATE file_reservations SET task_id=NULL WHERE workspace=? AND task_id=?",
            params![ws, task_id],
        )
        .map_err(db_err)?;
        let remaining = list_tasks_tx(&tx, ws)?;
        for mut other in remaining {
            if other.dependencies.iter().any(|d| d == task_id) {
                other.dependencies.retain(|d| d != task_id);
                other.updated_at = now();
                let doc = serde_json::to_string(&other).map_err(|_| "Cannot encode task.")?;
                tx.execute(
                    "UPDATE tasks SET updated_at=?, document=? WHERE workspace=? AND id=?",
                    params![other.updated_at, doc, ws, other.id],
                )
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn add_task_verification(
        &self,
        ws: &str,
        task_id: &str,
        command: String,
        passed: bool,
        summary: String,
        actor: String,
    ) -> Res<TaskItem> {
        if command.trim().is_empty() || command.len() > 512 || summary.len() > 2048 {
            return Err("Verification command (<=512B) and summary (<=2KiB) required.".into());
        }
        if !valid_actor(&actor) {
            return Err("Invalid verification actor.".into());
        }
        let mut db = self.connection()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let doc_str: String = tx
            .query_row(
                "SELECT document FROM tasks WHERE workspace=? AND id=?",
                params![ws, task_id],
                |r| r.get(0),
            )
            .map_err(|_| "Task not found in this project.")?;
        let mut task = parse_task(doc_str)?;
        task.verifications.insert(
            0,
            VerificationRecord {
                id: id(),
                command: command.trim().into(),
                passed,
                summary: summary.trim().into(),
                actor: actor.trim().into(),
                created_at: now(),
            },
        );
        task.verifications.truncate(20);
        task.updated_at = now();
        let doc = serde_json::to_string(&task).map_err(|_| "Cannot encode task.")?;
        tx.execute(
            "UPDATE tasks SET updated_at=?, document=? WHERE workspace=? AND id=?",
            params![task.updated_at, doc, ws, task.id],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(task)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reserve_file(
        &self,
        ws: &str,
        path: &str,
        owner: &str,
        task_id: Option<String>,
        lock_mode: &str,
        ttl_minutes: u32,
        reason: &str,
        override_hard: bool,
    ) -> Res<ReserveOutcome> {
        let norm_path = normalize_relative_path(path)?;
        if !valid_actor(owner) {
            return Err("Invalid reservation owner.".into());
        }
        if !matches!(lock_mode, "soft" | "hard") {
            return Err("Lock mode must be 'soft' or 'hard'.".into());
        }
        if reason.len() > 512 {
            return Err("Reservation reason must be at most 512 bytes.".into());
        }
        let mut db = self.connection()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let now_ts = now();
        prune_expired(&tx, ws, &now_ts)?;

        let active = list_reservations_tx(&tx, ws)?;
        let overlapping: Vec<FileReservation> = active
            .into_iter()
            .filter(|r| r.path == norm_path && r.owner != owner)
            .collect();

        let hard_holders: Vec<&FileReservation> = overlapping
            .iter()
            .filter(|r| r.lock_mode == "hard")
            .collect();
        if !hard_holders.is_empty() && !override_hard {
            let holder = hard_holders[0];
            return Err(format!(
                "File '{}' is hard-locked by {} until {}. Request handoff or pass explicit override.",
                norm_path, holder.owner, holder.expires_at
            ));
        }

        if override_hard {
            for holder in hard_holders {
                tx.execute(
                    "DELETE FROM file_reservations WHERE workspace=? AND id=?",
                    params![ws, holder.id],
                )
                .map_err(db_err)?;
            }
        }

        // Refresh existing reservation by the same owner on the same path, or insert a new one.
        tx.execute(
            "DELETE FROM file_reservations WHERE workspace=? AND path=? AND owner=?",
            params![ws, norm_path, owner],
        )
        .map_err(db_err)?;

        let reservation = FileReservation {
            id: id(),
            workspace: ws.into(),
            path: norm_path,
            owner: owner.trim().into(),
            task_id: task_id.filter(|s| !s.trim().is_empty()),
            lock_mode: lock_mode.into(),
            reason: reason.trim().into(),
            created_at: now_ts,
            expires_at: expires_in(ttl_minutes),
        };
        tx.execute(
            "INSERT INTO file_reservations(id,workspace,path,owner,task_id,lock_mode,reason,created_at,expires_at)
             VALUES(?,?,?,?,?,?,?,?,?)",
            params![
                reservation.id,
                reservation.workspace,
                reservation.path,
                reservation.owner,
                reservation.task_id,
                reservation.lock_mode,
                reservation.reason,
                reservation.created_at,
                reservation.expires_at,
            ],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(ReserveOutcome {
            reservation,
            conflicts: overlapping,
        })
    }

    pub fn renew_file_reservation(
        &self,
        ws: &str,
        reservation_id: &str,
        ttl_minutes: u32,
    ) -> Res<FileReservation> {
        let mut db = self.connection()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        prune_expired(&tx, ws, &now())?;
        let next_exp = expires_in(ttl_minutes);
        let updated = tx
            .execute(
                "UPDATE file_reservations SET expires_at=? WHERE workspace=? AND id=?",
                params![next_exp, ws, reservation_id],
            )
            .map_err(db_err)?;
        if updated == 0 {
            return Err("Reservation expired or not found.".into());
        }
        let item = tx
            .query_row(
                "SELECT id,workspace,path,owner,task_id,lock_mode,reason,created_at,expires_at
                 FROM file_reservations WHERE workspace=? AND id=?",
                params![ws, reservation_id],
                |r| {
                    Ok(FileReservation {
                        id: r.get(0)?,
                        workspace: r.get(1)?,
                        path: r.get(2)?,
                        owner: r.get(3)?,
                        task_id: r.get(4)?,
                        lock_mode: r.get(5)?,
                        reason: r.get(6)?,
                        created_at: r.get(7)?,
                        expires_at: r.get(8)?,
                    })
                },
            )
            .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(item)
    }

    pub fn release_file_reservation(&self, ws: &str, reservation_id: &str) -> Res<()> {
        let db = self.connection()?;
        db.execute(
            "DELETE FROM file_reservations WHERE workspace=? AND id=?",
            params![ws, reservation_id],
        )
        .map_err(db_err)?;
        Ok(())
    }
}

fn check_ws(project: &State<'_, Arc<Terminals>>, ws: &str) -> Res<()> {
    if project.workspace().as_deref() != Some(ws) {
        return Err("Project changed. Refresh task board.".into());
    }
    Ok(())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| "Task board worker failed.".to_string())?
}

#[tauri::command]
pub async fn list_task_board(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
) -> Res<TaskBoard> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || db.task_board(&workspace)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_task(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    title: String,
    description: Option<String>,
    priority: Option<String>,
    owner: Option<String>,
    dependencies: Option<Vec<String>>,
    files: Option<Vec<String>>,
) -> Res<TaskItem> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || {
        db.create_task(
            &workspace,
            title,
            description.unwrap_or_default(),
            priority.unwrap_or_else(|| "medium".into()),
            owner,
            dependencies.unwrap_or_default(),
            files.unwrap_or_default(),
        )
    })
    .await
}

#[tauri::command]
pub async fn update_task(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    task_id: String,
    patch: Map<String, Value>,
) -> Res<TaskItem> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || db.update_task(&workspace, &task_id, patch)).await
}

#[tauri::command]
pub async fn delete_task(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    task_id: String,
) -> Res<()> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || db.delete_task(&workspace, &task_id)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn add_task_verification(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    task_id: String,
    command: String,
    passed: bool,
    summary: String,
    actor: String,
) -> Res<TaskItem> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || db.add_task_verification(&workspace, &task_id, command, passed, summary, actor))
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn reserve_file(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    path: String,
    owner: String,
    task_id: Option<String>,
    lock_mode: Option<String>,
    ttl_minutes: Option<u32>,
    reason: Option<String>,
    override_hard: Option<bool>,
) -> Res<ReserveOutcome> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || {
        db.reserve_file(
            &workspace,
            &path,
            &owner,
            task_id,
            lock_mode.as_deref().unwrap_or("soft"),
            ttl_minutes.unwrap_or(20),
            reason.as_deref().unwrap_or(""),
            override_hard.unwrap_or(false),
        )
    })
    .await
}

#[tauri::command]
pub async fn renew_file_reservation(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    reservation_id: String,
    ttl_minutes: Option<u32>,
) -> Res<FileReservation> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || db.renew_file_reservation(&workspace, &reservation_id, ttl_minutes.unwrap_or(20)))
        .await
}

#[tauri::command]
pub async fn release_file_reservation(
    terminals: State<'_, Arc<Terminals>>,
    store: State<'_, Arc<Store>>,
    workspace: String,
    reservation_id: String,
) -> Res<()> {
    check_ws(&terminals, &workspace)?;
    let db = store.inner().clone();
    blocking(move || db.release_file_reservation(&workspace, &reservation_id)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    fn patch(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn task_board_crud_dependencies_cycles_reviews_and_verifications() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tasks.sqlite3");
        let db = Store::open(&path).unwrap();

        let t1 = db
            .create_task(
                "/proj",
                "Implement telemetry".into(),
                "Track token usage".into(),
                "high".into(),
                Some("gemini".into()),
                vec![],
                vec!["src-tauri/src/chat/history.rs".into()],
            )
            .unwrap();
        let t2 = db
            .create_task(
                "/proj",
                "Add UI badges".into(),
                String::new(),
                "medium".into(),
                Some("gemini".into()),
                vec![t1.id.clone()],
                vec!["src/components/ChatsView.svelte".into()],
            )
            .unwrap();

        // Dependency cycle rejected.
        assert!(db
            .update_task("/proj", &t1.id, patch(json!({"dependencies": [t2.id]})))
            .is_err());

        // Review request & verification record persisted.
        let reviewed = db
            .update_task(
                "/proj",
                &t1.id,
                patch(json!({
                    "status": "in_review",
                    "reviewStatus": "requested",
                    "reviewer": "codex",
                    "reviewNotes": "Check token accounting"
                })),
            )
            .unwrap();
        assert_eq!(reviewed.status, "in_review");
        assert_eq!(reviewed.review_status, "requested");

        let verified = db
            .add_task_verification(
                "/proj",
                &t1.id,
                "cargo test --lib".into(),
                true,
                "33 passed".into(),
                "gemini".into(),
            )
            .unwrap();
        assert_eq!(verified.verifications.len(), 1);
        assert!(verified.verifications[0].passed);

        // Persists across SQLite reopen.
        drop(db);
        let reopened = Store::open(&path).unwrap();
        let board = reopened.task_board("/proj").unwrap();
        assert_eq!(board.tasks.len(), 2);
        assert!(reopened.task_board("/other").unwrap().tasks.is_empty());

        // Deleting t1 removes dangling dependency from t2.
        reopened.delete_task("/proj", &t1.id).unwrap();
        let board_after = reopened.task_board("/proj").unwrap();
        assert_eq!(board_after.tasks.len(), 1);
        assert!(board_after.tasks[0].dependencies.is_empty());
    }

    #[test]
    fn advisory_soft_locks_warn_hard_locks_block_and_override_works() {
        let db = Store::open(Path::new(":memory:")).unwrap();

        // Path traversal rejected.
        assert!(normalize_relative_path("../secret").is_err());
        assert!(normalize_relative_path("/etc/passwd").is_err());
        assert_eq!(
            normalize_relative_path("./src//App.svelte").unwrap(),
            "src/App.svelte"
        );

        let r1 = db
            .reserve_file("/proj", "src/App.svelte", "gemini", None, "soft", 15, "editing UI", false)
            .unwrap();
        assert!(r1.conflicts.is_empty());

        // Soft lock by another owner succeeds with conflict warning.
        let r2 = db
            .reserve_file("/proj", "src/App.svelte", "codex", None, "soft", 15, "pairing", false)
            .unwrap();
        assert_eq!(r2.conflicts.len(), 1);
        assert_eq!(r2.conflicts[0].owner, "gemini");

        // Hard lock on critical migration blocks another owner unless override_hard is true.
        let h1 = db
            .reserve_file("/proj", "src-tauri/src/store.rs", "codex", None, "hard", 10, "migration", false)
            .unwrap();
        assert!(db
            .reserve_file("/proj", "src-tauri/src/store.rs", "gemini", None, "soft", 10, "need edit", false)
            .is_err());
        let h2 = db
            .reserve_file("/proj", "src-tauri/src/store.rs", "gemini", None, "hard", 10, "explicit handoff", true)
            .unwrap();
        assert_eq!(h2.conflicts.len(), 1);
        assert_eq!(h2.conflicts[0].id, h1.reservation.id);

        // Renew & release.
        let renewed = db
            .renew_file_reservation("/proj", &h2.reservation.id, 30)
            .unwrap();
        assert_eq!(renewed.id, h2.reservation.id);
        db.release_file_reservation("/proj", &h2.reservation.id).unwrap();
        let board = db.task_board("/proj").unwrap();
        assert!(!board.reservations.iter().any(|r| r.id == h2.reservation.id));
    }
}
