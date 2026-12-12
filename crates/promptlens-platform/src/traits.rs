use std::fmt;

/// Atalho de reserva quando o configurado está ocupado por outro programa.
pub const FALLBACK_HOTKEY: &str = "Ctrl+Alt+P";
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+Space";

/// Atalhos sugeridos nas Configurações (um clique escolhe, salva e registra). Todos em forma
/// canônica, para comparar com `HotkeySpec::to_string`.
pub const PRESET_HOTKEYS: [&str; 6] = [
    "Ctrl+Shift+Space",
    "Ctrl+Alt+P",
    "Ctrl+Shift+P",
    "Ctrl+Shift+E",
    "Alt+Shift+Space",
    "Ctrl+Alt+L",
];

/// Por que uma combinação gravada não vira atalho global.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// Falta Ctrl, Alt ou Win (Shift sozinho atrapalharia a digitação).
    NeedsModifier,
    /// Tecla fora de `A`–`Z`, `0`–`9`, `Space` e `F1`–`F12`.
    UnsupportedKey(String),
}

/// Hotkey usada pelo aplicativo, analisada sem tocar nas APIs de registro do Windows para que a
/// configuração possa ser validada em qualquer lugar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Tecla canônica: `A`–`Z`, `0`–`9`, `F1`–`F24`, `Space`, `Enter`, `Tab`, setas etc.
    pub key: String,
}

const NAMED_KEYS: &[&str] = &[
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Up",
    "Down",
    "Left",
    "Right",
];

impl HotkeySpec {
    /// Aceita combinações como `Ctrl+Shift+Space`, `Ctrl+Alt+P`, `Alt+Space`, `Win+Shift+K`
    /// (maiúsculas, espaços e ordem são livres). Exige ao menos um modificador entre Ctrl, Alt e
    /// Win (Shift sozinho atrapalharia a digitação) e exatamente uma tecla.
    pub fn parse(value: &str) -> Result<Self, String> {
        let mut spec = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: String::new(),
        };
        for raw in value.split('+') {
            let part = raw.trim();
            if part.is_empty() {
                return Err(format!("atalho inválido '{value}': parte vazia"));
            }
            let flag = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "ctl" => Some(&mut spec.ctrl),
                "alt" | "option" => Some(&mut spec.alt),
                "shift" => Some(&mut spec.shift),
                "win" | "windows" | "super" | "meta" | "cmd" => Some(&mut spec.win),
                _ => None,
            };
            match flag {
                Some(flag) => {
                    if *flag {
                        return Err(format!(
                            "atalho inválido '{value}': modificador repetido '{part}'"
                        ));
                    }
                    *flag = true;
                }
                None => {
                    if !spec.key.is_empty() {
                        return Err(format!(
                            "atalho inválido '{value}': mais de uma tecla ('{}' e '{part}')",
                            spec.key
                        ));
                    }
                    spec.key = canonical_key(part)
                        .ok_or_else(|| format!("tecla não suportada '{part}'"))?;
                }
            }
        }
        if spec.key.is_empty() {
            return Err(format!("atalho inválido '{value}': falta a tecla"));
        }
        if !(spec.ctrl || spec.alt || spec.win) {
            return Err(format!(
                "atalho inválido '{value}': use ao menos Ctrl, Alt ou Win"
            ));
        }
        Ok(spec)
    }

    /// Monta o atalho a partir de uma tecla pressionada (`key` no formato do gpui: `p`, `1`, `space`,
    /// `f5`) e dos modificadores seguros no momento. Aceita `A`–`Z`, `0`–`9`, `Space` e `F1`–`F12`,
    /// com ao menos Ctrl, Alt ou Win (a mesma regra de `parse`).
    pub fn from_capture(
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        key: &str,
    ) -> Result<Self, CaptureError> {
        let canonical = canonical_key(key.trim())
            .filter(|k| {
                k == "Space"
                    || (k.len() == 1)
                    || k.strip_prefix('F')
                        .and_then(|n| n.parse::<u8>().ok())
                        .is_some_and(|n| (1..=12).contains(&n))
            })
            .ok_or_else(|| CaptureError::UnsupportedKey(key.to_string()))?;
        if !(ctrl || alt || win) {
            return Err(CaptureError::NeedsModifier);
        }
        Ok(Self {
            ctrl,
            alt,
            shift,
            win,
            key: canonical,
        })
    }

    pub fn fallback() -> Self {
        Self::parse(FALLBACK_HOTKEY).expect("atalho de reserva válido")
    }

    pub fn default_hotkey() -> Self {
        Self::parse(DEFAULT_HOTKEY).expect("atalho padrão válido")
    }
}

