//! Privacy-safe presentation state for the Sync settings tab.
//!
//! This module deliberately has no endpoint, credential, recovery identity, pairing secret, or
//! filesystem-path field. Network workers keep those values in their short-lived request state
//! and project only these typed summaries into the renderer.

use crate::personal_state::DeviceRecord;
use crate::sync::{
    SyncAuditAction, SyncAuditEntry, SyncAuditOutcome, SyncFailureKind, SyncHealthState,
};

/// The Sync tab's current screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SyncDisplayPage {
    #[default]
    Status,
    Create,
    Join,
    PairDevice,
    MergePreview,
    Devices,
    Recovery,
    Activity,
    RevokeDevice,
}

impl SyncDisplayPage {
    pub fn title(self) -> &'static str {
        match self {
            Self::Status => "Personal sync",
            Self::Create => "Set up personal sync",
            Self::Join => "Join personal sync",
            Self::PairDevice => "Add a device",
            Self::MergePreview => "Review changes",
            Self::Devices => "Devices",
            Self::Recovery => "Recovery",
            Self::Activity => "Sync activity",
            Self::RevokeDevice => "Remove device",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Status => "Your listening data stays available on this device.",
            Self::Create => "Save a recovery kit before connecting another device.",
            Self::Join => "Enter the connection details and one-time code from an approved device.",
            Self::PairDevice => {
                "The code expires after 10 minutes. Review the device before approving it."
            }
            Self::MergePreview => "The first merge keeps both sides. Nothing is deleted.",
            Self::Devices => "Only remove a device you no longer trust or use.",
            Self::Recovery => "Keep the recovery kit separate from your sync password.",
            Self::Activity => {
                "Recent results are shown without passwords, addresses, or file locations."
            }
            Self::RevokeDevice => "Removed devices cannot receive future changes.",
        }
    }
}

/// Stable actions a Sync row can invoke. Secret-bearing form values live outside this model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncRowAction {
    Create,
    Join,
    SyncNow,
    Retry,
    ResumeConnection,
    ReenterConnection,
    DiscardConnection,
    ReviewDevice,
    ReviewMerge,
    ViewMergeResult,
    AddDevice,
    Devices,
    Recovery,
    Activity,
    SaveRecoveryKit,
    ApproveDevice,
    RejectDevice,
    ApplyMerge,
    RemoveDevice,
    ConfirmRemoveDevice,
    Back,
}

impl SyncRowAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Create => "Create encrypted sync",
            Self::Join => "Join existing sync",
            Self::SyncNow => "Sync now",
            Self::Retry => "Retry",
            Self::ResumeConnection => "Continue saved connection",
            Self::ReenterConnection => "Enter connection details again",
            Self::DiscardConnection => "Discard unfinished connection",
            Self::ReviewDevice => "Review device",
            Self::ReviewMerge => "Review changes",
            Self::ViewMergeResult => "View merge result",
            Self::AddDevice => "Add device",
            Self::Devices => "Devices & recovery",
            Self::Recovery => "Recovery",
            Self::Activity => "View sync activity",
            Self::SaveRecoveryKit => "Save recovery kit",
            Self::ApproveDevice => "Approve device",
            Self::RejectDevice => "Reject device",
            Self::ApplyMerge => "Merge these changes",
            Self::RemoveDevice => "Remove device",
            Self::ConfirmRemoveDevice => "Remove this device",
            Self::Back => "Back",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncNotice {
    RecoveryKitRequired,
    WaitingForDevice,
    FirstMergeKeepsEverything,
    NeedsCleanup,
    DeviceRevoked,
    RecoveryKitSaved,
    NoOtherDevices,
    NoActivity,
}

impl SyncNotice {
    pub fn label(self) -> &'static str {
        match self {
            Self::RecoveryKitRequired => "Save and confirm your recovery kit to finish setup.",
            Self::WaitingForDevice => "Waiting for the other device…",
            Self::FirstMergeKeepsEverything => "Both sides will be kept. Nothing will be deleted.",
            Self::NeedsCleanup => {
                "A connection did not finish. Local listening data is safe. Try the saved connection or enter the same details again."
            }
            Self::DeviceRevoked => {
                "This device was removed from sync. Its local listening data was not deleted."
            }
            Self::RecoveryKitSaved => "Recovery kit saved",
            Self::NoOtherDevices => "No other connected devices",
            Self::NoActivity => "No sync activity yet",
        }
    }
}

/// A single device projected for display. Values are normalized to bounded, single-line text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncDeviceRow {
    name: String,
    fingerprint: String,
    pub current: bool,
    pub active: bool,
}

