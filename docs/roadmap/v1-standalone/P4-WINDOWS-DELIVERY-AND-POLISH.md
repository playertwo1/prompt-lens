# P4 — Entrega Windows, Benchmark e Empacotamento v1

**Estado:** Concluída 11/12. **Checkpoint:** CP4 (APROVADO). **Índice:** [V1-STANDALONE](../V1-STANDALONE.md).

**Resultado:** Integração final com o ambiente Windows (paste-back robusto, disparo de CLIs em terminal externo, abertura de arquivos no editor, notificações), validação das metas de leveza e pacote instalável/portátil pronto para uso diário.

**Pré-requisito:** CP3 aprovado.

## Subfases
- [x] **P4.1** Endurecer o **Paste-back** no Windows (`HWND`, `Ctrl+V`/`Ctrl+Shift+V`, fallback UIPI no clipboard, captura de texto selecionado) e expandir `HotkeySpec` com fallback automático (`Ctrl+Shift+P` sem conflito). (D4, D11)
- [x] **P4.2** Implementar **Disparar agente CLI** em terminal externo (`wt.exe -d`, fallback `pwsh`/`powershell`) com adaptadores Claude, Codex, Gemini e template customizado (`Ctrl+T` e menu Disparar CLI). (D4, D8)
- [x] **P4.3** Implementar **Abrir arquivo de contexto** (`code -g` / editor padrão) e "Iniciar com o Windows" via `HKCU\...\Run`. (D8, D9)
- [x] **P4.4** Implementar **variáveis vivas** (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`), **Sync multi-máquina via JSON** (sem chaves de API) e **trava 2-cliques**. (D13)
- [x] **P4.5** Limpar warnings (0 warnings), validar **258 testes passando** e benchmark `--release`: `--tray` **1,4 MiB WS / 32,3 MiB Private** (`< 40 MB`), `--bench-open` mediana **52,7 ms** (41 ms instalado, `< 150 ms`). (Anti-metas)
- [x] **P4.6** Configurar `[profile.release]` e gerar pacote portátil local em `dist/PromptLens-win64/` (`promptlens.exe` 32,05 MiB, `README-PORTABLE.txt`, `SHA256SUMS.txt`, `scripts/install-local.ps1`, zero GitHub Actions). (D2, D9)

## Aceite (CP4)
- Todos os critérios de sucesso do questionário validados em build `--release`:
  - RAM em idle na bandeja **< 40 MB**;
  - Abertura do modo flutuante via `Ctrl+Shift+Space` **< 150 ms**;
  - Paste-back validado em pelo menos 4 alvos reais (T3 Code, Windows Terminal, VS Code/Cursor e navegador) sem pressionar Enter automaticamente;
  - Disparo de pelo menos 1 CLI (Claude Code, Codex ou Gemini CLI) abre terminal externo na pasta certa com o prompt pronto.
- Executável final instalado e testado a partir de um diretório limpo fora de `target/`.
- O que NÃO pode ter acontecido: nenhuma dependência de GitHub Actions, Node, Electron ou WebView2; nenhuma regressão na bateria de evals de P2.
