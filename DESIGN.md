# Design System — PromptLens

> **Estrela-guia:** *"Raycast / Spotlight Moderno encontra Precision Workbench"* — comando instantâneo em qualquer janela do Windows, superfícies planas de alto contraste, foco de teclado inequívoco e zero ruído decorativo.

**Fonte oficial da verdade:** o UI Kit do Google Stitch aprovado em [`docs/design/stitch/stitch_promptlens_desktop_ui_kit/`](docs/design/stitch/stitch_promptlens_desktop_ui_kit/) — tokens em [`promptlens_design_system.md`](docs/design/stitch/stitch_promptlens_desktop_ui_kit/promptlens_design_system.md) e 16 telas em `code.html`. Em caso de conflito, o UI Kit vence este arquivo. As 3 imagens antigas (`docs/design/0*.png`, acento `#38BDF8`) eram obsoletas e foram removidas do repositório.

Baseado nas decisões [D1, D3, D6, D7, D10, D12](docs/questionario/2026-12-10-prompt-lens.md) e na evolução do `DESIGN.md` do fork [`playertwo1/orca-enhance-prompt`](https://github.com/playertwo1/orca-enhance-prompt).

---

## 1. Telas Oficiais do Stitch UI Kit (16)

Base dos links: `docs/design/stitch/stitch_promptlens_desktop_ui_kit/<pasta>/code.html`.

### 1.1 Modo Flutuante (Command Bar — overlay `760px`)

| # | Tela | Arquivo | Cobre |
|---|---|---|---|
| 1 | Input (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/1._floating_command_bar_input_dark/code.html) | Estado inicial: projeto, nível de contexto, composer, anexos, quick modes, chips de contexto e rodapé de atalhos |
| 2 | Enhanced Result (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/2._floating_command_bar_enhanced_result_dark/code.html) | Prompt melhorado estruturado (Goal / Context & Files / Requirements / Done When), `Desfazer`, `Editar rascunho`, `Disparar CLI`, `Copiar`, `Colar na janela anterior` |
| 9 | Popover `Ctrl+/` Skills (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/9._floating_command_bar_popover_ctrl_skills_dark/code.html) | Lista de skills (`/fix`, `/sdd`, `/refactor`, `/review`), navegação `↑↓`, `Enter` aplica |
| 10 | Menu `Disparar CLI` (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/10._floating_command_bar_menu_disparar_cli_dark/code.html) | Claude Code / Codex / Gemini CLI + `Abrir no Windows Terminal` (`Ctrl+T`) |
| 11 | Seletor de Projetos (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/11._floating_command_bar_seletor_de_projetos_dark/code.html) | Busca, `FIXADOS`, `RECENTES`, `Sem projeto`, `Adicionar pasta...` (`Ctrl+O`) |
| 12 | Nível de Contexto (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/12._floating_command_bar_n_vel_de_contexto_dark/code.html) | Profundidade 1/5–5/5 (Mínimo → Máximo), orçamento de tokens, checklist do que entra, `Filtro de segredos ativo` |
| 15 | Input (Light) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/15._floating_command_bar_input_light/code.html) | Contraparte Light da tela 1 |
| 16 | Segredos Mascarados & Fallback (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/16._floating_command_bar_segredos_mascarados_fallback_dark/code.html) | Banner `N segredos mascarados` + `Inspecionar`, placeholders `[REDACTED_*]`, `Fallback Log` (CLI → API) |

### 1.2 Janela Completa — Workbench (`1440×900`, sidebar `240px`)

| # | Tela | Arquivo | Cobre |
|---|---|---|---|
| 3 | Melhorar (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/3._full_workbench_melhorar_dark/code.html) | 2 colunas: composer/opções/contexto à esquerda; resultado, progresso, desfazer e entrega à direita |
| 4 | Modelos & Fallback (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/4._full_workbench_modelos_fallback_dark/code.html) | CLIs detectadas, cadeia de fallback reordenável, provedores/API, teste de conexão |
| 5 | Regras & Estruturas (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/5._full_workbench_regras_estruturas_dark/code.html) | Regras globais e por projeto |
| 6 | Histórico (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/6._full_workbench_hist_rico_dark/code.html) | Busca instantânea, reutilizar/copiar/excluir |
| 7 | Configurações & Privacidade (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/7._full_workbench_configura_es_privacidade_dark/code.html) | Toggles de privacidade, atalho global, captura de seleção, `auto-enhance` |
| 8 | Melhorar (Light) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/8._full_workbench_melhorar_light/code.html) | Contraparte Light da tela 3 |
| 13 | Modal Adicionar Provedor (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/13._full_workbench_modal_adicionar_provedor_dark/code.html) | Provedor (Anthropic, OpenAI, Gemini, Groq, DeepSeek, Mistral, LM Studio, Custom API), API Key via `Windows Credential Manager`, modelo padrão, `Testar conexão` |
| 14 | Estruturas de Prompt (Dark) | [code.html](docs/design/stitch/stitch_promptlens_desktop_ui_kit/14._full_workbench_estruturas_de_prompt_dark/code.html) | Aba `Estruturas de Prompt` (templates `/fix`, `/sdd`, `/refactor`, `/review`, `Nova estrutura`, padrão do modo) |