impl SyncDeviceRow {
    pub fn new(name: &str, fingerprint: &str, current: bool, active: bool) -> Self {
        Self {
            name: safe_one_line(name, 80, "Unnamed device"),
            fingerprint: safe_one_line(fingerprint, 96, "—"),
            current,
            active,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

/// A redacted activity row. Counts and typed outcomes are safe to retain in Settings state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncAuditRow {
    pub at_unix: i64,
    pub action: SyncAuditAction,
    pub outcome: SyncAuditOutcome,
    pub failure: Option<SyncFailureKind>,
    pub local_changes: usize,
    pub remote_changes: usize,
}

impl From<&SyncAuditEntry> for SyncAuditRow {
    fn from(entry: &SyncAuditEntry) -> Self {
        Self {
            at_unix: entry.at_unix,
            action: entry.action,
            outcome: entry.outcome,
            failure: entry.failure,
            local_changes: entry.local_operations,
            remote_changes: entry.remote_operations,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncMergeSummary {
    pub local_changes: usize,
    pub remote_changes: usize,
    pub duplicates_skipped: usize,
}

/// A presentation row. It contains no arbitrary endpoint, path, credential, or error string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncRow {
    Action(SyncRowAction),
    Device(SyncDeviceRow),
    Audit(SyncAuditRow),
    MergeSummary(SyncMergeSummary),
    Notice(SyncNotice),
}

/// Cloneable, redacted snapshot consumed by the Sync settings renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncSettingsModel {
    pub page: SyncDisplayPage,
    pub health: SyncHealthState,
    pub failure: Option<SyncFailureKind>,
    pub configured: bool,
    pub busy: bool,
    pub selected: usize,
    pub rows: Vec<SyncRow>,
}

impl Default for SyncSettingsModel {
    fn default() -> Self {
        Self::off()
    }
}

impl SyncSettingsModel {
    pub fn off() -> Self {
        Self {
            page: SyncDisplayPage::Status,
            health: SyncHealthState::Off,
            failure: None,
            configured: false,
            busy: false,
            selected: 0,
            rows: vec![
                SyncRow::Action(SyncRowAction::Create),
                SyncRow::Action(SyncRowAction::Join),
            ],
        }
    }

    pub fn configured(health: SyncHealthState, failure: Option<SyncFailureKind>) -> Self {
        let mut rows = Vec::new();
        if let Some(failure) = failure {
            rows.push(SyncRow::Action(failure_action(failure)));
        }
        rows.extend([
            SyncRow::Action(SyncRowAction::SyncNow),
            SyncRow::Action(SyncRowAction::AddDevice),
            SyncRow::Action(SyncRowAction::Devices),
            SyncRow::Action(SyncRowAction::Activity),
        ]);
        Self {
            page: SyncDisplayPage::Status,
            health,
            failure,
            configured: true,
            busy: health == SyncHealthState::Syncing,
            selected: 0,
            rows,
        }
    }

    pub fn selected(&self) -> Option<usize> {
        (!self.rows.is_empty()).then(|| self.selected.min(self.rows.len() - 1))
    }
}

fn failure_action(failure: SyncFailureKind) -> SyncRowAction {
    match failure {
        SyncFailureKind::RemoteChanged => SyncRowAction::ViewMergeResult,
        SyncFailureKind::DeviceApproval => SyncRowAction::ReviewDevice,
        SyncFailureKind::InvalidRemoteData | SyncFailureKind::Storage => SyncRowAction::Activity,
        SyncFailureKind::Authentication
        | SyncFailureKind::Certificate
        | SyncFailureKind::Offline
        | SyncFailureKind::LocalStateChanged => SyncRowAction::Retry,
    }
}

pub fn health_label(state: SyncHealthState) -> &'static str {
    match state {
        SyncHealthState::Off => "Off",
        SyncHealthState::UpToDate => "Up to date",
        SyncHealthState::Syncing => "Syncing",
        SyncHealthState::OfflineWillRetry => "Offline — will retry",
        SyncHealthState::NeedsAttention => "Needs attention",
    }
}

pub fn failure_label(failure: SyncFailureKind) -> &'static str {
    match failure {
        SyncFailureKind::Authentication => "The password needs updating",
        SyncFailureKind::Certificate => "The certificate needs attention",
        SyncFailureKind::Offline => "Sync storage cannot be reached",
        SyncFailureKind::RemoteChanged => "New changes were found",
        SyncFailureKind::DeviceApproval => "A device is waiting for approval",
        SyncFailureKind::InvalidRemoteData => "Sync data needs review",
        SyncFailureKind::LocalStateChanged => "Local changes arrived during sync",
        SyncFailureKind::Storage => "Sync files need review",
    }
}

pub fn failure_recovery_label(failure: SyncFailureKind) -> &'static str {
    match failure {
        SyncFailureKind::Authentication
        | SyncFailureKind::Certificate
        | SyncFailureKind::Offline
        | SyncFailureKind::LocalStateChanged => "Retry",
        SyncFailureKind::RemoteChanged => "View merge result",
        SyncFailureKind::DeviceApproval => "Review device",
        SyncFailureKind::InvalidRemoteData | SyncFailureKind::Storage => "Review sync activity",
    }
}

