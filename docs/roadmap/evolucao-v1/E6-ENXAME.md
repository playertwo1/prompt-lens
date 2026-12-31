# E6 — Enxame no Android (substituída pelo criador de prompts)

**Estado** · Fluxo de criação convertido para **criador de prompts de enxame** ([Refinamento R2–R4, R9, R11–R12](../REFINAMENTO-PROMPTS.md)) · **Opção C implementada (C0.4):** histórico antigo congelado/migrado para formato estático somente leitura e `SwarmEngine` aposentado e removido · [Auditoria C0.4](../../qa/composicao/C0/e6-historico-android.md) · [Registro histórico da execução (BLOCKED)](../../qa/evolucao-v1/E6.md) · **Checkpoint** CPE6 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

> **Alinhamento de escopo (25/12/2026 · R11) e aposentadoria do motor (30/12/2026 · Opção C / C0.4)** — O PromptLens só cria prompts; quem executa e coordena os agentes é a ferramenta que recebe o texto. As entradas de enxame no editor e na conversa abrem o **criador de prompts** (`SwarmPromptScreens.kt` + `SwarmRefinePanels.kt`) com os sete modelos oficiais (implementação paralela, modelos cruzados, reparo de testes, investigação com hipóteses rivais, Boost, Teamwork e subagente), conselheiro de modo (R2), contrato completo por worker (R3) e verificação proporcional e independente (R4/R12), gerando o prompt para copiar, abrir no editor ou salvar na biblioteca — sem disparar chamadas de enxame dentro do app.
>
> O antigo motor de execução (`SwarmEngine.kt`) foi **aposentado e removido**, e `SwarmHub.kt` atua agora apenas como fachada de histórico estático, rascunhos do criador e variantes de rotina. Execuções antigas salvas em disco são migradas/congeladas de forma idempotente para estado estático somente leitura (`archived = true`, congelando quaisquer status ativos legados sem perda de artefatos, pareceres, objeções, diffs ou texto final). As telas `SwarmRunContent` e `SwarmArtifactContent` são 100% somente leitura + reuso de texto (copiar, inserir no editor, salvar na biblioteca, enviar texto pronto para nova conversa com confirmação) + exclusão local com confirmação; as antigas telas de criação (`SwarmPlanScreens.kt`) e todos os controles de pausa/retomada/repetição/resposta foram removidos.

**Resultado atual** — Gerar prompts estruturados de enxame (7 modelos oficiais) no Android e no Windows, sem motor de execução de agentes dentro do app, preservando a leitura estática do histórico legado.

**Onde trabalhar** — `core/SwarmTemplates.kt` / `crates/promptlens-core/src/swarm/` (modelos, conselheiro e contrato), `ui/swarm/SwarmPromptScreens.kt` e `ui/swarm/SwarmRefinePanels.kt` (telas de criação de prompt), `swarm/SwarmHub.kt` e `ui/swarm/SwarmRunScreens.kt` (leitura estática de histórico antigo).

## Registro histórico da E6 original (motor de execução)

- [x] **E6.1 · Plano editável** — Escolher modo no editor ou na sessão. Exibir objetivo, entregas, papéis, fontes, conta, modelo, estimativa de chamadas e limites. Permitir edição antes de executar. Validar ciclos, dependências, capacidade e transferência de contexto antes de reservar cota.

- [x] **E6.2 · Paralelo** — Dividir uma tarefa ampla em entregas independentes, por exemplo requisitos e riscos. Rodar simultaneamente até o limite, publicar resultados identificados em quadro comum e integrar na ordem do plano. Sinalizar contradições e lacunas. Verificador confere cobertura antes da entrega.

- [x] **E6.3 · Boost** — Para problema difícil, gerar candidato, desafiar com contraexemplos, corrigir e verificar de novo com os mesmos critérios. Limitar iterações e custo no plano. Sem progresso, encerrar com objeções abertas. Não contar repetição da mesma resposta como verificação.

- [x] **E6.4 · Teamwork** — Realizar entrevista curta de escopo. Para cada marco passar artefato do executor a um revisor independente com rubrica, ID e versão. Devolver objeções ao executor e reavaliar só a nova versão. Bloquear próximo marco até aceite. Aprovação de agente não autoriza publicação.

- [x] **E6.5 · Debate** — Gerar hipóteses independentes para a mesma decisão, trocar críticas e pedir a um árbitro que compare evidência e incerteza. Se faltarem dados, devolver pergunta ao dono. Preservar argumentos minoritários no resumo.

- [x] **E6.6 · Execução retomável** — Registrar tarefa, tentativa, papel, dependências, orçamento e artefato sanitizado. Ao falhar bloquear descendentes, liberar reservas e deixar independentes seguir se autorizado. Pausar, cancelar ou repetir só o ramo afetado. Revalidar efeitos incertos sem duplicação e invalidar parecer sobre artefato antigo.

- [x] **E6.7 · Consolidação** — Identificar resultado parcial, recusado, interrompido ou completo. Apresentar autoria, fontes, revisão e custo observado. Permitir inserir no editor ou continuar na conversa. Exigir consentimento antes de transferir contexto entre contas.

## Telas de referência

<a href="telas/escuro/A14.png"><img src="telas/escuro/A14.png" width="310" alt="Escolha do modo · escuro"></a> <a href="telas/claro/A14.png"><img src="telas/claro/A14.png" width="310" alt="Escolha do modo · claro"></a>

[Comparar temas](TELAS.html#A14) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E6.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Escolha do modo | [Abrir](telas/escuro/A14.png) | [Abrir](telas/claro/A14.png) |
| Paralelo | [Abrir](telas/escuro/A15.png) | [Abrir](telas/claro/A15.png) |
| Boost | [Abrir](telas/escuro/A16.png) | [Abrir](telas/claro/A16.png) |
| Teamwork | [Abrir](telas/escuro/A17.png) | [Abrir](telas/claro/A17.png) |
| Debate | [Abrir](telas/escuro/A18.png) | [Abrir](telas/claro/A18.png) |

## Aceite CPE6

- [x] Provar concorrência com barreira determinística e limite de cota. Trocar ordem de conclusão sem alterar a ordem de integração.
- [x] Boost rejeita o primeiro candidato e verifica a correção. Teamwork exige dois papéis e impede avanço com parecer desatualizado. Debate expõe empate.
- [x] Falhar B em A e B → C, constatar C bloqueado, retomar sem repetir A. Cancelar em transmissão, observar zero efeito duplicado.
- [ ] Executar cenário real com Claude disponível e comparar IDs por papel com E5.

Registrar em `docs/qa/evolucao-v1/E6.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE6 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
