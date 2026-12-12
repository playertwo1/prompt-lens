//! Tokens do Stitch UI Kit (`DESIGN.md`, seção 2): Dark + Light, acento tangerina.
//!
//! Nenhuma cor fora desta tabela é usada pela interface. O piso tipográfico é `11px`.

use gpui::{App, Hsla, Rgba, SharedString, WindowAppearance, px, rgb, rgba};
use gpui_component::{Theme, ThemeMode};

/// Menor tamanho de texto funcional permitido pelo design (`label-sm`).
#[cfg(test)]
pub const MIN_TEXT_PX: f32 = 11.0;
pub const TEXT_BODY: f32 = 13.0;
pub const TEXT_SMALL: f32 = 12.0;
pub const TEXT_MICRO: f32 = 11.0;

pub const RADIUS_LG: f32 = 14.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_FULL: f32 = 9999.0;

pub const FLOATING_SIZE: (f32, f32) = (760.0, 460.0);
pub const FLOATING_MAX_HEIGHT: f32 = 560.0;
pub const WORKBENCH_SIZE: (f32, f32) = (1280.0, 820.0);
pub const WORKBENCH_MIN_SIZE: (f32, f32) = (840.0, 600.0);
/// Modo Mini expandido / recolhido (aba), em pixels lógicos.
pub const MINI_SIZE: (f32, f32) = (380.0, 320.0);
pub const MINI_PEEK_SIZE: (f32, f32) = (44.0, 36.0);
pub const SIDEBAR_WIDTH: f32 = 200.0;
pub const TITLEBAR_HEIGHT: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePref {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemePref {
    #[expect(dead_code, reason = "seletor de tema ainda sem tela")]
    pub const ALL: [ThemePref; 3] = [ThemePref::Dark, ThemePref::Light, ThemePref::System];

    pub fn tag(self) -> &'static str {
        match self {
            ThemePref::Dark => "dark",
            ThemePref::Light => "light",
            ThemePref::System => "system",
        }
    }

    pub fn parse(tag: &str) -> Self {
        match tag {
            "light" => ThemePref::Light,
            "system" => ThemePref::System,
            _ => ThemePref::Dark,
        }
    }

    #[expect(dead_code, reason = "seletor de tema ainda sem tela")]
    pub fn label_key(self) -> &'static str {
        match self {
            ThemePref::Dark => "ui.theme_dark",
            ThemePref::Light => "ui.theme_light",
            ThemePref::System => "ui.theme_system",
        }
    }

    /// Escolhe a paleta efetiva (o modo `Sistema` segue a aparência do Windows).
    pub fn resolve(self, system: WindowAppearance) -> &'static Palette {
        match self {
            ThemePref::Dark => &DARK,
            ThemePref::Light => &LIGHT,
            ThemePref::System => match system {
                WindowAppearance::Light | WindowAppearance::VibrantLight => &LIGHT,
                WindowAppearance::Dark | WindowAppearance::VibrantDark => &DARK,
            },
        }
    }
}

/// Paleta completa de um tema. Valores `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    pub primary: u32,
    pub primary_text: u32,
    pub on_primary: u32,
    pub surface: u32,
    pub sidebar: u32,
    pub card: u32,
    pub hover: u32,
    pub border_subtle: u32,
    pub border_control: u32,
    pub on_surface: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub success: u32,
    pub warning: u32,
    pub danger: u32,
    pub on_semantic: u32,
}

pub const DARK: Palette = Palette {
    dark: true,
    primary: 0xFB923C,
    primary_text: 0xFB923C,
    on_primary: 0x0B0B0D,
    surface: 0x0B0B0D,
    sidebar: 0x111114,
    card: 0x17171C,
    hover: 0x202027,
    border_subtle: 0x27272F,
    border_control: 0x63636E,
    on_surface: 0xF4F4F5,
    text_secondary: 0xA1A1AA,
    text_muted: 0x8E8E98,
    success: 0x34D399,
    warning: 0xFBBF24,
    danger: 0xF87171,
    on_semantic: 0x0B0B0D,
};

