//! Local fake game for StreamController smoke tests.
//! Prints JSON lines for the bound socket and admitted triggers; stdin EOF stops it.

use std::io::{self, Write};
use std::time::Duration;

use sc_telemetry_mock::{sample_frames, MockServer};
use serde_json::{json, Value};
use tokio::io::AsyncReadExt;

fn report(event: Value) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{event}")?;
    stdout.flush()
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mock = MockServer::builder()
        .passphrase("streamcontroller-test")
        .actions([("v_lights", "lights_controller")])
        .frames(sample_frames(100))
        .interval(Duration::from_millis(100))
        .start()
        .await;
    report(json!({
        "event": "bound",
        "host": mock.addr().ip(),
        "port": mock.addr().port(),
    }))?;

    let eof = async {
        let mut stdin = tokio::io::stdin();
        let mut buf = [0; 1024];
        loop {
            if stdin.read(&mut buf).await? == 0 {
                return Ok::<(), io::Error>(());
            }
        }
    };
    tokio::pin!(eof);
    let mut interval = tokio::time::interval(Duration::from_millis(25));
    let mut reported = 0;
    loop {
        tokio::select! {
            done = &mut eof => {
                done?;
                break;
            }
            _ = interval.tick() => {
                let counters = mock.counters();
                for action in &counters.trigger_calls[reported..] {
                    report(json!({"event": "trigger", "action": action, "status": "ok"}))?;
                }
                reported = counters.trigger_calls.len();
            }
        }
    }
    Ok(())
}
