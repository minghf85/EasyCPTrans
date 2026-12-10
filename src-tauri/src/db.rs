use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Written to `PRAGMA user_version`. Version 1 is the first versioned schema:
/// clipboard items plus the `copy_events` timeline.
pub const SCHEMA_VERSION: i64 = 1;

pub struct AppState {
    pub pool: SqlitePool,
    /// Serialises the hash lookup + insert in `ingest_clipboard`.
    ///
    /// Windows emits one clipboard notification per format during a copy, so the
    /// same copy can reach the front end twice. Without this lock both calls
    /// miss the SELECT and insert, and the item is stored twice.
    pub ingest_lock: tokio::sync::Mutex<()>,
    /// True while a legacy database waits for the user to approve the upgrade.
    /// Ingest checks it so a copy cannot hit the not-yet-created timeline table.
    pub migration_pending: AtomicBool,
    /// Where the database file lives, for the pre-migration backup.
    pub db_path: PathBuf,
}

/// What `check_and_migrate` decided about the schema on disk.
pub struct MigrationCheck {
    /// A legacy database holding data is waiting for consent.
    pub pending: bool,
    pub item_count: i64,
}

pub fn compute_hash(content_type: &str, content: &str) -> String {
    let normalized: &str = if content_type == "text" {
        content.trim()
    } else {
        content
    };
    let mut h = Sha256::new();
    h.update(content_type.as_bytes());
    h.update(b"\0");
    h.update(normalized.as_bytes());
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_stable_for_the_same_input() {
        assert_eq!(compute_hash("text", "hello"), compute_hash("text", "hello"));
    }

    #[test]
    fn trims_text_but_not_other_content_types() {
        // Trailing whitespace in copied text should not create a second entry…
        assert_eq!(compute_hash("text", "  hello  "), compute_hash("text", "hello"));
        // …but a file path or an image payload is compared verbatim.
        assert_ne!(compute_hash("file", "C:\\a.txt "), compute_hash("file", "C:\\a.txt"));
    }

    #[test]
    fn separates_the_same_payload_across_content_types() {
        assert_ne!(compute_hash("text", "a"), compute_hash("file", "a"));
    }

    #[test]
    fn separates_different_payloads() {
        assert_ne!(compute_hash("text", "a"), compute_hash("text", "b"));
    }

    #[test]
    fn is_a_hex_encoded_sha256_digest() {
        let hash = compute_hash("text", "hello");
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }
}

pub async fn open_pool(db_path: &Path) -> Result<SqlitePool, sqlx::Error> {
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        .busy_timeout(std::time::Duration::from_secs(5))
        // WAL lets the burst of ingest writes proceed without blocking readers
        // (history reloads), and NORMAL sync is the recommended pairing: it only
        // risks the last transactions on a power loss, never corruption.
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .synchronous(sqlx::sqlite::SqliteSynchronous::Normal);

    SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(opts)
        .await
}

pub async fn ensure_schema(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS clipboard_items (
            id                INTEGER PRIMARY KEY AUTOINCREMENT,
            content_type      TEXT NOT NULL,
            content_hash      TEXT,
            storage_path      TEXT,
            preview_text      TEXT,
            encrypted_content TEXT,
            is_private        BOOLEAN DEFAULT FALSE,
            created_at        DATETIME DEFAULT CURRENT_TIMESTAMP,
            last_used_at      DATETIME DEFAULT CURRENT_TIMESTAMP,
            use_count         INTEGER DEFAULT 0,
            is_pinned         BOOLEAN DEFAULT FALSE,
            tags              TEXT,
            metadata          TEXT
        )",
    )
    .execute(pool)
    .await?;

    let _ = sqlx::query("ALTER TABLE clipboard_items ADD COLUMN metadata TEXT")
        .execute(pool)
        .await;
    let _ = sqlx::query("ALTER TABLE clipboard_items ADD COLUMN encrypted_content TEXT")
        .execute(pool)
        .await;
    let _ = sqlx::query("ALTER TABLE clipboard_items ADD COLUMN is_private BOOLEAN DEFAULT FALSE")
        .execute(pool)
        .await;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_clipboard_items_content_hash
         ON clipboard_items(content_hash)",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_clipboard_items_pinned_last_used
         ON clipboard_items(is_pinned DESC, last_used_at DESC)",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_clipboard_items_pinned_id
         ON clipboard_items(is_pinned DESC, id DESC)",
    )
    .execute(pool)
    .await?;

    // The `copy_events` timeline is created by `apply_schema_v1` — behind the
    // consent prompt when the database predates it.

    // Drop the table that backed the removed paste-recommendation feature. It
    // only ever held derived id pairs, so there is nothing of the user's to keep.
    let _ = sqlx::query("DROP TABLE IF EXISTS item_transitions")
        .execute(pool)
        .await;

    backfill_hashes(pool).await?;

    Ok(())
}

