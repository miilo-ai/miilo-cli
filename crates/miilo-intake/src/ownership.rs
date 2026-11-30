//! Explicit manual ownership; observed links never enroll an executor.
use crate::domain::Entry;
use miilo_adapter_sdk::intake::*;
pub fn link(url: &str) -> Result<WorkLink, String> {
    WorkLink::from_url(url, LinkProvenance::OwnerConfirmed).map_err(Into::into)
}
pub fn context(entry: &Entry) -> WorkContext {
    WorkContext {
        version: 1,
        owner: if entry.decision == DecisionState::Accepted {
            WorkOwner::Factory
        } else if entry.manual {
            WorkOwner::Manual
        } else {
            WorkOwner::Unclaimed
        },
        source_status: None,
        source_category: SourceCategory::Unknown,
        links_status: LinksStatus::NotSupported,
        links: entry.manual_link.clone().into_iter().collect(),
    }
}
