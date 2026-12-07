use super::*;

pub(super) fn load_from_path(path: &std::path::Path) -> Config {
    let recovery = crate::persist::begin_config_recovery(path);
    let base = recovery.read_base(MAX_CONFIG_BYTES);
    load_from_path_after_read(recovery, path, base)
}

#[cfg(test)]
fn load_from_path_using(
    path: &std::path::Path,
    read: impl FnOnce(&std::path::Path, u64) -> std::io::Result<Vec<u8>>,
) -> Config {
    let recovery = crate::persist::begin_config_recovery(path);
    let base = recovery.read_base_with(MAX_CONFIG_BYTES, read);
    load_from_path_after_read(recovery, path, base)
}

fn load_from_path_after_read(
    recovery: crate::persist::ConfigRecoveryGuard,
    path: &std::path::Path,
    base: std::io::Result<Vec<u8>>,
) -> Config {
    let can_persist_default = match base {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                    return recover_value(recovery, value, InstallPolicy::IfChanged);
                }
                safe_fs::backup_aside_secret(path).is_ok()
            }
            Err(_) => safe_fs::backup_aside_secret(path).is_ok(),
        },
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            safe_fs::backup_too_large_secret(path).is_ok()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => safe_fs::backup_unreadable_secret(path).is_ok(),
    };

    let mut cfg = Config::default();
    let value = match serde_json::to_value(&cfg) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(
                error = %error,
                "failed to encode recovered config; keeping the in-memory recovery"
            );
            return cfg;
        }
    };
    if can_persist_default {
        cfg = recover_value(recovery, value, InstallPolicy::Always);
    } else {
        cfg = recover_value(recovery, value, InstallPolicy::Forbidden);
        tracing::error!(
            path = %path.display(),
            "refusing to overwrite unreadable/corrupt config because recovery backup failed"
        );
    }
    cfg
}

/// Replay as raw JSON before typed recovery. This preserves unknown keys in both the
/// primary config and a pending sidecar. A replay is cleared only after its effective raw object is
/// atomically installed; any failed write leaves the old marker/journal available for retry.
#[derive(Clone, Copy)]
enum InstallPolicy {
    Always,
    IfChanged,
    Forbidden,
}

struct PreparedConfigRecovery {
    transaction: crate::persist::ConfigRecoveryTransaction,
    should_install: bool,
}

impl PreparedConfigRecovery {
    fn complete(self) -> serde_json::Value {
        if self.should_install {
            finish_install(self.transaction.install_and_settle())
        } else {
            self.transaction.into_value()
        }
    }

    #[cfg(test)]
    fn complete_with(
        self,
        write: impl FnOnce(&std::path::Path, &serde_json::Value) -> std::io::Result<()>,
    ) -> serde_json::Value {
        if self.should_install {
            finish_install(self.transaction.install_and_settle_with(write))
        } else {
            self.transaction.into_value()
        }
    }
}

fn finish_install((value, result): (serde_json::Value, std::io::Result<()>)) -> serde_json::Value {
    if let Err(error) = result {
        tracing::warn!(
            error = %error,
            "failed to install recovered config snapshot; will retry"
        );
    }
    value
}

fn prepare_recovery(
    recovery: crate::persist::ConfigRecoveryGuard,
    base_value: serde_json::Value,
    policy: InstallPolicy,
) -> PreparedConfigRecovery {
    let recovery = recovery.replay(base_value, MAX_CONFIG_BYTES);
    // The persistence layer validates that a replay is an object before returning it, retaining
    // a rejected scalar/array intent for a future compatible reader.
    let replayed = recovery.has_replayed_candidate();
    let should_install = match policy {
        InstallPolicy::Always => true,
        InstallPolicy::IfChanged => replayed,
        InstallPolicy::Forbidden => false,
    };
    PreparedConfigRecovery {
        transaction: recovery,
        should_install,
    }
}

fn recover_value(
    recovery: crate::persist::ConfigRecoveryGuard,
    value: serde_json::Value,
    policy: InstallPolicy,
) -> Config {
    decode_config(prepare_recovery(recovery, value, policy).complete())
}

#[cfg(test)]
fn recover_value_with_writer(
    recovery: crate::persist::ConfigRecoveryGuard,
    base_value: serde_json::Value,
    policy: InstallPolicy,
    write: impl FnOnce(&std::path::Path, &serde_json::Value) -> std::io::Result<()>,
) -> Config {
    decode_config(prepare_recovery(recovery, base_value, policy).complete_with(write))
}

fn decode_config(value: serde_json::Value) -> Config {
    // Fast path when the schema is current; otherwise keep every field that still fits instead of
    // resetting the whole config. The typed fallback mirrors the raw rule defensively for a value
    // whose marker shape could not be interpreted above.
    serde_json::from_value::<Config>(value.clone())
        .unwrap_or_else(|_| safe_fs::recover_lenient::<Config>(value))
}

#[cfg(test)]
mod tests;
