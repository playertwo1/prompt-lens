# Spec Kit · S6–S18

[Roadmap](../../ROADMAP.md) · [Referência fixada em 571736d](https://github.com/github/spec-kit/tree/571736d35db0f0611f2faf90bc0703f2eb632670)

S6 e S7 concluídas. Em `78b1568` (2026-12-28), as provas automatizadas de S8–S18 foram revalidadas com 0 falhas (`promptlens-core` 961/961, `promptlens-app` 36/36 nos recortes, Android `:core:test` 65/65, `:app:testDebugUnitTest` 1088/1088 incluindo `SwarmRoutineVariantTest` 20/20 no Windows, e `:app:compileDebugAndroidTestKotlin`). As verificações `.4` de S8–S18 permanecem em aberto apenas para itens `NOT_RUN` (aparelho/TalkBack, Narrador real, movimento reduzido do Windows, aceite humano/contas reais e piloto humano em projetos reais para S18). [Continuação S19–S32](CONTEXTO.md). Os IDs preservam a trilha anterior e não impõem ordem de entrega.

| Fatia | Resultado | Dependência | Aceite | Estado |
|---|---|---|---|---|
| [S6](spec-kit/S6.md) | Conferir restrições por campo | S4 | CPS6 | Concluída · [Evidência](../qa/spec-kit/S6.md) |
| [S7](spec-kit/S7.md) | Comparar entrega e intenção | S6 | CPS7 | Concluída · [Evidência](../qa/spec-kit/S7.md) |
| [S8](spec-kit/S8.md) | Fixar o roteiro da entrevista | E2 | CPS8 | Em andamento: falta S8.4 · [Evidência](../qa/spec-kit/S8.md) |
| [S9](spec-kit/S9.md) | Recuperar envios interrompidos | Plano persistente | CPS9 | Em andamento: falta S9.4 · [Evidência](../qa/spec-kit/S9.md) |
| [S10](spec-kit/S10.md) | Distinguir o que cada comando pode fazer | S5 | CPS10 | Em andamento: falta S10.4 · [Evidência](../qa/spec-kit/S10.md) |
| [S11](spec-kit/S11.md) | Avaliar uma ideia antes de gerar um plano | E2 · independente de S10 | CPS11 | Em andamento: falta S11.4 · [Evidência](../qa/spec-kit/S11.md) |
| [S12](spec-kit/S12.md) | Perguntar primeiro o que muda a solução | E2 · usar S8 para versões | CPS12 | Em andamento: falta S12.4 · [Evidência](../qa/spec-kit/S12.md) |
| [S13](spec-kit/S13.md) | Revisar a qualidade do pedido antes do envio | E2 · integra S12 quando disponível | CPS13 | Em andamento: falta S13.4 · [Evidência](../qa/spec-kit/S13.md) |
| [S14](spec-kit/S14.md) | Investigar um bug antes de propor a correção | E2 · S10 para atalhos | CPS14 | Em andamento: falta S14.4 · [Evidência](../qa/spec-kit/S14.md) |
| [S15](spec-kit/S15.md) | Explicar de onde veio cada instrução | S8 | CPS15 | Em andamento: falta S15.4 · [Evidência](../qa/spec-kit/S15.md) |
| [S16](spec-kit/S16.md) | Personalizar uma seção sem copiar a skill inteira | S15 | CPS16 | Em andamento: falta S16.4 · [Evidência](../qa/spec-kit/S16.md) |
| [S17](spec-kit/S17.md) | Montar rotinas com etapas reutilizáveis | S8 e S9 | CPS17 | Em andamento: falta S17.4 · [Evidência](../qa/spec-kit/S17.md) |
| [S18](spec-kit/S18.md) | Adaptar uma rotina por projeto com prévia | S17 · condicional ao piloto de rotinas | CPS18 | Em andamento: falta S18.4 · [Evidência](../qa/spec-kit/S18.md) |

## Como as entregas se conectam

- **Editor** — S10 preserva a intenção do comando. S12 resolve lacunas e S13 revisa o texto. O fluxo rápido continua disponível sem entrevista.
- **Ideias e incidentes** — S11 transforma uma hipótese em decisão. S14 parte de uma falha observada. São entradas independentes. Reusar exportação de entrevistas, sem exigir repositório ou agente conectado.
- **Confiabilidade** — S6 verifica contratos antes de executar. S7 compara entrega e evidência depois. S9 trata o intervalo entre um envio e sua confirmação.
- **Personalização** — S8 fixa a versão. S15 explica a seleção. S16 altera uma seção local. S17 combina etapas. Só iniciar S18 se o piloto demonstrar duas variantes de uma mesma rotina em projetos distintos. Caso contrário manter a edição manual.

## Percurso de aceite integrado

1. Em um projeto fictício, pedir “compartilhar meu resumo semanal”. S11 registra hipótese e alternativas. Ao adiar, nenhuma chamada de implementação ocorre.
2. Ao avançar, S12 pergunta quem pode ler. Responder “só eu” torna o compartilhamento externo incompatível. S13 sinaliza a contradição antes de exportar.
3. Alterar o pedido para “salvar localmente por sete dias”. S10 mantém a fase de especificação. S15 mostra as fontes. Mudar a skill durante a pausa aciona S8 e mantém as decisões.
4. Introduzir uma tarefa de retenção de 30 dias. S6 deve apontar a divergência. Corrigir, simular execução interrompida e conferir em S9 que não há repetição automática.
5. Apresentar prova apenas do Android. S7 mantém Windows sem evidência. Se o resumo desaparecer antes de sete dias, iniciar S14 com o cenário original anexado mediante escolha.

## Verificações comuns

Caminhos Kotlin abreviados partem de `android/app/src/main/java/io/github/playertwo1/promptlens/`. Os módulos Rust ficam em `crates/`. Primeiro reproduzir o caso com dados descartáveis na versão atual. Se já passar, registrar a evidência e dispensar a mudança. Preservar E0–E9 e S0–S5.

Para interfaces, validar Android antes de Windows. Em critique, conferir objetivo e saída. Em layout, testar largura mínima e texto ampliado. Em typeset, conferir PT/EN e leitor de tela. Em animate, validar foco e movimento reduzido. Em polish, testar vazio, erro, cancelamento e retomada. Conferir também a experiência sem as novas opções.

Em cada registro de QA incluir revisão, comando, entrada, esperado, observado e prova por plataforma. Separar teste sintético, execução real e aceite humano. Ausência de execução é NOT_RUN. Ao reprovar, manter o fluxo anterior disponível e preservar documentos e sessões.

## Limites da adaptação

A referência fornece padrões de fluxo. O piloto usa as skills e o motor existentes. A instalação de bundles externos, execução de hooks, troca de integrações por CLI e publicação de servidor MCP ficam fora desta etapa. Exigiriam decisões sobre confiança e permissões sem necessidade para os cenários acima. O catálogo de artefatos inspira a explicação de origem em S15 sem expor o projeto a um servidor.

## Evidência da análise de 23/12/2026

Na revisão 571736d do Spec Kit, 357 testes selecionados passaram em 268,09 s no Windows com pytest em ambiente uv isolado e PYTHONPATH apontando para src. Os dez testes preliminares estão incluídos nesse total. A seleção não cobre o repositório completo nem valida funções do PromptLens.

| Arquivos sob tests/ na referência | O que conferir na adaptação |
|---|---|
| test_clarify_stage_gate.py, test_tasks_template_constraints.py, test_converge_template_scaffold.py | Limite de adiamento, citação de campos e inventário de intenção. São verificações dos textos dos comandos. |
| workflows/test_bundled_bugfix_assess_workflows.py | Ordem das etapas e revisão preservada quando a decisão vem vazia. |
| workflows/test_composition_execution.py | Persistência anterior ao início, erros em chamadas filhas e identificação de passos aninhados. |
| workflows/test_overlay_composer.py | Âncoras inválidas e validação antes da composição. |
| specify_cli/presets/test_resolver.py | Substituição de seção preservando o restante e falha explícita quando não há base. |
| specify_cli/workflows/test_command_resume_state.py | Recusa de retomada quando links simbólicos atravessam limites de projeto. |
| specify_cli/artifacts/test_command_info.py | Identificação por ID e coerência entre o comando e o resultado compartilhado. |