pub const LIGHT: Palette = Palette {
    dark: false,
    primary: 0xC2410C,
    primary_text: 0x9A3412,
    on_primary: 0xFFFFFF,
    surface: 0xFAFAFA,
    sidebar: 0xF4F4F5,
    card: 0xFFFFFF,
    hover: 0xF0F0F3,
    border_subtle: 0xD4D4D8,
    border_control: 0x76767F,
    on_surface: 0x18181B,
    text_secondary: 0x52525B,
    text_muted: 0x6B6B73,
    success: 0x065F46,
    warning: 0x92400E,
    danger: 0xB91C1C,
    on_semantic: 0xFFFFFF,
};

impl Palette {
    #[expect(dead_code, reason = "auxiliar de paleta sem chamador atual")]
    pub fn color(&self, hex: u32) -> Rgba {
        rgb(hex)
    }

    /// `hex` com opacidade `alpha` (0–255).
    pub fn alpha(&self, hex: u32, alpha: u8) -> Rgba {
        rgba((hex << 8) | u32::from(alpha))
    }

    pub fn primary(&self) -> Rgba {
        rgb(self.primary)
    }
    pub fn primary_text(&self) -> Rgba {
        rgb(self.primary_text)
    }
    pub fn on_primary(&self) -> Rgba {
        rgb(self.on_primary)
    }
    pub fn surface(&self) -> Rgba {
        rgb(self.surface)
    }
    pub fn sidebar(&self) -> Rgba {
        rgb(self.sidebar)
    }
    pub fn card(&self) -> Rgba {
        rgb(self.card)
    }
    pub fn hover(&self) -> Rgba {
        rgb(self.hover)
    }
    pub fn border(&self) -> Rgba {
        rgb(self.border_subtle)
    }
    pub fn border_subtle(&self) -> Rgba {
        rgb(self.border_subtle)
    }
    pub fn border_control(&self) -> Rgba {
        rgb(self.border_control)
    }
    pub fn text(&self) -> Rgba {
        rgb(self.on_surface)
    }
    pub fn text2(&self) -> Rgba {
        rgb(self.text_secondary)
    }
    pub fn muted(&self) -> Rgba {
        rgb(self.text_muted)
    }
    pub fn success(&self) -> Rgba {
        rgb(self.success)
    }
    pub fn warning(&self) -> Rgba {
        rgb(self.warning)
    }
    pub fn danger(&self) -> Rgba {
        rgb(self.danger)
    }
    pub fn on_semantic(&self) -> Rgba {
        rgb(self.on_semantic)
    }
    /// Tint do acento para pill ativa / item selecionado (`primary/15`).
    pub fn primary_tint(&self) -> Rgba {
        self.alpha(self.primary, 0x26)
    }
    /// Anel luminoso da command bar (`ring-primary/25`).
    pub fn primary_ring(&self) -> Rgba {
        self.alpha(self.primary, 0x40)
    }
    pub fn warning_tint(&self) -> Rgba {
        self.alpha(self.warning, 0x1F)
    }
    pub fn success_tint(&self) -> Rgba {
        self.alpha(self.success, 0x1F)
    }
    pub fn danger_tint(&self) -> Rgba {
        self.alpha(self.danger, 0x1F)
    }
    pub fn overlay(&self) -> Rgba {
        self.alpha(if self.dark { 0x000000 } else { 0x18181B }, 0x66)
    }
}

/// Famílias de fonte resolvidas a partir das instaladas (Inter / JetBrains Mono quando existem).
#[derive(Debug, Clone)]
pub struct Fonts {
    pub ui: SharedString,
    pub mono: SharedString,
}

impl Fonts {
    pub fn detect(cx: &App) -> Self {
        let installed = cx.text_system().all_font_names();
        let pick = |wanted: &[&str], fallback: &str| -> SharedString {
            wanted
                .iter()
                .find(|w| installed.iter().any(|n| n.eq_ignore_ascii_case(w)))
                .map_or_else(|| fallback.to_string(), |w| (*w).to_string())
                .into()
        };
        Self {
            ui: pick(&["Inter", "Segoe UI Variable Text", "Segoe UI"], "Segoe UI"),
            mono: pick(&["JetBrains Mono", "Cascadia Mono", "Consolas"], "Consolas"),
        }
    }
}

pub fn hsla(c: Rgba) -> Hsla {
    c.into()
}

