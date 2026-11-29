use miilo_adapter_sdk::runtime::observation::Observation;
use serde_json::Value;

pub(super) fn apply(row: &Value, state: &mut Observation) {
    let Some(at) = row["created_at"].as_str().and_then(super::index::timestamp) else {
        return;
    };
    // Tool errors/results, user prompts, system content, thinking and unknown types are excluded.
    if row["type"] != "PLANNER_RESPONSE" || row["source"] != "MODEL" || row["status"] != "DONE" {
        return;
    }
    let visible_text = row["content"].as_str().filter(|s| !s.trim().is_empty());
    if let Some(text) = visible_text {
        let text: String = text
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(280)
            .collect();
        state.public_summary = Some(text.clone());
        state.activity(&at, text, "active");
    }
    for call in row["tool_calls"].as_array().into_iter().flatten().take(32) {
        let Some(name) = call["name"].as_str() else {
            continue;
        };
        let name: String = name
            .chars()
            .filter(|c| c.is_alphanumeric() || "_./-".contains(*c))
            .take(80)
            .collect();
        if !name.is_empty() {
            let summary = format!("Tool started: {name}");
            if visible_text.is_none() {
                // Snapshot summaries prefer public_summary; do not leave an old
                // reply masking a new tool-only step.
                state.public_summary = Some(summary.clone());
            }
            state.activity(&at, summary, "active");
        }
    }
}