impl fmt::Display for HotkeySpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.win, "Win"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{}", self.key)
    }
}

fn canonical_key(part: &str) -> Option<String> {
    let lower = part.to_ascii_lowercase();
    if lower.chars().count() == 1 {
        let c = lower.chars().next()?;
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        return None;
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
        && (1..=24).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    let lower = match lower.as_str() {
        "esc" | "escape" => return Some("Escape".into()),
        "return" => "enter",
        "del" => "delete",
        "ins" => "insert",
        "pgup" | "pageup" => "pageup",
        "pgdn" | "pagedown" => "pagedown",
        "spacebar" => "space",
        other => other,
    };
    NAMED_KEYS
        .iter()
        .find(|k| k.eq_ignore_ascii_case(lower))
        .map(|k| (*k).to_string())
}

/// Detalhes estruturados quando foi preciso usar o atalho de reserva (para localização na UI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyFallback {
    pub requested: HotkeySpec,
    pub reason: String,
    pub active: HotkeySpec,
}

/// Resultado do registro com reserva automática.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyOutcome {
    /// Atalho realmente ativo.
    pub active: HotkeySpec,
    /// Aviso claro para a UI quando foi preciso usar o atalho de reserva.
    pub warning: Option<String>,
    /// Dados estruturados do fallback para formatação localizada.
    pub fallback: Option<HotkeyFallback>,
}

/// Tenta registrar `requested`; se estiver ocupado, tenta `Ctrl+Alt+P`. `register` é injetado para
/// que a lógica seja testável sem o Windows.
pub fn register_with_fallback(
    requested: &HotkeySpec,
    mut register: impl FnMut(&HotkeySpec) -> Result<(), String>,
) -> Result<HotkeyOutcome, String> {
    let first = match register(requested) {
        Ok(()) => {
            return Ok(HotkeyOutcome {
                active: requested.clone(),
                warning: None,
                fallback: None,
            });
        }
        Err(e) => e,
    };
    let fallback = HotkeySpec::fallback();
    if *requested == fallback {
        return Err(format!("não foi possível registrar {requested}: {first}"));
    }
    match register(&fallback) {
        Ok(()) => Ok(HotkeyOutcome {
            warning: Some(format!(
                "O atalho {requested} está ocupado por outro programa ({first}). O PromptLens está usando {fallback}; \
                 escolha outro em Configurações."
            )),
            fallback: Some(HotkeyFallback {
                requested: requested.clone(),
                reason: first,
                active: fallback.clone(),
            }),
            active: fallback,
        }),
        Err(second) => Err(format!(
            "não foi possível registrar {requested} ({first}) nem o atalho de reserva {fallback} ({second})"
        )),
    }
}

/// Troca um registro por outro: **desregistra o anterior primeiro** e só então registra o novo;
/// se o novo falhar (ocupado por outro programa), registra o anterior de volta. Assim nunca ficam
/// dois atalhos ativos nem nenhum. `register` e `unregister` são injetados para testar sem Windows.
pub fn swap_registration<T: Clone>(
    previous: Option<&T>,
    next: &T,
    mut unregister: impl FnMut(&T),
    mut register: impl FnMut(&T) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(old) = previous {
        unregister(old);
    }
    match register(next) {
        Ok(()) => Ok(()),
        Err(error) => {
            if let Some(old) = previous {
                let _ = register(old);
            }
            Err(error)
        }
    }
}

/// Qual atalho de colagem o alvo espera: `Ctrl+V` (editores, navegadores) ou `Ctrl+Shift+V`
/// (terminais). O PromptLens nunca envia `Enter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteMode {
    #[default]
    CtrlV,
    CtrlShiftV,
}

impl PasteMode {
    /// Valores das preferências: `ctrl-v` e `ctrl-shift-v`; qualquer outro vira `Ctrl+V`.
    pub fn from_pref(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("ctrl-shift-v") {
            Self::CtrlShiftV
        } else {
            Self::CtrlV
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlV => "Ctrl+V",
            Self::CtrlShiftV => "Ctrl+Shift+V",
        }
    }
}