/// Aplica a paleta ao tema do `gpui-component` (campos de texto, scrollbars, cursor).
pub fn apply_component_theme(cx: &mut App, p: &Palette, fonts: &Fonts) {
    Theme::change(
        if p.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    let (ui, mono) = (fonts.ui.clone(), fonts.mono.clone());
    let p = *p;
    Theme::update(cx, move |theme| {
        let c = &mut theme.colors;
        c.background = hsla(p.card());
        c.foreground = hsla(p.text());
        c.border = hsla(p.border_subtle());
        c.input = hsla(p.border_control());
        c.caret = hsla(p.primary());
        c.ring = hsla(p.primary());
        c.primary = hsla(p.primary());
        c.primary_foreground = hsla(p.on_primary());
        c.muted = hsla(p.hover());
        c.muted_foreground = hsla(p.muted());
        c.popover = hsla(p.card());
        c.popover_foreground = hsla(p.text());
        c.selection = hsla(p.alpha(p.primary, 0x55));
        c.accent = hsla(p.hover());
        c.accent_foreground = hsla(p.text());
        c.scrollbar = hsla(p.alpha(p.border_subtle, 0x00));
        c.scrollbar_thumb = hsla(p.alpha(p.text_muted, 0x99));
        c.scrollbar_thumb_hover = hsla(p.alpha(p.text_secondary, 0xCC));
        theme.font_family = ui;
        theme.mono_font_family = mono;
        theme.font_size = px(TEXT_BODY);
        theme.mono_font_size = px(TEXT_SMALL);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forbidden() -> String {
        ["38BD", "F8"].concat()
    }

    #[test]
    fn tokens_match_design_md() {
        assert_eq!(DARK.primary, 0xFB923C);
        assert_eq!(DARK.primary_text, 0xFB923C);
        assert_eq!(LIGHT.primary, 0xC2410C);
        assert_eq!(LIGHT.primary_text, 0x9A3412);
        assert_eq!(
            (DARK.surface, DARK.sidebar, DARK.card),
            (0x0B0B0D, 0x111114, 0x17171C)
        );
        assert_eq!(
            (LIGHT.surface, LIGHT.sidebar, LIGHT.card),
            (0xFAFAFA, 0xF4F4F5, 0xFFFFFF)
        );
        assert_eq!(
            (DARK.border_subtle, LIGHT.border_subtle),
            (0x27272F, 0xD4D4D8)
        );
        assert_eq!(
            (DARK.border_control, LIGHT.border_control),
            (0x63636E, 0x76767F)
        );
        assert_eq!((DARK.hover, LIGHT.hover), (0x202027, 0xF0F0F3));
        assert_ne!(LIGHT.hover, LIGHT.border_subtle);
        assert_eq!((DARK.on_surface, LIGHT.on_surface), (0xF4F4F5, 0x18181B));
        assert_eq!((DARK.text_muted, LIGHT.text_muted), (0x8E8E98, 0x6B6B73));
        assert_eq!(
            (DARK.success, DARK.warning, DARK.danger, DARK.on_semantic),
            (0x34D399, 0xFBBF24, 0xF87171, 0x0B0B0D)
        );
        assert_eq!(
            (
                LIGHT.success,
                LIGHT.warning,
                LIGHT.danger,
                LIGHT.on_semantic
            ),
            (0x065F46, 0x92400E, 0xB91C1C, 0xFFFFFF)
        );
    }

    fn channel(c: u8) -> f64 {
        let s = f64::from(c) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn rgb_parts(hex: u32) -> (u8, u8, u8) {
        (
            ((hex >> 16) & 0xFF) as u8,
            ((hex >> 8) & 0xFF) as u8,
            (hex & 0xFF) as u8,
        )
    }

    fn relative_luminance(hex: u32) -> f64 {
        let (r, g, b) = rgb_parts(hex);
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast_ratio(fg: u32, bg: u32) -> f64 {
        let l1 = relative_luminance(fg);
        let l2 = relative_luminance(bg);
        let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn blend(fg: u32, alpha: u8, bg: u32) -> u32 {
        let a = f64::from(alpha) / 255.0;
        let (fr, fg_c, fb) = rgb_parts(fg);
        let (br, bg_c, bb) = rgb_parts(bg);
        let mix = |f: u8, b: u8| -> u32 {
            (f64::from(f) * a + f64::from(b) * (1.0 - a))
                .round()
                .clamp(0.0, 255.0) as u32
        };
        (mix(fr, br) << 16) | (mix(fg_c, bg_c) << 8) | mix(fb, bb)
    }

    #[test]
    fn wcag_aa_contrast_matrix_passes_for_dark_and_light() {
        for (name, p) in [("DARK", &DARK), ("LIGHT", &LIGHT)] {
            // Core text pairs >= 4.5:1 across surface, sidebar, and card
            for (bg_name, bg) in [
                ("surface", p.surface),
                ("sidebar", p.sidebar),
                ("card", p.card),
            ] {
                for (fg_name, fg) in [
                    ("on_surface", p.on_surface),
                    ("text_secondary", p.text_secondary),
                    ("text_muted", p.text_muted),
                    ("primary_text", p.primary_text),
                    ("success", p.success),
                    ("warning", p.warning),
                    ("danger", p.danger),
                ] {
                    let ratio = contrast_ratio(fg, bg);
                    assert!(
                        ratio >= 4.5,
                        "{name} {fg_name} (#{fg:06X}) on {bg_name} (#{bg:06X}) contrast {ratio:.2}:1 < 4.5:1"
                    );
                }
            }

            // Solid button / badge foreground pairs >= 4.5:1
            assert!(
                contrast_ratio(p.on_primary, p.primary) >= 4.5,
                "{name} on_primary on primary"
            );
            for (sem_name, sem) in [
                ("success", p.success),
                ("warning", p.warning),
                ("danger", p.danger),
            ] {
                let ratio = contrast_ratio(p.on_semantic, sem);
                assert!(
                    ratio >= 4.5,
                    "{name} on_semantic on {sem_name} contrast {ratio:.2}:1 < 4.5:1"
                );
            }

            // Tinted badges / banners on card and sidebar >= 4.5:1
            for (bg_name, bg) in [("card", p.card), ("sidebar", p.sidebar)] {
                let primary_tint_bg = blend(p.primary, 0x26, bg);
                let ratio = contrast_ratio(p.primary_text, primary_tint_bg);
                assert!(
                    ratio >= 4.5,
                    "{name} primary_text on primary_tint/{bg_name} contrast {ratio:.2}:1 < 4.5:1"
                );
                for (sem_name, sem) in [
                    ("success", p.success),
                    ("warning", p.warning),
                    ("danger", p.danger),
                ] {
                    let tint_bg = blend(sem, 0x1F, bg);
                    let ratio = contrast_ratio(sem, tint_bg);
                    assert!(
                        ratio >= 4.5,
                        "{name} {sem_name} on {sem_name}_tint/{bg_name} contrast {ratio:.2}:1 < 4.5:1"
                    );
                }
            }

            // Inline code: primary_text on hover >= 4.5:1
            let inline_ratio = contrast_ratio(p.primary_text, p.hover);
            assert!(
                inline_ratio >= 4.5,
                "{name} primary_text on hover contrast {inline_ratio:.2}:1 < 4.5:1"
            );

            // WCAG 1.4.11 non-text interactive control borders >= 3.0:1 against card and surface
            for (bg_name, bg) in [("card", p.card), ("surface", p.surface)] {
                let ratio = contrast_ratio(p.border_control, bg);
                assert!(
                    ratio >= 3.0,
                    "{name} border_control on {bg_name} contrast {ratio:.2}:1 < 3.0:1"
                );
            }
        }
    }

    #[test]
    fn text_floor_is_eleven_pixels() {
        const { assert!(MIN_TEXT_PX >= 11.0) };
        for size in [TEXT_BODY, TEXT_SMALL, TEXT_MICRO] {
            assert!(size >= MIN_TEXT_PX);
        }
    }

    #[test]
    fn system_theme_follows_the_window_appearance() {
        assert!(!ThemePref::System.resolve(WindowAppearance::Light).dark);
        assert!(ThemePref::System.resolve(WindowAppearance::Dark).dark);
        assert!(ThemePref::Dark.resolve(WindowAppearance::Light).dark);
        assert!(!ThemePref::Light.resolve(WindowAppearance::Dark).dark);
        assert_eq!(ThemePref::parse(ThemePref::System.tag()), ThemePref::System);
    }

    #[test]
    fn no_source_file_uses_the_obsolete_accent() {
        let needle = forbidden().to_lowercase();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![dir];
        let mut checked = 0;
        while let Some(path) = stack.pop() {
            for entry in std::fs::read_dir(path).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap().to_lowercase();
                    assert!(
                        !text.contains(&needle),
                        "{} usa a cor obsoleta",
                        p.display()
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 0);
    }
}
