# Arquitetura — PromptLens

Documento técnico de referência para portar e evoluir [`playertwo1/orca-enhance-prompt`](https://github.com/playertwo1/orca-enhance-prompt) para um aplicativo desktop **100% Rust nativo** com **GPUI + `gpui-component`** (Windows-first, núcleo portável).

Referência de decisões: [2026-12-10-prompt-lens.md](questionario/2026-12-10-prompt-lens.md).

---

## 1. Estrutura de Workspace Cargo

```text
prompt-lens/
├── Cargo.toml                  # Cargo workspace (versões GPUI travadas por tag/rev)
├── crates/
│   ├── promptlens-core/        # Núcleo 100% puro e portável (zero dependência de UI ou Win32)
│   │   ├── context/            # 5 níveis de contexto (files, gitignore, git, stack, instructions, relevance, secrets, ecosystem)
│   │   ├── prompts/            # System prompts, estilos, estruturas, quick modes (incl. SDD), regras
│   │   ├── providers/          # Clientes HTTP (OpenAI, Anthropic, Gemini, OpenRouter, Groq, DeepSeek, Mistral, Ollama, LM Studio)
│   │   ├── cli_runner/         # Detecção e execução one-shot de CLIs por assinatura (Claude Code, Codex, Gemini CLI)
│   │   ├── fallback/           # Cadeia de fallback com retry/classificação de erro e telemetria local de latência
│   │   ├── storage/            # SQLite (rusqlite) para histórico + JSON/TOML para configs, regras, projetos recentes/fixados
│   │   ├── attachments/        # Validação, limites de imagem/texto e leitura de anexos
│   │   └── i18n/               # Dicionários PT-BR e EN (compilados no binário)
│   │
│   ├── promptlens-platform/    # Traits de SO + implementação Windows (Win32)
│   │   ├── traits.rs           # GlobalHotkey, SystemTray, PasteBack, SecretStore, TerminalLauncher, FileOpener, Notifier
│   │   └── windows/            # Implementações Win32 (RegisterHotKey, tray-icon, SendInput + clipboard, keyring/CredMan, WT/PowerShell)
│   │
│   └── promptlens-app/         # Binário desktop GPUI + gpui-component
│       ├── main.rs             # Boot, ciclo de vida tray/janela, runtime Tokio em background
│       ├── theme.rs            # Tokens Dark + Light com acento #38BDF8 (DESIGN.md)
│       ├── state.rs            # Estado reativo global (projeto ativo, composer, resultado, fila de cancelamento)
│       ├── windows/
│       │   ├── floating.rs     # Modo Flutuante (Command Bar Raycast/Spotlight)
│       │   └── workbench.rs    # Modo Janela Completa (2 colunas + sidebar)
│       └── views/              # Abas: enhance, models, rules, history, settings
│
└── docs/
    ├── questionario/           # Decisões fechadas (D1–D12)
    ├── design/                 # Imagens de referência UI/UX
    └── roadmap/                # Roadmap em fases (V1-STANDALONE)
```

---

## 2. Mapeamento do Fork (`orca-enhance-prompt`) → `PromptLens`

| Módulo no Fork (TypeScript) | Destino no PromptLens (Rust) | Mudança / Adaptação |
|---|---|---|
| `src/context/{files,gitignore,git,stack,instructions,relevance,secrets,ecosystem}.ts` | `promptlens-core::context` | Porte fiel da lógica; `ignore` + `git2`/CLI `git` assíncrono com cancelamento por `CancellationToken`. |
| `src/prompts.ts`, `src/presets.ts`, `src/rules.ts` | `promptlens-core::prompts` | Porte 1:1 dos system prompts, estilos, estruturas e regras (globais + por projeto em `%APPDATA%\PromptLens`). |
| `src/llm.ts`, `src/models.ts`, `src/catalog.ts` | `promptlens-core::providers` + `fallback` | `reqwest` (rustls) + streaming/cancelamento + cadeia de fallback ordenada. |
| `src/cli.ts` | `promptlens-core::cli_runner` | Detecção em `PATH` + execução one-shot sem janela preta (`CREATE_NO_WINDOW` no Windows). |
| `src/history.ts` | `promptlens-core::storage` | SQLite local (`rusqlite`) em `%APPDATA%\PromptLens\history.db` com FTS5 para busca rápida. |
| `src/attachments.ts`, `src/images.ts`, `src/image-limits.ts` | `promptlens-core::attachments` | Validação de tamanho/MIME + paste de imagem do clipboard Windows. |
| `src/i18n.ts`, `src/i18n-dict.ts` | `promptlens-core::i18n` | Focado em `PT-BR` e `EN` na v1 (D10); idioma do prompt gerado livre por pedido. |
| `orca-plugin.json` (`terminal:send`) | `promptlens-platform::windows::paste_back` | Salva HWND anterior → copia para clipboard → devolve foco → simula `Ctrl+V` ou `Ctrl+Shift+V` (sem Enter). |
| `orca-plugin.json` (`agent:launch`) | `promptlens-platform::windows::terminal_launcher` | Abre Windows Terminal / PowerShell na pasta do projeto rodando o CLI escolhido com o prompt. |
| `orca-plugin.json` (`workspace.changed`) | `promptlens-app::state` (Seletor rápido) | Projetos recentes + fixados + "Sem projeto" (D5). |
| `orca-plugin.json` (`secrets:own`) | `promptlens-platform::windows::secret_store` | Windows Credential Manager via crate `keyring` (D11). |
| `orca-plugin.json` (`allowOpenFiles`) | `promptlens-platform::windows::file_opener` | Abre arquivo no editor padrão do SO ou VS Code (`code -g path:line`) (D8). |
| `allowOtherAgents`, `allowAgentActivity`, `allowEditorSaves` | *(Removido na v1)* | Exclusivos internos do host Orca (D8). |

---

## 3. Orçamento de Performance e Anti-metas

Conforme as anti-metas fechadas no questionário:
1. **Leveza real:**
   - RAM em idle minimizado na bandeja: **< 40 MB** (estratégia de ciclo de vida da janela GPUI validada no spike **P0**).
   - Abertura do modo flutuante via `Ctrl+Shift+Space`: **< 150 ms**.
   - Zero I/O síncrono na thread de renderização do GPUI (toda coleta de contexto, git e rede roda em pool `tokio`).
2. **Qualidade dos prompts:**
   - Testes determinísticos em `promptlens-core` comparando o **payload de contexto + system prompt** gerado pelo Rust contra fixtures geradas pelo fork original `playertwo1/orca-enhance-prompt`.
   - Bateria de evals adaptada de `scripts/eval-prompts.mjs` para garantir que nenhum caso real regrida em especificidade (arquivos reais, regras do repo, comandos de teste).

---

## 4. Segurança e Privacidade

- **100% local por padrão:** nenhuma telemetria, conta obrigatória ou envio de dados além do provedor/CLI escolhido pelo usuário.
- **Máscara de segredos:** executada sempre antes de enviar contexto ao modelo (com contador visível na UI).
- **Chaves de API:** nunca gravadas em JSON/SQLite em texto puro — armazenadas exclusivamente no Windows Credential Manager (com opção opt-in para ler variáveis de ambiente como `OPENAI_API_KEY`).
- **Não polui repositórios:** regras e configurações por projeto ficam em `%APPDATA%\PromptLens` indexadas pelo caminho canônico do repo.
