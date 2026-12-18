//! Private newline-delimited StreamController transport.

use std::io;
use std::os::fd::AsFd;
use std::sync::Arc;

use anyhow::Context;
use futures_util::stream;
use sd_protocol::Outbound;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Interest};
use tokio::net::unix::pipe;
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::{mpsc, Notify};
use tokio_tungstenite::tungstenite::Message;

use crate::deck::{DeckHandle, Plugin};
use crate::log::Logger;
use crate::outbound::{self, ControlSender};

const MAX_FRAME: usize = 1024 * 1024;
const CONTROL_QUEUE_DEPTH: usize = 128;

pub async fn run() -> anyhow::Result<()> {
    // Unlike Tokio's stdio handles, these pipes do not block runtime shutdown.
    let stdin = pipe::Receiver::from_owned_fd(io::stdin().as_fd().try_clone_to_owned()?)
        .context("StreamController stdin must be a private pipe")?;
    let mut stdout = pipe::Sender::from_owned_fd(io::stdout().as_fd().try_clone_to_owned()?)
        .context("StreamController stdout must be a private pipe")?;
    let stdout_watch = pipe::Sender::from_owned_fd(stdout.as_fd().try_clone_to_owned()?)?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    crate::render::art::set_host_asset_dir(std::env::current_dir()?);

    let overflow = Arc::new(Notify::new());
    let (control, control_rx) = mpsc::channel(CONTROL_QUEUE_DEPTH);
    let (render, render_rx) = mpsc::channel(outbound::RENDER_QUEUE_DEPTH);
    let out = ControlSender::StreamController(control, Arc::clone(&overflow));
    let logger = Arc::new(Logger::with_sender(out.clone()));
    let plugin = Plugin::new_streamcontroller(DeckHandle::with_sender(out, Arc::clone(&logger)));
    let coalescer = outbound::spawn(plugin.outbox(), render, logger);
    plugin.request_global_settings();

    let events = stream::try_unfold(BufReader::new(stdin), |mut lines| async move {
        Ok::<_, io::Error>(
            read_frame(&mut lines)
                .await?
                .map(|text| (Message::text(text), lines)),
        )
    });

    let result = tokio::select! {
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
        result = stdout_watch.ready(Interest::ERROR) => result.map(|_| ()).map_err(Into::into),
        _ = overflow.notified() => Err(anyhow::anyhow!("StreamController control queue is full")),
        result = plugin.run_events(events) => result,
        result = write_frames(&mut stdout, control_rx, render_rx) => match result {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            Err(error) => Err(error).context("could not write a StreamController frame"),
        },
    };
    coalescer.abort();
    result
}

async fn read_frame(reader: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Option<String>> {
    let mut frame = Vec::new();
    let count = reader
        .take(u64::try_from(MAX_FRAME + 1).expect("frame limit fits"))
        .read_until(b'\n', &mut frame)
        .await?;
    if count > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "stdio frame too large",
        ));
    }
    if frame.last() != Some(&b'\n') {
        return Ok(None);
    }
    frame.pop();
    String::from_utf8(frame)
        .map(Some)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "stdio frame is not UTF-8"))
}

async fn write_frames(
    stdout: &mut pipe::Sender,
    mut control: mpsc::Receiver<Outbound>,
    mut render: mpsc::Receiver<Outbound>,
) -> io::Result<()> {
    loop {
        let command = tokio::select! {
            biased;
            command = control.recv() => command,
            command = render.recv() => command,
        };
        let Some(command) = command else {
            return Ok(());
        };
        if let Ok(mut json) = command.to_json() {
            json.push('\n');
            stdout.write_all(json.as_bytes()).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{timeout, Duration};

    #[tokio::test]
    async fn only_complete_utf8_lines_are_delivered() {
        let mut lines = "one\ncafé\r\nincomplete".as_bytes();
        assert_eq!(
            read_frame(&mut lines).await.unwrap().as_deref(),
            Some("one")
        );
        assert_eq!(
            read_frame(&mut lines).await.unwrap().as_deref(),
            Some("café\r")
        );
        assert_eq!(read_frame(&mut lines).await.unwrap(), None);
        assert_eq!(
            read_frame(&mut &[0xff, b'\n'][..])
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[tokio::test]
    async fn an_oversized_unterminated_line_stops_at_the_limit() {
        let bytes = vec![b'x'; MAX_FRAME + 16];
        let mut lines = bytes.as_slice();
        assert_eq!(
            read_frame(&mut lines).await.unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(lines.len(), 15);
    }

    #[tokio::test]
    async fn dropping_the_reader_wakes_an_idle_pending_writer() {
        let (sender, receiver) = pipe::pipe().unwrap();
        drop(receiver);
        let ready = timeout(Duration::from_secs(2), sender.ready(Interest::ERROR))
            .await
            .expect("broken pipe must wake the writer")
            .unwrap();
        assert!(ready.is_error());
    }
}