/// O Windows (UIPI) bloqueia entrada simulada de um processo comum para uma janela elevada.
pub fn uipi_blocks(target_elevated: bool, self_elevated: bool) -> bool {
    target_elevated && !self_elevated
}

pub trait GlobalHotkey {
    fn register_prompt_lens(&self) -> Result<(), String>;
}
pub trait SystemTray {
    fn create(&self) -> Result<(), String>;
}
pub trait PasteBack {
    fn paste_text(&self, text: &str) -> Result<(), String>;
}
pub trait SecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    /// Remove o segredo (inexistente não é erro).
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// Abre um agente de linha de comando em um terminal externo (ver `crate::terminal`).
pub trait TerminalLauncher {
    fn launch(&self, request: &crate::terminal::LaunchRequest) -> Result<(), String>;
}

/// Abre um arquivo no editor (ver `crate::opener`).
pub trait FileOpener {
    fn open(&self, request: &crate::opener::OpenRequest) -> Result<(), String>;
}
pub trait Notifier {
    fn notify(&self, title: &str, body: &str) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_world_combinations_case_insensitively() {
        let cases = [
            ("ctrl + SHIFT + space", "Ctrl+Shift+Space"),
            ("Ctrl+Alt+P", "Ctrl+Alt+P"),
            ("alt+space", "Alt+Space"),
            ("Ctrl+Shift+P", "Ctrl+Shift+P"),
            ("shift+ctrl+f5", "Ctrl+Shift+F5"),
            ("Win+Shift+K", "Shift+Win+K"),
            ("control+esc", "Ctrl+Escape"),
            ("Ctrl+1", "Ctrl+1"),
        ];
        for (input, canonical) in cases {
            let spec = HotkeySpec::parse(input).unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(spec.to_string(), canonical, "{input}");
            assert_eq!(
                HotkeySpec::parse(canonical).unwrap(),
                spec,
                "canônico faz round-trip"
            );
        }
        let spec = HotkeySpec::parse("Ctrl+Alt+P").unwrap();
        assert!(spec.ctrl && spec.alt && !spec.shift && !spec.win && spec.key == "P");
    }