### 1.3 Inventário de Componentes, Popovers e Modais

| Componente | Tipo | Telas |
|---|---|---|
| Command bar (barra de topo: projeto · nível de contexto · `Expandir`) | Overlay | 1, 2, 9–12, 15, 16 |
| Composer multilinha + anexos (`Anexar`, chip de arquivo removível) | Campo | 1, 9, 11, 12, 15 |
| Popover `Ctrl+/` Skills | Popover | 9 |
| Quick modes (`Auto`, `Bug Fix`, `Feature Spec (SDD)`, `Refactor`) | Pills | 1, 9, 11, 12, 15 |
| Seletor de projetos (fixados / recentes / `Sem projeto` / adicionar pasta) | Popover | 11 |
| Seletor de nível de contexto (1–5 + checklist de fontes + orçamento de tokens) | Popover | 12 |
| Chips de contexto (`AGENTS.md`, `git diff (N arquivos)`, `N segredos`) | Chips | 1, 9–12 |
| Resultado estruturado + `Desfazer` / `Editar rascunho` | Painel | 2, 3, 8 |
| Menu `Disparar CLI` (Claude Code · Codex · Gemini CLI · Windows Terminal) | Menu | 10 |
| Barra de entrega (`Copiar` + `Colar na janela anterior` `Ctrl+Enter`) | Ações | 2, 10, 16 |
| Estado `Segredos Mascarados` + `Fallback Log` | Banner/estado | 16 |
| Sidebar (`Melhorar`, `Modelos`, `Regras & Estruturas`, `Histórico`, `Configurações` + projetos) | Navegação | 3–8, 13, 14 |
| Cadeia de fallback reordenável + status de conexão | Lista | 4 |
| Modal `Adicionar Provedor de IA` | Modal | 13 |
| Aba `Estruturas de Prompt` (templates) | Aba | 14 |
| Toggles de privacidade e atalhos | Formulário | 7 |
| Alternância Dark/Light | Tema | 1↔15, 3↔8 |

---

## 2. Tokens de Cor (Dark + Light, Acento Tangerina)

Superfícies neutras **carbono/grafite** sem tom azulado, separadas por hairlines `1px`. O acento tangerina é reservado a anel de foco, navegação ativa, pill de modo ativo, CTA primário e ícone da lente.

| Papel | Dark (Padrão) | Light | Uso |
|---|---|---|---|
| `primary` | `#FB923C` | `#9A3412` | Foco de teclado, item ativo, CTA primário, ícone da lente |
| `on-primary` | `#0B0B0D` | `#FFFFFF` | Texto sobre botão primário sólido |
| `surface` | `#0B0B0D` | `#FAFAFA` | Fundo principal da janela |
| `sidebar` | `#111114` | `#F4F4F5` | Barra lateral do Workbench |
| `card` | `#17171C` | `#FFFFFF` | Cards, composer, caixa de resultado |
| `hover` | `#202027` | `#E4E4E7` | Hover em linhas, pills e itens de lista |
| `border` | `#27272F` | `#E4E4E7` | Bordas `1px` e divisórias hairline |
| `border-control` | `#63636E` | `#76767F` | Contornos interativos `>= 3:1` (inputs, checkboxes, toggles, keycaps, botões secundários) |
| `on-surface` / `on-card` / `on-sidebar` | `#F4F4F5` | `#18181B` | Texto principal e títulos |
| `text-secondary` | `#A1A1AA` | `#52525B` | Labels, metadados, atalhos |
| `text-muted` | `#8E8E99` | `#63636D` | Metadados discretos, placeholders e texto desabilitado |
| `success` | `#34D399` | `#065F46` | CLI conectada, colado/copiado |
| `warning` | `#FBBF24` | `#92400E` | Fallback acionado, segredos mascarados |
| `danger` | `#F87171` | `#B91C1C` | Erro de provedor, ação destrutiva |
| `on-semantic` | `#0B0B0D` | `#FFFFFF` | Texto sobre botões semânticos sólidos (`success`/`warning`/`danger`) |

- **Tint do acento:** `primary/12`–`primary/15` para pill ativa e item selecionado; `ring-primary/25` para o brilho sutil da borda da command bar.
- **Semânticas (recalibradas para WCAG 2.1 AA >= 4.5:1 em ambos os temas):** Dark usa `success` `#34D399`, `warning` `#FBBF24`, `danger` `#F87171` com `on-semantic` `#0B0B0D`; Light usa `success` `#065F46`, `warning` `#92400E`, `danger` `#B91C1C` com `on-semantic` `#FFFFFF`.

