# C4 — Skills por papel e entregas encadeadas

**Concluída (prova local)** · CPC4 · [Índice](../COMPOSICAO.md) · [Evidências](EVIDENCIAS.md) · [Registro CPC4](../../qa/composicao/C4/CPC4.md)

**Resultado** — Gerar um único prompt que atribui método e entrega a cada papel, com dependências verificáveis antes de copiar.

**Pré-requisito** — CPC3.

## Trabalho em ordem

- [x] **C4.1** Partir de [WorkerSlice](../../../crates/promptlens-core/src/swarm/templates.rs), dos [campos de S23](../../../crates/promptlens-core/src/context_routine.rs) e do [piloto S17](../../../crates/promptlens-core/src/swarm/routine.rs). Manter rascunhos antigos legíveis. Os nomes internos esclarecer, planejar e revisar não equivalem automaticamente a IDs do catálogo.
- [x] **C4.2** Adicionar vínculo opcional de SkillRef por etapa, modo de uso, produtor, consumidor, campos obrigatórios, prova de aceite e condição de parada. Reutilizar a validação de ciclos, ordem e entradas ausentes. Exigir evidência do destino para invocação.
- [x] **C4.3** Experimentar esclarecer → planejar → revisar. Retirar escopo, inverter revisão e plano, trocar a versão de uma skill e simular destino sem delegação. Explicar o impedimento e só oferecer fluxo individual quando permitido.
- [x] **C4.4** Integrar ao Melhorar em Rust e Kotlin. Preservar um comando inicial, um prompt, uma seção de conflitos quando necessária e nenhuma verificação repetida. Não impor contratos longos para tarefas simples.
- [x] **C4.5** Conferir renderização para Antigravity, Codex, Claude Subagents e Claude Agent Teams onde suportada. Distinguir renderização local da geração dinâmica. Conferir suporte desconhecido, custo estimado e texto de indisponibilidade.
- [x] **C4.6** Validar reabertura e cancelamento. Conservar a restrição de variante por projeto de [S23](../contexto/S23.md) até o piloto S18. Não iniciar agentes pelo criador.

## CPC4

O fluxo válido preserva campos, método e responsável na prévia e na saída. Falta de entrada, ciclo, conflito de escrita e versão divergente são identificados. O prompt impede a etapa dependente de presumir sucesso. A prévia não promete fiscalização do destino externo.

Registrar em `docs/qa/composicao/C4/` a revisão, o caso, o resultado esperado e observado e a evidência por cliente. Separar prova local, execução no destino e aceite humano. Usar NOT_RUN com motivo para o que não foi verificado.

[Relógio em equipe](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/agent-teams/agent-teams-prompt.md) · [Orquestrador](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/.claude/commands/weather-orchestrator.md)
