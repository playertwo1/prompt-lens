//! Disparar agente CLI em terminal externo (P4.2): Windows Terminal com reserva para
//! `pwsh.exe`/`powershell.exe`, sempre na pasta do projeto.
//!
//! Este módulo só **planeja** os comandos (puro, testável em qualquer SO); quem executa é
//! `windows::WindowsTerminalLauncher`. O prompt nunca vai na linha de comando: vai para um arquivo
//! temporário que o próprio script lê e apaga, evitando limites de tamanho, `;` do `wt.exe` e
//! problemas de aspas. O PromptLens **não** pressiona Enter por você, e a CLI só recebe o prompt
//! como argumento quando isso é seguro (executável `.exe`); caso contrário abre a CLI vazia e o
//! prompt continua na área de transferência.

use base64::Engine as _;
use std::path::{Path, PathBuf};

/// Agentes com adaptador pronto, ou um template do usuário.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAgent {
    Claude,
    Codex,
    Agy,
    /// Comando PowerShell do usuário. `{{prompt}}` vira a variável com o prompt e `{{dir}}` a pasta.
    Custom(String),
}

impl CliAgent {
    /// Binário (nome no `PATH`) dos adaptadores prontos.
    pub fn binary(&self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("claude"),
            Self::Codex => Some("codex"),
            Self::Agy => Some("agy"),
            Self::Custom(_) => None,
        }
    }

    /// `claude`, `claude.exe`, `Codex`, `agy-cli`... → adaptador; outro nome → `None`.
    pub fn from_binary(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        let stem = lower.trim_end_matches(".exe").trim_end_matches(".cmd");
        match stem {
            "claude" | "claude-code" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "agy" | "agy-cli" => Some(Self::Agy),
            _ => None,
        }
    }

    /// Como o prompt entra na CLI (`$p` é a variável do script).
    fn prompt_args(&self) -> &'static str {
        match self {
            // `-i` = `--prompt-interactive`: abre a sessão já com o prompt, sem rodar em modo one-shot.
            Self::Agy => "-i $p",
            _ => "$p",
        }
    }
}

/// Mensagens de status exibidas via `Write-Host` no script PowerShell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalMessages {
    /// Exibida quando o terminal abre sem agente CLI.
    pub terminal_ready: String,
    /// Exibida quando a CLI não é `.exe` nativo e o usuário precisa colar do clipboard.
    pub prompt_copied_hint: String,
}

