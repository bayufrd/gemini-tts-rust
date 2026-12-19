use chrono::{DateTime, Utc};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;
use uuid::Uuid;

use crate::models::{AppConfig, HistoryItem, LogEntry, SpeakerMode};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("SQLite error: {0}")]
    Sqlite(String),
}

pub struct LocalStore {
    data_dir: PathBuf,
    default_output_dir: PathBuf,
    db_path: PathBuf,
}

fn sql_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn sql_opt_i64(v: Option<i64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "NULL".to_string(),
    }
}

impl LocalStore {
    pub fn new(data_dir: PathBuf, output_dir: PathBuf) -> Result<Self, StorageError> {
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(&output_dir)?;
        let db_path = data_dir.join("gemini-tts.db");
        let store = Self {
            data_dir,
            default_output_dir: output_dir,
            db_path,
        };
        store.init_db()?;
        Ok(store)
    }

    pub fn default_mac() -> Result<Self, StorageError> {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let data_dir = std::env::var("GEMINI_TTS_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                PathBuf::from(format!("{home}/Library/Application Support/gemini-tts-rs"))
            });
        let output_dir = std::env::var("GEMINI_TTS_OUTPUT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(format!("{home}/Music/gemini-tts")));
        Self::new(data_dir, output_dir)
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn output_dir(&self) -> PathBuf {
        let cfg = self.load_config();
        let trimmed = cfg.output_dir.trim();
        if trimmed.is_empty() {
            self.default_output_dir.clone()
        } else {
            PathBuf::from(trimmed)
        }
    }

    fn exec_sql(&self, sql: &str) -> Result<(), StorageError> {
        let output = Command::new("/usr/bin/sqlite3")
            .arg(&self.db_path)
            .arg(sql)
            .output()?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::Sqlite(err.trim().to_string()));
        }
        Ok(())
    }

    fn query_json(&self, sql: &str) -> Result<String, StorageError> {
        let output = Command::new("/usr/bin/sqlite3")
            .arg(&self.db_path)
            .arg("-json")
            .arg(sql)
            .output()?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::Sqlite(err.trim().to_string()));
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if text.is_empty() {
            Ok("[]".to_string())
        } else {
            Ok(text)
        }
    }

    fn init_db(&self) -> Result<(), StorageError> {
        let schema = r#"
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS history (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    model TEXT NOT NULL,
    mode TEXT NOT NULL,
    voice_label TEXT NOT NULL,
    language_code TEXT NOT NULL,
    style_instructions TEXT NOT NULL,
    text_preview TEXT NOT NULL,
    file_name TEXT NOT NULL,
    file_path TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    duration_secs REAL NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at TEXT NOT NULL,
    level TEXT NOT NULL,
    action TEXT NOT NULL,
    status_code INTEGER,
    duration_ms INTEGER,
    detail TEXT NOT NULL
);
"#;
        self.exec_sql(schema)?;
        Ok(())
    }

    pub fn load_config(&self) -> AppConfig {
        let mut cfg = AppConfig {
            output_dir: self.default_output_dir.to_string_lossy().to_string(),
            ..AppConfig::default()
        };
        if let Ok(raw) = self.query_json("SELECT key, value FROM settings;") {
            if let Ok(rows) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
                for row in rows {
                    let k = row.get("key").and_then(|v| v.as_str()).unwrap_or("");
                    let v = row.get("value").and_then(|v| v.as_str()).unwrap_or("");
                    match k {
                        "base_url" if !v.is_empty() => cfg.base_url = v.to_string(),
                        "default_model" if !v.is_empty() => cfg.default_model = v.to_string(),
                        "output_dir" if !v.is_empty() => cfg.output_dir = v.to_string(),
                        _ => {}
                    }
                }
            }
        }
        cfg
    }

    pub fn save_config(&self, cfg: &AppConfig) -> Result<(), StorageError> {
        let out_dir = cfg.output_dir.trim();
        if !out_dir.is_empty() {
            fs::create_dir_all(out_dir)?;
        }
        let sql = format!(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('base_url', {base}), ('default_model', {model}), ('output_dir', {out});",
            base = sql_quote(cfg.base_url.trim()),
            model = sql_quote(cfg.default_model.trim()),
            out = sql_quote(out_dir),
        );
        self.exec_sql(&sql)
    }

    pub fn log_event(
        &self,
        level: &str,
        action: &str,
        status_code: Option<i64>,
        duration_ms: Option<i64>,
        detail: &str,
    ) {
        let now = Utc::now().to_rfc3339();
        let sql = format!(
            "INSERT INTO logs (created_at, level, action, status_code, duration_ms, detail) VALUES ({t}, {l}, {a}, {s}, {d}, {msg});",
            t = sql_quote(&now),
            l = sql_quote(level),
            a = sql_quote(action),
            s = sql_opt_i64(status_code),
            d = sql_opt_i64(duration_ms),
            msg = sql_quote(detail),
        );
        let _ = self.exec_sql(&sql);
    }

    pub fn list_logs(&self, limit: usize) -> Result<Vec<LogEntry>, StorageError> {
        let sql = format!(
            "SELECT id, created_at, level, action, status_code, duration_ms, detail FROM logs ORDER BY id DESC LIMIT {limit};"
        );
        let raw = self.query_json(&sql)?;
        let entries: Vec<LogEntry> = serde_json::from_str(&raw)?;
        Ok(entries)
    }

    pub fn list_history(&self) -> Result<Vec<HistoryItem>, StorageError> {
        let raw = self.query_json(
            "SELECT id, title, model, mode, voice_label, language_code, style_instructions, text_preview, file_name, file_path, mime_type, size_bytes, duration_secs, created_at FROM history ORDER BY created_at DESC LIMIT 200;",
        )?;
        let rows: Vec<serde_json::Value> = serde_json::from_str(&raw)?;
        let mut items = Vec::with_capacity(rows.len());
        for r in rows {
            let id_str = r.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let Ok(id) = Uuid::parse_str(id_str) else {
                continue;
            };
            let mode = match r.get("mode").and_then(|v| v.as_str()).unwrap_or("single") {
                "multi" => SpeakerMode::Multi,
                _ => SpeakerMode::Single,
            };
            let created_at = r
                .get("created_at")
                .and_then(|v| v.as_str())
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(Utc::now);
            items.push(HistoryItem {
                id,
                title: r.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                model: r.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                mode,
                voice_label: r.get("voice_label").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                language_code: r.get("language_code").and_then(|v| v.as_str()).unwrap_or("auto").to_string(),
                style_instructions: r.get("style_instructions").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                text_preview: r.get("text_preview").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                file_name: r.get("file_name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                file_path: r.get("file_path").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                mime_type: r.get("mime_type").and_then(|v| v.as_str()).unwrap_or("audio/wav").to_string(),
                size_bytes: r.get("size_bytes").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                duration_secs: r.get("duration_secs").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                created_at,
            });
        }
        Ok(items)
    }

    pub fn save_audio_and_record(
        &self,
        item: &mut HistoryItem,
        audio_bytes: &[u8],
    ) -> Result<(), StorageError> {
        let out_dir = self.output_dir();
        fs::create_dir_all(&out_dir)?;
        let full_path = out_dir.join(&item.file_name);
        fs::write(&full_path, audio_bytes)?;
        item.file_path = full_path.to_string_lossy().to_string();
        item.size_bytes = audio_bytes.len();

        let mode_str = match item.mode {
            SpeakerMode::Single => "single",
            SpeakerMode::Multi => "multi",
        };
        let sql = format!(
            "INSERT OR REPLACE INTO history (id, title, model, mode, voice_label, language_code, style_instructions, text_preview, file_name, file_path, mime_type, size_bytes, duration_secs, created_at) VALUES ({id}, {title}, {model}, {mode}, {voice}, {lang}, {style}, {preview}, {fname}, {fpath}, {mime}, {size}, {dur}, {ts});",
            id = sql_quote(&item.id.to_string()),
            title = sql_quote(&item.title),
            model = sql_quote(&item.model),
            mode = sql_quote(mode_str),
            voice = sql_quote(&item.voice_label),
            lang = sql_quote(&item.language_code),
            style = sql_quote(&item.style_instructions),
            preview = sql_quote(&item.text_preview),
            fname = sql_quote(&item.file_name),
            fpath = sql_quote(&item.file_path),
            mime = sql_quote(&item.mime_type),
            size = item.size_bytes,
            dur = item.duration_secs,
            ts = sql_quote(&item.created_at.to_rfc3339()),
        );
        self.exec_sql(&sql)
    }

    pub fn find_history(&self, id: Uuid) -> Result<Option<HistoryItem>, StorageError> {
        Ok(self.list_history()?.into_iter().find(|i| i.id == id))
    }

    pub fn delete_history(&self, id: Uuid) -> Result<bool, StorageError> {
        let Some(item) = self.find_history(id)? else {
            return Ok(false);
        };
        let path = PathBuf::from(&item.file_path);
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        let sql = format!("DELETE FROM history WHERE id = {};", sql_quote(&id.to_string()));
        self.exec_sql(&sql)?;
        Ok(true)
    }
}

pub fn sanitize_filename_slug(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch.is_whitespace() || ch == '-' || ch == '_')
            && !out.ends_with('_')
            && !out.is_empty()
        {
            out.push('_');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "voice_over".to_string()
    } else {
        trimmed
    }
}
