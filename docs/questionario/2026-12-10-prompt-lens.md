# PromptLens — Standalone (fork playertwo1/orca-enhance-prompt)
Status: concluído · Início: 2026-12-10 · Sessões: 2026-12-10
Objetivo: Transformar o plugin playertwo1/orca-enhance-prompt em um app desktop independente e leve em C:\Users\notefael\projetos\prompt-lens (**PromptLens**), utilizável em qualquer lugar e com qualquer agente/modelo, mantendo a qualidade e as funcionalidades do plugin.
Por quê: Poder usar o aprimoramento de prompts com contexto de projeto fora do Orca, em qualquer aplicativo e com qualquer agente ou modelo.
Sucesso: Abrir o PromptLens pelo atalho global em qualquer app no Windows (<150ms), gerar prompts com a mesma (ou superior) qualidade contextual do plugin original e colar de volta/disparar agente sem atrito, mantendo consumo baixo de RAM na bandeja (<40 MB em idle).
Fora de escopo: Interface CLI headless e servidor MCP local na v1 (parqueados para versões futuras); ganchos internos exclusivos do Orca (`allowOtherAgents`, `allowAgentActivity`, `allowEditorSaves`); suporte nativo macOS/Linux na v1 (arquitetura pronta via traits para v2); traduções VI/ZH/ES na v1.
Anti-metas: Aplicativo pesado (alto uso de RAM/CPU em idle, demora para abrir pelo atalho ou travamento de UI); prompts ruins gerados (perder a fidelidade dos prompts de sistema, heurísticas de contexto, relevância de código, regras/estruturas e fallbacks do fork original).
Combinado: ~8-10 perguntas · ritmo normal · preferir opções concretas (usuário prefere reagir a opções em vez de perguntas abertas)

## Contexto
- Repositório base: `https://github.com/playertwo1/orca-enhance-prompt` (branch `main`, licença MIT) — fonte: `gh repo view playertwo1/orca-enhance-prompt`
- Funcionalidades atuais do plugin: 5 níveis de contexto (arquivos, git, stack, `AGENTS.md`/instruções, busca por relevância, máscara de segredos, skills/ecossistema), CLIs por assinatura (Claude Code, Codex, Gemini CLI), múltiplos provedores de LLM com fallback (OpenAI, Anthropic, OpenRouter, Gemini, Groq, DeepSeek, Mistral, Ollama, LM Studio, OpenAI-compatible), regras globais/por projeto, estruturas de prompt, quick modes (incl. SDD), anexos/imagens, histórico, auto-enhance, toggles de privacidade, i18n (EN/VI/ZH/ES) — fonte: `README.md` e `orca-plugin.json`
- UI atual: React 19 + Tailwind CSS v4 + Radix UI / Base UI + Vite (`web/package.json`), design system flat monocromático documentado em `DESIGN.md` — fonte: `web/package.json` e `DESIGN.md`
- Acoplamentos ao Orca a substituir: `workspace.changed` / `workspace:read` / `workspace:write`, `terminal:send` / `terminal:read`, `agent:read` / `agent:launch`, `storage:own` / `settings:own` / `secrets:own`, `notifications:show` — fonte: `orca-plugin.json`
- Ambiente local: Windows, `C:\Users\notefael\projetos` existe, Rust (`.cargo`/`.rustup`) e Node instalados — fonte: listagem de `C:\Users\notefael`

## Decisões
### D1 - Formato do app no desktop
- Pergunta: Como o app deve aparecer e funcionar no seu desktop no dia a dia?
- Decisão: Híbrido — atalho global que abre um painel flutuante rápido sobre qualquer app (para melhorar e colar de volta) + modo janela completa expansível para modelos, regras, histórico e configurações.
- Por quê: Une velocidade para usar em qualquer aplicativo sem perder o conforto para gerenciar todos os recursos do plugin.
- Descartado: Painel lateral/flutuante único (menos espaço para regras longas e histórico); app desktop tradicional (exige Alt+Tab toda vez, menos imediato).

### D2 - Stack / linguagem do app
- Pergunta: Qual stack/linguagem devemos adotar para construir o app independente?
- Decisão: 100% Rust nativo (sem WebView, sem Node/JS em runtime — binário único, linguagem única, máxima leveza).
- Por quê: Prioridade máxima em leveza real (baixo consumo de RAM, startup instantâneo) e base unificada em Rust.
- Descartado: Tauri v2 + UI React/Tailwind (mantém WebView2 e duas linguagens); Tauri v2 + sidecar TS/Bun (mais pesado em RAM/disco por depender de runtime JS).
- Mão única: Trocar depois de implementar a UI e o motor exige reescrever toda a camada de interface.
- Revisar se: A implementação de componentes complexos da UI (composer multilinha, drawers pesquisáveis, preview de imagens) travar por limitação do framework Rust escolhido.