pub fn audit_action_label(action: SyncAuditAction) -> &'static str {
    match action {
        SyncAuditAction::Setup => "Personal sync was set up",
        SyncAuditAction::ManualSync => "Personal data was synced",
        SyncAuditAction::AutomaticSync => "Personal data was synced automatically",
        SyncAuditAction::PairCreate => "A device connection was started",
        SyncAuditAction::PairJoin => "This device joined personal sync",
        SyncAuditAction::RevokeDevice => "A device was removed",
        SyncAuditAction::RecoveryExport => "A recovery kit was saved",
    }
}

pub fn audit_outcome_label(outcome: SyncAuditOutcome) -> &'static str {
    match outcome {
        SyncAuditOutcome::Succeeded => "Completed",
        SyncAuditOutcome::NoChanges => "No changes",
        SyncAuditOutcome::Failed => "Needs attention",
    }
}

fn safe_one_line(value: &str, max_chars: usize, fallback: &'static str) -> String {
    let value: String = value
        .chars()
        .filter(|character| !DeviceRecord::is_forbidden_name_char(*character))
        .take(max_chars)
        .collect();
    let value = value.trim();
    if value.is_empty() {
        fallback.to_owned()
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn labels_are_localized_for_all_public_sync_states() {
        let _guard = crate::i18n::lock_for_test();
        for language in [Language::English, Language::Korean, Language::Japanese] {
            crate::i18n::set_language(language);
            for state in [
                SyncHealthState::Off,
                SyncHealthState::UpToDate,
                SyncHealthState::Syncing,
                SyncHealthState::OfflineWillRetry,
                SyncHealthState::NeedsAttention,
            ] {
                assert!(!health_label(state).is_empty());
            }
            for failure in [
                SyncFailureKind::Authentication,
                SyncFailureKind::Certificate,
                SyncFailureKind::Offline,
                SyncFailureKind::RemoteChanged,
                SyncFailureKind::DeviceApproval,
                SyncFailureKind::InvalidRemoteData,
                SyncFailureKind::LocalStateChanged,
                SyncFailureKind::Storage,
            ] {
                assert!(!failure_label(failure).is_empty());
                assert!(!failure_recovery_label(failure).is_empty());
            }
            for action in [
                SyncRowAction::ResumeConnection,
                SyncRowAction::ReenterConnection,
                SyncRowAction::DiscardConnection,
            ] {
                assert!(!action.label().is_empty());
            }
            assert!(!SyncNotice::NeedsCleanup.label().is_empty());
        }
    }

    #[test]
    fn device_rows_are_bounded_single_line_display_values() {
        let row = SyncDeviceRow::new(" living\nroom\u{7} ", &"a".repeat(120), false, true);
        assert_eq!(row.name(), "livingroom");
        assert_eq!(row.fingerprint().chars().count(), 96);
        assert!(!row.name().chars().any(char::is_control));
    }

    #[test]
    fn device_rows_remove_every_forbidden_format_character_and_controls() {
        for character in [
            '\u{061c}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}', '\u{200f}', '\u{202a}',
            '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}',
            '\u{2069}', '\u{feff}', '\0', '\n', '\u{007f}', '\u{0085}',
        ] {
            let row =
                SyncDeviceRow::new(&format!("safe{character}name"), "fingerprint", false, true);
            assert_eq!(
                row.name(),
                "safename",
                "U+{:04X} must be removed",
                u32::from(character)
            );
        }
    }

    #[test]
    fn default_model_contains_no_free_form_values() {
        let model = SyncSettingsModel::default();
        assert_eq!(model.health, SyncHealthState::Off);
        assert!(
            model
                .rows
                .iter()
                .all(|row| matches!(row, SyncRow::Action(_)))
        );
        assert_eq!(model.selected(), Some(0));
    }
}