/// Decides whether the schema on disk needs the version-1 upgrade.
///
/// A fresh database, or one a development build already converted (the timeline
/// table exists), is stamped straight to the current version. A database that
/// predates the timeline *and* holds user data is left untouched and reported as
/// pending: the upgrade backfills one synthetic copy event per item — a data
/// change the release app must not make without the user's consent. The command
/// layer surfaces the prompt; until consent, `migration_pending` gates ingest.
pub async fn check_and_migrate(
    pool: &SqlitePool,
    db_path: &Path,
) -> Result<MigrationCheck, sqlx::Error> {
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(pool)
        .await?;
    if version >= SCHEMA_VERSION {
        // Idempotent, so this also heals a damaged database whose timeline
        // table went missing, and keeps the per-startup backfill that gives
        // event-less items (sync pulls, OCR saves, stacks) a first event.
        apply_schema_v1(pool, db_path, false).await?;
        return Ok(MigrationCheck {
            pending: false,
            item_count: 0,
        });
    }

    let item_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clipboard_items")
        .fetch_one(pool)
        .await?;
    let has_events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'copy_events'",
    )
    .fetch_one(pool)
    .await?;

    if has_events == 0 && item_count > 0 {
        return Ok(MigrationCheck {
            pending: true,
            item_count,
        });
    }

    // Fresh file, or a database an earlier build already converted — stamping
    // the version is bookkeeping, not a rewrite, so no consent or backup.
    apply_schema_v1(pool, db_path, false).await?;
    Ok(MigrationCheck {
        pending: false,
        item_count,
    })
}

/// Writes schema version 1: the copy timeline plus a synthetic first event per
/// item, dated at `created_at`. Idempotent, so re-running after an interrupted
/// convert finishes the job instead of doubling the events.
pub async fn apply_schema_v1(
    pool: &SqlitePool,
    db_path: &Path,
    backup: bool,
) -> Result<(), sqlx::Error> {
    if backup {
        backup_database(pool, db_path).await?;
    }

    // One row per capture of an item's content. The item itself is deduped by
    // hash; this table is what keeps the provenance — when and where each
    // recopy happened — instead of overwriting it.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS copy_events (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            item_id     INTEGER NOT NULL,
            copied_at   DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            source_app  TEXT,
            device_name TEXT
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_copy_events_item
         ON copy_events(item_id, id DESC)",
    )
    .execute(pool)
    .await?;

    backfill_copy_events(pool).await?;

    sqlx::query(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
        .execute(pool)
        .await?;

    Ok(())
}

/// Snapshot of the database before its data is rewritten. `VACUUM INTO` takes a
/// transactionally consistent single-file copy even with WAL active; the plain
/// file copy is only a fallback for builds of SQLite that refuse it.
async fn backup_database(pool: &SqlitePool, db_path: &Path) -> Result<(), sqlx::Error> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup_path = db_path.with_extension(format!("db.backup-{stamp}"));
    let backup_str = backup_path.to_string_lossy().to_string();

    let vacuum = sqlx::query("VACUUM INTO ?1")
        .bind(&backup_str)
        .execute(pool)
        .await;
    if vacuum.is_ok() {
        println!("[EasyCPTrans] Database backed up to {:?}", backup_path);
        return Ok(());
    }

    println!(
        "[EasyCPTrans] VACUUM INTO backup failed ({}), falling back to a file copy",
        vacuum.err().map(|e| e.to_string()).unwrap_or_default()
    );
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(pool)
        .await
        .ok();
    std::fs::copy(db_path, &backup_path).map_err(sqlx::Error::Io)?;
    Ok(())
}