### D3 - Framework de UI nativa em Rust
- Pergunta: Qual framework de interface nativa em Rust devemos usar?
- Decisão: GPUI + `gpui-component` (com versões travadas).
- Por quê: Visual moderno GPU-acelerado (Win32/DirectWrite nativo, estilo Zed/Raycast) e 75+ componentes prontos em Rust com estilização estilo Tailwind.
- Descartado: Iced (menos componentes prontos, mais código manual para drawers/markdown/pickers); egui (visual tende a parecer ferramenta de debug).
- Mão única: Toda a camada de telas e componentes fica acoplada ao modelo do GPUI.
- Revisar se: Build ou incompatibilidade de versão do GPUI/`gpui-component` no Windows bloquear o spike inicial de validação.

### D4 - Entrega do prompt melhorado (v1)
- Pergunta: Quais formas de entrega do prompt melhorado devem entrar na v1? (Desmarcados ficam parqueados para depois)
- Decisão: Paste-back na janela anterior (sem pressionar Enter automaticamente) + Copiar para clipboard + Disparar agente CLI (Claude Code, Codex, Gemini CLI ou outro configurado) na pasta do projeto.
- Por quê: Cobre uso universal em qualquer janela e mantém a capacidade de lançar agentes do plugin original.
- Descartado: Interface CLI headless e servidor MCP local (parqueados para depois da v1).

### D5 - Seleção de projeto e modo sem projeto
- Pergunta: Como o app deve selecionar a pasta do projeto (e lidar com prompts fora de código)?
- Decisão: Seletor rápido no topo com projetos recentes, projetos fixados e opção "Sem projeto", lembrando o último usado.
- Por quê: Evita puxar contexto do repositório errado por engano e permite usar o app também para prompts gerais fora de código.
- Descartado: Detecção automática pelo título da janela ativa (heurística frágil no Windows); exigir sempre pasta de projeto (impede prompts gerais).

### D6 - Direção visual (UI/UX)
- Pergunta: Qual direção visual (UI/UX) você quer para o app e para as imagens de referência?
- Decisão: Raycast / Spotlight Moderno — tema escuro (com suporte a claro se desejado) com profundidade suave, borda luminosa discreta e cor de destaque limpa (ex.: azul-gelo ou âmbar) nos controles ativos e foco de teclado.
- Por quê: Entrega sensação imediata de command palette premium, alinhada ao modo híbrido flutuante + janela completa.
- Descartado: Precision Workbench estritamente monocromático (menos destaque visual); Minimalista Ultra-denso/Terminal (menos confortável para leitura longa e configs).

### D7 - Nome do app e pasta do projeto
- Pergunta: Qual nome vamos dar ao app (e à pasta em C:\Users\notefael\projetos)?
- Decisão: **PromptLens**, pasta `C:\Users\notefael\projetos\prompt-lens`.
- Por quê: Identidade própria alinhada ao visual Spotlight/Raycast e à proposta de enxergar o contexto do projeto.
- Descartado: `enhance-prompt` (muito preso ao fork); `prompt-forge` (mais genérico).

### D8 - Ganchos exclusivos internos do Orca e equivalentes no standalone
- Pergunta: não feita
- Decisão:
  - Remover da v1 os 3 ganchos internos exclusivos do host Orca (`allowOtherAgents` / `terminal:read`, `allowAgentActivity`, `allowEditorSaves`).
  - `allowOpenFiles` (clicar em um arquivo na lista de contexto) passa a abrir o arquivo no editor padrão do SO (ou VS Code configurado).
  - `notifications:show` vira toast in-app + notificação nativa opcional do Windows ao concluir em segundo plano.
  - "Disparar agente CLI" (D4) abre um terminal externo (Windows Terminal / PowerShell) na pasta do projeto já com o comando do agente (Claude Code, Codex, Gemini CLI ou template customizado) — sem embutir PTY interno para preservar leveza.
  - `auto-enhance` no standalone funciona como modo opcional "Enter melhora e já cola de volta" (sem monitorar digitação de outros apps).
