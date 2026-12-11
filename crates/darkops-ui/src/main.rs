mod audio;
mod notify;
mod state;
mod theme;
mod views;
mod views_agents;
mod views_integrations;
mod views_productions;
mod views_skills;
mod views_system;

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    px, size, App, Application, Bounds, Context, FocusHandle, Render, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use tracing_subscriber::EnvFilter;

use crate::state::DarkOpsState;

pub struct DarkOpsApp {
    pub state: DarkOpsState,
    pub focus_handle: FocusHandle,
}

impl DarkOpsApp {
    pub fn new(dry_run: bool, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let keep_going = this.update(cx, |app, cx| {
                if app.state.poll_background() {
                    cx.notify();
                }
            });
            if keep_going.is_err() {
                break;
            }
        })
        .detach();

        Self {
            state: DarkOpsState::initialize(dry_run),
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for DarkOpsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        views::render_app(self, window, cx)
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

    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);

        if let Err(err) = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("DarkStudio — Agentes, Skills & FileBus".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| DarkOpsApp::new(dry_run, cx));
                let focus = view.read(cx).focus_handle.clone();
                window.focus(&focus);
                view
            },
        ) {
            tracing::error!(error = %err, "Falha ao abrir janela GPUI");
        }

        cx.activate(true);
    });
}
