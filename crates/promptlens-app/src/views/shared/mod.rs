//! Blocos compartilhados entre o Modo Flutuante e a aba Melhorar do Workbench:
//! composer, pills, preview de contexto, resultado, entrega e os popovers (T9–T12).

mod banners;
mod composer;
mod context_preview;
mod directives;
mod origins;
mod popover_data;
mod popover_overlay;
mod popover_pickers;
mod recovery;
mod result;
mod topbar;

pub use banners::*;
pub use composer::*;
pub use context_preview::*;
pub use directives::*;
pub use origins::*;
pub use popover_data::*;
pub use popover_overlay::*;
pub use popover_pickers::*;
pub use recovery::*;
pub use result::*;
pub use topbar::*;

use crate::app::{ModalFocusTarget, Pop, PromptLens, clipboard_image};
use crate::i18n::{self, L};
use crate::markdown;
use crate::state::{AppState, Conn, Mode, Phase, QuickSel, Tab, quick_choices};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::widgets::{KeyboardControl as _, Ui, focus_ring, trap_modal_tab};
use gpui::{
    AnyElement, Context, Div, ElementId, ExternalPaths, FocusHandle, Focusable, FontWeight,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, PathBuilder, SharedString, Styled,
    Window, WindowControlArea, canvas, div, list, point, prelude::*, px,
};
use gpui_component::input::Textarea;
use promptlens_core::context::{ContextFormat, Level};
#[cfg(test)]
use promptlens_core::fallback::ErrorClass;
use promptlens_core::prompts::{OptimizationTarget, Style};
use promptlens_core::quick::{
    DeliveryMode, QuickPromptMatch, QuickScopeFilter, match_inline_triggers_at,
};
use promptlens_core::rules::built_in_structures;
use promptlens_core::storage::{CustomStyle, CustomStyleColor, Project, custom_style_tag};
use promptlens_platform::geometry::{OVERLAY_MARGIN, OverlayAnchor, VerticalEdge, clamp_overlay};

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

fn short_name(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

// ------------------------------------------------------------------------------------------
// Barra de topo
// ------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
