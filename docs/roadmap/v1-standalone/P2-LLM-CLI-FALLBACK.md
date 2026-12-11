# P2 — Motor de Prompts, CLIs, Provedores LLM e Storage

**Estado:** Concluída 10/12. **Checkpoint:** CP2 (APROVADO). **Índice:** [V1-STANDALONE](../V1-STANDALONE.md).

**Resultado:** Pipeline completo de aprimoramento de prompts funcionando end-to-end em `promptlens-core` (sem UI): system prompts fiéis ao fork, regras/estruturas, detecção e execução one-shot de CLIs por assinatura, provedores API/locais com fallback, persistência local segura e evals de qualidade aprovados.

**Pré-requisito:** CP1 aprovado.

## Subfases
- [x] **P2.1** Portar fielmente `prompts.ts`, `presets.ts` e `rules.ts` (`BASE` idêntico, 14 presets, estilos, estruturas, quick modes incl. SDD, regras globais/por projeto, detecção de idioma). (D8, D10)
- [x] **P2.2** Implementar storage em `%APPDATA%\PromptLens`: JSON atômico (rejeitando escrita dentro de repos Git) + histórico SQLite (`rusqlite` bundled + FTS5) com redação de segredos + anexos com limites. (D5, D11)
- [x] **P2.3** Implementar `SecretStore` Windows via `keyring` 3.x (Credential Manager, teste real de ida e volta) + fallback opt-in de env vars, 0 chaves em texto puro. (D11)
- [x] **P2.4** Portar `cli_runner`: detecção de `claude`, `codex`, `gemini` + `custom-cli`, execução one-shot com `CREATE_NO_WINDOW` e kill de árvore ao cancelar (testado com `.cmd`). (D4, D8)
- [x] **P2.5** Portar `providers`, `fallback` e `pipeline`: OpenAI-compatível + Anthropic (`reqwest` + `rustls`), catálogo `/models` e `run_chain` testado contra HTTP mocks (500/429/timeout/401). (D8)
- [x] **P2.6** Portar i18n (`PT-BR` e `EN`, 123 chaves com paridade 100%) + 8 casos de eval de `fixtures-eval.json` — **213 testes passando no workspace (0 avisos)**. (D10, Anti-meta de qualidade)

## Aceite (CP2)
- `cargo test --workspace` passa 100%, cobrindo fallback automático quando o provedor #1 falha (timeout/429/500) e execução real ou mockada dos 3 CLIs de assinatura.
- Bateria de evals (mínimo 5 cenários reais de bug fix, feature SDD, refactor e modo sem projeto) atinge paridade de qualidade com o plugin original (cita arquivos reais, critérios "Done when" e comandos de teste quando existem).
- Nenhuma chave de API encontrada em texto puro em `%APPDATA%\PromptLens`.
- O que NÃO pode ter acontecido: nenhuma escrita de arquivos de configuração dentro dos repositórios do usuário.
