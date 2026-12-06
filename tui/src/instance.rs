//! Single-instance guard and the hand-off of files to the running player.
//!
//! The first interactive launch binds a private Unix socket in the app runtime directory. A
//! later launch finds it alive, sends the audio files or folders it was started with, and
//! exits; the running player queues them. The socket carries nothing else.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::tokio::{Listener, Stream};
use interprocess::local_socket::{GenericFilePath, ListenerOptions};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

use crate::util::runtime;

const IO_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_MESSAGE_BYTES: u64 = 256 * 1024;
const MAX_PATHS: usize = 1024;
const ACK: &[u8] = b"ok\n";

#[derive(Serialize, Deserialize)]
struct OpenFiles {
    open: Vec<PathBuf>,
}

/// What the single-instance guard decided for this launch.
pub enum Claim {
    /// No other player is running; this process owns the socket.
    Primary(InstanceSocket),
    /// A live player already owns the socket.
    AlreadyRunning,
    /// The socket could not be set up; run as an ordinary player without hand-off.
    Unavailable,
}

/// The bound hand-off socket of the running player.
pub struct InstanceSocket {
    listener: Option<Listener>,
    path: PathBuf,
}

fn socket_path() -> io::Result<PathBuf> {
    Ok(runtime::app_runtime_dir()?.join(format!(
        "rossignol-instance-{}.sock",
        runtime::filesystem_user_tag()
    )))
}

fn socket_name(path: &std::path::Path) -> io::Result<interprocess::local_socket::Name<'_>> {
    path.to_fs_name::<GenericFilePath>()
}

async fn probe_alive(path: &std::path::Path) -> bool {
    let Ok(name) = socket_name(path) else {
        return false;
    };
    matches!(timeout(IO_TIMEOUT, Stream::connect(name)).await, Ok(Ok(_)))
}

fn bind(path: &std::path::Path) -> io::Result<Listener> {
    // No unlink-on-drop: `InstanceGuard` is the one place that removes the socket file.
    ListenerOptions::new()
        .name(socket_name(path)?)
        .reclaim_name(false)
        .create_tokio()
}

/// Decide whether this launch is the player or a second launch.
///
/// `new_instance` (`--new-instance`) skips the guard entirely: it runs beside the player and
/// binds nothing.
pub async fn claim(new_instance: bool) -> Claim {
    if new_instance {
        return Claim::Unavailable;
    }
    match socket_path() {
        Ok(path) => claim_at(path).await,
        Err(error) => {
            tracing::warn!(%error, "instance: no runtime directory; file hand-off unavailable");
            Claim::Unavailable
        }
    }
}

async fn claim_at(path: PathBuf) -> Claim {
    if probe_alive(&path).await {
        return Claim::AlreadyRunning;
    }
    // Stale or absent: clear a leftover socket file, then bind.
    let _ = std::fs::remove_file(&path);
    match bind(&path) {
        Ok(listener) => Claim::Primary(InstanceSocket {
            listener: Some(listener),
            path,
        }),
        Err(error) if error.kind() == io::ErrorKind::AddrInUse && probe_alive(&path).await => {
            Claim::AlreadyRunning
        }
        Err(error) => {
            tracing::warn!(%error, "instance: could not bind the socket; file hand-off unavailable");
            Claim::Unavailable
        }
    }
}

