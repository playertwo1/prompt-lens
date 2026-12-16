# A8i — Paralelismo, cotas e recuperação

[Índice](../V2-ANDROID.md) · [D3, D7, D9, D12–D14](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8h e A4c. Coordenar no Android sem PC ou servidor intermediário próprio.

## Trabalho em ordem

- [ ] **A8i.1** Definir estados por tarefa — planejada, pronta, aguardando autorização, em execução, pausada, bloqueada, concluída, falhou, cancelada ou resultado incerto. Cada tentativa tem ID próprio e vínculo com a tarefa. Processar eventos duplicados uma única vez.

- [ ] **A8i.2** Usar fila local com limite simultâneo configurável. Aplicar o menor limite entre preferência, capacidade de conta, restrições do provedor e recursos do aparelho. Quando só couber uma execução, manter as demais na fila e explicar o motivo. Não inventar sessões concorrentes.

- [ ] **A8i.3** Reservar capacidade de modo atômico antes do despacho. Compartilhar reservas de janelas comuns entre contas, aplicar A4c e liberar após conclusão confirmada. Se o custo for desconhecido, não prometer saldo garantido. Em dúvida sobre consumo, reconciliar antes de reutilizar a reserva.

- [ ] **A8i.4** Permitir limite de tarefas, tentativas e duração por execução. Sem autorização para outra conta, pausar o item afetado. Em indisponibilidade de rede, bateria crítica ou pressão de memória, suspender novos despachos e exibir o motivo. Não aumentar esforço ou orçamento silenciosamente.

- [ ] **A8i.5** Pausar impede novos efeitos. Cancelar solicita interrupção dos agentes ativos e encerra a fila dependente. Consultar o destino para distinguir cancelamento solicitado de confirmado. Não repetir push, PR, cobrança ou gravação após timeout incerto.

- [ ] **A8i.6** Em sessão persistente, recuperar IDs e estados após reinício e consultar o provedor antes de retomar. Em modo privado não persistir conteúdo nem reiniciar o enxame. Se a integração não oferecer retomada, pedir decisão do usuário.

## Aceite CPA8i

Forçar duas tarefas a disputar a última vaga e comprovar apenas um despacho. Simular perda de rede após envio, cancelamento parcial, processo encerrado e eventos fora de ordem. Demonstrar sobreposição real de duas tarefas por horários quando suportada.

Registrar em docs/qa/android/A8i.md aparelho, versão, roteiro, evidências sanitizadas e limitações. Separar simulação de execução real por provedor e distinguir PASS, FAIL, BLOCKED e NOT_RUN.
