# P5 — Quick Prompts, Pastas e Slots Fixos `1–8`

**Estado:** Concluída 11/12. **Checkpoint:** CP5 (APROVADO). **Índice:** [V1-STANDALONE](../V1-STANDALONE.md).

**Resultado:** Biblioteca de Quick Prompts / Snippets reutilizáveis (disparo instantâneo em 0 ms sem LLM, ou inserção no composer para melhorar) com pastas colapsáveis Global/Por Projeto, slots fixos `1–8` (`Ctrl+1..8`) e modo Append (`Shift+Click`), sincronizados junto ao JSON multi-máquina.

**Pré-requisito:** CP4 aprovado.

## Subfases
- [x] **P5.1** Modelar e persistir `QuickPrompt` e `QuickFolder` (`quick.rs`, `%APPDATA%\PromptLens\quick.json`) integrados ao Sync JSON (0 chaves de API). (D13)
- [x] **P5.2** Implementar slots fixos posicionais `1–8` (desfixar slot 4 não desloca slot 5) e expansão `{{branch}}` via `.git/HEAD` (`read_branch_fast`), `{{workspace}}` e `{{clipboard}}` em `< 20 ms`. (D13)
- [x] **P5.3** Construir aba **Quick Prompts** no Workbench (grade/lista, pastas colapsáveis, editores, PT-BR/EN) e barra de slots `1–8` (`Ctrl+1..8`) no Modo Flutuante. (D1, D13)
- [x] **P5.4** Implementar **Modo Append (`Shift+Click` / toggle)** preservando rascunho e trava visual de 2 cliques (`confirm_2_clicks`). (D13)
- [x] **P5.5** Validar **275 testes PASS (0 warnings)**, atualizar `dist/PromptLens-win64/promptlens.exe` (`32,58 MiB`) + `SHA256SUMS.txt` e confirmar `--tray` **1,4 MiB WS / 32,3 MiB Private** (`< 40 MB`) e `--bench-open` **45,8 ms** (`< 150 ms`). (D13, Anti-metas)

## Aceite (CP5)
- Disparar um Quick Prompt via clique ou `Ctrl+1..8` expande `{{branch}}`/`{{workspace}}`/`{{clipboard}}` e entrega em `< 20 ms` sem chamada de rede/LLM.
- Desfixar o slot 4 mantém o slot 5 na posição 5 (coberto por teste unitário).
- `Shift+Click` anexa o snippet ao rascunho existente sem apagá-lo; snippets protegidos exigem 2 cliques.
- RAM em idle na bandeja permanece `< 40 MB`.
- O que NÃO pode ter acontecido: nenhuma chave de API exportada no JSON de sync.