impl InstanceSocket {
    /// Start accepting hand-offs. `deliver` receives each batch of paths and returns false once
    /// the player no longer accepts work.
    pub fn start<F>(mut self, deliver: F) -> InstanceGuard
    where
        F: Fn(Vec<PathBuf>) -> bool + Send + Sync + 'static,
    {
        let listener = self
            .listener
            .take()
            .expect("an instance socket can only be started once");
        let deliver = Arc::new(deliver);
        let task = tokio::spawn(async move {
            loop {
                let Ok(stream) = listener.accept().await else {
                    // A failed accept (for example out of descriptors) must not spin.
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let deliver = Arc::clone(&deliver);
                tokio::spawn(async move {
                    let _ = timeout(IO_TIMEOUT, serve(stream, deliver)).await;
                });
            }
        });
        InstanceGuard {
            path: std::mem::take(&mut self.path),
            task: Some(task),
        }
    }
}

impl Drop for InstanceSocket {
    fn drop(&mut self) {
        if self.listener.take().is_some() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

async fn serve<F>(mut stream: Stream, deliver: Arc<F>) -> io::Result<()>
where
    F: Fn(Vec<PathBuf>) -> bool,
{
    // One JSON line in, one acknowledgement line out.
    let mut raw = Vec::new();
    tokio::io::BufReader::new((&mut stream).take(MAX_MESSAGE_BYTES))
        .read_until(b'\n', &mut raw)
        .await?;
    let Ok(message) = serde_json::from_slice::<OpenFiles>(&raw) else {
        return Ok(());
    };
    let paths: Vec<PathBuf> = message
        .open
        .into_iter()
        .filter(|path| path.is_absolute())
        .take(MAX_PATHS)
        .collect();
    if !paths.is_empty() && deliver(paths) {
        stream.write_all(ACK).await?;
    }
    stream.flush().await
}

/// Removes the socket file when the player exits.
pub struct InstanceGuard {
    path: PathBuf,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Send `paths` to the running player. Returns once it has accepted them.
pub async fn hand_off(paths: &[PathBuf]) -> io::Result<()> {
    hand_off_to(&socket_path()?, paths).await
}

async fn hand_off_to(path: &std::path::Path, paths: &[PathBuf]) -> io::Result<()> {
    let mut message = serde_json::to_vec(&OpenFiles {
        open: paths.to_vec(),
    })
    .map_err(io::Error::other)?;
    message.push(b'\n');
    let exchange = async {
        let mut stream = Stream::connect(socket_name(path)?).await?;
        stream.write_all(&message).await?;
        let mut reply = Vec::new();
        tokio::io::BufReader::new((&mut stream).take(16))
            .read_until(b'\n', &mut reply)
            .await?;
        if reply == ACK {
            Ok(())
        } else {
            Err(io::Error::other(
                "the running player did not accept the files",
            ))
        }
    };
    timeout(IO_TIMEOUT, exchange)
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_socket(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rossignol-instance-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("i.sock")
    }

    #[tokio::test]
    async fn a_second_launch_hands_its_files_to_the_first() {
        let path = scratch_socket("handoff");
        let Claim::Primary(socket) = claim_at(path.clone()).await else {
            panic!("the first launch owns the socket");
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let guard = socket.start(move |paths| tx.send(paths).is_ok());

        assert!(matches!(
            claim_at(path.clone()).await,
            Claim::AlreadyRunning
        ));
        let files = vec![PathBuf::from("/music/a.flac"), PathBuf::from("/music/b")];
        hand_off_to(&path, &files).await.unwrap();
        assert_eq!(rx.recv().await.unwrap(), files);

        drop(guard);
        assert!(!path.exists(), "the guard removes the socket file");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn relative_paths_and_a_missing_player_are_rejected() {
        let path = scratch_socket("reject");
        assert!(
            hand_off_to(&path, &[PathBuf::from("/music/a.flac")])
                .await
                .is_err()
        );

        let Claim::Primary(socket) = claim_at(path.clone()).await else {
            panic!("the first launch owns the socket");
        };
        let _guard = socket.start(|_| true);
        let result = hand_off_to(&path, &[PathBuf::from("relative.flac")]).await;
        assert!(result.is_err(), "a relative path is never delivered");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn a_stale_socket_file_is_replaced_by_the_new_player() {
        let path = scratch_socket("stale");
        std::fs::write(&path, b"").unwrap();
        assert!(matches!(claim_at(path.clone()).await, Claim::Primary(_)));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
