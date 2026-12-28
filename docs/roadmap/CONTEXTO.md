# Contexto e qualidade dos prompts · S19–S32

[Roadmap](../../ROADMAP.md) · [S6–S18](SPEC-KIT.md) · [R1–R13](REFINAMENTO-PROMPTS.md) · [Preparação e validação](contexto/BASE.md)

**Planejada em 27/12/2026.** A linha de base de S32.1 está capturada. As ondas 1 a 5 (S19–S32) estão concluídas em prova sintética (execução real, aceite humano e variante por projeto de S23 seguem pendentes/NOT_RUN). As ondas indicam prioridade. Só os pré-requisitos da fatia bloqueiam seu aceite. Dentro da onda, itens independentes podem avançar em paralelo.

**Preparação concluída em 28/12/2026** — [Atalhos](../qa/contexto/ATALHOS.md) · [Verificações S6–S18](../qa/contexto/PREPARACAO.md) · [Linha de base S32.1](../qa/contexto/linha-de-base/S32.1.md). S9, S15 e S16 passam em teste sintético. Lacunas viram casos obrigatórios em S24, S26, S27 e S28. A variante por projeto em S23 está bloqueada pela falha de gravação no Android e pela falta de piloto real.

| Onda | Fatia | Resultado | Depende de | Aceite | Estado |
|---|---|---|---|---|---|
| 1 | [S24](contexto/S24.md) | Revisão crítica de premissas | S11, S12 | [CPS24](contexto/S24.md#cps24) | [Concluída](../qa/contexto/onda-1/S24.md); aceite humano NOT_RUN |
| 1 | [S26](contexto/S26.md) | Controle de escopo | S10, S13 | [CPS26](contexto/S26.md#cps26) | [Concluída](../qa/contexto/onda-1/S26.md); aceite humano NOT_RUN |
| 1 | [S28](contexto/S28.md) | Revisão adversarial independente | S7 | [CPS28](contexto/S28.md#cps28) | [Concluída](../qa/contexto/onda-1/S28.md); aceite humano NOT_RUN |
| 2 | [S32](contexto/S32.md) | Laboratório de prompts | S24, S26, S28 | [CPS32](contexto/S32.md#cps32) | [Concluída](../qa/contexto/onda-2/S32-rust.md); execução real e aceite humano NOT_RUN |
| 3 | [S19](contexto/S19.md) | Mapa de contexto por tarefa | S15, S32 | [CPS19](contexto/S19.md#cps19) | [Concluída](../qa/contexto/onda-3/rust.md); execução real e aceite humano NOT_RUN |
| 3 | [S20](contexto/S20.md) | Validade do conhecimento | S19 | [CPS20](contexto/S20.md#cps20) | [Concluída](../qa/contexto/onda-3/rust.md); execução real e aceite humano NOT_RUN |
| 3 | [S21](contexto/S21.md) | Retomada independente de sessão | S9, S20 | [CPS21](contexto/S21.md#cps21) | [Concluída](../qa/contexto/onda-3/rust.md); execução real e aceite humano NOT_RUN |
| 3 | [S22](contexto/S22.md) | Auditoria da documentação e memória | S20 | [CPS22](contexto/S22.md#cps22) | [Concluída](../qa/contexto/onda-3/rust.md); execução real e aceite humano NOT_RUN |
| 4 | [S25](contexto/S25.md) | Revisão de arquitetura | S19, S24 | [CPS25](contexto/S25.md#cps25) | [Concluída](../qa/contexto/onda-4/rust.md) · [Android](../qa/contexto/onda-4/android.md); execução real e aceite humano NOT_RUN |
| 4 | [S27](contexto/S27.md) | Pré-mortem do plano | S24, S26 | [CPS27](contexto/S27.md#cps27) | [Concluída](../qa/contexto/onda-4/rust.md) · [Android](../qa/contexto/onda-4/android.md); execução real e aceite humano NOT_RUN |
| 4 | [S29](contexto/S29.md) | QA por jornada | S28 | [CPS29](contexto/S29.md#cps29) | [Concluída](../qa/contexto/onda-4/rust.md) · [Android](../qa/contexto/onda-4/android.md); execução real e aceite humano NOT_RUN |
| 4 | [S30](contexto/S30.md) | Prontidão e reversão | S29, S7 | [CPS30](contexto/S30.md#cps30) | [Concluída](../qa/contexto/onda-4/rust.md) · [Android](../qa/contexto/onda-4/android.md); execução real e aceite humano NOT_RUN |
| 5 | [S23](contexto/S23.md) | Processo em rotina editável | S17, S26 | [CPS23](contexto/S23.md#cps23) | [Concluída](../qa/contexto/onda-5/rust.md) · [Android](../qa/contexto/onda-5/android.md); variante por projeto bloqueada; execução real e aceite humano NOT_RUN |
| 5 | [S31](contexto/S31.md) | Retrospectiva e aprendizagem | S20, S30 | [CPS31](contexto/S31.md#cps31) | [Concluída](../qa/contexto/onda-5/rust.md) · [Android](../qa/contexto/onda-5/android.md); execução real e aceite humano NOT_RUN |

Para avançar, conferir os checkpoints de entrada, aplicar o [aceite comum](contexto/BASE.md#aceite) e atualizar o estado aqui e na fatia. A numeração identifica o tema, não a ordem.
