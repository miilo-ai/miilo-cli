#![cfg(unix)]
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
const ID: &str = "12345678-1234-4321-8123-123456789abc";
struct Observer(std::process::Child);
impl Drop for Observer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn command(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_miilo-local"));
    cmd.env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("MIILO_ANTIGRAVITY_HOME", home.join("store"))
        .env("MIILO_LOCAL_CONFIG", home.join("local.json"))
        .env("MIILO_CODEX_EXECUTABLE", home.join("no-codex"))
        .env("MIILO_CURSOR_PROJECTS", home.join("no-cursor"))
        .env("GROK_HOME", home.join("no-grok"))
        .env("CLAUDE_CONFIG_DIR", home.join("no-claude"))
        .env("HERMES_HOME", home.join("no-hermes"))
        .env_remove("MIILO_HOME");
    cmd
}
fn run(home: &Path, args: &[&str], input: Option<Value>) -> Value {
    let mut cmd = command(home);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    if let Some(v) = input {
        writeln!(child.stdin.take().unwrap(), "{v}").unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    if args.first() == Some(&"run") {
        return Value::Null;
    }
    serde_json::from_slice(&output.stdout).unwrap()
}
fn snapshot(home: &Path) -> Value {
    let config: Value =
        serde_json::from_slice(&fs::read(home.join("local.json")).unwrap()).unwrap();
    serde_json::from_slice(&fs::read(config["snapshotFile"].as_str().unwrap()).unwrap()).unwrap()
}
fn wait(home: &Path, predicate: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let value = snapshot(home);
        if predicate(&value) {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "observer did not deliver expected change"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}
#[test]
fn native_discovery_import_notifications_status_restart_and_isolation() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let root = home.join("store");
    fs::create_dir(&root).unwrap();
    let project = home.join("work/project");
    fs::create_dir_all(&project).unwrap();
    let db = Connection::open(root.join("conversation_summaries.db")).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE conversation_summaries(conversation_id TEXT PRIMARY KEY, workspace_uris TEXT,last_modified_time TEXT,status TEXT,not_fully_idle BOOLEAN,killed BOOLEAN,parent_conversation_id TEXT,nesting_depth INTEGER);").unwrap();
    let uri = format!("file://{}", project.display());
    db.execute(
        "INSERT INTO conversation_summaries VALUES(?1,?2,?3,'CASCADE_RUN_STATUS_IDLE',0,0,'',0)",
        rusqlite::params![
            ID,
            json!([uri]).to_string(),
            chrono::Utc::now().to_rfc3339()
        ],
    )
    .unwrap();
    let log = root
        .join("brain")
        .join(ID)
        .join(".system_generated/logs/transcript.jsonl");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log,format!("{}\n",json!({"type":"USER_INPUT","created_at":"2026-11-01T00:00:00Z","content":"PRIVATE_PROMPT"}))).unwrap();
    let cursor_id = "22222222-2222-2222-2222-222222222222";
    let cursor = home.join(format!(
        "no-cursor/project/agent-transcripts/{cursor_id}/{cursor_id}.jsonl"
    ));
    fs::create_dir_all(cursor.parent().unwrap()).unwrap();
    fs::write(&cursor,format!("{}\n",json!({"role":"assistant","message":{"content":[{"type":"text","text":"SECOND_SOURCE_UNCHANGED"}]}}))).unwrap();
    let discovered = run(&home, &["discover"], None);
    let selected = discovered["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "antigravity")
        .unwrap();
    assert_eq!(
        selected["kind"], "antigravity",
        "Antigravity must be discoverable through the native CLI"
    );
    let request = json!({"project":project,"sessions":[{"kind":"antigravity","id":selected["id"],"path":"/forged","conversationId":"forged"},{"kind":"cursor","id":cursor_id}],"groups":[{"name":"Research","folder":project,"pattern":"","kind":"antigravity","future":false}],"startService":false,"connectWidget":false});
    let receipt = run(&home, &["import"], Some(request.clone()));
    assert_eq!(receipt["mode"], "local");
    run(&home, &["import"], Some(request));
    let saved: Value = serde_json::from_slice(&fs::read(home.join("local.json")).unwrap()).unwrap();
    assert_eq!(saved["sessions"].as_array().unwrap().len(), 2);
    assert_ne!(saved["sessions"][0]["path"], "/forged");
    assert_eq!(saved["sessions"][0]["conversationId"], ID);
    let inventory = command(&home)
        .env_remove("MIILO_ANTIGRAVITY_HOME")
        .arg("discover")
        .output()
        .unwrap();
    assert!(inventory.status.success());
    let inventory: Value = serde_json::from_slice(&inventory.stdout).unwrap();
    assert!(
        inventory["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == selected["id"]),
        "an explicitly enrolled custom store must remain discoverable without inherited service environment"
    );
    let initial = snapshot(&home);
    let observer = Observer(
        command(&home)
            .arg("run")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait(&home, |v| v["snapshotId"] != initial["snapshotId"]);
    db.execute("UPDATE conversation_summaries SET status='CASCADE_RUN_STATUS_RUNNING',last_modified_time=?1",[chrono::Utc::now().to_rfc3339()]).unwrap();
    wait(&home, |v| v["workItems"][0]["lifecycle"] == "active");
    writeln!(fs::OpenOptions::new().append(true).open(&log).unwrap(),"{}",json!({"type":"PLANNER_RESPONSE","source":"MODEL","status":"DONE","created_at":chrono::Utc::now().to_rfc3339(),"content":"Observer integration checked","thinking":"PRIVATE_REASONING","tool_calls":[{"name":"test","args":{"token":"PRIVATE_ARGUMENT"}}]})).unwrap();
    let active = wait(&home, |v| {
        v["workItems"][0]["summary"] == "Observer integration checked"
    });
    assert!(!active.to_string().contains("PRIVATE"));
    assert!(
        active["workItems"][0]["actions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        active["providers"][0]["extensions"]["dev.miilo.groups"],
        json!(["Research"])
    );
    db.execute(
        "UPDATE conversation_summaries SET status='CASCADE_RUN_STATUS_IDLE',last_modified_time=?1",
        [chrono::Utc::now().to_rfc3339()],
    )
    .unwrap();
    wait(&home, |v| v["workItems"][0]["lifecycle"] == "waiting");
    drop(observer);
    let before = fs::read(&log).unwrap();
    run(&home, &["run", "--once"], None);
    assert_eq!(snapshot(&home)["workItems"][0]["lifecycle"], "waiting");
    assert_eq!(fs::read(&log).unwrap(), before);
    // Losing one selected source must not take the whole collector down on restart.
    drop(db);
    fs::remove_file(&log).unwrap();
    fs::remove_file(root.join("conversation_summaries.db")).unwrap();
    let previous = snapshot(&home)["snapshotId"].clone();
    let _observer = Observer(
        command(&home)
            .arg("run")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let missing = wait(&home, |v| v["snapshotId"] != previous);
    assert_eq!(missing["workItems"][0]["health"], "unreachable");
    assert!(
        missing["workItems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["health"] == "healthy" && w["summary"] == "SECOND_SOURCE_UNCHANGED")
    );
}