---

## 3. Tipografia

- **UI:** `Inter`, raiz `13px`. **Mono** (caminhos, keycaps `Ctrl+Enter`/`Esc`/`Ctrl+/`/`Ctrl+K`, contadores de diff, tokens de código): `JetBrains Mono` com `tabular-nums`.
- **Piso de legibilidade:** nenhum texto funcional abaixo de `11px`.

| Token | Fonte | Tamanho / Peso / Altura | Uso |
|---|---|---|---|
| `headline-lg` | Inter | `18px` / 600 / `24px` | Títulos de tela |
| `headline-md` | Inter | `15px` / 600 / `20px` | Títulos de seção |
| `title-md` | Inter | `13px` / 600 / `18px` | Título de card/header |
| `body-md` | Inter | `13px` / 400 / `20px` | Corpo e composer |
| `body-sm` | Inter | `12px` / 400 / `18px` | Texto secundário |
| `label-md` | Inter | `12px` / 500 / `16px` | Labels, chips |
| `label-sm` | Inter | `11px` / 500 / `14px` (+`0.2px`) | Micro-badges |
| `mono-md` | JetBrains Mono | `12px` / 400 / `18px` | Caminhos e código |
| `mono-sm` | JetBrains Mono | `11px` / 500 / `14px` | Keycaps e contadores |

---

## 4. Formas, Elevação, Layout e Motion

- **Raios:** command bar `14px` (`lg`), cards/composer/painéis `10px` (`md`), botões/inputs/keycaps `6px` (`sm`), pills/status `9999px` (`full`).
- **Elevação:** profundidade por **camadas tonais** (`surface` → `sidebar` → `card`) e hairline `1px` `border`; sem gradientes decorativos. Sombra suave + anel `primary/25` reservados à command bar e aos popovers.
- **Espaçamento:** grade de `4px` (`4 · 8 · 12 · 16 · 24`, seção `32`). Workbench `1440×900` com sidebar fixa `240px` e titlebar mínima `40px`; command bar centralizada com `760px` de largura.
- **Ícones (Windows):** traço Lucide embutido em `crates/promptlens-app/assets/icons`, aplicado por `src/icons.rs`; nunca caractere Unicode desenhado pela fonte. Seleção em listas usa só o fundo `primary_tint`, sem barra lateral.
- **Motion:** mudanças de estado `80ms ease-out`; entrada de overlay `140ms cubic-bezier(0.16, 1, 0.3, 1)`; saída `100ms ease-in`. Nada quica nem repete.

### Modo Flutuante
- Altura dinâmica até `560px`, centralizada no monitor ativo.
- 100% operável por teclado: `Ctrl+Shift+Space` abre com foco no composer → `Tab`/`Shift+Tab` navega → `Enter` melhora → `Ctrl+Enter` cola na janela anterior → `Esc` fecha e devolve foco.
- **Expandir (`open_in_full`)** alterna para o Workbench preservando rascunho, anexos, contexto e resultado.

### Modo Janela Completa (Workbench)
- Sidebar com 5 seções: **Melhorar**, **Modelos**, **Regras & Estruturas**, **Histórico**, **Configurações** + projetos fixados/recentes e **Sem projeto**.
- Aba **Melhorar** em 2 colunas (Input + Contexto à esquerda; Resultado + Entrega à direita).
- Indicadores explícitos de rolagem quando listas forem cortadas (nunca fade/gradiente).

---

## 5. Voz e Conteúdo

Todo texto visível em **PT-BR** (com camada i18n `PT-BR`/`EN`), mantendo **PromptLens** e termos técnicos (`git diff`, `AGENTS.md`, `SDD`, `CLI`, `Paste-back`, `Windows Credential Manager`, `SQLite`) sem tradução. Copy concisa e orientada à ação (`Colar na janela anterior`, `Disparar CLI`, `Melhorar`).

---

## 6. Regras de Ouro (Do's & Don'ts)

- **Faça:** toda string visível via camada i18n (`PT-BR` e `EN`), mantendo `PromptLens` sem tradução.
- **Faça:** toda coleta de contexto e chamada de LLM assíncrona com feedback de progresso claro e botão de cancelar.
- **Faça:** mascarar segredos antes do envio e sinalizar com o estado `Segredos Mascarados` (tela 16).
- **Não faça:** bloquear a thread de UI do GPUI com I/O de disco, `git` ou HTTP.
- **Não faça:** pressionar `Enter` automaticamente após o paste-back (o usuário sempre revisa antes de enviar ao agente).
- **Não faça:** usar cores fora dos tokens acima (inclusive o antigo azul `#38BDF8`) ou texto menor que `11px`.
