//! Per-turn approval preferences. Never change the provider sandbox or widen access mode.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode {
    Manual,
    #[default]
    Smart,
    All,
}

pub fn allow_action(
    mode: ApprovalMode,
    safe: bool,
    agent: &str,
    workspace: &str,
    detail: &str,
    cancel: &AtomicBool,
) -> bool {
    if cancel.load(Ordering::Acquire) {
        return false;
    }
    if mode == ApprovalMode::All || (mode == ApprovalMode::Smart && safe) {
        return true;
    }
    let clean = super::stream::redact_secrets(detail);
    let (clean, _) = super::stream::truncate_utf8(&clean, 8192);
    let answer = rfd::MessageDialog::new()
        .set_title("Tandem action approval")
        .set_description(format!("{agent} requests an action in:\n{workspace}\n\n{clean}\n\nAllow this action once? Existing sandbox restrictions remain."))
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    answer == rfd::MessageDialogResult::Yes && !cancel.load(Ordering::Acquire)
}