impl Default for TerminalMessages {
    fn default() -> Self {
        Self {
            terminal_ready: "PromptLens: terminal ready.".to_string(),
            prompt_copied_hint:
                "PromptLens: prompt copied; paste with Ctrl+Shift+V and review before sending."
                    .to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    /// Pasta do projeto (`None` = pasta padrão do terminal).
    pub dir: Option<PathBuf>,
    /// `None` abre só o terminal, sem CLI.
    pub agent: Option<CliAgent>,
    /// Preferência: `Windows Terminal` (padrão) ou `PowerShell`.
    pub terminal: String,
    /// Prompt pronto para a CLI (gravado em arquivo temporário pelo executor).
    pub prompt: String,
    /// Mensagens localizadas para os `Write-Host` do script PowerShell.
    pub messages: TerminalMessages,
}

/// Um jeito de abrir o terminal; o executor tenta os planos em ordem até um funcionar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Programa de console fora do Windows Terminal: precisa da própria janela.
    pub new_console: bool,
}

fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// `C:\proj\` → `C:\proj` (barra final escapa a aspa na linha de comando do Windows).
fn clean_dir(dir: &Path) -> String {
    let text = dir.to_string_lossy().into_owned();
    let trimmed = text.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() || trimmed.ends_with(':') {
        text
    } else {
        trimmed.to_string()
    }
}

/// Script PowerShell executado dentro do terminal.
pub fn powershell_script(request: &LaunchRequest, prompt_file: &Path) -> String {
    let Some(agent) = &request.agent else {
        return format!("Write-Host {}", ps_quote(&request.messages.terminal_ready));
    };
    let read = format!(
        "$p = Get-Content -Raw -Encoding UTF8 -LiteralPath {f}; Remove-Item -LiteralPath {f} -Force -ErrorAction SilentlyContinue; ",
        f = ps_quote(&prompt_file.to_string_lossy())
    );
    match agent {
        CliAgent::Custom(template) => {
            let dir = request
                .dir
                .as_deref()
                .map(|d| ps_quote(&clean_dir(d)))
                .unwrap_or_else(|| "(Get-Location).Path".into());
            let body = template
                .replace("{{prompt}}", "$p")
                .replace("{{dir}}", &dir);
            format!("{read}{body}")
        }
        ready => {
            let bin = ready.binary().expect("adaptadores prontos têm binário");
            let args = ready.prompt_args();
            let copied_hint = ps_quote(&request.messages.prompt_copied_hint);
            // Windows PowerShell 5.1 não escapa aspas ao chamar executáveis nativos.
            format!(
                "{read}$c = Get-Command {bin} -ErrorAction SilentlyContinue; \
                 if ($c -and $c.CommandType -eq 'Application' -and $c.Source -like '*.exe') {{ \
                 if ($PSVersionTable.PSVersion.Major -lt 7) {{ $p = $p -replace '(\\\\*)\"', '$1$1\\\"' }}; \
                 & $c.Source {args} }} \
                 else {{ Write-Host {copied_hint}; & {bin} }}"
            )
        }
    }
}

/// `-EncodedCommand` pede UTF-16LE em Base64: sem aspas nem `;` que o `wt.exe` interpretaria.
pub fn encode_command(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Planos de execução, do preferido ao último recurso. `have` diz se um executável está no `PATH`.
pub fn plan_launch(
    request: &LaunchRequest,
    prompt_file: &Path,
    have: &dyn Fn(&str) -> bool,
) -> Vec<LaunchPlan> {
    let encoded = encode_command(&powershell_script(request, prompt_file));
    let shell_args = |_: &str| -> Vec<String> {
        vec![
            "-NoLogo".into(),
            "-NoExit".into(),
            "-EncodedCommand".into(),
            encoded.clone(),
        ]
    };
    let mut shells = Vec::new();
    if have("pwsh.exe") {
        shells.push("pwsh.exe");
    }
    shells.push("powershell.exe");

    let pref = request.terminal.to_ascii_lowercase();
    let wants_wt = !(pref.contains("powershell") || pref.contains("pwsh"));
    let dir = request.dir.as_deref().map(clean_dir);

    let mut plans = Vec::new();
    if wants_wt {
        let mut args = Vec::new();
        if let Some(dir) = &dir {
            args.push("-d".to_string());
            args.push(dir.clone());
        }
        args.push(shells[0].to_string());
        args.extend(shell_args(shells[0]));
        plans.push(LaunchPlan {
            program: "wt.exe".into(),
            args,
            cwd: None,
            new_console: false,
        });
    }
    for shell in shells {
        plans.push(LaunchPlan {
            program: shell.into(),
            args: shell_args(shell),
            cwd: dir.as_ref().map(PathBuf::from),
            new_console: true,
        });
    }
    plans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(agent: Option<CliAgent>, terminal: &str) -> LaunchRequest {
        LaunchRequest {
            dir: Some(PathBuf::from(r"C:\Users\me\meu projeto\")),
            agent,
            terminal: terminal.into(),
            prompt: "oi".into(),
            messages: TerminalMessages::default(),
        }
    }

    fn decode(encoded: &str) -> String {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap();
        let units: Vec<u16> = bytes
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    }

    #[test]
    fn maps_binaries_to_adapters() {
        assert_eq!(CliAgent::from_binary("claude"), Some(CliAgent::Claude));
        assert_eq!(CliAgent::from_binary("Codex.EXE"), Some(CliAgent::Codex));
        assert_eq!(CliAgent::from_binary("agy"), Some(CliAgent::Agy));
        assert_eq!(CliAgent::from_binary("agy.exe"), Some(CliAgent::Agy));
        assert_eq!(CliAgent::from_binary("Agy-CLI"), Some(CliAgent::Agy));
        assert_eq!(CliAgent::Agy.binary(), Some("agy"));
        assert_eq!(CliAgent::from_binary("aider"), None);
    }

    #[test]
    fn windows_terminal_comes_first_in_the_project_folder_with_pwsh() {
        let file = Path::new(r"C:\Temp\p.txt");
        let plans = plan_launch(
            &request(Some(CliAgent::Claude), "Windows Terminal"),
            file,
            &|_| true,
        );
        let wt = &plans[0];
        assert_eq!(wt.program, "wt.exe");
        assert_eq!(
            &wt.args[..3],
            ["-d", r"C:\Users\me\meu projeto", "pwsh.exe"],
            "sem barra final, que escaparia a aspa"
        );
        assert!(
            !wt.args.iter().any(|a| a.contains(';')),
            "wt.exe trata ';' como separador de comandos"
        );
        assert_eq!(
            plans.iter().map(|p| p.program.as_str()).collect::<Vec<_>>(),
            ["wt.exe", "pwsh.exe", "powershell.exe"]
        );
        assert!(plans[1].new_console && plans[1].cwd.is_some());
    }

    #[test]
    fn falls_back_to_windows_powershell_when_pwsh_is_missing() {
        let plans = plan_launch(
            &request(Some(CliAgent::Codex), "Windows Terminal"),
            Path::new("p.txt"),
            &|_| false,
        );
        assert_eq!(plans[0].args[2], "powershell.exe");
        assert_eq!(plans.last().unwrap().program, "powershell.exe");
    }

    #[test]
    fn powershell_preference_skips_windows_terminal() {
        let plans = plan_launch(
            &request(Some(CliAgent::Agy), "PowerShell"),
            Path::new("p.txt"),
            &|_| true,
        );
        assert_eq!(plans[0].program, "pwsh.exe");
        assert!(plans.iter().all(|p| p.program != "wt.exe"));
    }

    #[test]
    fn ready_adapters_read_the_prompt_file_and_call_the_cli() {
        let file = Path::new(r"C:\Temp\it's.txt");
        for (agent, needle) in [
            (CliAgent::Claude, "Get-Command claude"),
            (CliAgent::Codex, "Get-Command codex"),
            (CliAgent::Agy, "& $c.Source -i $p"),
        ] {
            let script = powershell_script(&request(Some(agent), ""), file);
            assert!(script.contains(needle), "{script}");
            assert!(
                script.contains(r"'C:\Temp\it''s.txt'"),
                "aspa simples escapada: {script}"
            );
            assert!(
                script.contains("Remove-Item"),
                "o arquivo com o prompt é apagado"
            );
            assert!(
                !script.to_ascii_lowercase().contains("enter"),
                "nunca envia Enter"
            );
        }
        // O comando enviado ao terminal é só Base64.
        let plans = plan_launch(&request(Some(CliAgent::Claude), ""), file, &|_| true);
        let encoded = plans[0].args.last().unwrap();
        assert!(decode(encoded).contains("Get-Command claude"));
    }

    #[test]
    fn custom_template_expands_prompt_and_dir() {
        let template = "aider --message {{prompt}} --cwd {{dir}}".to_string();
        let script = powershell_script(
            &request(Some(CliAgent::Custom(template)), ""),
            Path::new("p.txt"),
        );
        assert!(
            script.ends_with(r"aider --message $p --cwd 'C:\Users\me\meu projeto'"),
            "{script}"
        );
    }

    #[test]
    fn no_agent_just_opens_the_terminal() {
        let script = powershell_script(&request(None, ""), Path::new("p.txt"));
        assert!(!script.contains("Get-Content"));
        assert!(script.contains("Write-Host 'PromptLens: terminal ready.'"));
    }

    #[test]
    fn powershell_script_uses_localized_messages_and_escapes_quotes() {
        let mut req = request(None, "Windows Terminal");
        req.messages = TerminalMessages {
            terminal_ready: "PromptLens: terminal pronto.".into(),
            prompt_copied_hint: "PromptLens: prompt copiado; cole com Ctrl+Shift+V.".into(),
        };
        let ready_script = powershell_script(&req, Path::new("p.txt"));
        assert_eq!(ready_script, "Write-Host 'PromptLens: terminal pronto.'");

        req.agent = Some(CliAgent::Claude);
        req.messages.prompt_copied_hint =
            "PromptLens: it's copied; paste with Ctrl+Shift+V.".into();
        let cli_script = powershell_script(&req, Path::new("p.txt"));
        assert!(
            cli_script.contains("Write-Host 'PromptLens: it''s copied; paste with Ctrl+Shift+V.'")
        );
    }
}
