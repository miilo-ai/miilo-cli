#![cfg(unix)]
use miilo_adapter_sdk::runtime::observation::Observation;
use miilo_local::adapters::{AntigravityReader, antigravity_discovery};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{fs, io::Write, path::PathBuf};
const ID: &str = "12345678-1234-4321-8123-123456789abc";
struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    path: PathBuf,
    log: PathBuf,
    db: Connection,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let path = root.join("conversation_summaries.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE conversation_summaries(conversation_id TEXT PRIMARY KEY, title TEXT, preview TEXT, workspace_uris TEXT,last_modified_time TEXT,status TEXT,not_fully_idle BOOLEAN,killed BOOLEAN,parent_conversation_id TEXT,nesting_depth INTEGER);").unwrap();
        db.execute("INSERT INTO conversation_summaries VALUES(?1,'PRIVATE_TITLE','PRIVATE_PREVIEW','[\"file:///fixture/project\"]',?2,'CASCADE_RUN_STATUS_IDLE',0,0,'',0)",rusqlite::params![ID,chrono::Utc::now().to_rfc3339()]).unwrap();
        let log = root
            .join("brain")
            .join(ID)
            .join(".system_generated/logs/transcript.jsonl");
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        fs::write(&log,format!("{}\n",json!({"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","created_at":"2026-11-01T00:00:00Z","content":"PRIVATE_PROMPT"}))).unwrap();
        Self {
            _temp: temp,
            root,
            path,
            log,
            db,
        }
    }
    fn append(&self, v: Value) {
        writeln!(
            fs::OpenOptions::new().append(true).open(&self.log).unwrap(),
            "{v}"
        )
        .unwrap();
    }
    fn reply(&self, text: &str) -> Value {
        json!({"type":"PLANNER_RESPONSE","source":"MODEL","status":"DONE","created_at":chrono::Utc::now().to_rfc3339(),"content":text,"thinking":"PRIVATE_REASONING","tool_calls":[{"name":"read_file","args":{"secret":"PRIVATE_ARGUMENT"}}]})
    }
    fn state(&self) -> Observation {
        Observation::new(
            "fixture",
            "Antigravity",
            "antigravity_transcript",
            &json!({"id":ID,"name":"project"}),
        )
    }
    fn reader(&self) -> AntigravityReader {
        AntigravityReader::new(self.path.clone(), self.root.clone(), ID.into())
    }
    fn status(&self, status: &str) {
        self.db.execute("UPDATE conversation_summaries SET status=?1,last_modified_time=?2 WHERE conversation_id=?3",rusqlite::params![status,chrono::Utc::now().to_rfc3339(),ID]).unwrap();
    }
}
#[test]
fn discovery_uses_only_top_level_metadata_and_stable_store_scoped_ids() {
    let f = Fixture::new();
    let found = antigravity_discovery::sessions(&f.root).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["name"], "project");
    assert_eq!(found[0]["cwd"], "/fixture/project");
    assert_eq!(found[0]["createdAt"], "2026-11-01T00:00:00+00:00");
    assert!(!serde_json::to_string(&found).unwrap().contains("PRIVATE"));
    let other = Fixture::new();
    assert_ne!(
        found[0]["id"],
        antigravity_discovery::sessions(&other.root).unwrap()[0]["id"]
    );
    f.db.execute(
        "UPDATE conversation_summaries SET parent_conversation_id='parent',nesting_depth=1",
        [],
    )
    .unwrap();
    assert!(antigravity_discovery::sessions(&f.root).unwrap().is_empty());
}
#[test]
fn live_replies_private_exclusions_partial_writes_and_polling_are_correct() {
    let f = Fixture::new();
    f.append(f.reply("Historical reply"));
    let before = fs::read(&f.log).unwrap();
    let mut state = f.state();
    let mut reader = f.reader();
    reader.read(&mut state).unwrap();
    assert_eq!(state.state, "waiting");
    assert_eq!(state.public_summary.as_deref(), Some("Historical reply"));
    let revision = state.revision;
    reader.read(&mut state).unwrap();
    assert_eq!(state.revision, revision);
    for kind in ["USER_INPUT", "SYSTEM_MESSAGE", "GENERIC", "UNKNOWN"] {
        f.append(json!({"type":kind,"source":"MODEL","status":"ERROR","created_at":chrono::Utc::now().to_rfc3339(),"content":"PRIVATE_RESULT"}));
    }
    f.append(json!({"type":"PLANNER_RESPONSE","source":"MODEL","status":"DONE","created_at":chrono::Utc::now().to_rfc3339(),"thinking":"PRIVATE_THINKING","content":{"unknown":"PRIVATE_UNKNOWN"}}));
    reader.read(&mut state).unwrap();
    assert_eq!(state.revision, revision);
    f.status("CASCADE_RUN_STATUS_RUNNING");
    reader.read(&mut state).unwrap();
    assert_eq!(state.state, "active");
    let mut file = fs::OpenOptions::new().append(true).open(&f.log).unwrap();
    let reply = f.reply("New reply").to_string();
    file.write_all(reply.as_bytes()).unwrap();
    let revision = state.revision;
    reader.read(&mut state).unwrap();
    assert_eq!(state.revision, revision);
    file.write_all(b"\n").unwrap();
    reader.read(&mut state).unwrap();
    assert_eq!(state.public_summary.as_deref(), Some("New reply"));
    let revision = state.revision;
    f.status("CASCADE_RUN_STATUS_IDLE");
    reader.read(&mut state).unwrap();
    assert_eq!(state.state, "waiting");
    assert!(state.revision > revision);
    let revision = state.revision;
    reader.read(&mut state).unwrap();
    assert_eq!(state.revision, revision);
    let snapshot = serde_json::to_string(&state.snapshot().unwrap()).unwrap();
    assert!(!snapshot.contains("PRIVATE"));
    assert!(!snapshot.contains("secret"));
    assert!(state.snapshot().unwrap().work_items[0].actions.is_empty());
    assert_eq!(&fs::read(&f.log).unwrap()[..before.len()], before);
}
#[test]
fn bootstrap_and_stale_status_never_claim_live_execution() {
    let f = Fixture::new();
    f.status("CASCADE_RUN_STATUS_RUNNING");
    f.append(f.reply("History"));
    let mut state = f.state();
    let mut reader = f.reader();
    reader.read(&mut state).unwrap();
    assert_eq!(state.state, "waiting");
    reader.read(&mut state).unwrap();
    assert_eq!(state.state, "waiting");
    f.db.execute(
        "UPDATE conversation_summaries SET last_modified_time='2020-01-01T00:00:00Z'",
        [],
    )
    .unwrap();
    reader.read(&mut state).unwrap();
    assert_eq!(state.state, "waiting");
    f.status("UNFAMILIAR_STATUS");
    reader.read(&mut state).unwrap();
    assert_eq!(state.state, "waiting");
}
#[test]
fn missing_sessions_incompatible_schema_and_foreign_paths_fail_closed() {
    let f = Fixture::new();
    let mut reader = f.reader();
    let mut state = f.state();
    reader.read(&mut state).unwrap();
    f.db.execute("DELETE FROM conversation_summaries", [])
        .unwrap();
    assert!(reader.read(&mut state).is_err());
    f.db.execute_batch("DROP TABLE conversation_summaries")
        .unwrap();
    assert!(antigravity_discovery::sessions(&f.root).is_err());
    assert!(antigravity_discovery::authorized_path(&f.path, &f.root.join("elsewhere")).is_err());
    assert!(antigravity_discovery::transcript_path(&f.root, "../../auth").is_err());
}
#[test]
fn symlinks_replacement_and_truncation_cannot_redirect_observation() {
    let f = Fixture::new();
    let mut reader = f.reader();
    let mut state = f.state();
    reader.read(&mut state).unwrap();
    let replacement = f.log.with_extension("new");
    fs::write(&replacement, "{}\n").unwrap();
    fs::rename(&replacement, &f.log).unwrap();
    assert!(reader.read(&mut state).is_err());
    fs::remove_file(&f.log).unwrap();
    std::os::unix::fs::symlink(&f.path, &f.log).unwrap();
    assert!(antigravity_discovery::sessions(&f.root).unwrap().is_empty());
    let f = Fixture::new();
    let mut reader = f.reader();
    reader.read(&mut state).unwrap();
    fs::write(&f.log, "").unwrap();
    assert!(reader.read(&mut state).is_err());
    f.append(f.reply(&"x".repeat(2048)));
    assert!(
        reader.read(&mut state).is_err(),
        "regrowth must not repair an invalidated cursor"
    );
    let f = Fixture::new();
    let mut reader = f.reader();
    reader.read(&mut state).unwrap();
    let other = Fixture::new();
    fs::copy(&other.path, f.root.join("new.db")).unwrap();
    fs::rename(f.root.join("new.db"), &f.path).unwrap();
    assert!(reader.read(&mut state).is_err());
}
#[test]
fn nonlocal_workspaces_and_injected_summary_views_are_not_discovered() {
    let f = Fixture::new();
    f.db.execute("UPDATE conversation_summaries SET workspace_uris='[\"https://example.com/private\",\"file://foreign-host/etc\"]'",[]).unwrap();
    assert!(antigravity_discovery::sessions(&f.root).unwrap().is_empty());
    f.db.execute_batch("DROP TABLE conversation_summaries; CREATE VIEW conversation_summaries AS SELECT 'PRIVATE' AS conversation_id;").unwrap();
    assert!(antigravity_discovery::sessions(&f.root).is_err());
}

