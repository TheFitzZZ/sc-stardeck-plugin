use std::sync::Arc;

use sc_streamdeck::{
    deck::{spawn_writer, DeckHandle, Plugin},
    log::Logger,
    outbound,
};
use sd_protocol::PluginArgs;
use tokio::sync::mpsc::{channel, unbounded_channel};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut launch = std::env::args().skip(1).peekable();
    if launch
        .peek()
        .is_some_and(|arg| arg == "--streamcontroller-stdio")
    {
        anyhow::ensure!(
            launch.nth(1).is_none(),
            "--streamcontroller-stdio takes no arguments"
        );
        #[cfg(target_os = "linux")]
        return sc_streamdeck::streamcontroller::run().await;
        #[cfg(not(target_os = "linux"))]
        anyhow::bail!("--streamcontroller-stdio requires Linux");
    }

    let (args, extras) = PluginArgs::from_args_reporting_extras(launch)?;
    let (sink, events) = sd_protocol::connect(&args).await?;

    let (out, queue) = unbounded_channel();
    let (render_tx, render_rx) = channel(outbound::RENDER_QUEUE_DEPTH);
    let writer = spawn_writer(sink, queue, render_rx);
    let logger = Arc::new(Logger::new(out.clone()));
    let deck = DeckHandle::new(out, Arc::clone(&logger));

    logger.info(format!(
        "sc-streamdeck {} registered as {}",
        env!("CARGO_PKG_VERSION"),
        args.plugin_uuid
    ));
    if !extras.is_empty() {
        logger.warn(format!(
            "ignoring unrecognised launch arguments: {extras:?}"
        ));
    }
    match args.parse_info() {
        Ok(info) => logger.debug(|| {
            format!(
                "Stream Deck {} on {}, {} device(s) attached",
                info.application.version.as_deref().unwrap_or("?"),
                info.application.platform,
                info.devices.len()
            )
        }),
        Err(error) => logger.warn(format!("could not read the -info argument: {error}")),
    }

    let plugin = Plugin::new(args, deck);
    let coalescer = outbound::spawn(plugin.outbox(), render_tx, Arc::clone(&logger));

    plugin.request_global_settings();
    let result = plugin.run(events).await;

    coalescer.abort();
    writer.abort();
    result
}
