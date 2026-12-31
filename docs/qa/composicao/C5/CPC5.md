# CPC5 — Checkpoint da Fase C5 (Pilotos de colaboração e decisão de adoção)

- **Data:** 2026-12-30
- **Branch:** `feat/composicao-c0-c5`
- **Veredito:** **PASS (prova local; promoção permanente mantida em `NOT_RUN` por ausência de execução real no destino)** · Execução no destino: `NOT_RUN` · Aceite humano: `NOT_RUN`

## Evidências por cliente

| Cliente | Artefato | Validação executada |
|---|---|---|
| **Windows / Rust** | [rust-c5.md](rust-c5.md) | `cargo test -p promptlens-core --lib swarm::` (**146/146 PASS**) · `cargo check --workspace` (`exit 0`). |
| **Android / Kotlin** | [android-c5.md](android-c5.md) | `.\gradlew.bat :app:testDebugUnitTest --tests "*Swarm*" --no-daemon` (**179/179 PASS**, `BUILD SUCCESSFUL`). |

## Decisão consolidada por perfil (regra CPC5)

| Perfil | Decisão Windows/Rust | Decisão Android/Kotlin | Alternativa simples preservada |
|---|---|---|---|
| **Agente único (`SingleAgent`)** | Preservado como referência padrão | Preservado como referência padrão | — |
| **Acordo de interface (`InterfaceAgreementPilot`)** | Piloto opt-in (`NOT_RUN` para promoção) | Piloto opt-in (`NOT_RUN` para promoção) | `SingleAgent` / delegação simples |
| **Reconciliação sobre versão fixa (`VersionReconciliationPilot`)** | Piloto opt-in (`NOT_RUN` para promoção) | Piloto opt-in (`NOT_RUN` para promoção) | `SingleAgent` (preservando escopo R12) |

## Critérios de CPC5 conferidos

- Conselheiro estendido (`advisor.rs` e `SwarmCollaborationAdvisor`) considera dependência entre entregas, conversa direta entre pares, orçamento e suporte do destino, preservando escolha manual e favorecendo agente único em empate/restrição: **PASS**.
- Acordo de interface (líder + 2 pares + verificador, exemplo congelado antes da divisão, lista compartilhada apenas onde suportada, detecção de quebra incompatível do contrato): **PASS** (Rust e Android).
- Reconciliação sobre versão fixa (autor ≠ verificador, critério + evidência + versão em cada objeção, reabertura seletiva, ausência de retorno como `NOT_RUN`, escopo R12 preservado): **PASS** (Rust e Android).
- Matriz de destinos conferida contra fontes versionadas sem editar configurações externas; execução real e promoção permanente mantidas em `NOT_RUN` até haver prova observada no destino dentro do orçamento: **PASS**.
- Aceites históricos das trilhas anteriores preservados sem fechamento por associação: **PASS**.