#[test]
fn linked_parent_or_sqlite_sidecar_cannot_escape_selected_storage() {
    let f = Fixture::new();
    fs::rename(f.root.join("brain"), f.root.join("real-brain")).unwrap();
    std::os::unix::fs::symlink(f.root.join("real-brain"), f.root.join("brain")).unwrap();
    assert!(antigravity_discovery::sessions(&f.root).unwrap().is_empty());
    let f = Fixture::new();
    f.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let sidecar = f.root.join("conversation_summaries.db-journal");
    std::os::unix::fs::symlink(&f.log, &sidecar).unwrap();
    assert!(antigravity_discovery::sessions(&f.root).is_err());
    assert!(antigravity_discovery::sessions(std::path::Path::new("relative-store")).is_err());
}

#[test]
fn tool_only_steps_replace_stale_replies_without_exposing_payloads() {
    let f = Fixture::new();
    f.append(f.reply("Earlier reply"));
    let mut reader = f.reader();
    let mut state = f.state();
    reader.read(&mut state).unwrap();
    f.status("CASCADE_RUN_STATUS_RUNNING");
    f.append(json!({"type":"PLANNER_RESPONSE","source":"MODEL","status":"DONE","created_at":chrono::Utc::now().to_rfc3339(),"thinking":"PRIVATE_REASONING","tool_calls":[{"name":"read_file","args":{"token":"PRIVATE_ARGUMENT"}}]}));
    reader.read(&mut state).unwrap();
    let snapshot = state.snapshot().unwrap();
    assert_eq!(snapshot.work_items[0].summary, "Tool started: read_file");
    assert!(
        !serde_json::to_string(&snapshot)
            .unwrap()
            .contains("PRIVATE")
    );
}
