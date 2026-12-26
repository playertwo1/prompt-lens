//! Variáveis vivas de template (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`, `{{date}}`,
//! `{{time}}`, `{{datetime}}`, `{{selection}}`, `{{cursor}}`).
//!
//! Valem para regras, estruturas e prompts, e são expandidas **antes da entrega**. O casamento
//! ignora maiúsculas/minúsculas e espaços internos (`{{ Branch }}` = `{{branch}}`). Variável
//! desconhecida, ou conhecida mas sem valor, fica como o usuário escreveu: nunca some em silêncio.

use crate::rules::Structure;
use std::borrow::Cow;
use std::path::Path;
use unicode_segmentation::UnicodeSegmentation;

/// Valores atuais das variáveis. `None` = indisponível (o texto da variável é preservado).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variables {
    pub branch: Option<String>,
    pub workspace: Option<String>,
    pub clipboard: Option<String>,
    pub date: Option<String>,
    pub time: Option<String>,
    pub datetime: Option<String>,
    pub selection: Option<String>,
}

impl Variables {
    /// `branch` e `workspace` vêm da pasta do projeto; o clipboard é informado por quem chama
    /// (a UI lê o clipboard na thread dela). Lê `.git/HEAD` diretamente sem spawnar `git`.
    pub fn from_project(
        root: Option<&Path>,
        workspace_name: &str,
        clipboard: Option<String>,
    ) -> Self {
        let branch = root.and_then(read_branch_fast);
        let workspace = if !workspace_name.trim().is_empty() {
            Some(workspace_name.trim().to_string())
        } else {
            root.and_then(|r| r.file_name())
                .map(|n| n.to_string_lossy().into_owned())
        };
        Self {
            branch,
            workspace,
            clipboard,
            date: None,
            time: None,
            datetime: None,
            selection: None,
        }
    }

    /// Preenche `date` (`YYYY-MM-DD`), `time` (`HH:MM`) e `datetime` (`YYYY-MM-DD HH:MM`) com o
    /// relógio atual.
    pub fn with_now(mut self) -> Self {
        let (date, time, datetime) = current_date_time();
        self.date = Some(date);
        self.time = Some(time);
        self.datetime = Some(datetime);
        self
    }

    fn value(&self, name: &str) -> Option<&str> {
        match name {
            "branch" => self.branch.as_deref(),
            "workspace" => self.workspace.as_deref(),
            "clipboard" => self.clipboard.as_deref(),
            "date" => self.date.as_deref(),
            "time" => self.time.as_deref(),
            "datetime" => self.datetime.as_deref(),
            "selection" => self.selection.as_deref(),
            _ => None,
        }
    }
}

/// Retorna `true` se o texto mencionar `{{clipboard}}` (ignorando maiúsculas e espaços).
pub fn mentions_clipboard(text: &str) -> bool {
    text.contains("{{")
        && text
            .to_ascii_lowercase()
            .replace(' ', "")
            .contains("{{clipboard}}")
}

/// Retorna `(date, time, datetime)` no formato `YYYY-MM-DD`, `HH:MM` e `YYYY-MM-DD HH:MM`.
pub fn current_date_time() -> (String, String, String) {
    format_date_time_parts(current_date_time_parts())
}

fn format_date_time_parts((y, mo, d, h, mi): (i32, u8, u8, u8, u8)) -> (String, String, String) {
    let date = format!("{y:04}-{mo:02}-{d:02}");
    let time = format!("{h:02}:{mi:02}");
    let datetime = format!("{date} {time}");
    (date, time, datetime)
}

#[cfg(windows)]
fn current_date_time_parts() -> (i32, u8, u8, u8, u8) {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    }
    let mut st = SystemTimeWin::default();
    // SAFETY: `GetLocalTime` writes into a valid, aligned `SYSTEMTIME` struct.
    unsafe {
        GetLocalTime(&mut st);
    }
    (
        i32::from(st.w_year),
        st.w_month as u8,
        st.w_day as u8,
        st.w_hour as u8,
        st.w_minute as u8,
    )
}

