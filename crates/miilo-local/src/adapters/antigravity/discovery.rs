use super::index::{self, INDEX, Result};
pub use super::index::{authorized_path, configured_path};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
pub fn transcript_path(root: &Path, id: &str) -> Result<std::path::PathBuf> {
    index::transcript(root, id)
}

pub fn sessions(root: &Path) -> Result<Vec<Value>> {
    if !root.is_absolute() {
        return Err("Antigravity root must be absolute".into());
    }
    if fs::symlink_metadata(root)
        .map_err(|_| "Antigravity storage unavailable")?
        .file_type()
        .is_symlink()
    {
        return Err("Antigravity root must not be linked".into());
    }
    let root = root
        .canonicalize()
        .map_err(|_| "Antigravity storage unavailable")?;
    let path = root.join(INDEX);
    let db = index::open(&path, &root)?;
    // Never select titles, previews, raw_summary, FTS text or account/configuration tables.
    let mut sql = db.prepare("SELECT conversation_id, substr(workspace_uris,1,16384), substr(last_modified_time,1,80) FROM conversation_summaries WHERE parent_conversation_id='' AND nesting_depth=0 AND length(conversation_id)=36 AND length(workspace_uris)<=16384 ORDER BY last_modified_time DESC LIMIT 100")
        .map_err(|_| "Unsupported Antigravity session schema")?;
    let rows = sql
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|_| "Cannot discover Antigravity sessions")?;
    let scope = format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()));
    let mut out = vec![];
    for row in rows {
        let (id, uris, updated) = row.map_err(|_| "Invalid Antigravity session metadata")?;
        if !index::valid_id(&id) {
            continue;
        }
        let Ok(transcript) = index::transcript(&root, &id) else {
            continue;
        };
        let Some(updated) = index::timestamp(&updated) else {
            continue;
        };
        let Ok(uris) = serde_json::from_str::<Vec<String>>(&uris) else {
            continue;
        };
        let workspaces: Vec<_> = uris
            .iter()
            .take(32)
            .filter_map(|s| {
                let uri = url::Url::parse(s).ok()?;
                if uri.scheme() != "file"
                    || uri
                        .host_str()
                        .is_some_and(|h| !h.is_empty() && h != "localhost")
                {
                    return None;
                }
                let path = uri.to_file_path().ok()?;
                let text = path.to_str()?;
                (path.is_absolute() && text.len() <= 4096 && !text.chars().any(char::is_control))
                    .then_some(path)
            })
            .collect();
        let Some(cwd) = workspaces.first() else {
            continue;
        };
        let name: String = cwd
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Local session")
            .chars()
            .take(120)
            .collect();
        let created = created_at(&transcript);
        out.push(json!({"kind":"antigravity","id":format!("{}:{id}",&scope[..16]),"conversationId":id,"name":name,"cwd":cwd,"workspaces":workspaces,"createdAt":created,"updatedAt":updated,"path":path,"root":root,"observable":true}));
    }
    Ok(out)
}
fn created_at(path: &Path) -> Option<String> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut first = String::new();
    BufReader::new(file.take(65536))
        .read_line(&mut first)
        .ok()?;
    let row: Value = serde_json::from_str(&first).ok()?;
    index::timestamp(row["created_at"].as_str()?)
}
