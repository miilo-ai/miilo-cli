use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) type Result<T> = std::result::Result<T, String>;
pub(super) const INDEX: &str = "conversation_summaries.db";

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

pub(super) fn selected(path: &Path, root: &Path) -> Result<PathBuf> {
    let root = root
        .canonicalize()
        .map_err(|_| "Antigravity storage unavailable")?;
    let relative = path
        .strip_prefix(&root)
        .map_err(|_| "Antigravity path outside selected storage")?;
    let mut cursor = root.clone();
    for part in relative.components() {
        if !matches!(part, std::path::Component::Normal(_)) {
            return Err("Invalid Antigravity storage path".into());
        }
        cursor.push(part);
        let meta = fs::symlink_metadata(&cursor).map_err(|_| "Antigravity storage unavailable")?;
        if meta.file_type().is_symlink() || meta.uid() != unsafe { libc::geteuid() } {
            return Err("Antigravity storage must be owned and not linked".into());
        }
    }
    if cursor != path || !cursor.is_file() {
        return Err("Antigravity source must be a selected regular file".into());
    }
    Ok(cursor)
}

/// Validate a saved selection without requiring the source to still exist.
/// Every actual read separately calls `authorized_path`.
pub fn configured_path(path: &Path, root: &Path) -> Result<PathBuf> {
    if !root.is_absolute()
        || root
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || path != root.join(INDEX)
    {
        return Err("Invalid configured Antigravity index path".into());
    }
    Ok(path.to_path_buf())
}

pub fn authorized_path(path: &Path, root: &Path) -> Result<PathBuf> {
    if path != root.join(INDEX) {
        return Err("Select the Antigravity session index".into());
    }
    selected(path, root)
}

pub(super) fn transcript(root: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        return Err("Invalid Antigravity conversation ID".into());
    }
    selected(
        &root
            .join("brain")
            .join(id)
            .join(".system_generated/logs/transcript.jsonl"),
        root,
    )
}

pub(super) fn open(path: &Path, root: &Path) -> Result<Connection> {
    authorized_path(path, root)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sibling = path.as_os_str().to_os_string();
        sibling.push(suffix);
        let sibling = PathBuf::from(sibling);
        if fs::symlink_metadata(&sibling).is_ok() {
            selected(&sibling, root)?;
        }
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NOFOLLOW
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "Cannot open Antigravity index read-only")?;
    db.busy_timeout(Duration::from_millis(200))
        .map_err(|_| "Cannot bound Antigravity index reads")?;
    // Bound work rather than index size: Antigravity keeps unrelated FTS history
    // in this database too. Large histories must not require copying or pruning.
    let started = Instant::now();
    let mut steps = 0u32;
    db.progress_handler(
        1000,
        Some(move || {
            steps += 1000;
            steps > 500_000 || started.elapsed() > Duration::from_millis(200)
        }),
    );
    db.pragma_update(None, "query_only", true)
        .map_err(|_| "Cannot enforce read-only observation")?;
    db.pragma_update(None, "trusted_schema", false)
        .map_err(|_| "Cannot restrict Antigravity schema")?;
    let table: String = db
        .query_row(
            "SELECT type FROM sqlite_master WHERE name='conversation_summaries'",
            [],
            |r| r.get(0),
        )
        .map_err(|_| "Unsupported Antigravity session schema")?;
    if table != "table" {
        return Err("Unsupported Antigravity session schema".into());
    }
    Ok(db)
}

pub(super) fn timestamp(raw: &str) -> Option<String> {
    // The index uses SQLite/Go datetime strings; transcript timestamps use RFC3339.
    chrono::DateTime::parse_from_rfc3339(raw)
        .or_else(|_| chrono::DateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f%:z"))
        .ok()
        .map(|at| at.to_rfc3339())
}
