//! Binary entry point for `vnkey-desktop` (`org.vnkey.Desktop`).

fn main() {
    tracing_subscriber::fmt::init();

    #[cfg(feature = "gtk4-ui")]
    {
        let code = vnkey_desktop::ui::gtk::run();
        std::process::exit(code);
    }

    #[cfg(not(feature = "gtk4-ui"))]
    {
        eprintln!(
            "vnkey-desktop ({}) was built without the 'gtk4-ui' feature.\n\
             Enable '--features gtk4-ui' in an environment with GTK4 and Libadwaita development libraries.",
            vnkey_desktop::APP_ID
        );
        std::process::exit(1);
    }
}
