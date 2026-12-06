//! Native desktop notifications.
//!
//! The second-launch path uses this to tell the user that Rossignol is already running when the
//! new process has no terminal to print to. Delivery is best-effort through `notify-rust`.

fn show_native(title: &str, body: &str) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut n = notify_rust::Notification::new();
        n.appname("Rossignol").summary(title).body(body);
        let _ = n.show();
    }));
}

/// Show a native toast on the calling thread: `show()` completes (or fails) before this returns.
/// The second-launch no-tty path exits the process immediately afterwards, so a detached notify
/// thread would be killed before the D-Bus round-trip finishes and the toast would vanish.
/// The macOS `NSUserNotification` backend can panic on some OS versions, which `panic = "abort"`
/// builds cannot contain, so those builds skip the native toast.
pub(crate) fn emit_native_notification_blocking(title: &str, body: &str) {
    show_native(title, body);
}