    #[test]
    fn every_common_key_parses_and_round_trips() {
        let mut keys: Vec<String> = ('A'..='Z').map(String::from).collect();
        keys.extend(('0'..='9').map(String::from));
        keys.extend((1..=12).map(|n| format!("F{n}")));
        keys.push("Space".into());
        assert_eq!(keys.len(), 26 + 10 + 12 + 1);
        for key in keys {
            let text = format!("Ctrl+Alt+{key}");
            let spec = HotkeySpec::parse(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(spec.to_string(), text);
            // o que o gravador manda (minúsculas, como o gpui) dá o mesmo atalho
            let captured =
                HotkeySpec::from_capture(true, true, false, false, &key.to_lowercase()).unwrap();
            assert_eq!(captured, spec, "{key}");
        }
    }

    #[test]
    fn capture_requires_a_modifier_and_a_supported_key() {
        let ok = HotkeySpec::from_capture(true, true, false, false, "p").unwrap();
        assert_eq!(ok.to_string(), "Ctrl+Alt+P");
        assert_eq!(
            HotkeySpec::from_capture(true, false, true, false, "space")
                .unwrap()
                .to_string(),
            "Ctrl+Shift+Space"
        );
        assert_eq!(
            HotkeySpec::from_capture(false, true, false, false, "f12")
                .unwrap()
                .to_string(),
            "Alt+F12"
        );
        assert_eq!(
            HotkeySpec::from_capture(false, false, false, true, "1")
                .unwrap()
                .to_string(),
            "Win+1"
        );
        // sem Ctrl/Alt/Win (Shift sozinho não conta)
        assert_eq!(
            HotkeySpec::from_capture(false, false, true, false, "p"),
            Err(CaptureError::NeedsModifier)
        );
        assert_eq!(
            HotkeySpec::from_capture(false, false, false, false, "f5"),
            Err(CaptureError::NeedsModifier)
        );
        // teclas fora do conjunto do gravador
        for bad in [
            "enter",
            "tab",
            "up",
            "escape",
            "f13",
            "f0",
            "ç",
            "",
            "pageup",
            "backspace",
        ] {
            assert_eq!(
                HotkeySpec::from_capture(true, false, false, false, bad),
                Err(CaptureError::UnsupportedKey(bad.to_string())),
                "{bad}"
            );
        }
    }

    #[test]
    fn presets_are_canonical_and_valid() {
        for preset in PRESET_HOTKEYS {
            assert_eq!(HotkeySpec::parse(preset).unwrap().to_string(), preset);
        }
        assert!(
            PRESET_HOTKEYS.contains(&DEFAULT_HOTKEY) && PRESET_HOTKEYS.contains(&FALLBACK_HOTKEY)
        );
    }

    #[test]
    fn swap_unregisters_the_previous_before_registering_the_new_one() {
        let log = std::cell::RefCell::new(Vec::<String>::new());
        let result = swap_registration(
            Some(&"old".to_string()),
            &"new".to_string(),
            |k| log.borrow_mut().push(format!("unregister {k}")),
            |k| {
                log.borrow_mut().push(format!("register {k}"));
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(*log.borrow(), ["unregister old", "register new"]);
    }

    #[test]
    fn swap_restores_the_previous_hotkey_when_the_new_one_is_taken() {
        let log = std::cell::RefCell::new(Vec::<String>::new());
        let result = swap_registration(
            Some(&"old".to_string()),
            &"busy".to_string(),
            |k| log.borrow_mut().push(format!("unregister {k}")),
            |k| {
                log.borrow_mut().push(format!("register {k}"));
                if k == "busy" {
                    Err("em uso".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result, Err("em uso".to_string()));
        assert_eq!(
            *log.borrow(),
            ["unregister old", "register busy", "register old"]
        );
        // sem anterior: só tenta o novo
        log.borrow_mut().clear();
        let none: Option<&String> = None;
        assert!(
            swap_registration(
                none,
                &"busy".to_string(),
                |_| unreachable!(),
                |_| Err("x".into())
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_invalid_hotkeys() {
        for bad in [
            "",
            "Space",
            "P",
            "Shift+P",
            "Ctrl+",
            "Ctrl+Shift",
            "Ctrl+Ctrl+P",
            "Ctrl+A+B",
            "Ctrl+Ç",
            "Ctrl+F25",
            "Ctrl++",
        ] {
            assert!(HotkeySpec::parse(bad).is_err(), "deveria rejeitar '{bad}'");
        }
    }

    #[test]
    fn falls_back_to_ctrl_alt_p_when_the_hotkey_is_taken() {
        let requested = HotkeySpec::parse("Ctrl+Shift+Space").unwrap();
        let mut tried = Vec::new();
        let outcome = register_with_fallback(&requested, |spec| {
            tried.push(spec.to_string());
            if spec.to_string() == "Ctrl+Shift+Space" {
                Err("em uso".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(tried, ["Ctrl+Shift+Space", "Ctrl+Alt+P"]);
        assert_eq!(outcome.active, HotkeySpec::fallback());
        let warning = outcome.warning.unwrap();
        assert!(
            warning.contains("Ctrl+Shift+Space")
                && warning.contains("Ctrl+Alt+P")
                && warning.contains("ocupado")
        );
    }

    #[test]
    fn no_warning_when_the_hotkey_registers_and_error_when_nothing_works() {
        let requested = HotkeySpec::parse("Alt+Space").unwrap();
        let ok = register_with_fallback(&requested, |_| Ok(())).unwrap();
        assert!(ok.warning.is_none() && ok.active == requested);
        let err = register_with_fallback(&requested, |_| Err("x".into())).unwrap_err();
        assert!(err.contains("Alt+Space") && err.contains("Ctrl+Alt+P"));
        // Reserva pedida e ocupada: só uma tentativa.
        let mut n = 0;
        let _ = register_with_fallback(&HotkeySpec::fallback(), |_| {
            n += 1;
            Err("x".into())
        });
        assert_eq!(n, 1);
    }

    #[test]
    fn paste_mode_and_uipi_rules() {
        assert_eq!(PasteMode::from_pref("ctrl-shift-v"), PasteMode::CtrlShiftV);
        assert_eq!(PasteMode::from_pref("ctrl-v"), PasteMode::CtrlV);
        assert_eq!(PasteMode::from_pref("???"), PasteMode::CtrlV);
        assert!(uipi_blocks(true, false));
        assert!(
            !uipi_blocks(true, true) && !uipi_blocks(false, false) && !uipi_blocks(false, true)
        );
    }
}
