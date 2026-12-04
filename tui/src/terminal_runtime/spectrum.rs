use std::io::{self, Write};
use std::process::Stdio;

use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStdout, Command};

use crate::app::App;

pub(crate) const BARS: usize = 32;
const CONFIG: &str = "\
[general]\nframerate = 20\nbars = 32\n
[input]\nmethod = pulse\nsource = auto\n
[output]\nmethod = raw\nraw_target = /dev/stdout\ndata_format = binary\nbit_format = 8bit\nchannels = mono\n";

pub(super) struct Spectrum {
    _child: Child,
    output: ChildStdout,
    _config: tempfile::NamedTempFile,
    frame: [u8; BARS],
    filled: usize,
}

impl Spectrum {
    pub(super) fn start() -> io::Result<Self> {
        let mut config = tempfile::NamedTempFile::new()?;
        config.write_all(CONFIG.as_bytes())?;
        let mut child = Command::new("cava")
            .arg("-p")
            .arg(config.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let output = child.stdout.take().expect("Cava stdout is piped");
        Ok(Self {
            _child: child,
            output,
            _config: config,
            frame: [0; BARS],
            filled: 0,
        })
    }

    // Keep a partially read frame across select! cancellations.
    pub(super) async fn next_frame(&mut self) -> io::Result<Option<[u8; BARS]>> {
        while self.filled < BARS {
            let read = self.output.read(&mut self.frame[self.filled..]).await?;
            if read == 0 {
                return Ok(None);
            }
            self.filled += read;
        }
        self.filled = 0;
        Ok(Some(self.frame))
    }
}

pub(super) fn active(app: &App) -> bool {
    app.config.animations.visualizer
        && app.mode == crate::app::Mode::Player
        && app.focused
        && !app.lyrics.visible
        && !app.atlas_active()
        && !app.playback.paused
        && app.queue.current().is_some()
        && app.bridges.ui_tier.get() == crate::ui::layout::UiTier::Full
}
