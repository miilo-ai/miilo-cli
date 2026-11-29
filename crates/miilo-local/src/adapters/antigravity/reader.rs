use super::{
    index::{self, Result},
    transcript,
};
use crate::transcript::TranscriptTail;
use miilo_adapter_sdk::runtime::observation::Observation;
use std::{fs, os::unix::fs::MetadataExt, path::PathBuf};

pub struct Reader {
    path: PathBuf,
    root: PathBuf,
    id: String,
    identity: Option<(u64, u64)>,
    tail: Option<TranscriptTail>,
    last_status: Option<(String, String, bool, bool)>,
    invalidated: bool,
}
impl Reader {
    pub fn new(path: PathBuf, root: PathBuf, id: String) -> Self {
        Self {
            path,
            root,
            id,
            identity: None,
            tail: None,
            last_status: None,
            invalidated: false,
        }
    }
    pub fn read(&mut self, state: &mut Observation) -> Result<()> {
        if self.invalidated {
            return Err("Antigravity source changed; reconnect explicitly".into());
        }
        if !index::valid_id(&self.id) {
            return Err("Invalid Antigravity conversation ID".into());
        }
        index::authorized_path(&self.path, &self.root)?;
        let meta = fs::metadata(&self.path).map_err(|_| "Antigravity index unavailable")?;
        let identity = (meta.dev(), meta.ino());
        if self.identity.is_some_and(|old| old != identity) {
            self.invalidated = true;
            return Err("Antigravity index replaced; reconnect explicitly".into());
        }
        let db = index::open(&self.path, &self.root)?;
        let row:(String,String,bool,bool)=db.query_row("SELECT substr(status,1,80),substr(last_modified_time,1,80),not_fully_idle,killed FROM conversation_summaries WHERE conversation_id=?1 AND parent_conversation_id='' AND nesting_depth=0",[&self.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
            .map_err(|_|"Selected Antigravity session unavailable or incompatible")?;
        let at = index::timestamp(&row.1).ok_or("Invalid Antigravity session timestamp")?;
        let transcript = index::transcript(&self.root, &self.id)?;
        let bootstrap = self.identity.is_none();
        if let Err(error) = self
            .tail
            .get_or_insert_with(|| TranscriptTail::new(transcript, transcript::apply))
            .read(state)
        {
            // Transcript replacement/truncation invalidates the saved cursor, even if
            // a later file grows past the old offset. Never silently reattach it.
            self.invalidated = true;
            return Err(error);
        }
        let recent = chrono::DateTime::parse_from_rfc3339(&at).is_ok_and(|t| {
            (0..120).contains(&(chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_seconds())
        });
        let running = matches!(
            row.0.as_str(),
            "CASCADE_RUN_STATUS_RUNNING" | "CASCADE_RUN_STATUS_BUSY"
        );
        let changed = self.last_status.as_ref() != Some(&row);
        let status =
            if !bootstrap && recent && running && !row.3 && (changed || state.state == "active") {
                "active"
            } else {
                "waiting"
            };
        if !bootstrap && state.state != status {
            state.activity(
                &at,
                if status == "active" {
                    "Agent activity observed"
                } else {
                    "Agent is idle"
                }
                .into(),
                status,
            );
        } else {
            state.state = status;
        }
        self.identity = Some(identity);
        self.last_status = Some(row);
        state.error = None;
        Ok(())
    }
}
