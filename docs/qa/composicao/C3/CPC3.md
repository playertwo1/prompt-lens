# CPC3 — Checkpoint da Fase C3 (Ativação contextual e conflitos)

- **Data:** 2026-12-30
- **Branch:** `feat/composicao-c0-c5`
- **Veredito:** **PASS (prova local)** · Execução no destino: `NOT_RUN` · Aceite humano: `NOT_RUN`

## Evidências por cliente

| Cliente | Artefato | Validação executada |
|---|---|---|
| **Windows / Rust** | [rust-c3.md](rust-c3.md) | `cargo test -p promptlens-core --lib skills::` (**102 passed, 0 failed**) · `cargo check --workspace` (`exit 0`). Benchmark congelado (28 casos): baseline `fp=3, om=12, none=5/5, avg_chars=849` vs shortlist `fp=1, om=0, none=5/5, avg_chars=269` (-68,3% contexto). |
| **Android / Kotlin** | [android-c3.md](android-c3.md) | `.\gradlew.bat :app:testDebugUnitTest --tests "*Skill*" --no-daemon` (**64/64 PASS**, `BUILD SUCCESSFUL`). Conjunto congelado (13 casos): 0 fp, 0 om, none 3/3, menor contexto que resumo completo. |

## Critérios de CPC3 conferidos

- Catálogo legado (`skills.json` sem campos novos) continua utilizável e digests fixos multiplataforma preservados: **PASS** (Rust e Android).
- Filtro por escopo, destino, forma de uso e `path_patterns` sem conceder permissões de ferramentas: **PASS** (Rust e Android).
- Prévia/shortlist explica inclusões, exclusões, opção válida de "nenhuma skill" e material omitido por orçamento: **PASS** (Rust e Android).
- Revisão das 8 skills conforme `EVIDENCIAS.md#6` e composição `Combined` (1 responsável por entrega, fusão de checagens, conflitos explícitos, prevalência de restrição do usuário): **PASS** (Rust e Android).
- Referências sob demanda dentro do orçamento sem fetch externo nem execução de scripts: **PASS** (Rust e Android).
- Confronto C3.6 com `ATALHOS.md`: `auditar-catalogo` e `revisar-compatibilidade` implementados como diagnósticos locais; `revisar-passagem-etapas` mantido como extensão S23/prévia (nenhuma skill duplicada criada): **PASS** (Rust e Android).
