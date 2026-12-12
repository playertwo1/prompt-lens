//! Abrir arquivo de contexto no editor (P4.3): VS Code/Cursor com `-g caminho:linha` ou o editor
//! padrão do Windows. Planejamento puro; a execução fica em `windows::WindowsFileOpener`.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRequest {
    pub path: PathBuf,
    /// Linha (1-based) quando o editor souber ir até ela.
    pub line: Option<u32>,
    /// Preferência do usuário: `VS Code`, `Cursor`, `Padrão do sistema`, ou o nome de um
    /// executável (ex.: `notepad++`).
    pub editor: String,
}

/// Como abrir. O executor tenta em ordem e o último recurso é sempre o editor padrão do sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenPlan {
    Program {
        program: String,
        args: Vec<String>,
    },
    /// `ShellExecuteW("open", ...)`: o editor associado ao tipo de arquivo.
    SystemDefault(PathBuf),
}

fn is_system_default(editor: &str) -> bool {
    let e = editor.trim().to_ascii_lowercase();
    e.is_empty()
        || e.contains("padr")
        || e.contains("default")
        || e.contains("sistema")
        || e.contains("system")
}

fn located(path: &Path, line: Option<u32>) -> String {
    match line {
        Some(l) if l > 0 => format!("{}:{l}", path.display()),
        _ => path.display().to_string(),
    }
}

pub fn plan_open(request: &OpenRequest) -> Vec<OpenPlan> {
    let editor = request.editor.trim();
    let lower = editor.to_ascii_lowercase();
    let mut plans = Vec::new();
    // `code`/`cursor` no Windows são scripts `.cmd`; `-g` abre na linha pedida.
    let goto = |program: &str| OpenPlan::Program {
        program: program.to_string(),
        args: vec!["-g".into(), located(&request.path, request.line)],
    };
    if lower == "vs code" || lower == "vscode" || lower == "code" || lower == "visual studio code" {
        plans.push(goto("code.cmd"));
    } else if lower == "cursor" {
        plans.push(goto("cursor.cmd"));
    } else if !is_system_default(editor) {
        plans.push(OpenPlan::Program {
            program: editor.to_string(),
            args: vec![request.path.display().to_string()],
        });
    }
    plans.push(OpenPlan::SystemDefault(request.path.clone()));
    plans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(editor: &str, line: Option<u32>) -> OpenRequest {
        OpenRequest {
            path: PathBuf::from(r"C:\proj\src\main.rs"),
            line,
            editor: editor.into(),
        }
    }

    #[test]
    fn vs_code_goes_to_the_line_and_falls_back_to_the_system_editor() {
        let plans = plan_open(&req("VS Code", Some(42)));
        assert_eq!(
            plans,
            vec![
                OpenPlan::Program {
                    program: "code.cmd".into(),
                    args: vec!["-g".into(), r"C:\proj\src\main.rs:42".into()]
                },
                OpenPlan::SystemDefault(PathBuf::from(r"C:\proj\src\main.rs")),
            ]
        );
    }

    #[test]
    fn without_a_line_the_path_is_plain() {
        let OpenPlan::Program { args, .. } = &plan_open(&req("vscode", None))[0] else {
            panic!()
        };
        assert_eq!(args[1], r"C:\proj\src\main.rs");
        let OpenPlan::Program { args, .. } = &plan_open(&req("Cursor", Some(0)))[0] else {
            panic!()
        };
        assert_eq!(args[1], r"C:\proj\src\main.rs", "linha 0 é ignorada");
    }

    #[test]
    fn system_default_and_custom_editors() {
        for pref in ["", "Padrão do sistema", "default", "System default"] {
            assert_eq!(
                plan_open(&req(pref, Some(3))),
                vec![OpenPlan::SystemDefault(PathBuf::from(
                    r"C:\proj\src\main.rs"
                ))],
                "{pref}"
            );
        }
        let plans = plan_open(&req("notepad++", None));
        assert_eq!(plans.len(), 2);
        assert!(matches!(&plans[0], OpenPlan::Program { program, .. } if program == "notepad++"));
    }
}