#[cfg(not(windows))]
fn current_date_time_parts() -> (i32, u8, u8, u8, u8) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    unix_secs_to_utc_parts(secs)
}

#[cfg(any(not(windows), test))]
fn unix_secs_to_utc_parts(secs: i64) -> (i32, u8, u8, u8, u8) {
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let hour = (secs_of_day / 3_600) as u8;
    let minute = ((secs_of_day % 3_600) / 60) as u8;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (y + i64::from(month <= 2)) as i32;
    (year, month, day, hour, minute)
}

/// Branch atual lida de `.git/HEAD` (sobe pelas pastas; entende `.git` de worktree). HEAD
/// destacado ou ausente = `None`.
pub fn read_branch_fast(root: &Path) -> Option<String> {
    let start: Cow<'_, Path> = if root.is_absolute() {
        Cow::Borrowed(root)
    } else {
        std::fs::canonicalize(root)
            .map(Cow::Owned)
            .unwrap_or(Cow::Borrowed(root))
    };
    let dot_git = start
        .ancestors()
        .map(|a| a.join(".git"))
        .find(|g| g.exists())?;
    let git_dir = if dot_git.is_file() {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let target = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
        let target = Path::new(target);
        if target.is_absolute() {
            target.to_path_buf()
        } else {
            dot_git.parent()?.join(target)
        }
    } else {
        dot_git
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let name = head.trim().strip_prefix("ref: refs/heads/")?.trim();
    Some(name.to_string()).filter(|n| !n.is_empty())
}

/// Expande as variáveis conhecidas em `text`. Uma passada só: o valor inserido não é
/// reexpandido (um clipboard com `{{branch}}` entra literalmente).
pub fn expand(text: &str, vars: &Variables) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let name = after[..end].trim().to_ascii_lowercase();
                match vars.value(&name) {
                    Some(value) => out.push_str(value),
                    None => out.push_str(&rest[start..start + 2 + end + 2]),
                }
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Remove o primeiro marcador `{{cursor}}` (case-insensitive, ignorando espaços internos) e
/// devolve `(texto_limpo, Some(byte_offset))`. Se não houver marcador, devolve `(text, None)`.
pub fn extract_cursor(text: &str) -> (String, Option<usize>) {
    let mut rest = text;
    let mut prefix_len = 0usize;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        if after[..end].trim().eq_ignore_ascii_case("cursor") {
            let offset = prefix_len + start;
            let tail = &after[end + 2..];
            let mut out = String::with_capacity(offset + tail.len());
            out.push_str(&text[..offset]);
            out.push_str(tail);
            return (out, Some(offset));
        }
        let advance = start + 2 + end + 2;
        prefix_len += advance;
        rest = &rest[advance..];
    }
    (text.to_string(), None)
}

/// Conta quantos passos de seta esquerda (`Left Arrow`) movem o cursor do fim de `text`
/// até `cursor_offset`, tratando cada grapheme cluster estendido (multi-byte UTF-8, acentos
/// combinados, emojis e pares `\r\n`) como um único passo.
pub fn cursor_rewind_steps(text: &str, cursor_offset: Option<usize>) -> usize {
    let Some(offset) = cursor_offset else {
        return 0;
    };
    text.get(offset..)
        .map_or(0, |tail| tail.graphemes(true).count())
}

/// Expande cada texto de uma lista (regras aplicáveis).
pub fn expand_all(texts: &[String], vars: &Variables) -> Vec<String> {
    texts.iter().map(|t| expand(t, vars)).collect()
}

