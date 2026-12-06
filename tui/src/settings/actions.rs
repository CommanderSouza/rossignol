/// How a field is edited / rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// Free text edited in-place (paths). Enter toggles edit mode.
    Text,
    /// On/off, flipped with ←/→ or Enter.
    Toggle,
    /// A value cycled through a set with ←/→.
    Select,
    /// A numeric value nudged with ←/→.
    Slider,
    /// A pressable action (no value); Enter/Confirm triggers it.
    Button,
}

/// Progress shown by the Settings personal-data export row.
///
/// Detailed success paths and errors belong in the Settings status line; this compact state
/// keeps the row useful in narrow terminals and gives the reducer one source of truth for
/// suppressing duplicate activation while an export is running.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PersonalDataExportStatus {
    #[default]
    Idle,
    Exporting,
    Succeeded,
    Failed,
}

impl PersonalDataExportStatus {
    pub fn from_busy(busy: bool) -> Self {
        if busy { Self::Exporting } else { Self::Idle }
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Exporting)
    }

    pub fn value_display(&self) -> String {
        match self {
            Self::Idle => "↵ Export to Downloads".to_owned(),
            Self::Exporting => "Exporting…".to_owned(),
            Self::Succeeded => "✓ Exported".to_owned(),
            Self::Failed => "Failed · ↵ retry".to_owned(),
        }
    }
}