- Por quê: Mantém todos os recursos úteis do plugin sem violar a anti-meta de leveza nem depender de APIs internas do Orca.
- Descartado: Embutir emulador de terminal PTY no app (aumenta muito o escopo e peso); monitorar digitação global em outros apps.
- Decidido por: Claude, padrão (vete se errado)

### D12 - Paleta de temas e cor de destaque
- Pergunta: Qual paleta de tema e cor de destaque devemos usar no PromptLens (e nas imagens de referência)?
- Decisão: Dark + Light com acento Azul-Gelo / Ciano (`#38BDF8`) nos controles ativos e foco de teclado (complementando D6).
- Por quê: Visual técnico, limpo e de alta legibilidade, coerente com a identidade óptica de "PromptLens" e usável em ambiente claro ou escuro.
- Descartado: Somente tema escuro; acento Âmbar (`#F59E0B`); acento Violeta (`#818CF8`).

### D13 - Ideias incorporadas de `yohangwak/orca-quick-prompts`
- Pergunta: Quais ideias do orca-quick-prompts devemos incorporar ao roadmap do PromptLens e quando?
- Decisão:
  - **Já na v1 (P4):** variáveis vivas de template (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`), sync multi-máquina via arquivo JSON local compartilhado (OneDrive/Google Drive/dotfiles, sem chaves de API no JSON) com export/import, e trava anti-clique acidental (2 cliques) para ações de alto impacto.
  - **Logo após v1 (Fase P5):** biblioteca completa de Quick Prompts / Snippets (0 ms sem LLM) com pastas colapsáveis (Global + Por Projeto, modo grade/lista), slots fixos `1–8` (`Ctrl+1..8`) que não deslocam ao desfixar, e modo Append (`Shift+Click`).
- Por quê: Aproveita os ganhos de produtividade sem atrasar a entrega principal da v1.
- Descartado: Seletor de abas internas do Orca / Steer `--now` e Status Bar do Orca (acoplados ao host Orca).

### D9 - Plataformas alvo na v1
- Pergunta: Qual deve ser o alvo de sistemas operacionais na v1 do PromptLens?
- Decisão: Windows-first na v1, com núcleo Rust portável e camada de sistema operacional isolada em traits (atalho global, paste-back, tray, cofre de credenciais) para suportar macOS/Linux na v2.
- Por quê: Entrega mais rápida e totalmente testável na máquina Windows atual sem comprometer portabilidade futura.
- Descartado: Multiplataforma (Windows + macOS + Linux) desde a v1 (alto esforço sem ambiente local de validação para macOS/Linux).

### D10 - Idiomas da interface (i18n)
- Pergunta: Quais idiomas devem existir na interface do PromptLens na v1?
- Decisão: PT-BR e Inglês (EN) na interface na v1; idioma do prompt melhorado continua configurável por pedido.
- Por quê: Atende o uso em português e inglês com menor custo de manutenção de traduções.
- Descartado: Todos os 5 idiomas (PT-BR, EN, ES, VI, ZH) na v1; somente inglês.

### D11 - Armazenamento local, segredos e atalho padrão
- Pergunta: não feita
- Decisão:
  - Configurações, regras globais/por projeto (indexadas por caminho, sem escrever arquivos dentro dos repositórios do usuário), estruturas e anexos salvos em `%APPDATA%\PromptLens`; histórico em SQLite local (`rusqlite`) para busca rápida e leve.
  - Chaves de API guardadas no Windows Credential Manager (`keyring`).
  - Atalho global configurável com padrão `Ctrl+Shift+Space` (evita conflito com `Alt+Space` do Windows / PowerToys Run); captura automática de texto selecionado via toggle opcional (desligada por padrão).
- Por quê: Padrão nativo seguro no Windows, 100% offline/local, não polui repositórios Git e evita conflitos de atalho.
- Descartado: Armazenamento em texto puro de chaves de API; escrever arquivos de config dentro de cada repositório; `Alt+Space` como padrão (conflita com o menu de sistema do Windows).
- Decidido por: Claude, padrão (vete se errado)

### D12 - Paleta de temas e cor de destaque
- Pergunta: Qual paleta de tema e cor de destaque devemos usar no PromptLens (e nas imagens de referência)?
- Decisão: Dark + Light com acento Azul-Gelo / Ciano (`#38BDF8`) nos controles ativos e foco de teclado (complementando D6).
- Por quê: Visual técnico, limpo e de alta legibilidade, coerente com a identidade óptica de "PromptLens" e usável em ambiente claro ou escuro.
- Descartado: Somente tema escuro; acento Âmbar (`#F59E0B`); acento Violeta (`#818CF8`).

### D13 - Ideias incorporadas de `yohangwak/orca-quick-prompts`
- Pergunta: Quais ideias do orca-quick-prompts devemos incorporar ao roadmap do PromptLens e quando?
- Decisão:
  - **Já na v1 (P4):** variáveis vivas de template (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`), sync multi-máquina via arquivo JSON local compartilhado (OneDrive/Google Drive/dotfiles, sem chaves de API no JSON) com export/import, e trava anti-clique acidental (2 cliques) para ações de alto impacto.
  - **Logo após v1 (Fase P5):** biblioteca completa de Quick Prompts / Snippets (0 ms sem LLM) com pastas colapsáveis (Global + Por Projeto, modo grade/lista), slots fixos `1–8` (`Ctrl+1..8`) que não deslocam ao desfixar, e modo Append (`Shift+Click`).
- Por quê: Aproveita os ganhos de produtividade sem atrasar a entrega principal da v1.
- Descartado: Seletor de abas internas do Orca / Steer `--now` e Status Bar do Orca (acoplados ao host Orca).

## Decidir vendo
- Ciclo de vida da janela GPUI na bandeja (manter oculta vs recriar ao apertar o atalho; uma janela redimensionável vs duas janelas) — aprovado quando: spike inicial no Windows atingir RAM em idle < 40 MB e abertura pelo atalho < 150 ms.
- Imagens de referência UI/UX (modo flutuante + janela completa) — aprovado quando: usuário confirmar que o layout e a estética representam o PromptLens desejado.

## Riscos
- **Aplicativo pesado** (citado pelo usuário) — sinal de alerta: RAM em idle na bandeja > 40 MB, abertura do modo flutuante > 150ms, ou UI travando durante coleta de contexto/git. Mitigação: GPUI nativo em Rust, coleta de contexto 100% assíncrona em background com cancelamento, orçamento de performance medido no spike inicial antes de construir as telas.
- **Prompts ruins gerados** (citado pelo usuário) — sinal de alerta: prompts genéricos que ignoram arquivos reais, `AGENTS.md`, git diff ou comandos de teste do projeto. Mitigação: portar fielmente `src/prompts.ts`, `src/context/*`, `src/rules.ts` e `src/presets.ts` do fork; validar com testes determinísticos comparando o **contexto montado + system prompt** do Rust contra o plugin original, além de evals com casos reais baseados em `scripts/eval-prompts.mjs`.
- **Instabilidade pré-1.0 de GPUI + `gpui-component` no Windows** — sinal de alerta: falha de compilação Win32/DirectWrite ou quebra de API em crates git. Mitigação: travar `rev`/tag exatos no `Cargo.toml` e validar janela flutuante + janela completa + input + tray + hotkey no spike inicial antes de construir as telas.
- **Paste-back falhar em janelas específicas do Windows** (janelas elevadas/UIPI ou terminais que usam `Ctrl+Shift+V`) — sinal de alerta: texto não aparece na janela alvo ao enviar. Mitigação: sempre copiar para o clipboard antes de simular cola, oferecer configuração de atalho de cola (`Ctrl+V` vs `Ctrl+Shift+V`) e fallback claro com feedback visual.

## Em aberto
- Validação prática do orçamento de RAM (<40 MB) e latência (<150 ms) do GPUI no Windows · bloqueia: sim (define ciclo de vida da janela) · decidir quando: no spike inicial da Fase P0 · depende de: medição real na máquina Windows

## Próximos passos
- Criar a estrutura inicial do projeto em `C:\Users\notefael\projetos\prompt-lens` (com este registro em `docs/questionario/2026-12-10-prompt-lens.md`).
- Gerar as 3 imagens de referência UI/UX em `docs/design/` (modo flutuante Dark, janela completa Dark, tela de Modelos em Light Mode).
- Documentar o Design System (`DESIGN.md`) e a arquitetura de crates Rust/GPUI (`docs/ARCHITECTURE.md`).
- Criar o roadmap em fases (`ROADMAP.md`, `docs/roadmap/V1-STANDALONE.md` e `P0` a `P4`).
- Executar a Fase **P0 — Spike GPUI no Windows** (opcionalmente rodar a skill `plano` antes de iniciar o código da P0).
