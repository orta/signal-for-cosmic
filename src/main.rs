// SPDX-License-Identifier: MPL-2.0

mod app;
mod config;
mod i18n;
mod signal;
mod views;

fn main() -> cosmic::iced::Result {
    // Initialize tracing with filters to suppress noisy GPU/graphics logs.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::builder()
                .with_default_directive(tracing_subscriber::filter::LevelFilter::INFO.into())
                .from_env_lossy()
                .add_directive("wgpu_core=warn".parse().unwrap())
                .add_directive("wgpu_hal=off".parse().unwrap())
                .add_directive("iced_wgpu=warn".parse().unwrap())
                .add_directive("iced_winit=warn".parse().unwrap())
                .add_directive("sctk_adwaita=warn".parse().unwrap())
                .add_directive("cosmic_text=warn".parse().unwrap()),
        )
        .init();

    // Get the system's preferred languages.
    let requested_languages = i18n_embed::DesktopLanguageRequester::requested_languages();

    // Enable localizations to be applied.
    i18n::init(&requested_languages);

    // Settings for configuring the application window and iced runtime.
    let settings = cosmic::app::Settings::default().size_limits(
        cosmic::iced::Limits::NONE
            .min_width(600.0)
            .min_height(400.0),
    );

    // Starts the application's event loop with `()` as the application's flags.
    cosmic::app::run::<app::AppModel>(settings, ())
}
