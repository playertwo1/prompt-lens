# A8k — Painel do enxame e controles pelo balão

[Índice](../V2-ANDROID.md) · [D3, D7, D9, D12–D14](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A3 e A8h para protótipo. A8i e A8j para aceite integrado. Coordenar no Android sem PC ou servidor intermediário próprio.

## Trabalho em ordem

- [ ] **A8k.1** Mostrar no balão recolhido contagem de agentes ativos e sinal de intervenção. Não expor prompts, contas ou nomes de projetos em notificações públicas. Ao expandir, abrir a tarefa que exige decisão sem perder o rascunho.

- [ ] **A8k.2** Na tela cheia agrupar fila, execução, bloqueios, revisão e concluídos. Cada item exibe especialidade, destino abreviado, modelo, tempo, dependências, último evento e motivo de espera. Exibir contagem real de tarefas finalizadas e mudanças do plano sem porcentagens inventadas.

- [ ] **A8k.3** Atualizar painel e balão pela mesma fonte de eventos. Indicar última sincronização e conexão perdida. Distinguir agente de IA, verificação local e CI remoto. Atualização ao vivo com app ativo não garante execução contínua em segundo plano.

- [ ] **A8k.4** Oferecer pausar, retomar, cancelar item ou enxame, revisar diferenças e responder solicitações. Mostrar impacto sobre dependentes antes de cancelar. Ao alterar autonomia pelo balão, revalidar a fila inteira em A4a. Uma aprovação não se aplica a outro agente.

- [ ] **A8k.5** Integrar histórico e resumo de A4e. Ao reabrir sessão, mostrar versão auditada, pendências e efeitos externos confirmados. Permitir filtrar por tarefa, falha e aprovação. Não persistir dados da sessão privada.

## Aceite CPA8k

Testar rotação, fonte ampliada, TalkBack, painel recolhido, conta revogada e duas aprovações simultâneas. Conferir que o detalhe aberto corresponde à tarefa correta e que o painel final reflete os eventos reais.

Registrar em docs/qa/android/A8k.md aparelho, versão, roteiro, evidências sanitizadas e limitações. Separar simulação de execução real por provedor e distinguir PASS, FAIL, BLOCKED e NOT_RUN.
