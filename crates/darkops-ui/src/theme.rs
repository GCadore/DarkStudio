use gpui::{rgb, rgba, Rgba};

/// DarkOps Studio color palette — obsidian surfaces + electric lime accent.
pub const BG_CANVAS: u32 = 0x060706;
pub const BG_PANEL: u32 = 0x0f110f;
pub const BG_SURFACE: u32 = 0x161916;
pub const BG_ELEVATED: u32 = 0x1c201b;

pub const BORDER: u32 = 0x232822;
pub const BORDER_STRONG: u32 = 0x30382e;

pub const TEXT_PRIMARY: u32 = 0xf3f5f2;
pub const TEXT_MUTED: u32 = 0x939d90;

pub const ACCENT_LIME: u32 = 0xa3e635;
pub const ACCENT_LIME_TEXT: u32 = 0x0b0f06;
pub const ACCENT_AMBER: u32 = 0xf59e0b;
pub const ACCENT_ROSE: u32 = 0xf43f5e;
pub const BUBBLE_OLIVE: u32 = 0x253516;

pub const MODAL_BACKDROP: u32 = 0x060706cc;

pub fn bg_canvas() -> Rgba {
    rgb(BG_CANVAS)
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

pub fn border() -> Rgba {
    rgb(BORDER)
}

pub fn border_strong() -> Rgba {
    rgb(BORDER_STRONG)
}

pub fn text_primary() -> Rgba {
    rgb(TEXT_PRIMARY)
}

pub fn text_muted() -> Rgba {
    rgb(TEXT_MUTED)
}

pub fn accent_lime() -> Rgba {
    rgb(ACCENT_LIME)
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

pub fn bubble_olive() -> Rgba {
    rgb(BUBBLE_OLIVE)
}

pub fn modal_backdrop() -> Rgba {
    rgba(MODAL_BACKDROP)
}

pub fn status_color(status: &str) -> Rgba {
    match status {
        "completed" | "approved" => accent_lime(),
        "waiting_approval" | "running" => accent_amber(),
        "failed" | "discarded" => accent_rose(),
        _ => text_muted(),
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "queued" => "Na Fila",
        "running" => "Executando",
        "waiting_approval" => "Aguardando Aprovação",
        "approved" => "Aprovado",
        "completed" => "Concluído",
        "failed" => "Falhou",
        "discarded" => "Descartado",
        "skipped" => "Pulado",
        _ => "Pendente",
    }
}
