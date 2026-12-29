//! SQLite + FTS5 persistent storage layer.

use crate::models::{CategoryItem, ClipItem, ClipKind, ClipQuery, MigrationReport, NewClipInput};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_LIST_LIMIT: i64 = 200;
const MAX_LIST_LIMIT: i64 = 10_000;
const META_MIGRATION_REPORT: &str = "ms_migration_report";
const META_CATEGORIES_SEEDED: &str = "categories_seeded_v1";

const CLIP_SELECT_COLS: &str = "c.id, c.kind, c.content_text, c.preview_text, c.pin_label, \
    c.category, c.source_app, c.source_title, c.sha256_hash, c.is_pinned, c.pin_order, \
    c.image_width, c.image_height, c.image_bytes_len, c.thumb_data_url, c.hit_count, \
    c.created_at, c.updated_at";

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS clips (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    content_text TEXT NOT NULL,
    preview_text TEXT NOT NULL,
    pin_label TEXT,
    category TEXT NOT NULL,
    source_app TEXT,
    source_title TEXT,
    sha256_hash TEXT NOT NULL UNIQUE,
    is_pinned INTEGER NOT NULL DEFAULT 0,
    pin_order INTEGER NOT NULL DEFAULT 0,
    image_bytes BLOB,
    image_width INTEGER,
    image_height INTEGER,
    image_bytes_len INTEGER,
    thumb_data_url TEXT,
    hit_count INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_clips_updated_at
    ON clips(updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_clips_pinned
    ON clips(is_pinned, pin_order ASC, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_clips_category
    ON clips(category);

CREATE INDEX IF NOT EXISTS idx_clips_kind
    ON clips(kind);

CREATE VIRTUAL TABLE IF NOT EXISTS clips_fts USING fts5(
    content_text,
    preview_text,
    pin_label,
    source_app,
    source_title,
    category,
    content='clips',
    content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER IF NOT EXISTS clips_ai AFTER INSERT ON clips BEGIN
    INSERT INTO clips_fts(rowid, content_text, preview_text, pin_label, source_app, source_title, category)
    VALUES (
        new.id,
        new.content_text,
        new.preview_text,
        COALESCE(new.pin_label, ''),
        COALESCE(new.source_app, ''),
        COALESCE(new.source_title, ''),
        new.category
    );
END;

CREATE TRIGGER IF NOT EXISTS clips_ad AFTER DELETE ON clips BEGIN
    INSERT INTO clips_fts(clips_fts, rowid, content_text, preview_text, pin_label, source_app, source_title, category)
    VALUES (
        'delete',
        old.id,
        old.content_text,
        old.preview_text,
        COALESCE(old.pin_label, ''),
        COALESCE(old.source_app, ''),
        COALESCE(old.source_title, ''),
        old.category
    );
END;

CREATE TRIGGER IF NOT EXISTS clips_au
AFTER UPDATE OF content_text, preview_text, pin_label, source_app, source_title, category ON clips
BEGIN
    INSERT INTO clips_fts(clips_fts, rowid, content_text, preview_text, pin_label, source_app, source_title, category)
    VALUES (
        'delete',
        old.id,
        old.content_text,
        old.preview_text,
        COALESCE(old.pin_label, ''),
        COALESCE(old.source_app, ''),
        COALESCE(old.source_title, ''),
        old.category
    );
    INSERT INTO clips_fts(rowid, content_text, preview_text, pin_label, source_app, source_title, category)
    VALUES (
        new.id,
        new.content_text,
        new.preview_text,
        COALESCE(new.pin_label, ''),
        COALESCE(new.source_app, ''),
        COALESCE(new.source_title, ''),
        new.category
    );
END;

CREATE TABLE IF NOT EXISTS categories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    is_builtin INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS app_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// Thread-safe handle to the SQLite + FTS5 clipboard store.
#[derive(Clone)]
pub struct Storage {
    conn: Arc<Mutex<Connection>>,
}

impl Storage {
    /// Opens (or creates) the SQLite database at `db_path`, applies WAL & tuned pragmas,
    /// creates the schema and FTS5 triggers, and seeds built-in categories.
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "Failed to create database directory '{}': {e}",
                        parent.display()
                    )
                })?;
            }
        }

        let conn = Connection::open(db_path)
            .map_err(|e| format!("Failed to open database '{}': {e}", db_path.display()))?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA temp_store = MEMORY;",
        )
        .map_err(|e| format!("Failed to configure SQLite pragmas: {e}"))?;

        conn.execute_batch(SCHEMA_SQL)
            .map_err(|e| format!("Failed to initialize database schema: {e}"))?;

        // Always guarantee root 'all' category exists, and seed other built-ins ONLY ONCE
        // so deleted built-in categories stay deleted across restarts.
        conn.execute(
            "INSERT OR IGNORE INTO categories (name, slug, is_builtin, sort_order) VALUES ('All', 'all', 1, 0)",
            [],
        )
        .map_err(|e| format!("Failed to ensure root category: {e}"))?;

        let seeded: Option<String> = conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1",
                params![META_CATEGORIES_SEEDED],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to check categories seed flag: {e}"))?;

        if seeded.is_none() {
            seed_default_categories_conn(&conn)?;
            conn.execute(
                "INSERT OR REPLACE INTO app_meta (key, value) VALUES (?1, '1')",
                params![META_CATEGORIES_SEEDED],
            )
            .map_err(|e| format!("Failed to persist categories seed flag: {e}"))?;
        }

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, String> {
        self.conn
            .lock()
            .map_err(|e| format!("Storage mutex poisoned: {e}"))
    }

    /// Inserts a new clip or bumps an existing clip matching `sha256_hash`.
    /// Preserves `is_pinned`, `pin_order`, `pin_label`, `category`, and `created_at` on dedupe.
    pub fn insert_or_bump(&self, input: NewClipInput) -> Result<ClipItem, String> {
        let conn = self.lock()?;
        let now = now_ms();

        let source_app = non_empty_owned(input.source_app);
        let source_title = non_empty_owned(input.source_title);
        let thumb_data_url = non_empty_owned(input.thumb_data_url);
        let image_bytes_len = input
            .image_bytes_len
            .or_else(|| input.image_bytes.as_ref().map(|b| b.len() as u64));
        let category = normalize_input_category(input.category.as_deref(), input.kind);

        let image_width_i64 = input.image_width.map(i64::from);
        let image_height_i64 = input.image_height.map(i64::from);
        let image_bytes_len_i64 = image_bytes_len.and_then(|v| i64::try_from(v).ok());

        let existing_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM clips WHERE sha256_hash = ?1",
                params![input.sha256_hash],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to check duplicate clip: {e}"))?;

        let clip_id = if let Some(id) = existing_id {
            conn.execute(
                "UPDATE clips
                 SET updated_at = ?1,
                     hit_count = hit_count + 1,
                     source_app = COALESCE(NULLIF(source_app, ''), ?2),
                     source_title = COALESCE(NULLIF(source_title, ''), ?3),
                     image_bytes = COALESCE(image_bytes, ?4),
                     image_width = COALESCE(image_width, ?5),
                     image_height = COALESCE(image_height, ?6),
                     image_bytes_len = COALESCE(image_bytes_len, ?7),
                     thumb_data_url = COALESCE(NULLIF(thumb_data_url, ''), ?8)
                 WHERE id = ?9",
                params![
                    now,
                    source_app,
                    source_title,
                    input.image_bytes,
                    image_width_i64,
                    image_height_i64,
                    image_bytes_len_i64,
                    thumb_data_url,
                    id
                ],
            )
            .map_err(|e| format!("Failed to bump existing clip: {e}"))?;
            id
        } else {
            conn.execute(
                "INSERT INTO clips (
                    kind, content_text, preview_text, pin_label, category,
                    source_app, source_title, sha256_hash, is_pinned, pin_order,
                    image_bytes, image_width, image_height, image_bytes_len,
                    thumb_data_url, hit_count, created_at, updated_at
                 ) VALUES (
                    ?1, ?2, ?3, NULL, ?4,
                    ?5, ?6, ?7, 0, 0,
                    ?8, ?9, ?10, ?11,
                    ?12, 1, ?13, ?13
                 )",
                params![
                    input.kind.as_str(),
                    input.content_text,
                    input.preview_text,
                    category,
                    source_app,
                    source_title,
                    input.sha256_hash,
                    input.image_bytes,
                    image_width_i64,
                    image_height_i64,
                    image_bytes_len_i64,
                    thumb_data_url,
                    now
                ],
            )
            .map_err(|e| format!("Failed to insert clip: {e}"))?;
            conn.last_insert_rowid()
        };

        get_clip_conn(&conn, clip_id)?
            .ok_or_else(|| format!("Inserted clip {clip_id} could not be reloaded"))
    }

    /// Transactionally inserts migrated clips, skipping duplicate `sha256_hash` entries
    /// and preserving input order via monotonically increasing timestamps.
    pub fn insert_many_migration(&self, items: Vec<NewClipInput>) -> Result<usize, String> {
        if items.is_empty() {
            return Ok(0);
        }

        let mut conn = self.lock()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to start migration transaction: {e}"))?;

        let base_ts = now_ms().saturating_sub(items.len() as i64);
        let mut inserted: usize = 0;

        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT OR IGNORE INTO clips (
                        kind, content_text, preview_text, pin_label, category,
                        source_app, source_title, sha256_hash, is_pinned, pin_order,
                        image_bytes, image_width, image_height, image_bytes_len,
                        thumb_data_url, hit_count, created_at, updated_at
                     ) VALUES (
                        ?1, ?2, ?3, NULL, ?4,
                        ?5, ?6, ?7, 0, 0,
                        ?8, ?9, ?10, ?11,
                        ?12, 1, ?13, ?13
                     )",
                )
                .map_err(|e| format!("Failed to prepare migration insert: {e}"))?;

            for (idx, input) in items.into_iter().enumerate() {
                let ts = base_ts.saturating_add(idx as i64);
                let source_app = non_empty_owned(input.source_app);
                let source_title = non_empty_owned(input.source_title);
                let thumb_data_url = non_empty_owned(input.thumb_data_url);
                let image_bytes_len = input
                    .image_bytes_len
                    .or_else(|| input.image_bytes.as_ref().map(|b| b.len() as u64));
                let category = normalize_input_category(input.category.as_deref(), input.kind);

                let changed = stmt
                    .execute(params![
                        input.kind.as_str(),
                        input.content_text,
                        input.preview_text,
                        category,
                        source_app,
                        source_title,
                        input.sha256_hash,
                        input.image_bytes,
                        input.image_width.map(i64::from),
                        input.image_height.map(i64::from),
                        image_bytes_len.and_then(|v| i64::try_from(v).ok()),
                        thumb_data_url,
                        ts
                    ])
                    .map_err(|e| format!("Failed to insert migrated clip: {e}"))?;
                inserted += changed;
            }
        }

        tx.commit()
            .map_err(|e| format!("Failed to commit migration transaction: {e}"))?;

        Ok(inserted)
    }

    /// Queries clips with optional FTS5 full-text search and category filtering.
    pub fn list_clips(&self, query: &ClipQuery) -> Result<Vec<ClipItem>, String> {
        let conn = self.lock()?;
        let limit = query
            .limit
            .unwrap_or(DEFAULT_LIST_LIMIT)
            .clamp(0, MAX_LIST_LIMIT);
        let offset = query.offset.unwrap_or(0).max(0);

        let raw_search = query.search.as_deref().map(str::trim).unwrap_or("");
        let mut from_clause = String::from("FROM clips c");
        let mut conditions: Vec<String> = Vec::new();
        let mut params_vec: Vec<Value> = Vec::new();

        if !raw_search.is_empty() {
            if let Some(fts_query) = build_fts_query(raw_search) {
                from_clause.push_str(" JOIN clips_fts ON clips_fts.rowid = c.id");
                params_vec.push(Value::Text(fts_query));
                conditions.push(format!("clips_fts MATCH ?{}", params_vec.len()));
            } else {
                // Pure-punctuation search (e.g. "=>", "::", "&&"): fall back to escaped LIKE.
                let pattern = format!("%{}%", escape_like(raw_search));
                params_vec.push(Value::Text(pattern));
                let idx = params_vec.len();
                conditions.push(format!(
                    "(c.content_text LIKE ?{idx} ESCAPE '\\' \
                      OR c.preview_text LIKE ?{idx} ESCAPE '\\' \
                      OR COALESCE(c.pin_label, '') LIKE ?{idx} ESCAPE '\\' \
                      OR COALESCE(c.source_app, '') LIKE ?{idx} ESCAPE '\\' \
                      OR COALESCE(c.source_title, '') LIKE ?{idx} ESCAPE '\\' \
                      OR c.category LIKE ?{idx} ESCAPE '\\')"
                ));
            }
        }

        if let Some(cat_cond) = build_category_filter(query.category.as_deref(), &mut params_vec) {
            conditions.push(cat_cond);
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        params_vec.push(Value::Integer(limit));
        let limit_idx = params_vec.len();
        params_vec.push(Value::Integer(offset));
        let offset_idx = params_vec.len();

        let cat_norm = query
            .category
            .as_deref()
            .map(|c| c.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let order_clause = if cat_norm == "pinned" {
            "ORDER BY c.pin_order ASC, c.updated_at DESC, c.id DESC"
        } else {
            "ORDER BY c.is_pinned ASC, CASE WHEN c.is_pinned = 1 THEN c.pin_order ELSE 0 END ASC, c.updated_at DESC, c.id DESC"
        };

        let sql = format!(
            "SELECT {CLIP_SELECT_COLS} {from_clause} {where_clause} \
             {order_clause} \
             LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
        );

        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| format!("Failed to prepare clip query: {e}"))?;
        let rows = stmt
            .query_map(params_from_iter(params_vec), map_clip_row)
            .map_err(|e| format!("Failed to query clips: {e}"))?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|e| format!("Failed to decode clip row: {e}"))?);
        }
        Ok(items)
    }

    /// Returns ALL pinned clips (no limit) ordered by `pin_order ASC, updated_at DESC`.
    pub fn list_pinned(&self) -> Result<Vec<ClipItem>, String> {
        let conn = self.lock()?;
        let sql = format!(
            "SELECT {CLIP_SELECT_COLS} FROM clips c \
             WHERE c.is_pinned = 1 \
             ORDER BY c.pin_order ASC, c.updated_at DESC, c.id DESC"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| format!("Failed to prepare pinned query: {e}"))?;
        let rows = stmt
            .query_map([], map_clip_row)
            .map_err(|e| format!("Failed to query pinned clips: {e}"))?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|e| format!("Failed to decode pinned clip row: {e}"))?);
        }
        Ok(items)
    }

    /// Persists a custom drag-and-drop ordering for pinned clips (`pin_order = 1..=N`).
    pub fn reorder_pinned(&self, ordered_ids: &[i64]) -> Result<(), String> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to start reorder transaction: {e}"))?;
        let mut next_order: i64 = 1;
        {
            let mut stmt = tx
                .prepare("UPDATE clips SET pin_order = ?1 WHERE id = ?2 AND is_pinned = 1")
                .map_err(|e| format!("Failed to prepare reorder statement: {e}"))?;
            for id in ordered_ids {
                let changed = stmt
                    .execute(params![next_order, id])
                    .map_err(|e| format!("Failed to update pin_order for clip {id}: {e}"))?;
                if changed > 0 {
                    next_order += 1;
                }
            }
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit pin reorder: {e}"))?;
        Ok(())
    }

    pub fn get_clip(&self, id: i64) -> Result<Option<ClipItem>, String> {
        let conn = self.lock()?;
        get_clip_conn(&conn, id)
    }

    #[allow(clippy::type_complexity)]
    pub fn get_clip_image_bytes(
        &self,
        id: i64,
    ) -> Result<Option<(Vec<u8>, Option<u32>, Option<u32>)>, String> {
        let conn = self.lock()?;
        let row: Option<(Option<Vec<u8>>, Option<i64>, Option<i64>)> = conn
            .query_row(
                "SELECT image_bytes, image_width, image_height FROM clips WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| format!("Failed to load image bytes for clip {id}: {e}"))?;

        Ok(row.and_then(|(bytes_opt, w, h)| {
            bytes_opt.map(|bytes| {
                let width = w.and_then(|v| u32::try_from(v).ok());
                let height = h.and_then(|v| u32::try_from(v).ok());
                (bytes, width, height)
            })
        }))
    }

    pub fn get_clip_full_image_data_url(&self, id: i64) -> Result<Option<String>, String> {
        let Some((bytes, _, _)) = self.get_clip_image_bytes(id)? else {
            return Ok(None);
        };
        if bytes.is_empty() {
            return Ok(None);
        }
        let encoded = BASE64_STANDARD.encode(&bytes);
        Ok(Some(format!("data:image/png;base64,{encoded}")))
    }

    /// Toggles pin state for `id`. When pinning, assigns `MAX(pin_order) + 1`.
    /// When unpinning, clears `is_pinned = 0` and resets `pin_order = 0`.
    pub fn toggle_pin(&self, id: i64, pin_label: Option<String>) -> Result<ClipItem, String> {
        let conn = self.lock()?;
        let current: Option<(i64, Option<String>)> = conn
            .query_row(
                "SELECT is_pinned, pin_label FROM clips WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("Failed to load pin state for clip {id}: {e}"))?;

        let Some((is_pinned, existing_label)) = current else {
            return Err(format!("Clip {id} not found"));
        };

        if is_pinned == 0 {
            let next_order: i64 = conn
                .query_row(
                    "SELECT COALESCE(MAX(pin_order), 0) + 1 FROM clips WHERE is_pinned = 1",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| format!("Failed to compute next pin order: {e}"))?;

            let label = match pin_label {
                Some(raw) => non_empty_owned(Some(raw)),
                None => existing_label,
            };

            conn.execute(
                "UPDATE clips SET is_pinned = 1, pin_order = ?1, pin_label = ?2 WHERE id = ?3",
                params![next_order, label, id],
            )
            .map_err(|e| format!("Failed to pin clip {id}: {e}"))?;
        } else {
            conn.execute(
                "UPDATE clips SET is_pinned = 0, pin_order = 0 WHERE id = ?1",
                params![id],
            )
            .map_err(|e| format!("Failed to unpin clip {id}: {e}"))?;
        }

        get_clip_conn(&conn, id)?.ok_or_else(|| format!("Clip {id} not found after toggle_pin"))
    }

    pub fn update_pin_label(&self, id: i64, pin_label: Option<String>) -> Result<ClipItem, String> {
        let conn = self.lock()?;
        let label = non_empty_owned(pin_label);
        let changed = conn
            .execute(
                "UPDATE clips SET pin_label = ?1 WHERE id = ?2",
                params![label, id],
            )
            .map_err(|e| format!("Failed to update pin label for clip {id}: {e}"))?;
        if changed == 0 {
            return Err(format!("Clip {id} not found"));
        }
        get_clip_conn(&conn, id)?
            .ok_or_else(|| format!("Clip {id} not found after update_pin_label"))
    }

    pub fn set_clip_category(&self, id: i64, category: &str) -> Result<ClipItem, String> {
        let conn = self.lock()?;
        let cleaned = category.trim().to_ascii_lowercase();
        if cleaned.is_empty() {
            return Err("Category cannot be empty".to_string());
        }
        let changed = conn
            .execute(
                "UPDATE clips SET category = ?1 WHERE id = ?2",
                params![cleaned, id],
            )
            .map_err(|e| format!("Failed to update category for clip {id}: {e}"))?;
        if changed == 0 {
            return Err(format!("Clip {id} not found"));
        }
        get_clip_conn(&conn, id)?
            .ok_or_else(|| format!("Clip {id} not found after set_clip_category"))
    }

    pub fn delete_clip(&self, id: i64) -> Result<(), String> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM clips WHERE id = ?1", params![id])
            .map_err(|e| format!("Failed to delete clip {id}: {e}"))?;
        Ok(())
    }

    /// Deletes all unpinned clips and returns the number of removed rows.
    pub fn delete_unpinned(&self) -> Result<i64, String> {
        let conn = self.lock()?;
        let deleted = conn
            .execute("DELETE FROM clips WHERE is_pinned = 0", [])
            .map_err(|e| format!("Failed to delete unpinned clips: {e}"))?;
        if deleted > 0 {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        }
        Ok(deleted as i64)
    }

    /// Deletes ALL clips including pinned clips and returns the number of removed rows.
    pub fn delete_all(&self) -> Result<i64, String> {
        let conn = self.lock()?;
        let deleted = conn
            .execute("DELETE FROM clips", [])
            .map_err(|e| format!("Failed to delete all clips: {e}"))?;
        if deleted > 0 {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
        }
        Ok(deleted as i64)
    }

    pub fn total_count(&self) -> Result<i64, String> {
        let conn = self.lock()?;
        conn.query_row("SELECT COUNT(*) FROM clips", [], |r| r.get(0))
            .map_err(|e| format!("Failed to count clips: {e}"))
    }

    /// Lists all categories ordered by `sort_order ASC, id ASC` with live clip counts.
    pub fn list_categories(&self) -> Result<Vec<CategoryItem>, String> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, slug, is_builtin, sort_order \
                 FROM categories \
                 ORDER BY sort_order ASC, id ASC",
            )
            .map_err(|e| format!("Failed to prepare categories query: {e}"))?;

        let raw_cats: Vec<(i64, String, String, bool, i64)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, i64>(3)? != 0,
                    r.get(4)?,
                ))
            })
            .map_err(|e| format!("Failed to query categories: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Failed to decode category row: {e}"))?;
        drop(stmt);

        let mut categories = Vec::with_capacity(raw_cats.len());
        for (id, name, slug, is_builtin, sort_order) in raw_cats {
            let clip_count = count_clips_for_category(&conn, &slug)?;
            categories.push(CategoryItem {
                id,
                name,
                slug,
                is_builtin,
                sort_order,
                clip_count,
            });
        }

        Ok(categories)
    }

    /// Creates a custom category, rejecting empty names or duplicate slugs.
    pub fn create_category(&self, name: &str) -> Result<CategoryItem, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Category name cannot be empty".to_string());
        }

        let slug = slugify_category(trimmed);
        if slug.is_empty() {
            return Err("Category name must contain at least one letter or digit".to_string());
        }

        let conn = self.lock()?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT id FROM categories WHERE slug = ?1",
                params![slug],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to check duplicate category: {e}"))?;

        if exists.is_some() {
            return Err(format!("Category '{trimmed}' already exists"));
        }

        let sort_order: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 5) + 1 FROM categories",
                [],
                |r| r.get(0),
            )
            .map_err(|e| format!("Failed to compute category sort order: {e}"))?;

        conn.execute(
            "INSERT INTO categories (name, slug, is_builtin, sort_order) VALUES (?1, ?2, 0, ?3)",
            params![trimmed, slug, sort_order],
        )
        .map_err(|e| format!("Failed to create category '{trimmed}': {e}"))?;

        let id = conn.last_insert_rowid();
        let clip_count = count_clips_for_category(&conn, &slug)?;

        Ok(CategoryItem {
            id,
            name: trimmed.to_string(),
            slug,
            is_builtin: false,
            sort_order,
            clip_count,
        })
    }

    /// Deletes any category (prebuilt or custom) except the permanent root `'all'` category.
    /// Affected clips are reassigned cleanly so no clip data is ever lost.
    pub fn delete_category(&self, slug: &str) -> Result<(), String> {
        let cleaned = slug.trim().to_ascii_lowercase();
        if cleaned.is_empty() {
            return Err("Category slug cannot be empty".to_string());
        }
        if cleaned == "all" {
            return Err("Cannot delete the 'All' category".to_string());
        }

        let mut conn = self.lock()?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT id FROM categories WHERE slug = ?1",
                params![cleaned],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to look up category '{cleaned}': {e}"))?;

        if exists.is_none() {
            return Err(format!("Category '{cleaned}' not found"));
        }

        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to start category delete transaction: {e}"))?;

        // Reassign clips whose category matches the deleted slug (fallback to 'all' if kind's default was deleted)
        tx.execute(
            "UPDATE clips
             SET category = CASE
                 WHEN kind = 'link' AND ?1 != 'links' THEN 'links'
                 WHEN kind = 'code' AND ?1 != 'code' THEN 'code'
                 WHEN kind = 'image' AND ?1 != 'images' THEN 'images'
                 WHEN ?1 != 'text' THEN 'text'
                 ELSE 'all'
             END
             WHERE category = ?1",
            params![cleaned],
        )
        .map_err(|e| format!("Failed to reset clips from category '{cleaned}': {e}"))?;

        tx.execute("DELETE FROM categories WHERE slug = ?1", params![cleaned])
            .map_err(|e| format!("Failed to delete category '{cleaned}': {e}"))?;

        tx.commit()
            .map_err(|e| format!("Failed to commit category deletion: {e}"))?;
        Ok(())
    }

    /// Restores any deleted built-in categories (`All`, `Pinned`, `Text`, `Links`, `Code`, `Images`).
    pub fn restore_default_categories(&self) -> Result<Vec<CategoryItem>, String> {
        {
            let conn = self.lock()?;
            seed_default_categories_conn(&conn)?;
        }
        self.list_categories()
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT value FROM app_meta WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("Failed to read app_meta '{key}': {e}"))
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| format!("Failed to write app_meta '{key}': {e}"))?;
        Ok(())
    }

    pub fn save_migration_report(&self, report: &MigrationReport) -> Result<(), String> {
        let json = serde_json::to_string(report)
            .map_err(|e| format!("Failed to serialize migration report: {e}"))?;
        self.set_meta(META_MIGRATION_REPORT, &json)
    }

    pub fn load_migration_report(&self) -> Result<Option<MigrationReport>, String> {
        let Some(raw) = self.get_meta(META_MIGRATION_REPORT)? else {
            return Ok(None);
        };
        let report = serde_json::from_str::<MigrationReport>(&raw)
            .map_err(|e| format!("Failed to parse stored migration report: {e}"))?;
        Ok(Some(report))
    }

    /// Prunes the oldest unpinned clips so at most `max_unpinned` remain.
    /// Pinned clips are NEVER pruned.
    pub fn prune_unpinned(&self, max_unpinned: usize) -> Result<usize, String> {
        let conn = self.lock()?;
        let keep = i64::try_from(max_unpinned).unwrap_or(i64::MAX);
        let unpinned_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM clips WHERE is_pinned = 0", [], |r| {
                r.get(0)
            })
            .map_err(|e| format!("Failed to count unpinned clips: {e}"))?;

        if unpinned_count <= keep {
            return Ok(0);
        }

        let deleted = conn
            .execute(
                "DELETE FROM clips
                 WHERE id IN (
                     SELECT id FROM clips
                     WHERE is_pinned = 0
                     ORDER BY updated_at DESC, id DESC
                     LIMIT -1 OFFSET ?1
                 )",
                params![keep],
            )
            .map_err(|e| format!("Failed to prune unpinned clips: {e}"))?;

        Ok(deleted)
    }
}