/// Estrutura com as variáveis expandidas nos cabeçalhos e no rótulo.
pub fn expand_structure(structure: &Structure, vars: &Variables) -> Structure {
    Structure {
        id: structure.id.clone(),
        label: expand(&structure.label, vars),
        sections: structure.sections.iter().map(|s| expand(s, vars)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Variables {
        Variables {
            branch: Some("feat/x".into()),
            workspace: Some("prompt-lens".into()),
            clipboard: Some("CLIP".into()),
            date: Some("2026-12-13".into()),
            time: Some("14:35".into()),
            datetime: Some("2026-12-13 14:35".into()),
            selection: Some("let x = 1;".into()),
        }
    }

    #[test]
    fn expands_case_insensitively_and_trims_inner_spaces() {
        let out = expand(
            "{{branch}} {{ BRANCH }} {{  Workspace}} {{clipboard }}",
            &vars(),
        );
        assert_eq!(out, "feat/x feat/x prompt-lens CLIP");
    }

    #[test]
    fn unknown_or_unavailable_variables_are_kept_verbatim() {
        let partial = Variables {
            branch: None,
            ..vars()
        };
        assert_eq!(
            expand("a {{ nope }} b {{Branch}}", &partial),
            "a {{ nope }} b {{Branch}}"
        );
        assert_eq!(expand("aberto {{branch", &vars()), "aberto {{branch");
        assert_eq!(
            expand("sem variáveis é ção", &vars()),
            "sem variáveis é ção"
        );
    }

    #[test]
    fn inserted_values_are_not_expanded_again() {
        let v = Variables {
            clipboard: Some("{{branch}}".into()),
            ..vars()
        };
        assert_eq!(expand("{{clipboard}}", &v), "{{branch}}");
    }

    #[test]
    fn expands_rules_and_structures() {
        let rules = expand_all(&["Work on {{branch}}".to_string()], &vars());
        assert_eq!(rules, ["Work on feat/x"]);
        let s = Structure {
            id: "x".into(),
            label: "{{workspace}}".into(),
            sections: vec!["Goal ({{branch}})".into()],
        };
        let out = expand_structure(&s, &vars());
        assert_eq!(
            (out.label.as_str(), out.sections[0].as_str()),
            ("prompt-lens", "Goal (feat/x)")
        );
    }

    #[test]
    fn fast_branch_reads_head_without_git() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/feat/p5\n").unwrap();
        assert_eq!(
            read_branch_fast(&repo.join("src")).as_deref(),
            Some("feat/p5")
        );
        let v = Variables::from_project(Some(&repo), "", Some("c".into()));
        assert_eq!(
            (
                v.branch.as_deref(),
                v.workspace.as_deref(),
                v.clipboard.as_deref()
            ),
            (Some("feat/p5"), Some("repo"), Some("c"))
        );
        std::fs::write(repo.join(".git").join("HEAD"), "0123456789abcdef\n").unwrap();
        assert_eq!(read_branch_fast(&repo), None, "HEAD destacado");

        // Linked worktree (`.git` file pointing via relative `gitdir:`)
        let wt_gitdir = dir.path().join("common_git").join("worktrees").join("wt1");
        std::fs::create_dir_all(&wt_gitdir).unwrap();
        std::fs::write(wt_gitdir.join("HEAD"), "ref: refs/heads/feat/worktree\n").unwrap();
        let wt = dir.path().join("wt1");
        std::fs::create_dir_all(wt.join("nested/sub")).unwrap();
        std::fs::write(wt.join(".git"), "gitdir: ../common_git/worktrees/wt1\n").unwrap();
        assert_eq!(
            read_branch_fast(&wt.join("nested/sub")).as_deref(),
            Some("feat/worktree")
        );
        let v_from = Variables::from_project(Some(&wt), "", None);
        assert_eq!(v_from.branch.as_deref(), Some("feat/worktree"));
    }

    #[test]
    fn read_branch_fast_handles_nested_dirs_worktrees_and_detached_head() {
        let dir = tempfile::tempdir().unwrap();
        // Normal repo + nested subdirectory (fake .git without objects/refs proves no `git` spawn)
        let repo = dir.path().join("main-repo");
        let nested = repo.join("crates").join("core").join("src");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(
            repo.join(".git").join("HEAD"),
            "ref: refs/heads/feature/fast-head\n",
        )
        .unwrap();
        assert_eq!(
            read_branch_fast(&repo).as_deref(),
            Some("feature/fast-head")
        );
        assert_eq!(
            read_branch_fast(&nested).as_deref(),
            Some("feature/fast-head")
        );

        // Variables::from_project reads HEAD without spawning git
        let vars = Variables::from_project(Some(&nested), "", None);
        assert_eq!(vars.branch.as_deref(), Some("feature/fast-head"));

        // Linked worktree with absolute gitdir
        let wt_gitdir_abs = repo.join(".git").join("worktrees").join("wt-abs");
        std::fs::create_dir_all(&wt_gitdir_abs).unwrap();
        std::fs::write(wt_gitdir_abs.join("HEAD"), "ref: refs/heads/wt/abs\n").unwrap();
        let wt_abs = dir.path().join("wt-abs");
        let wt_abs_nested = wt_abs.join("sub").join("dir");
        std::fs::create_dir_all(&wt_abs_nested).unwrap();
        std::fs::write(
            wt_abs.join(".git"),
            format!("gitdir: {}\n", wt_gitdir_abs.display()),
        )
        .unwrap();
        assert_eq!(read_branch_fast(&wt_abs).as_deref(), Some("wt/abs"));
        assert_eq!(read_branch_fast(&wt_abs_nested).as_deref(), Some("wt/abs"));

        // Linked worktree with relative gitdir
        let wt_gitdir_rel = repo.join(".git").join("worktrees").join("wt-rel");
        std::fs::create_dir_all(&wt_gitdir_rel).unwrap();
        std::fs::write(wt_gitdir_rel.join("HEAD"), "ref: refs/heads/wt/rel\n").unwrap();
        let wt_rel = dir.path().join("wt-rel");
        std::fs::create_dir_all(&wt_rel).unwrap();
        std::fs::write(
            wt_rel.join(".git"),
            "gitdir: ../main-repo/.git/worktrees/wt-rel\n",
        )
        .unwrap();
        assert_eq!(read_branch_fast(&wt_rel).as_deref(), Some("wt/rel"));

        // Detached HEAD in worktree returns None
        std::fs::write(
            wt_gitdir_rel.join("HEAD"),
            "deadbeef0123456789abcdef0123456789abcdef\n",
        )
        .unwrap();
        assert_eq!(read_branch_fast(&wt_rel), None);
    }

    #[test]
    fn workspace_falls_back_to_the_folder_name() {
        let v = Variables::from_project(Some(Path::new("C:/tmp/meu-projeto")), "", None);
        assert_eq!(v.workspace.as_deref(), Some("meu-projeto"));
    }

    #[test]
    fn expands_date_time_datetime_and_selection() {
        let out = expand(
            "{{date}} {{ TIME }} {{ datetime }} :: {{Selection}}",
            &vars(),
        );
        assert_eq!(out, "2026-12-13 14:35 2026-12-13 14:35 :: let x = 1;");
    }

    #[test]
    fn unavailable_selection_is_preserved_verbatim() {
        let v = Variables {
            selection: None,
            ..vars()
        };
        assert_eq!(expand("Review: {{selection}}", &v), "Review: {{selection}}");
    }

    #[test]
    fn single_pass_safety_applies_to_selection() {
        let v = Variables {
            selection: Some("{{date}} {{branch}}".into()),
            ..vars()
        };
        assert_eq!(expand("{{selection}}", &v), "{{date}} {{branch}}");
    }

    #[test]
    fn extract_cursor_strips_first_marker_and_returns_byte_offset() {
        assert_eq!(
            extract_cursor("Hello {{cursor}} world"),
            ("Hello  world".into(), Some(6))
        );
        assert_eq!(
            extract_cursor("Olá {{ CURSOR }}!"),
            ("Olá !".into(), Some("Olá ".len()))
        );
        assert_eq!(
            extract_cursor("a {{cursor}} b {{cursor}}"),
            ("a  b {{cursor}}".into(), Some(2))
        );
        assert_eq!(
            extract_cursor("{{branch}} {{cursor}}"),
            ("{{branch}} ".into(), Some(11))
        );
        assert_eq!(
            extract_cursor("no cursor here"),
            ("no cursor here".into(), None)
        );
        assert_eq!(
            extract_cursor("unclosed {{cursor"),
            ("unclosed {{cursor".into(), None)
        );
    }

    #[test]
    fn cursor_rewind_steps_counts_extended_graphemes_after_cursor() {
        let (clean, offset) = extract_cursor("Hello {{cursor}}world");
        assert_eq!(clean, "Hello world");
        assert_eq!(cursor_rewind_steps(&clean, offset), 5);

        // Precomposed and decomposed UTF-8 accents each count as one grapheme.
        let (clean, offset) = extract_cursor("Olá {{cursor}}café");
        assert_eq!(cursor_rewind_steps(&clean, offset), 4);
        let (clean, offset) = extract_cursor("a{{cursor}}e\u{0301}!");
        assert_eq!(cursor_rewind_steps(&clean, offset), 2);

        // Single emoji and multi-codepoint ZWJ emoji sequences each count as one grapheme.
        let (clean, offset) = extract_cursor("hi {{cursor}}🚀!");
        assert_eq!(cursor_rewind_steps(&clean, offset), 2);
        let (clean, offset) = extract_cursor("x{{cursor}}👨‍👩‍👧‍👦");
        assert_eq!(cursor_rewind_steps(&clean, offset), 1);

        // CRLF newline pairs count as a single grapheme cluster.
        let (clean, offset) = extract_cursor("line1{{cursor}}\r\nline2");
        assert_eq!(cursor_rewind_steps(&clean, offset), 6);
        let (clean, offset) = extract_cursor("line1{{cursor}}\r\n");
        assert_eq!(cursor_rewind_steps(&clean, offset), 1);
        let (clean, offset) = extract_cursor("line1{{cursor}}\nline2");
        assert_eq!(cursor_rewind_steps(&clean, offset), 6);

        // Trailing marker and absent marker require zero rewind steps.
        let (clean, offset) = extract_cursor("Hello {{cursor}}");
        assert_eq!(cursor_rewind_steps(&clean, offset), 0);
        let (clean, offset) = extract_cursor("no cursor here");
        assert_eq!(cursor_rewind_steps(&clean, offset), 0);

        // Out-of-bounds or non-char-boundary offsets safely return zero.
        assert_eq!(cursor_rewind_steps("café", Some(100)), 0);
        assert_eq!(cursor_rewind_steps("café", Some(4)), 0);
    }

    #[test]
    fn unix_secs_formats_expected_date_and_time() {
        // 2026-12-13 14:35:00 UTC = 1797172500
        let parts = unix_secs_to_utc_parts(1_797_172_500);
        assert_eq!(parts, (2026, 12, 13, 14, 35));
        assert_eq!(
            format_date_time_parts(parts),
            (
                "2026-12-13".to_string(),
                "14:35".to_string(),
                "2026-12-13 14:35".to_string()
            )
        );
        // Leap day 2024-02-29 00:00:00 UTC = 1709164800
        assert_eq!(unix_secs_to_utc_parts(1_709_164_800), (2024, 2, 29, 0, 0));
    }

    #[test]
    fn with_now_populates_formatted_date_time_fields() {
        let v = Variables::default().with_now();
        let date = v.date.as_deref().unwrap();
        let time = v.time.as_deref().unwrap();
        let datetime = v.datetime.as_deref().unwrap();
        assert_eq!(date.len(), 10);
        assert_eq!(time.len(), 5);
        assert_eq!(datetime, format!("{date} {time}"));
    }
}
