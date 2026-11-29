use super::{PathBuf, env, home};
use crate::session_database::Agent;
pub(super) fn configured() -> Vec<(Agent, PathBuf)> {
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"));
    [
        (
            Agent::Hermes,
            "MIILO_HERMES_DB",
            env::var_os("HERMES_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".hermes"))
                .join("state.db"),
        ),
        (
            Agent::OpenCode,
            "MIILO_OPENCODE_DB",
            data.join("opencode/opencode.db"),
        ),
        (
            Agent::Devin,
            "MIILO_DEVIN_DB",
            data.join("devin/cli/sessions.db"),
        ),
    ]
    .into_iter()
    .map(|(agent, key, default)| {
        (
            agent,
            env::var_os(key).map(PathBuf::from).unwrap_or(default),
        )
    })
    .collect()
}
pub(super) const SERVICE_VARIABLES: &[&str] = &[
    "CODEX_HOME",
    "MIILO_CURSOR_PROJECTS",
    "XDG_STATE_HOME",
    "XDG_DATA_HOME",
    "MIILO_OPENCODE_DB",
    "MIILO_DEVIN_DB",
    "CLAUDE_CONFIG_DIR",
    "GROK_HOME",
    "MIILO_ANTIGRAVITY_HOME",
    "MIILO_ANTIGRAVITY_EXTRA_HOMES",
    "HERMES_HOME",
    "MIILO_HERMES_DB",
];
