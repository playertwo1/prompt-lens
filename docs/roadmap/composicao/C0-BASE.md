# C0 — Linha de base e divergências

**Concluída (prova local)** · CPC0 · [Índice](../COMPOSICAO.md) · [Evidências](EVIDENCIAS.md) · [Registro CPC0](../../qa/composicao/C0/CPC0.md)

**Resultado** — Fixar casos de referência antes de alterar o produto. Separar lacunas de documentação, comportamento observado e hipóteses.

**Pré-requisito** — nenhum.

## Trabalho em ordem

- [x] **C0.1** Registrar revisão, cliente, idioma, entrada, seleção, destino, resultado esperado, resultado obtido e evidência por caso. Aproveitar [R1 e R13](../REFINAMENTO-PROMPTS.md) e a [base S32.1](../../qa/contexto/linha-de-base/S32.1.md). Usar dados fictícios e respostas simuladas para a primeira rodada.
- [x] **C0.2** Reproduzir no gerador dedicado a resposta com IDs repetidos, inexistentes e fora da seleção. No editor, testar a mesma intenção com apenas skill, apenas enxame, ambos e ambos desligados. Conferir o prompt final e os rótulos separadamente.
- [x] **C0.3** Congelar em PT e EN os casos de [argumentos e dependências](EVIDENCIAS.md#5-recomendações-para-prompts). Passar por gerar, encurtar e continuar. Incluir controles de autorização concedida, pedido de uma linha e prompt de sistema reutilizável.
- [x] **C0.4** Conferir [E6](../evolucao-v1/E6-ENXAME.md) contra SwarmRoutes, SwarmRunScreens e SwarmEngine. Verificar o preparo da correção do R5 em ResultContent. Registrar o que é histórico e o que ainda pode disparar uma execução. Não retomar sessões reais para este diagnóstico.
- [x] **C0.5** Comparar os casos de descoberta C2 com o índice de contexto Rust. No Android registrar quais origens realmente existem. Classificar o que for exclusivo de cliente como não aplicável, com justificativa.

## CPC0

Cada caso tem saída esperada antes da mudança e evidência de referência por cliente aplicável. Falhas conhecidas permanecem visíveis. Uma prova de montagem não vale como execução externa. Registrar a decisão pendente sobre o histórico sem alterar seu comportamento.

Registrar em `docs/qa/composicao/C0/` a revisão, o caso, o resultado esperado e observado e a evidência por cliente. Separar prova local, execução no destino e aceite humano. Usar NOT_RUN com motivo para o que não foi verificado.

[Avaliação existente](../../qa/refinamento/avaliacao-2026-12-25.md) · [Pares de exemplo](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/.claude/skills/weather-svg-creator/examples.md)
