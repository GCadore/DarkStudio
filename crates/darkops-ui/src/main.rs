mod state;
mod theme;
mod views;

use gpui::prelude::*;
use gpui::{
    px, size, App, Application, Bounds, Context, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions,
};
use tracing_subscriber::EnvFilter;

use crate::state::DarkOpsState;

pub struct DarkOpsApp {
    pub state: DarkOpsState,
}

impl DarkOpsApp {
    pub fn new(dry_run: bool) -> Self {
        Self {
            state: DarkOpsState::initialize(dry_run),
        }
    }
}

impl Render for DarkOpsApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        views::render_app(self, cx)
    }
}

fn is_dry_run_enabled() -> bool {
    let cli_flag = std::env::args().any(|arg| arg == "--dry-run");
    if cli_flag {
        return true;
    }

    std::env::var("DARKOPS_DRY_RUN")
        .map(|v| {
            let normalized = v.trim().to_ascii_lowercase();
            normalized == "1" || normalized == "true" || normalized == "yes"
        })
        .unwrap_or(false)
}

fn main() {
    let _ = dotenvy::dotenv();

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("darkops_ui=info,darkops_core=info"));
    let _ = tracing_subscriber::fmt().with_env_filter(env_filter).try_init();

    let dry_run = is_dry_run_enabled();

    // Note: in GPUI 0.3.0, the OS platform backend lives in `gpui_platform::application()`.
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("DarkOps Studio".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_window, cx| cx.new(|_cx| DarkOpsApp::new(dry_run)),
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
