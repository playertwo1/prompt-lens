//! Variáveis vivas de template (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`).
//!
//! Valem para regras, estruturas e prompts, e são expandidas **antes da entrega**. O casamento
//! ignora maiúsculas/minúsculas e espaços internos (`{{ Branch }}` = `{{branch}}`). Variável
//! desconhecida, ou conhecida mas sem valor, fica como o usuário escreveu: nunca some em silêncio.

use crate::rules::Structure;
use std::borrow::Cow;
use std::path::Path;

/// Valores atuais das variáveis. `None` = indisponível (o texto da variável é preservado).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variables {
    pub branch: Option<String>,
    pub workspace: Option<String>,
    pub clipboard: Option<String>,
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
        }
    }

    /// Alias de [`Variables::from_project`] (mantido para compatibilidade; ambos leem `.git/HEAD`
    /// sem criar processos).
    pub fn from_project_fast(
        root: Option<&Path>,
        workspace_name: &str,
        clipboard: Option<String>,
    ) -> Self {
        Self::from_project(root, workspace_name, clipboard)
    }

    fn value(&self, name: &str) -> Option<&str> {
        match name {
            "branch" => self.branch.as_deref(),
            "workspace" => self.workspace.as_deref(),
            "clipboard" => self.clipboard.as_deref(),
            _ => None,
        }
    }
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
        let v = Variables::from_project_fast(Some(&repo), "", Some("c".into()));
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
}
