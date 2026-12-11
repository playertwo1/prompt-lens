# P0 — Spike GPUI e Fundação Windows

**Estado:** Concluída 10/12. **Checkpoint:** CP0 (APROVADO). **Índice:** [V1-STANDALONE](../V1-STANDALONE.md).

**Resultado:** Workspace Cargo compilando no Windows com versões travadas de `gpui` e `gpui-component`, provando o ciclo de vida da janela híbrida (flutuante + completa), bandeja do sistema, atalho global `Ctrl+Shift+Space` e prova de conceito de paste-back dentro do orçamento de leveza.

**Pré-requisito:** nenhum.

## Subfases
- [x] **P0.1** Inicializar o Cargo workspace (`promptlens-core`, `promptlens-platform`, `promptlens-app`) com `gpui-pre = 0.3.16` e `gpui-component = 0.13.0` travados e `cargo check`/`cargo build --release` passando no Windows (`rustc 1.100.1`). (D2, D3, D7)
- [x] **P0.2** Definir os traits de plataforma em `promptlens-platform/src/traits.rs` (`GlobalHotkey`, `SystemTray`, `PasteBack`, `SecretStore`, `TerminalLauncher`, `FileOpener`, `Notifier`). (D9)
- [x] **P0.3** Implementar no Windows o ícone de bandeja (`tray-icon`) e registro de atalho global com detecção de conflito (observado conflito local em `Ctrl+Shift+Space`; fallback/configuração de atalho entra em P3/P4). (D1, D11)
- [x] **P0.4** Montar protótipo de janela flutuante GPUI (`760×460` ↔ `1280×820` preservando texto no `InputState`), `Esc` com retorno de foco e `Ctrl+Enter` / paste-back validado em janela de teste e Bloco de Notas sem Enter. (D1, D4)
- [x] **P0.5** Medir em `--release`: executável `25,71 MiB` (pré-LTO/strip); `--tray` idle **1,48 MiB Working Set / 32,45 MiB Private Bytes** (`< 40 MB`); janela aberta `87,72 MiB WS / 54,11 MiB Private`; `--bench-open` mediana **28,13 ms** (`< 150 ms`). (D1, D3)
- [x] **P0.6** Validar o critério go/no-go de GPUI: **APROVADO** — GPUI 0.3.16 + `gpui-component` 0.13.0 mantidos para P1–P4. (D3)

## Aceite (CP0)
- `cargo build --release` gera binário único funcional no Windows sem dependências externas de Node ou WebView2.
- RAM medida em idle na bandeja **< 40 MB** e abertura da janela flutuante pelo atalho **< 150 ms** (mediana de 5 aberturas).
- Paste-back cola o texto na janela anterior (testado em Notepad, Windows Terminal e navegador/T3 Code) mantendo o texto no clipboard e **sem** pressionar Enter.
- **Condição de revisão:** se após ajustar o ciclo de vida da janela o build falhar ou o consumo ficar consistentemente acima do orçamento, parar e reabrir **D3** (avaliar `Iced`) antes de avançar para P1.
- O que NÃO pode ter acontecido: nenhuma tela de produto final construída ainda; nenhuma chave de API hardcoded.
