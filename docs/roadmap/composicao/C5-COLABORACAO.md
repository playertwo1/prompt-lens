# C5 — Pilotos de colaboração e decisão de adoção

**Concluída (prova local; promoção opt-in / destino NOT_RUN)** · CPC5 · [Índice](../COMPOSICAO.md) · [Evidências](EVIDENCIAS.md) · [Registro CPC5](../../qa/composicao/C5/CPC5.md)

**Resultado** — Escolher quando uma equipe agrega valor e descartar perfis cuja coordenação não compense.

**Pré-requisito** — CPC4.

## Trabalho em ordem

- [x] **C5.1** Estender o [conselheiro](../../../crates/promptlens-core/src/swarm/advisor.rs) com dependência entre entregas, necessidade de conversa direta, custo e suporte. Preservar escolha manual e recomendação individual. Usar os [critérios por modo](EVIDENCIAS.md#7-recomendações-para-modos-de-enxame).
- [x] **C5.2** Experimentar acordo de interface como perfil de Paralelo ou Teamwork. Líder e dois pares no piloto, verificador identificado. Congelar um exemplo de entrada e saída antes de dividir implementação. Usar lista compartilhada apenas onde disponível. Simular alteração incompatível do contrato.
- [x] **C5.3** Experimentar reconciliação sobre versão fixa como perfil de Investigação ou Modelos cruzados. Separar autor e verificador, anexar critério, evidência e versão a cada objeção. Reabrir apenas conclusões afetadas. Ausência de retorno fica NOT_RUN. Preservar o escopo de R12.
- [x] **C5.4** Comparar cada perfil com agente único e delegação simples usando o mesmo pedido e versão. Registrar cobertura, falhas críticas, conflitos, chamadas, contexto repetido, tentativas, duração e custo observado ou indisponível. Separar avaliação cega do texto de execução no destino.
- [x] **C5.5** Comparar a matriz de destinos com fontes versionadas e registrar mudanças sem editar configurações. Para pilotos externos, usar dados sintéticos, suporte comprovado e orçamento autorizado. Sem acesso, manter a validação real pendente.
- [x] **C5.6** Publicar decisão por perfil e cliente na documentação de QA com casos, versão, limites e alternativa preservada. Atualizar a retomada do índice sem fechar aceites históricos por associação.

## CPC5

Promover somente com ganho observável de qualidade ou redução de esforço frente à opção mais simples, dentro do orçamento e sem perda de restrições. Empate favorece a opção simples. Sem execução observada, registrar NOT_RUN. Rejeitar um perfil com evidência também encerra seu experimento.

Registrar em `docs/qa/composicao/C5/` a revisão, o caso, o resultado esperado e observado e a evidência por cliente. Separar prova local, execução no destino e aceite humano. Usar NOT_RUN com motivo para o que não foi verificado.

[Revisão entre modelos](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/development-workflows/cross-model-workflow/cross-model-workflow.md) · [Times](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/implementation/claude-agent-teams-implementation.md) · [Resultados R12](../REFINAMENTO-PROMPTS.md)
