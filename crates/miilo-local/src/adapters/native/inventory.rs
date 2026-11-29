use super::*;
pub(super) fn claude_root() -> PathBuf {
    env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".claude"))
        .join("projects")
}
pub(super) fn grok_root() -> PathBuf {
    env::var_os("GROK_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".grok"))
        .join("sessions")
}
pub(super) fn antigravity_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = if let Some(root) = env::var_os("MIILO_ANTIGRAVITY_HOME") {
        vec![root.into()]
    } else {
        let mut defaults: Vec<_> = ["antigravity-cli", "antigravity", "antigravity-ide"]
            .iter()
            .map(|kind| home().join(".gemini").join(kind))
            .collect();
        if let Some(extra) = env::var_os("MIILO_ANTIGRAVITY_EXTRA_HOMES") {
            defaults.extend(env::split_paths(&extra).filter(|path| path.is_absolute()));
        }
        defaults
    };
    // GUI launch environments can differ from the collector's service. Keep
    // already-consented stores visible using Miilo's own protected selection;
    // never inspect provider profiles/account settings to find other stores.
    if let Ok(path) = config_path() {
        if let Ok(text) = private_read(&path) {
            if let Ok(config) = serde_json::from_str::<Value>(&text) {
                if config["version"] == 2 && config["mode"] == "local" {
                    for session in config["sessions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .take(100)
                    {
                        if session["kind"] == "antigravity" {
                            if let Some(root) = session["root"]
                                .as_str()
                                .map(PathBuf::from)
                                .filter(|p| p.is_absolute())
                            {
                                roots.push(root);
                            }
                        }
                    }
                }
            }
        }
    }
    roots.sort();
    roots.dedup();
    roots
}
pub(super) async fn inventory(directory: &Path) -> Value {
    let mut sessions = vec![];
    let mut errors = vec![];
    let executable = env::var("MIILO_CODEX_EXECUTABLE").unwrap_or_else(|_| "codex".into());
    match discovery::discover(Path::new(&executable), None).await {
        Ok(result) => {
            for thread in result["data"].as_array().into_iter().flatten() {
                sessions.push(json!({"kind":"codex","id":thread["id"],"name":thread["name"],"cwd":thread["cwd"],"updatedAt":thread["updatedAt"],"createdAt":thread["createdAt"],"observable":true}));
            }
        }
        Err(_) => errors.push("Codex discovery unavailable"),
    }
    let cursor = env::var_os("MIILO_CURSOR_PROJECTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cursor/projects"));
    if cursor.exists() {
        match crate::cursor::discovery::sessions(&cursor) {
            Ok(items) => {
                for item in items {
                    let cwd = groups::cursor_workspace(
                        directory,
                        item["workspace"].as_str().unwrap_or(""),
                    );
                    sessions.push(json!({"kind":"cursor","id":item["id"],"name":item["workspace"],"cwd":cwd.map(|p|json!(p)).unwrap_or(item["workspace"].clone()),"updatedAt":item["updatedAt"],"createdAt":item["createdAt"],"observable":true}));
                }
            }
            Err(_) => errors.push("Cursor discovery unavailable"),
        }
    }
    let grok = grok_root();
    if grok.exists() {
        match crate::grok::discovery::sessions(&grok) {
            Ok(items) => sessions.extend(items),
            Err(_) => errors.push("Grok local discovery unavailable"),
        }
    }
    for root in antigravity_roots() {
        if root.exists() {
            match crate::antigravity::discovery::sessions(&root) {
                Ok(items) => sessions.extend(items),
                Err(_) => errors.push("Antigravity local discovery unavailable"),
            }
        }
    }
    let claude = claude_root();
    if claude.exists() {
        match crate::claude::discovery::sessions(&claude) {
            Ok(items) => sessions.extend(items),
            Err(_) => errors.push("Claude Code local discovery unavailable"),
        }
    }
    for (agent, path) in super::session_databases::configured() {
        if path.exists() {
            match crate::session_database::sessions(&path, agent) {
                Ok(items) => sessions.extend(items),
                Err(_) => errors.push(match agent.kind() {
                    "devin" => "Devin local discovery unavailable",
                    "hermes" => "Hermes local discovery unavailable",
                    _ => "OpenCode local discovery unavailable",
                }),
            }
        }
    }
    let devin = json!({"available":super::session_databases::configured().iter().any(|(agent,path)|agent.kind()=="devin"&&path.is_file()),"observationSupported":true,"scope":"local sessions only"});
    json!({"sessions":sessions,"errors":errors,"devin":devin,"scope":directory,"readOnly":true})
}
