//! Read-only long-form seek diagnostics. This module never provisions the cache root.

use crate::config;
use crate::player::cache_support::{self, CacheRootAvailability, OverrideSource};
use crate::player::long_form_seek::{
    CACHE_SOFT_TARGET_BYTES, CacheEffectiveState, CacheOptionFamily, CacheReason,
    ControllerCapability, FREE_SPACE_RESERVE_BYTES,
};

#[derive(Debug, PartialEq, Eq)]
struct Summary {
    requested: &'static str,
    effective: CacheEffectiveState,
    reason: CacheReason,
    option_family: &'static str,
    override_source: &'static str,
    cache_root: CacheRootAvailability,
}

pub(super) fn print(audio: &config::MpvAudioConfig) {
    let summary = inspect(audio);
    println!("  long-form seek requested: {}", summary.requested);
    println!("  long-form seek effective: {}", summary.effective.id());
    println!("  long-form seek reason: {}", summary.reason.id());
    println!("  long-form seek status source: offline capability inspection");
    println!("  long-form seek option family: {}", summary.option_family);
    println!(
        "  long-form seek custom override: {}",
        summary.override_source
    );
    println!("  long-form seek cache root: {}", summary.cache_root.id());
    println!(
        "  long-form seek soft target: {} MiB",
        CACHE_SOFT_TARGET_BYTES / (1024 * 1024)
    );
    println!(
        "  long-form seek free-space reserve: max({} GiB, 5%)",
        FREE_SPACE_RESERVE_BYTES / (1024 * 1024 * 1024)
    );
}

fn inspect(audio: &config::MpvAudioConfig) -> Summary {
    let env_extra = std::env::var("YTM_MPV_EXTRA").ok();
    let support = cache_support::inspect_cache_support(
        &audio.extra_args,
        crate::paths::cache_dir().as_deref(),
        env_extra.as_deref(),
        crate::player::mpv::flag_supported,
    );
    summarize(audio, support)
}

fn summarize(
    audio: &config::MpvAudioConfig,
    support: cache_support::StaticCacheSupport,
) -> Summary {
    let (effective, reason) = match support.capability {
        ControllerCapability::Available(_) => (CacheEffectiveState::NoMedia, CacheReason::NoMedia),
        ControllerCapability::Overridden => (
            CacheEffectiveState::Overridden,
            CacheReason::CustomMpvOverride,
        ),
        ControllerCapability::Unavailable(reason) => (CacheEffectiveState::Unavailable, reason),
    };
    Summary {
        requested: audio.long_form_seek_optimization.id(),
        effective,
        reason,
        option_family: match support.option_family {
            Some(CacheOptionFamily::Modern) => "modern",
            Some(CacheOptionFamily::Legacy) => "legacy",
            None => "unsupported",
        },
        override_source: match support.override_source {
            Some(OverrideSource::Config) => "config",
            Some(OverrideSource::Environment) => "environment",
            None => "none",
        },
        cache_root: support.cache_root,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_uses_real_override_parser_without_retaining_values() {
        let audio = config::MpvAudioConfig {
            extra_args: vec!["--demuxer-cache-dir=/private/signed-token".to_owned()],
            ..config::MpvAudioConfig::default()
        };
        let support = cache_support::inspect_cache_support(
            &audio.extra_args,
            crate::paths::cache_dir().as_deref(),
            None,
            |_| true,
        );
        assert_eq!(support.override_source, Some(OverrideSource::Config));
        assert_eq!(support.capability, ControllerCapability::Overridden);
        let summary = summarize(&audio, support);
        assert_eq!(summary.effective, CacheEffectiveState::Overridden);
        assert_eq!(summary.reason, CacheReason::CustomMpvOverride);
        assert_eq!(summary.override_source, "config");
    }

    #[test]
    fn offline_summary_reports_capability_fallbacks_instead_of_claiming_runtime_state() {
        let audio = config::MpvAudioConfig::default();
        let available = summarize(
            &audio,
            cache_support::StaticCacheSupport {
                capability: ControllerCapability::Available(CacheOptionFamily::Modern),
                option_family: Some(CacheOptionFamily::Modern),
                override_source: None,
                cache_root: CacheRootAvailability::Available,
            },
        );
        assert_eq!(available.effective, CacheEffectiveState::NoMedia);
        assert_eq!(available.reason, CacheReason::NoMedia);

        let unavailable = summarize(
            &audio,
            cache_support::StaticCacheSupport {
                capability: ControllerCapability::Unavailable(CacheReason::ReadOnlyInstance),
                option_family: Some(CacheOptionFamily::Legacy),
                override_source: None,
                cache_root: CacheRootAvailability::ReadOnly,
            },
        );
        assert_eq!(unavailable.effective, CacheEffectiveState::Unavailable);
        assert_eq!(unavailable.reason, CacheReason::ReadOnlyInstance);
        assert_eq!(unavailable.cache_root, CacheRootAvailability::ReadOnly);
    }
}
