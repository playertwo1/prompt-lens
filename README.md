<p align="center">
  <img src="assets/promptlens-icon.png" alt="PromptLens" width="96" />
</p>

<h1 align="center">PromptLens</h1>

<p align="center">
  <strong>Ideia solta entra, prompt preciso com contexto real do projeto sai — em qualquer aplicativo, para qualquer agente ou modelo.</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-100%25%20Nativo-FB923C?style=flat-square&logo=rust&logoColor=white" alt="100% Rust Nativo" />
  <img src="https://img.shields.io/badge/UI-GPUI%20%2B%20gpui--component-181C25?style=flat-square" alt="GPUI" />
  <img src="https://img.shields.io/badge/Windows-Native%20App-0284C7?style=flat-square&logo=windows&logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/RAM%20Idle-1.4%20MiB%20WS%20%7C%2032%20MiB%20Private-34D399?style=flat-square" alt="RAM Idle" />
  <img src="https://img.shields.io/badge/Abertura-~45ms-FB923C?style=flat-square" alt="Latency" />
  <img src="https://img.shields.io/badge/License-MIT-64748B?style=flat-square" alt="MIT License" />
</p>

---

**PromptLens** é a evolução standalone, **100% em Rust nativo (GPUI)**, do plugin [`playertwo1/orca-enhance-prompt`](https://github.com/playertwo1/orca-enhance-prompt) combinada com ideias de produtividade do [`orca-quick-prompts`](https://github.com/yohangwak/orca-quick-prompts).

Ele mora leve na bandeja do Windows, abre instantaneamente por atalho global sobre **qualquer janela** (T3 Code, Windows Terminal, VS Code, Cursor, navegador, ChatGPT, Claude) e se expande para um Workbench completo quando você quer ajustar modelos, regras, histórico ou Quick Prompts.

---

## Destaques

### Modo Híbrido: Barra Flutuante + Workbench Completo
- **Barra Flutuante (estilo Raycast/Spotlight):** abre centralizada por atalho global com foco imediato no composer, quick modes, slots fixos `1–8`, preview de contexto e entrega sem tirar a mão do teclado.
- **Workbench Completo:** alterna em 1 clique preservando seu rascunho, anexos e resultado, com 6 abas: **Melhorar**, **Quick Prompts**, **Modelos**, **Regras & Estruturas**, **Histórico** e **Configurações**.
- **Tema Dark + Light** com identidade tangerina (`#FB923C` / `#C2410C`) e interface em **Português (BR) e Inglês**.

### Contexto Real do Projeto em 5 Níveis
- **Off → Basic → Standard → Deep → Max** + modo **Sem projeto** para prompts gerais fora de código.
- Lê `.gitignore`, árvore de arquivos, detecção de stack, `AGENTS.md` / `CLAUDE.md` / regras locais, `git status` e `git diff` (assíncrono e cancelável, sem janela preta de console), busca de relevância de código e skills (`Ctrl+/`).
- **Máscara automática de segredos** antes de enviar qualquer conteúdo ao modelo, com contagem visível e checkboxes para desmarcar qualquer item.

### Use sua Assinatura ou Qualquer Provedor com Fallback
- **CLIs por assinatura (sem API key):** auto-detecção de **Claude Code**, **Codex** e **Agy CLI**, com escolha de **modelo** e **esforço (`Auto` / `Low` / `Medium` / `High`)** por agente.
- **Provedores por API & Locais:** OpenAI, Anthropic, Gemini, OpenRouter, Groq, DeepSeek, Mistral, Ollama, LM Studio e qualquer endpoint OpenAI-compatível, com **cadeia de fallback automática** (429 / 500 / timeout).

### Entrega Universal + Quick Prompts (0 ms)
- **Paste-back na janela anterior (`Ctrl+Enter`):** devolve o foco para o app onde você estava e cola o prompt sem pressionar Enter automaticamente (com fallback garantido no clipboard em janelas elevadas e suporte a `Ctrl+V` / `Ctrl+Shift+V`).
- **Disparar agente CLI em terminal externo (`Ctrl+T`):** abre Windows Terminal / PowerShell direto na pasta do projeto.
- **Quick Prompts & Slots Fixos `1–8` (`Ctrl+1..8`):** biblioteca em pastas colapsáveis (Global e Por Projeto), modo **Append (`Shift+Click`)**, trava **2-cliques** para ações críticas e variáveis vivas (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`) expandidas em `< 20 ms` sem chamar LLM.

### Privacidade, Sync e Leveza Real
- **100% local e offline-first:** configurações/regras em `%APPDATA%\PromptLens` (nunca escreve arquivos dentro dos seus repositórios Git), histórico pesquisável em **SQLite FTS5** com redação de segredos, e chaves de API exclusivamente no **Windows Credential Manager**.
- **Sync multi-máquina via JSON compartilhado** (OneDrive, Google Drive, Dropbox ou `dotfiles`) excluindo estritamente qualquer chave de API.

---

## Métricas Reais (`--release` no Windows)

| Métrica | Resultado |
|---|---|
| **Stack** | 100% Rust nativo (`gpui-pre` + `gpui-component`), zero Node, zero Electron, zero WebView2 |
| **RAM em idle na bandeja (`--tray`)** | **1,4 MiB Working Set** / **32,3 MiB Private Bytes** |
| **Abertura pelo atalho (`--bench-open`)** | **~45 ms** mediana |
| **Contexto nível `Deep` (~500 arquivos)** | **~155 ms** (debug) |
| **Quick Prompts (`{{branch}}`/`{{workspace}}`/`{{clipboard}}`)** | **< 20 ms** sem rede/LLM |
| **Suíte de testes** | **275+ testes** automatizados no workspace Cargo |

---

## Instalação no Windows

### 1. Compilar e instalar como programa nativo do Windows
Requer **Rust / Cargo** instalado no Windows:

```powershell
cargo build --release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-local.ps1
```

Isso instala o **PromptLens** em `%LOCALAPPDATA%\PromptLens`, cria atalhos no **Menu Iniciar** e na **Área de Trabalho** (com ícone nativo), registra em **Configurações → Aplicativos Instalados** (com desinstalador próprio) e habilita abrir via **`Win+R` → `promptlens`**.

Para iniciar automaticamente minimizado na bandeja junto com o Windows:
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-local.ps1 -AutoStart
```

Para desinstalar (preservando seus dados em `%APPDATA%\PromptLens`):
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-local.ps1 -Uninstall
```

---

## Atalhos Principais

| Atalho | Ação |
|---|---|
| Atalho global configurável (gravador + chips em **Configurações**) | Abre/fecha o Modo Flutuante sobre qualquer app |
| `Enter` | Melhora o prompt atual |
| `Ctrl+Enter` | Cola o prompt de volta na janela anterior (sem enviar Enter) |
| `Ctrl+T` | Abre o menu para disparar agente CLI em terminal externo |
| `Ctrl+/` | Abre o popover de Skills do projeto |
| `Ctrl+1` … `Ctrl+8` | Dispara os Quick Prompts fixados nos Slots `1–8` |
| `Shift+Click` (Quick Prompt) | Modo **Append** — anexa ao rascunho atual sem apagar |
| `Esc` | Fecha a janela para a bandeja e devolve o foco |

---

## Arquitetura do Workspace

```text
prompt-lens/
├── assets/                   # Ícone oficial (.png e .ico multi-resolução)
├── crates/
│   ├── promptlens-core/      # Motor 100% portável: contexto 5 níveis, prompts, CLIs, LLM/fallback, SQLite FTS5, Quick Prompts, Sync JSON, i18n
│   ├── promptlens-platform/  # Traits de SO + Win32 (tray, hotkey, paste-back, Credential Manager, terminal launcher, file opener)
│   └── promptlens-app/       # Interface nativa GPUI + gpui-component (Modo Flutuante + Workbench 6 abas)
├── scripts/
│   └── install-local.ps1     # Instalador e desinstalador nativo Windows
└── docs/
    ├── ARCHITECTURE.md       # Arquitetura detalhada e mapeamento do fork
    ├── design/               # Stitch UI Kit oficial (16 telas)
    ├── questionario/         # Registro completo das decisões (D1–D13)
    └── roadmap/              # Roadmap em fases (P0–P5 concluídas)
```

---

## Documentação & Créditos

- **Arquitetura:** [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- **Design System:** [DESIGN.md](DESIGN.md)
- **Roadmap (P0–P5 Concluídas):** [ROADMAP.md](ROADMAP.md) → [docs/roadmap/V1-STANDALONE.md](docs/roadmap/V1-STANDALONE.md)
- **Decisões do Projeto:** [docs/questionario/2026-12-10-prompt-lens.md](docs/questionario/2026-12-10-prompt-lens.md)
- Inspirado no fork [`playertwo1/orca-enhance-prompt`](https://github.com/playertwo1/orca-enhance-prompt) (baseado em `cattfan/orca-enhance-prompt`) e em ideias de [`yohangwak/orca-quick-prompts`](https://github.com/yohangwak/orca-quick-prompts).

## Licença

MIT