/// Gives every item a first timeline entry.
///
/// Items captured before the timeline existed (and items imported by sync or
/// created by OCR / stacking) have no events; without this their history view
/// would be empty even though the row records a `created_at`. The synthetic
/// entry is dated at `created_at` with no source app — the modal labels it as
/// the first capture.
async fn backfill_copy_events(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO copy_events (item_id, copied_at)
         SELECT id, COALESCE(created_at, last_used_at, CURRENT_TIMESTAMP)
         FROM clipboard_items
         WHERE id NOT IN (SELECT item_id FROM copy_events)",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn backfill_hashes(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, content_type,
                COALESCE(preview_text, storage_path, '') AS content
         FROM clipboard_items
         WHERE (content_hash IS NULL OR content_hash = '')
           AND (is_private IS NULL OR is_private = 0)",
    )
    .fetch_all(pool)
    .await?;

    for row in rows {
        let id: i64 = row.get("id");
        let content_type: String = row.get("content_type");
        let content: String = row.try_get("content").unwrap_or_default();
        if content.is_empty() {
            continue;
        }
        let hash = compute_hash(&content_type, &content);
        sqlx::query("UPDATE clipboard_items SET content_hash = ?1 WHERE id = ?2")
            .bind(&hash)
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    /// A scratch database on disk: an in-memory database would not survive
    /// across the pool's connections the way the real file does, and the
    /// backup path needs a real file next to it.
    async fn scratch_pool(name: &str) -> (SqlitePool, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "eacp-migration-{}-{}.db",
            std::process::id(),
            name
        ));
        let _ = std::fs::remove_file(&path);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        (pool, path)
    }

    async fn version(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn count_events(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM copy_events")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn insert_item(pool: &SqlitePool, content: &str) {
        sqlx::query(
            "INSERT INTO clipboard_items (content_type, content_hash, preview_text)
             VALUES ('text', ?1, ?2)",
        )
        .bind(compute_hash("text", content))
        .bind(content)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn fresh_database_is_stamped_without_consent() {
        let (pool, path) = scratch_pool("fresh").await;
        ensure_schema(&pool).await.unwrap();

        let check = check_and_migrate(&pool, &path).await.unwrap();
        assert!(!check.pending);
        assert_eq!(version(&pool).await, SCHEMA_VERSION);
        assert_eq!(count_events(&pool).await, 0);
    }

    #[tokio::test]
    async fn legacy_database_with_items_waits_for_consent() {
        let (pool, path) = scratch_pool("legacy").await;
        ensure_schema(&pool).await.unwrap();
        insert_item(&pool, "older history").await;

        let check = check_and_migrate(&pool, &path).await.unwrap();
        assert!(check.pending);
        assert_eq!(check.item_count, 1);
        // Nothing was written: no version stamp, no timeline table.
        assert_eq!(version(&pool).await, 0);
        let has_events: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'copy_events'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(has_events, 0);
    }

    #[tokio::test]
    async fn consenting_migration_backfills_one_event_per_item() {
        let (pool, path) = scratch_pool("apply").await;
        ensure_schema(&pool).await.unwrap();
        insert_item(&pool, "one").await;
        insert_item(&pool, "two").await;

        apply_schema_v1(&pool, &path, true).await.unwrap();
        assert_eq!(version(&pool).await, SCHEMA_VERSION);
        assert_eq!(count_events(&pool).await, 2);

        // The pre-migration snapshot lands beside the database.
        let backup_exists = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                name.starts_with(&format!("eacp-migration-{}-apply.db.backup-", std::process::id()))
            });
        assert!(backup_exists);

        let check = check_and_migrate(&pool, &path).await.unwrap();
        assert!(!check.pending);
    }

    #[tokio::test]
    async fn migration_is_idempotent() {
        let (pool, path) = scratch_pool("idempotent").await;
        ensure_schema(&pool).await.unwrap();
        insert_item(&pool, "one").await;

        apply_schema_v1(&pool, &path, false).await.unwrap();
        apply_schema_v1(&pool, &path, false).await.unwrap();
        assert_eq!(count_events(&pool).await, 1);
    }
}
