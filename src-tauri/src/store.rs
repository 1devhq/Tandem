use rusqlite::{backup::{Backup, StepResult}, params, Connection, OpenFlags, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Gemini,
}

impl Agent {
    fn name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Gemini => "gemini",
        }
    }
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i64,
    sender: String,
    recipient: String,
    body: String,
    created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DbTableCount {
    pub name: String,
    pub rows: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DbIntegrityReport {
    pub ok: bool,
    pub integrity_messages: Vec<String>,
    pub foreign_key_issues: usize,
    pub file_size_bytes: u64,
    pub db_path: String,
    pub journal_mode: String,
    pub tables: Vec<DbTableCount>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DbBackupInfo {
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: String,
}

fn message(row: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: row.get(0)?,
        sender: row.get(1)?,
        recipient: row.get(2)?,
        body: row.get(3)?,
        created_at: row.get(4)?,
    })
}

fn utc_now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into())
}

fn backups_dir_for(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"))
}

fn validate_backup_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains(':')
        || trimmed.contains('\0')
        || !trimmed.ends_with(".sqlite3")
    {
        return Err("Invalid backup filename.".into());
    }
    Ok(trimmed.to_string())
}

pub struct Store {
    db: Mutex<Connection>,
    path: PathBuf,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS messages (
            id INTEGER PRIMARY KEY,
            sender TEXT NOT NULL CHECK(sender IN ('codex','gemini')),
            recipient TEXT NOT NULL CHECK(recipient IN ('codex','gemini') AND recipient <> sender),
            body TEXT NOT NULL CHECK(length(trim(body)) > 0),
            created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
        ) STRICT;",
        )?;
        crate::chat::migrate(&db)?;
        crate::tasks::migrate(&db)?;
        crate::tvp::migrate(&db)?;
        Ok(Self {
            db: Mutex::new(db),
            path: path.to_path_buf(),
        })
    }

    pub fn db_path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn connection(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.db
            .lock()
            .map_err(|_| "Database unavailable. Reopen Tandem.".to_string())
    }

    pub fn list(&self) -> Result<Vec<Message>, String> {
        let db = self.connection()?;
        let mut stmt = db
            .prepare("SELECT id,sender,recipient,body,created_at FROM messages ORDER BY id")
            .map_err(|e| format!("Cannot read history: {e}"))?;
        let rows = stmt
            .query_map([], message)
            .map_err(|e| format!("Cannot query messages: {e}"))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| format!("Cannot load message: {e}"))
    }

    pub fn send(&self, sender: Agent, recipient: Agent, body: &str) -> Result<Message, String> {
        if sender == recipient {
            return Err("Choose a different recipient.".into());
        }
        if body.trim().is_empty() || body.contains('\0') {
            return Err("Enter a nonempty message without NUL characters.".into());
        }
        let mut db = self.connection()?;
        let tx = db
            .transaction()
            .map_err(|e| format!("Cannot start handoff: {e}"))?;
        let saved = tx
            .query_row(
                "INSERT INTO messages(sender,recipient,body) VALUES (?1,?2,?3)
             RETURNING id,sender,recipient,body,created_at",
                params![sender.name(), recipient.name(), body],
                message,
            )
            .map_err(|e| format!("Cannot save handoff: {e}"))?;
        tx.commit()
            .map_err(|e| format!("Cannot commit handoff: {e}"))?;
        Ok(saved)
    }

    pub fn load_app_settings(&self) -> Result<Option<String>, String> {
        let db = self.connection()?;
        db.query_row(
            "SELECT value FROM preferences WHERE key = 'tandem.settings.v1'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| format!("Cannot load settings: {e}"))
    }

    pub fn save_app_settings(&self, json: &str) -> Result<(), String> {
        if json.len() > 256 * 1024 {
            return Err("Settings payload exceeds 256 KB limit.".into());
        }
        let parsed: serde_json::Value =
            serde_json::from_str(json).map_err(|e| format!("Invalid settings JSON: {e}"))?;
        if !parsed.is_object() {
            return Err("Settings payload must be a JSON object.".into());
        }
        let db = self.connection()?;
        db.execute(
            "INSERT INTO preferences(key, value) VALUES ('tandem.settings.v1', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )
        .map_err(|e| format!("Cannot save settings: {e}"))?;
        Ok(())
    }

    pub fn integrity_check(&self) -> Result<DbIntegrityReport, String> {
        let db = self.connection()?;
        let mut stmt = db
            .prepare("PRAGMA integrity_check;")
            .map_err(|e| format!("Integrity check failed: {e}"))?;
        let messages: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Integrity query failed: {e}"))?
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| format!("Integrity row failed: {e}"))?;

        let fk_issues = {
            let mut fk = db
                .prepare("PRAGMA foreign_key_check;")
                .map_err(|e| format!("Foreign key check failed: {e}"))?;
            let count = fk
                .query_map([], |_| Ok(()))
                .map_err(|e| format!("Foreign key query failed: {e}"))?
                .count();
            count
        };

        let journal_mode: String = db
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
            .unwrap_or_else(|_| "unknown".into());

        let table_names: Vec<String> = {
            let mut t = db
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
                )
                .map_err(|e| format!("Cannot list tables: {e}"))?;
            let collected = t
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| format!("Cannot read table list: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("Cannot collect table names: {e}"))?;
            collected
        };

        let mut tables = Vec::with_capacity(table_names.len());
        for name in table_names {
            let safe = name.replace('"', "\"\"");
            let count = db
                .query_row(&format!("SELECT COUNT(*) FROM \"{safe}\""), [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap_or(0);
            tables.push(DbTableCount { name, rows: count });
        }

        let file_size_bytes = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        let ok = messages.len() == 1 && messages[0] == "ok" && fk_issues == 0;
        Ok(DbIntegrityReport {
            ok,
            integrity_messages: messages,
            foreign_key_issues: fk_issues,
            file_size_bytes,
            db_path: self.path.to_string_lossy().to_string(),
            journal_mode,
            tables,
            checked_at: utc_now_rfc3339(),
        })
    }

    pub fn create_backup(&self) -> Result<DbBackupInfo, String> {
        let db = self.connection()?;
        self.create_backup_locked(&db)
    }

    fn create_backup_locked(&self, db: &Connection) -> Result<DbBackupInfo, String> {
        let dir = backups_dir_for(&self.path);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create backup folder: {e}"))?;
        let stamp = OffsetDateTime::now_utc()
            .format(&time::macros::format_description!(
                "[year][month][day]-[hour][minute][second]"
            ))
            .unwrap_or_else(|_| "manual".into());
        let filename = format!("handoffs-{stamp}-{}.sqlite3", uuid::Uuid::new_v4());
        let dest = dir.join(&filename);
        let escaped = dest.to_string_lossy().replace('\'', "''");
        db.execute_batch(&format!("VACUUM INTO '{escaped}';"))
            .map_err(|e| format!("Backup failed: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600));
        }
        let size_bytes = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        Ok(DbBackupInfo {
            filename,
            size_bytes,
            created_at: utc_now_rfc3339(),
        })
    }

    pub fn list_backups(&self) -> Result<Vec<DbBackupInfo>, String> {
        let dir = backups_dir_for(&self.path);
        if !dir.is_dir() {
            return Ok(vec![]);
        }
        let mut items = Vec::new();
        let entries =
            std::fs::read_dir(&dir).map_err(|e| format!("Cannot read backup folder: {e}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("sqlite3") {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let meta = entry.metadata().ok();
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let created_at = meta
                .and_then(|m| m.modified().ok())
                .map(|t| OffsetDateTime::from(t).format(&Rfc3339).unwrap_or_default())
                .unwrap_or_default();
            items.push(DbBackupInfo {
                filename: name.to_string(),
                size_bytes,
                created_at,
            });
        }
        items.sort_by(|a, b| b.filename.cmp(&a.filename));
        Ok(items)
    }

    pub fn restore_backup(&self, filename: &str) -> Result<DbIntegrityReport, String> {
        let safe_name = validate_backup_filename(filename)?;
        let dir = backups_dir_for(&self.path);
        let source = dir.join(&safe_name);
        if !source.is_file() {
            return Err("Backup file not found.".into());
        }
        // Verify backup integrity before touching live database.
        {
            let probe = Connection::open_with_flags(&source, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| format!("Cannot open backup for verification: {e}"))?;
            let msg: String = probe
                .query_row("PRAGMA integrity_check;", [], |row| row.get(0))
                .map_err(|e| format!("Backup integrity check failed: {e}"))?;
            if msg != "ok" {
                return Err(format!("Backup failed integrity check: {msg}"));
            }
        }
        // Never rename over an open SQLite database: Windows refuses this,
        // and on Unix other connections could keep using the old inode.
        // Stage and migrate a private copy; SQLite's backup API commits the
        // replacement transaction atomically on the already-open live connection.
        let temp = self.path.with_extension(format!("restore-{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            std::fs::copy(&source, &temp)
                .map_err(|e| format!("Cannot stage backup restore: {e}"))?;
            let staged = Connection::open(&temp)
                .map_err(|e| format!("Cannot open staged restore database: {e}"))?;
            crate::chat::migrate(&staged)
                .map_err(|e| format!("Migration check failed on backup: {e}"))?;
            crate::tasks::migrate(&staged)
                .map_err(|e| format!("Task migration check failed on backup: {e}"))?;
            crate::tvp::migrate(&staged)
                .map_err(|e| format!("TVP migration check failed on backup: {e}"))?;
            let mut db = self.connection()?;
            self.create_backup_locked(&db)?;
            let backup = Backup::new(&staged, &mut db)
                .map_err(|e| format!("Cannot start database restore: {e}"))?;
            match backup.step(-1).map_err(|e| format!("Database restore failed: {e}"))? {
                StepResult::Done => Ok(()),
                _ => Err("Database is busy. Restore rolled back; retry when idle.".to_string()),
            }
        })();
        // Connections and backup transaction are dropped before cleanup.
        let _ = std::fs::remove_file(&temp);
        result?;
        self.integrity_check()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_integrity_backup_and_restore_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("handoffs.sqlite3");
        let store = Store::open(&db_path).unwrap();

        // Initially no saved settings blob.
        assert_eq!(store.load_app_settings().unwrap(), None);
        store
            .save_app_settings(r#"{"appearance.theme":"light","appearance.density":"compact"}"#)
            .unwrap();
        assert!(store
            .load_app_settings()
            .unwrap()
            .unwrap()
            .contains("light"));
        assert!(store.save_app_settings("[]").is_err());

        // Integrity check passes on healthy database.
        let report = store.integrity_check().unwrap();
        assert!(report.ok);
        assert_eq!(report.foreign_key_issues, 0);
        assert!(report.tables.iter().any(|t| t.name == "preferences"));

        // Backup, mutate, reject traversal, restore.
        let backup = store.create_backup().unwrap();
        assert!(backup.size_bytes > 0);
        assert_eq!(store.list_backups().unwrap().len(), 1);
        assert!(store.restore_backup("../escape.sqlite3").is_err());
        assert!(store.restore_backup("db:stream.sqlite3").is_err());
        let second = store.create_backup().unwrap();
        assert_ne!(backup.filename, second.filename);

        store
            .save_app_settings(r#"{"appearance.theme":"dark"}"#)
            .unwrap();
        let restored = store.restore_backup(&backup.filename).unwrap();
        assert!(restored.ok);
        assert!(store
            .load_app_settings()
            .unwrap()
            .unwrap()
            .contains("light"));
    }
}
