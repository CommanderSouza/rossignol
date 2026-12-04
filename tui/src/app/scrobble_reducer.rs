//! Scrobble actor event handling.

use super::*;

impl App {
    /// Auth-flow progress and service-health notices from the scrobble actor.
    pub(in crate::app) fn on_scrobble_event(
        &mut self,
        event: crate::scrobble::ScrobbleEvent,
    ) -> Vec<Cmd> {
        use crate::scrobble::ScrobbleEvent;
        self.dirty = true;
        match event {
            ScrobbleEvent::OpenSubsonic { .. } => {
                // The runtime owner intercepts this durable work item before App reduction.
                Vec::new()
            }
            ScrobbleEvent::AuthUrl(url) => {
                let opened = crate::util::browser::open_in_browser_checked(&url);
                // Also copy the URL: xdg-open can fail silently (e.g. a Flatpak
                // browser the cleared env can't resolve), and this is the only
                // path that would otherwise leave the user no way to reach the
                // approval page.
                copy_to_clipboard(&url);
                self.status.text = if opened.launched() {
                    "Approve Rossignol in the browser (link copied as fallback)".to_owned()
                } else {
                    "Could not open browser; link copied. Paste it manually or run `ytt doctor --verbose`."
                    .to_owned()
                };
                self.status.kind = StatusKind::Info;
                Vec::new()
            }
            ScrobbleEvent::AuthDone {
                username,
                session_key,
            } => {
                self.config.scrobble.lastfm.session_key = Some(session_key.clone());
                self.config.scrobble.lastfm.username = Some(username.clone());
                // Mirror into the open draft too, or closing settings would clobber the
                // fresh session with the stale pre-connect values.
                if let Some(st) = self.settings.as_mut() {
                    st.draft.lastfm_session_key = session_key;
                    st.draft.lastfm_username = username.clone();
                }
                self.status.text = format!("Last.fm connected as {username}");
                self.status.kind = StatusKind::Info;
                vec![
                    Cmd::Persist(PersistCmd::Config(Box::new(self.config.clone()))),
                    Cmd::Scrobble(ScrobbleCmd::Reconfigure(Box::new(
                        self.config.scrobble_settings(),
                    ))),
                ]
            }
            ScrobbleEvent::AuthFailed(error) => {
                let error = crate::util::sanitize::sanitize_error_text(error);
                self.status.text = format!("{}: {error}", "Last.fm authorization failed");
                self.status.kind = StatusKind::Error;
                Vec::new()
            }
            ScrobbleEvent::SessionInvalid(kind) => {
                self.status.text = format!(
                    "{} session expired — reconnect in Settings › Accounts",
                    kind.label()
                );
                self.status.kind = StatusKind::Error;
                Vec::new()
            }
            ScrobbleEvent::QueueStalled { pending } => {
                self.status.text = if pending == 0 {
                    "Scrobble storage recovered; retained listens were saved".to_owned()
                } else {
                    format!("{pending} scrobbles waiting to be delivered")
                };
                self.status.kind = StatusKind::Info;
                Vec::new()
            }
            ScrobbleEvent::QueueDropped { dropped } => {
                self.status.text = {
                    format!("Offline scrobble queue was full; dropped {dropped} oldest scrobbles")
                };
                self.status.kind = StatusKind::Error;
                Vec::new()
            }
        }
    }
}
