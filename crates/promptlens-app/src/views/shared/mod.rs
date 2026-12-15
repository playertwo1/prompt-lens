//! Blocos compartilhados entre o Modo Flutuante e a aba Melhorar do Workbench:
//! composer, pills, preview de contexto, resultado, entrega e os popovers (T9–T12).

use crate::widgets::{KeyboardControl as _, Ui};
use gpui::prelude::*;
use promptlens_core::context::Level;
use promptlens_core::prompts::Style;

pub use crate::backend::LEVELS;

pub fn level_label_key(level: Level) -> &'static str {
    match level {
        Level::Off => "context.level.off",
        Level::Basic => "context.level.basic",
        Level::Standard => "context.level.standard",
        Level::Deep => "context.level.deep",
        Level::Max => "context.level.max",
    }
}

pub fn style_key(style: Style) -> &'static str {
    match style {
        Style::Balanced => "style.balanced",
        Style::Concise => "style.concise",
        Style::Detailed => "style.detailed",
        Style::Bugfix => "style.bugfix",
        Style::Feature => "style.feature",
        Style::Refactor => "style.refactor",
        Style::Review => "style.review",
        Style::Plan => "style.plan",
        Style::Custom => "style.custom",
    }
}

pub fn structure_label(lang: crate::i18n::Lang, id: &str, fallback: &str) -> String {
    match id {
        "brief" => crate::i18n::tx(lang, "structure.brief").to_string(),
        "steps" => crate::i18n::tx(lang, "structure.steps").to_string(),
        "spec" => crate::i18n::tx(lang, "structure.spec").to_string(),
        "plan" => crate::i18n::tx(lang, "structure.plan").to_string(),
        _ => fallback.to_string(),
    }
}

/// `Deep · 4/5`.
pub fn level_summary(ui: &Ui, level: Level) -> String {
    format!(
        "{} · {}/5",
        ui.l.t(level_label_key(level)),
        level.rank() + 1
    )
}

pub(super) fn short_name(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

mod banners;
mod composer;
mod context_preview;
mod popover_data;
mod popover_overlay;
mod popover_pickers;
mod recovery;
mod result;
#[cfg(test)]
mod tests;
mod topbar;

pub use banners::{
    dropped_attachments_banner, fallback_log, fallback_log_compact, paste_recovery_banner,
    secrets_banner, secrets_banner_compact,
};
pub use composer::{composer_card, quick_pills, quick_prompts_trigger};
pub use context_preview::{context_strip, model_indicator, shortcut_hint};
pub use popover_data::{
    menu_items, pin_file_entries, pop_apply, pop_apply_with_shift, pop_len, project_entries,
    skill_entries,
};
pub use popover_overlay::{conn_label, overlay};
pub(crate) use popover_pickers::quick_preview_line;
pub use popover_pickers::{
    cli_popover, format_ctx_budget, format_ctx_budget_chars, level_popover, menu_popover,
    projects_popover, quick_prompts_popover, skills_popover,
};
pub use recovery::{failure_view, render_mini_primary_recovery_action};
pub use result::{
    delivery_bar, jump_to_latest_button, progress_view, result_badge, result_body_card,
    result_card, result_header, setup_card, setup_card_compact, streaming_badge, truncation_banner,
};
pub use topbar::{
    brand, drag_region, expand_button, level_pill, project_pill, settings_button, window_close,
    window_controls,
};
