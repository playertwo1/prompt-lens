# CPC1 — Checkpoint da Fase C1 (Seleção verificável de skills)

- **Data:** 2026-12-30
- **Commit integrado:** `baec54e5` (mesclado em `feat/composicao-c0-c5`)
- **Veredito:** **PASS (prova local)** · Execução no destino: `NOT_RUN` · Aceite humano: `NOT_RUN`

## Evidências por cliente

| Cliente | Artefato | Validação executada |
|---|---|---|
| **Windows / Rust** | [rust-c1.md](rust-c1.md) | `cargo test -p promptlens-core --lib skills::` (94 passed, 0 failed) · `cargo check --workspace` (exit 0). |
| **Android / Kotlin** | [android-c1.md](android-c1.md) | `.\gradlew.bat :app:testDebugUnitTest --tests "*SkillPromptEnhancerTest*" --tests "*SkillDynamicStateTest*"` (17/17 passed, `BUILD SUCCESSFUL`). |

## Critérios de CPC1 conferidos

- Seleção manual `planejar` + resposta `revisar-prompt, fantasma, planejar, planejar`: apenas `planejar` elegível, aviso local, Markdown preservado, proveniência `InstructionsIncluded`: **PASS** (Rust e Android).
- Modo `Auto` vazio (`nenhuma`/`none`/vazio): 0 atribuições, `header_present`/`hasSelectionHeader = true`, distinto de resposta legada sem cabeçalho: **PASS** (Rust e Android).
- Respostas legadas sem cabeçalho preservam o texto: **PASS** (Rust e Android).
- Zero chamadas adicionais e nenhuma execução inferida (`InvocationConfirmed`/`ConfirmedInvocation` nunca emitido a partir da resposta do modelo): **PASS** (Rust e Android).
- Restauração de prévia, tela dedicada Windows, Biblioteca Android e editor comum preservados: **PASS** (Rust e Android).
