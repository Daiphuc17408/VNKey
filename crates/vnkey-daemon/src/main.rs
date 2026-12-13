//! `vnkey-daemon` binary entry point.

fn main() {
    tracing_subscriber::fmt::init();
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            tracing::error!("Failed to create Tokio runtime: {err}");
            std::process::exit(1);
        }
    };
    if let Err(err) = rt.block_on(vnkey_daemon::run_forever(None)) {
        tracing::error!("vnkey-daemon failed: {err}");
        std::process::exit(1);
    }
}
