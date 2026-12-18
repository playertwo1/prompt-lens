# A4a — Autonomia por sessão

[Índice](../V2-ANDROID.md) · [Decisão D7](../../questionario/2026-12-15-android.md) · **Concluída com executor simulado** · [evidência](../../qa/android/A4a.md) · ferramentas reais e aparelho físico pendentes (A9)

**Pré-requisito** — A4. Integrar o seletor com A3 e aplicar a política antes de habilitar ferramentas reais.

## Matriz proposta para D7

| Ação dentro do escopo concedido | Supervisionado | Moderado | Avançado |
|---|---|---|---|
| Ler e analisar projeto autorizado | Automático | Automático | Automático |
| Criar ou editar arquivo reversível | Confirmar | Automático | Automático |
| Executar teste permitido e isolado | Confirmar | Automático | Automático |
| Commit, criar branch, push ou abrir PR | Confirmar cada operação | Confirmar cada operação | Automático somente se solicitado |
| Excluir dados ou ampliar escopo | Confirmar | Confirmar | Confirmar |

Para A8d–A8g, a proposta inicial é pedir confirmação específica para merge após auditoria, exclusão de branch, disparo de workflow com efeitos externos, criação de tag e publicação de release. Monitoramento sozinho não concede autorização para escrita.

Uma operação indisponível continua bloqueada em qualquer modo. Ampliar escopo exige concessão real do usuário. Permanecem os limites de A8b para merge, branch padrão e envio forçado. O modo não autoriza trocar de conta, enviar anexos extras ou contratar serviços.

## Trabalho em ordem

- [x] **A4a.1** Mostrar o modo por nome junto ao projeto no balão e na tela cheia. Ao tocar, explicar os três níveis e destacar o que muda. Aplicar apenas à sessão atual sem perder conversa, rascunho ou progresso.
- [x] **A4a.2** Separar “Usar nesta sessão” de “Definir como padrão deste projeto”. Guardar preferência por conta e identificador estável do projeto. Usar o padrão só em novas sessões. Proposta inicial sem preferência explícita — Supervisionado.
- [x] **A4a.3** Centralizar a decisão em uma política comum às ferramentas. Antes de cada efeito conferir sessão, conta, projeto, versão da política, destino, argumentos e ação pedida. Retornar permitir, pedir aprovação ou bloquear com motivo. Arquivos e respostas da IA não podem alterar o modo.
- [x] **A4a.4** Ao trocar o modo, incrementar a versão e reavaliar a fila. Reduzir autonomia pausa o próximo efeito que exigir confirmação. Aumentar autonomia não aprova pedidos anteriores. Manter ações recusadas canceladas. Mostrar o estado de operações já enviadas e oferecer cancelamento quando disponível.
- [x] **A4a.5** Cada aprovação vale uma vez para a ação apresentada. Mostrar diferença ou comando, alvo e consequência. Invalidar com mudança de revisão, argumentos ou identidade. Restaurar sessão após interrupção sem repetir efeitos nem restaurar aprovações consumidas.
- [x] **A4a.6** Cobrir a matriz com testes parametrizados. Simular duas sessões do mesmo projeto, troca de modo pelo balão antes do push, resposta atrasada de aprovação e retomada após encerramento do processo. Conferir contagem de efeitos e isolamento entre contas.

## Aceite CPA4a

No modo avançado solicitar correção, teste e PR. Mudar para supervisionado antes do envio e verificar que o push aguarda confirmação. Recusar, voltar ao avançado e comprovar zero envio. Abrir nova sessão e conferir o padrão do projeto. Registrar SHA e evidências sanitizadas em docs/qa/android/A4a.md. Repetir com ferramentas reais autorizadas em A9.