fn seed_default_categories_conn(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "INSERT OR IGNORE INTO categories (name, slug, is_builtin, sort_order) VALUES
            ('All', 'all', 1, 0),
            ('Pinned', 'pinned', 1, 1),
            ('Text', 'text', 1, 2),
            ('Links', 'links', 1, 3),
            ('Code', 'code', 1, 4),
            ('Images', 'images', 1, 5);",
    )
    .map_err(|e| format!("Failed to seed default categories: {e}"))
}

pub fn default_category_for_kind(kind: ClipKind) -> &'static str {
    match kind {
        ClipKind::Text => "text",
        ClipKind::Link => "links",
        ClipKind::Code => "code",
        ClipKind::Image => "images",
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn non_empty_owned(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn normalize_input_category(category: Option<&str>, kind: ClipKind) -> String {
    category
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| default_category_for_kind(kind).to_string())
}

fn slugify_category(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;

    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }

    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

fn build_fts_query(raw: &str) -> Option<String> {
    let mut terms = Vec::new();
    for token in raw.split_whitespace() {
        let cleaned = token.replace('\0', "");
        if cleaned.is_empty() {
            continue;
        }
        // Only emit tokens containing at least one word character so FTS5's
        // unicode61 tokenizer doesn't treat pure punctuation as empty matches.
        if !cleaned.chars().any(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let escaped = cleaned.replace('"', "\"\"");
        terms.push(format!("\"{escaped}\"*"));
    }

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn build_category_filter(category: Option<&str>, params_vec: &mut Vec<Value>) -> Option<String> {
    let slug = category?.trim().to_ascii_lowercase();
    if slug.is_empty() || slug == "all" {
        return None;
    }

    match slug.as_str() {
        "pinned" => Some("c.is_pinned = 1".to_string()),
        "text" => Some("(c.category = 'text' OR c.kind = 'text')".to_string()),
        "links" => Some("(c.category = 'links' OR c.kind = 'link')".to_string()),
        "code" => Some("(c.category = 'code' OR c.kind = 'code')".to_string()),
        "images" => Some("(c.category = 'images' OR c.kind = 'image')".to_string()),
        _ => {
            params_vec.push(Value::Text(slug));
            Some(format!("c.category = ?{}", params_vec.len()))
        }
    }
}

fn count_clips_for_category(conn: &Connection, slug: &str) -> Result<i64, String> {
    let count: i64 = match slug {
        "all" => conn.query_row("SELECT COUNT(*) FROM clips", [], |r| r.get(0)),
        "pinned" => conn.query_row("SELECT COUNT(*) FROM clips WHERE is_pinned = 1", [], |r| {
            r.get(0)
        }),
        "text" => conn.query_row(
            "SELECT COUNT(*) FROM clips WHERE category = 'text' OR kind = 'text'",
            [],
            |r| r.get(0),
        ),
        "links" => conn.query_row(
            "SELECT COUNT(*) FROM clips WHERE category = 'links' OR kind = 'link'",
            [],
            |r| r.get(0),
        ),
        "code" => conn.query_row(
            "SELECT COUNT(*) FROM clips WHERE category = 'code' OR kind = 'code'",
            [],
            |r| r.get(0),
        ),
        "images" => conn.query_row(
            "SELECT COUNT(*) FROM clips WHERE category = 'images' OR kind = 'image'",
            [],
            |r| r.get(0),
        ),
        other => conn.query_row(
            "SELECT COUNT(*) FROM clips WHERE category = ?1",
            params![other],
            |r| r.get(0),
        ),
    }
    .map_err(|e| format!("Failed to count clips for category '{slug}': {e}"))?;

    Ok(count)
}

fn get_clip_conn(conn: &Connection, id: i64) -> Result<Option<ClipItem>, String> {
    let sql = format!("SELECT {CLIP_SELECT_COLS} FROM clips c WHERE c.id = ?1");
    conn.query_row(&sql, params![id], map_clip_row)
        .optional()
        .map_err(|e| format!("Failed to load clip {id}: {e}"))
}

fn map_clip_row(row: &Row<'_>) -> rusqlite::Result<ClipItem> {
    let kind_str: String = row.get(1)?;
    let image_width: Option<i64> = row.get(11)?;
    let image_height: Option<i64> = row.get(12)?;
    let image_bytes_len: Option<i64> = row.get(13)?;

    Ok(ClipItem {
        id: row.get(0)?,
        kind: ClipKind::from_str_lossy(&kind_str),
        content_text: row.get(2)?,
        preview_text: row.get(3)?,
        pin_label: row.get(4)?,
        category: row.get(5)?,
        source_app: row.get(6)?,
        source_title: row.get(7)?,
        sha256_hash: row.get(8)?,
        is_pinned: row.get::<_, i64>(9)? != 0,
        pin_order: row.get(10)?,
        image_width: image_width.and_then(|v| u32::try_from(v).ok()),
        image_height: image_height.and_then(|v| u32::try_from(v).ok()),
        image_bytes_len: image_bytes_len.and_then(|v| u64::try_from(v).ok()),
        thumb_data_url: row.get(14)?,
        hit_count: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDb {
        dir: PathBuf,
        db_path: PathBuf,
    }

    impl TempDb {
        fn new(name: &str) -> Self {
            let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "clipboard_for_windows_test_{name}_{}_{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp test dir");
            let db_path = dir.join("clipboard.db");
            Self { dir, db_path }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn text_clip(text: &str, hash: &str) -> NewClipInput {
        NewClipInput {
            kind: ClipKind::Text,
            content_text: text.to_string(),
            preview_text: text.to_string(),
            category: None,
            source_app: None,
            source_title: None,
            sha256_hash: hash.to_string(),
            image_bytes: None,
            image_width: None,
            image_height: None,
            image_bytes_len: None,
            thumb_data_url: None,
        }
    }

    #[test]
    fn opens_with_wal_fts5_and_seeded_categories() {
        let tmp = TempDb::new("schema");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        {
            let conn = storage.lock().expect("lock");
            let mode: String = conn
                .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
                .expect("journal_mode");
            assert_eq!(mode.to_ascii_lowercase(), "wal");

            let fts_exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'clips_fts'",
                    [],
                    |r| r.get(0),
                )
                .expect("fts table check");
            assert_eq!(fts_exists, 1);
        }

        let cats = storage.list_categories().expect("list categories");
        let slugs: Vec<&str> = cats.iter().map(|c| c.slug.as_str()).collect();
        assert_eq!(
            slugs,
            vec!["all", "pinned", "text", "links", "code", "images"]
        );
        assert!(cats.iter().all(|c| c.is_builtin && c.clip_count == 0));
    }

    #[test]
    fn dedupes_bumps_and_fills_missing_metadata() {
        let tmp = TempDb::new("dedupe");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        let first = storage
            .insert_or_bump(text_clip("hello world", "hash-1"))
            .expect("insert first");
        assert_eq!(first.hit_count, 1);
        assert_eq!(first.category, "text");
        assert!(first.source_app.is_none());

        let pinned = storage
            .toggle_pin(first.id, Some("Greeting".to_string()))
            .expect("pin");
        assert!(pinned.is_pinned);
        assert_eq!(pinned.pin_label.as_deref(), Some("Greeting"));

        let mut dup = text_clip("hello world", "hash-1");
        dup.source_app = Some("Notepad.exe".to_string());
        dup.source_title = Some("notes.txt".to_string());
        let bumped = storage.insert_or_bump(dup).expect("bump");

        assert_eq!(bumped.id, first.id);
        assert_eq!(bumped.hit_count, 2);
        assert!(bumped.is_pinned);
        assert_eq!(bumped.pin_label.as_deref(), Some("Greeting"));
        assert_eq!(bumped.source_app.as_deref(), Some("Notepad.exe"));
        assert_eq!(bumped.source_title.as_deref(), Some("notes.txt"));
        assert_eq!(storage.total_count().expect("count"), 1);
    }

    #[test]
    fn supports_unlimited_pins_in_pin_order() {
        let tmp = TempDb::new("pins");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        let mut ids = Vec::new();
        for i in 0..25 {
            let clip = storage
                .insert_or_bump(text_clip(&format!("pin item {i}"), &format!("p-{i}")))
                .expect("insert");
            let pinned = storage
                .toggle_pin(clip.id, Some(format!("Pin {i}")))
                .expect("pin");
            assert!(pinned.is_pinned);
            assert_eq!(pinned.pin_order, i + 1);
            ids.push(clip.id);
        }

        let pinned_list = storage.list_pinned().expect("list pinned");
        assert_eq!(pinned_list.len(), 25);
        assert_eq!(pinned_list[0].id, ids[0]);
        assert_eq!(pinned_list[24].id, ids[24]);

        let unpinned = storage.toggle_pin(ids[0], None).expect("unpin");
        assert!(!unpinned.is_pinned);
        assert_eq!(storage.list_pinned().expect("list pinned").len(), 24);
    }

    #[test]
    fn fts_search_handles_punctuation_urls_and_quotes() {
        let tmp = TempDb::new("fts");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        let mut link = text_clip("https://example.com/docs?v=1&ref=win", "h-link");
        link.kind = ClipKind::Link;
        link.source_app = Some("msedge.exe".to_string());
        storage.insert_or_bump(link).expect("insert link");

        let mut code = text_clip(
            r#"let msg = "hello \"world\""; std::sync::Mutex::new(1);"#,
            "h-code",
        );
        code.kind = ClipKind::Code;
        storage.insert_or_bump(code).expect("insert code");

        let url_hits = storage
            .list_clips(&ClipQuery {
                search: Some("https://example.com/docs?v=1&ref=win".to_string()),
                ..ClipQuery::default()
            })
            .expect("url search");
        assert_eq!(url_hits.len(), 1);
        assert_eq!(url_hits[0].kind, ClipKind::Link);

        let quote_hits = storage
            .list_clips(&ClipQuery {
                search: Some(r#""hello" Mutex::new(1)"#.to_string()),
                ..ClipQuery::default()
            })
            .expect("quote search");
        assert_eq!(quote_hits.len(), 1);
        assert_eq!(quote_hits[0].kind, ClipKind::Code);

        // Pure punctuation query should not error.
        let punct_hits = storage
            .list_clips(&ClipQuery {
                search: Some("::".to_string()),
                ..ClipQuery::default()
            })
            .expect("punct search");
        assert_eq!(punct_hits.len(), 1);
    }

    #[test]
    fn custom_categories_crud_and_clip_reset() {
        let tmp = TempDb::new("categories");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        let cat = storage.create_category("Work Snippets!").expect("create");
        assert_eq!(cat.slug, "work-snippets");
        assert!(!cat.is_builtin);
        assert!(storage.create_category("Work Snippets").is_err());
        assert!(storage.create_category("   ").is_err());
        assert!(storage.delete_category("all").is_err());
        // Built-in categories other than 'all' CAN now be deleted and stay deleted across reopens
        storage
            .delete_category("pinned")
            .expect("delete builtin pinned");
        assert!(!storage
            .list_categories()
            .expect("cats")
            .iter()
            .any(|c| c.slug == "pinned"));
        let reopened = Storage::open(&tmp.db_path).expect("reopen");
        assert!(!reopened
            .list_categories()
            .expect("cats")
            .iter()
            .any(|c| c.slug == "pinned"));
        reopened
            .restore_default_categories()
            .expect("restore defaults");
        assert!(reopened
            .list_categories()
            .expect("cats")
            .iter()
            .any(|c| c.slug == "pinned"));

        let mut clip_in = text_clip("SELECT * FROM users;", "h-sql");
        clip_in.kind = ClipKind::Code;
        let clip = storage.insert_or_bump(clip_in).expect("insert");
        let moved = storage
            .set_clip_category(clip.id, &cat.slug)
            .expect("move category");
        assert_eq!(moved.category, "work-snippets");

        let custom_list = storage
            .list_clips(&ClipQuery {
                category: Some(cat.slug.clone()),
                ..ClipQuery::default()
            })
            .expect("list custom");
        assert_eq!(custom_list.len(), 1);

        // Built-in "code" category still includes this clip via kind = 'code'.
        let code_list = storage
            .list_clips(&ClipQuery {
                category: Some("code".to_string()),
                ..ClipQuery::default()
            })
            .expect("list code");
        assert_eq!(code_list.len(), 1);

        storage.delete_category(&cat.slug).expect("delete custom");
        let reloaded = storage
            .get_clip(clip.id)
            .expect("get")
            .expect("clip exists");
        assert_eq!(reloaded.category, "code");
    }

    #[test]
    fn delete_unpinned_prune_and_delete_all() {
        let tmp = TempDb::new("deletes");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        let p = storage
            .insert_or_bump(text_clip("keep me", "h-keep"))
            .expect("insert");
        storage.toggle_pin(p.id, None).expect("pin");

        let batch: Vec<NewClipInput> = (0..5)
            .map(|i| text_clip(&format!("temp {i}"), &format!("h-temp-{i}")))
            .collect();
        assert_eq!(storage.insert_many_migration(batch).expect("migrate"), 5);

        // Re-inserting duplicates skips them cleanly.
        let dup_batch = vec![text_clip("temp 0", "h-temp-0")];
        assert_eq!(
            storage
                .insert_many_migration(dup_batch)
                .expect("migrate dup"),
            0
        );

        assert_eq!(storage.prune_unpinned(2).expect("prune"), 3);
        assert_eq!(storage.list_pinned().expect("pinned").len(), 1);
        assert_eq!(storage.total_count().expect("total"), 3);

        assert_eq!(storage.delete_unpinned().expect("delete unpinned"), 2);
        assert_eq!(storage.total_count().expect("total"), 1);
        assert_eq!(storage.list_pinned().expect("pinned").len(), 1);

        assert_eq!(storage.delete_all().expect("delete all"), 1);
        assert_eq!(storage.total_count().expect("total"), 0);
    }

    #[test]
    fn persists_image_bytes_and_migration_report() {
        let tmp = TempDb::new("image_meta");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        let fake_png = vec![137u8, 80, 78, 71, 13, 10, 26, 10];
        let clip = storage
            .insert_or_bump(NewClipInput {
                kind: ClipKind::Image,
                content_text: "[Image 2x2]".to_string(),
                preview_text: "Image 2×2".to_string(),
                category: None,
                source_app: None,
                source_title: None,
                sha256_hash: "img-1".to_string(),
                image_bytes: Some(fake_png.clone()),
                image_width: Some(2),
                image_height: Some(2),
                image_bytes_len: None,
                thumb_data_url: Some("data:image/png;base64,AA==".to_string()),
            })
            .expect("insert image");

        assert_eq!(clip.category, "images");
        assert_eq!(clip.image_bytes_len, Some(fake_png.len() as u64));

        let (bytes, w, h) = storage
            .get_clip_image_bytes(clip.id)
            .expect("get bytes")
            .expect("some bytes");
        assert_eq!(bytes, fake_png);
        assert_eq!((w, h), (Some(2), Some(2)));

        let data_url = storage
            .get_clip_full_image_data_url(clip.id)
            .expect("data url")
            .expect("some url");
        assert!(data_url.starts_with("data:image/png;base64,"));

        assert!(storage
            .load_migration_report()
            .expect("load empty")
            .is_none());

        let report = MigrationReport {
            already_ran: true,
            backed_up_count: 12,
            imported_count: 10,
            backup_path: Some("data/ms_clipboard_backup.json".to_string()),
            registry_disabled: true,
            note: "Migrated successfully".to_string(),
        };
        storage.save_migration_report(&report).expect("save report");

        let loaded = storage
            .load_migration_report()
            .expect("load report")
            .expect("some report");
        assert!(loaded.already_ran);
        assert_eq!(loaded.backed_up_count, 12);
        assert_eq!(loaded.imported_count, 10);
        assert_eq!(
            loaded.backup_path.as_deref(),
            Some("data/ms_clipboard_backup.json")
        );
        assert!(loaded.registry_disabled);
        assert_eq!(loaded.note, "Migrated successfully");
    }

    #[test]
    fn pin_reorder_persists_across_reopen_and_orders_pinned_at_bottom() {
        let tmp = TempDb::new("pin_persist");
        let (c1, c2, c3, u1) = {
            let storage = Storage::open(&tmp.db_path).expect("open storage");
            let c1 = storage
                .insert_or_bump(text_clip("first pin", "h-p1"))
                .expect("c1");
            let c2 = storage
                .insert_or_bump(text_clip("second pin", "h-p2"))
                .expect("c2");
            let c3 = storage
                .insert_or_bump(text_clip("third pin", "h-p3"))
                .expect("c3");
            let u1 = storage
                .insert_or_bump(text_clip("regular clip", "h-u1"))
                .expect("u1");

            storage
                .toggle_pin(c1.id, Some("A".to_string()))
                .expect("pin c1");
            storage
                .toggle_pin(c2.id, Some("B".to_string()))
                .expect("pin c2");
            storage
                .toggle_pin(c3.id, Some("C".to_string()))
                .expect("pin c3");

            // Reorder to [c3, c1, c2]; unpinned u1 ID is ignored by reorder_pinned.
            storage
                .reorder_pinned(&[c3.id, u1.id, c1.id, c2.id])
                .expect("reorder");
            (c1.id, c2.id, c3.id, u1.id)
        };

        let reopened = Storage::open(&tmp.db_path).expect("reopen storage");
        let pinned_ids: Vec<i64> = reopened
            .list_pinned()
            .expect("list pinned")
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(pinned_ids, vec![c3, c1, c2]);

        let all_ids: Vec<i64> = reopened
            .list_clips(&ClipQuery::default())
            .expect("list all")
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(all_ids, vec![u1, c3, c1, c2]);
    }

    #[test]
    fn fts_updates_on_pin_label_edit_and_removes_deleted_clips() {
        let tmp = TempDb::new("fts_lifecycle");
        let storage = Storage::open(&tmp.db_path).expect("open storage");

        let clip = storage
            .insert_or_bump(text_clip("deployment script", "h-dep"))
            .expect("insert");
        storage
            .update_pin_label(clip.id, Some("ProdRelease".to_string()))
            .expect("label");

        let hits = storage
            .list_clips(&ClipQuery {
                search: Some("ProdRelease".to_string()),
                ..ClipQuery::default()
            })
            .expect("search label");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, clip.id);

        storage.delete_clip(clip.id).expect("delete");
        let after_delete = storage
            .list_clips(&ClipQuery {
                search: Some("ProdRelease".to_string()),
                ..ClipQuery::default()
            })
            .expect("search after delete");
        assert!(after_delete.is_empty());
    }
}
