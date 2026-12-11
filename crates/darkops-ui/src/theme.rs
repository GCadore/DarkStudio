use gpui::{rgb, rgba, Rgba};

/// DarkStudio design system — layered obsidian surfaces, hairline borders & translucent tints.
pub const BG_CANVAS: u32 = 0x070807;
pub const BG_SIDEBAR: u32 = 0x0b0d0b;
pub const BG_PANEL: u32 = 0x101310;
pub const BG_SURFACE: u32 = 0x161a16;
pub const BG_ELEVATED: u32 = 0x1e241e;
pub const BG_HOVER: u32 = 0x242b23;

pub const BORDER_SUBTLE: u32 = 0x1b201a;
pub const BORDER: u32 = 0x252b24;
pub const BORDER_STRONG: u32 = 0x343d32;

pub const TEXT_PRIMARY: u32 = 0xf4f7f3;
pub const TEXT_SECONDARY: u32 = 0xc2cbc0;
pub const TEXT_MUTED: u32 = 0x859083;

pub const ACCENT_LIME: u32 = 0xa3e635;
pub const ACCENT_LIME_HOVER: u32 = 0xbef264;
pub const ACCENT_LIME_TEXT: u32 = 0x090d04;
pub const ACCENT_AMBER: u32 = 0xf59e0b;
pub const ACCENT_ROSE: u32 = 0xf43f5e;
pub const ACCENT_CYAN: u32 = 0x38bdf8;

pub const TINT_LIME: u32 = 0xa3e63522;
pub const TINT_AMBER: u32 = 0xf59e0b22;
pub const TINT_ROSE: u32 = 0xf43f5e22;
pub const TINT_CYAN: u32 = 0x38bdf822;

pub const MODAL_BACKDROP: u32 = 0x050605d8;

pub fn bg_canvas() -> Rgba {
    rgb(BG_CANVAS)
}

pub fn bg_sidebar() -> Rgba {
    rgb(BG_SIDEBAR)
}

pub fn bg_panel() -> Rgba {
    rgb(BG_PANEL)
}

pub fn bg_surface() -> Rgba {
    rgb(BG_SURFACE)
}

pub fn bg_elevated() -> Rgba {
    rgb(BG_ELEVATED)
}

pub fn bg_hover() -> Rgba {
    rgb(BG_HOVER)
}

pub fn border_subtle() -> Rgba {
    rgb(BORDER_SUBTLE)
}

pub fn border() -> Rgba {
    rgb(BORDER)
}

pub fn border_strong() -> Rgba {
    rgb(BORDER_STRONG)
}

pub fn text_primary() -> Rgba {
    rgb(TEXT_PRIMARY)
}

pub fn text_secondary() -> Rgba {
    rgb(TEXT_SECONDARY)
}

pub fn text_muted() -> Rgba {
    rgb(TEXT_MUTED)
}

pub fn accent_lime() -> Rgba {
    rgb(ACCENT_LIME)
}

pub fn accent_lime_hover() -> Rgba {
    rgb(ACCENT_LIME_HOVER)
}

pub fn accent_lime_text() -> Rgba {
    rgb(ACCENT_LIME_TEXT)
}

pub fn accent_amber() -> Rgba {
    rgb(ACCENT_AMBER)
}

pub fn accent_rose() -> Rgba {
    rgb(ACCENT_ROSE)
}

pub fn accent_cyan() -> Rgba {
    rgb(ACCENT_CYAN)
}

pub fn tint_lime() -> Rgba {
    rgba(TINT_LIME)
}

pub fn tint_amber() -> Rgba {
    rgba(TINT_AMBER)
}

pub fn tint_rose() -> Rgba {
    rgba(TINT_ROSE)
}

pub fn tint_cyan() -> Rgba {
    rgba(TINT_CYAN)
}

pub fn modal_backdrop() -> Rgba {
    rgba(MODAL_BACKDROP)
}

pub fn status_color(status: &str) -> Rgba {
    match status {
        "completed" | "approved" => accent_lime(),
        "waiting_approval" => accent_amber(),
        "running" => accent_cyan(),
        "failed" | "discarded" => accent_rose(),
        _ => text_muted(),
    }
}

pub fn status_tint(status: &str) -> Rgba {
    match status {
        "completed" | "approved" => tint_lime(),
        "waiting_approval" => tint_amber(),
        "running" => tint_cyan(),
        "failed" | "discarded" => tint_rose(),
        _ => bg_elevated(),
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "queued" => "Na Fila",
        "running" => "Executando",
        "waiting_approval" => "Aguardando Revisão",
        "approved" => "Aprovado",
        "completed" => "Concluído",
        "failed" => "Falhou",
        "discarded" => "Descartado",
        "skipped" => "Pulado",
        _ => "Pendente",
    }
}

pub fn context_badge_color(cleared: bool) -> Rgba {
    if cleared {
        accent_lime()
    } else {
        accent_cyan()
    }
}

pub fn context_badge_tint(cleared: bool) -> Rgba {
    if cleared {
        tint_lime()
    } else {
        tint_cyan()
    }
}
