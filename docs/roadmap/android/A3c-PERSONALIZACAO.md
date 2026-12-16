# A3c — Balão personalizável, gestos e janela redimensionável

[Índice](../V2-ANDROID.md) · [D2, D10, D11, D14, D17 e D18](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A3 e A1a. Concluir gestos e layout com dados sintéticos. Conectar as ações reais conforme A3a, A4 e A8k ficarem disponíveis. Aplicar as opções à janela do PromptLens. Nas bolhas de conversa nativas, respeitar os controles do sistema.

## Mapeamento inicial proposto

| Interação | Resultado | Regra de recuperação |
|---|---|---|
| Toque simples | Abrir Melhorar | Restaurar o rascunho |
| Toque duplo | Retomar última conversa elegível | Abrir lista se não existir sessão disponível |
| Pressão longa | Mostrar atalhos radiais ou em lista | Voltar fecha só o menu |
| Arrasto livre | Reposicionar e encaixar na borda | Cancelamento restaura a posição anterior |
| Deslize curto para dentro | Expandir o painel | Manter a aba ativa |
| Deslize para a borda | Recolher parcialmente | Manter alça visível e alcançável |
| Soltar na área de fechamento | Desligar o balão | Informar como reativar sem cancelar tarefas |

## Trabalho em ordem

- [ ] **A3c.1** Em Configurações → Balão oferecer prévia interativa, tamanho, opacidade, lado, altura, gestos, atalhos, animações e recolhimento por inatividade. Permitir desativar gestos e restaurar padrões. Manter 56 dp como referência e área de toque mínima de 48 dp. Validar legibilidade nos dois temas.
- [ ] **A3c.2** Usar tempos e limiares de movimento do sistema. Se toque duplo estiver habilitado, confirmar o simples só após descartar o duplo. Um gesto produz uma ação. Ao cruzar o limiar de arrasto, cancelar toques pendentes. Distinguir deslize direcional curto de reposicionamento livre. Só desligar ao soltar dentro do alvo destacado. Tratar cancelamento, múltiplos dedos e mudanças de orientação.
- [ ] **A3c.3** Permitir ordenar atalhos para Melhorar, Conversar, Capturar, Biblioteca e Enxame. Fazer o arco abrir para dentro da tela. Se não couber sem sobrepor alvos, usar lista com rótulos. Oferecer as mesmas ações por botões e TalkBack. Atalhos abrem o fluxo correspondente sem enviar texto, capturar ou aprovar operações automaticamente.
- [ ] **A3c.4** Adicionar alça de redimensionamento e opções Compacta, Ampliada e Restaurar. Usar 420 dp como referência inicial de largura compacta. Conter a janela na área útil, respeitar recortes, teclado e navegação por gestos. Guardar tamanho e posição relativos por orientação. Se não couber, oferecer tela cheia. Não perder seleção, revisão, sessão ou foco ao mudar o tamanho.
- [ ] **A3c.5** Representar disponível em tangerina, trabalhando em azul, concluído em verde, aprovação em amarelo e erro em vermelho. Usar ícone e descrição junto à cor. Mostrar quantidade de agentes em execução pelo estado de A8k. Prioridade proposta para eventos simultâneos — aprovação, erro, trabalho, conclusão e disponível. Manter todos os eventos no painel. Respeitar redução de movimento e parar pulsação ao ocultar.
- [ ] **A3c.6** Separar recolhimento por inatividade, ocultação temporária e desligamento. Não recolher durante digitação, arrasto, redimensionamento ou revisão de aprovação. Disponibilizar restauração pela tela principal mesmo sem notificações. Ao bloquear o aparelho, ocultar conteúdo. Não reabrir texto sensível automaticamente ao desbloquear.
- [ ] **A3c.7** Avaliar ocultação por aplicativo em protótipo isolado. Conferir [restrições da janela](https://developer.android.com/reference/android/view/WindowManager.LayoutParams#TYPE_APPLICATION_OVERLAY) e [acesso a estatísticas de uso](https://developer.android.com/reference/android/app/usage/UsageStatsManager). Se necessário, explicar e solicitar acesso especial somente ao ativar a função. Não registrar histórico de outros apps. Testar permissão negada ou revogada e tela dividida. Se a detecção for imprecisa, explicar a limitação e oferecer ocultação manual. Nunca usar acessibilidade para vigiar a tela nem contornar bloqueios.
- [ ] **A3c.8** Automatizar transições com relógio controlado e validar em aparelho nas duas bordas e nos quatro cantos. Testar conflito com Voltar, teclado aberto, texto a 200%, TalkBack e animação reduzida. Alternar balão e tela cheia durante resposta, aprovar uma única tarefa e conferir que o contador não duplica.

## Aceite CPA3c

Demonstrar cada gesto e sua alternativa acessível. Conferir que o toque duplo não abre o editor antes da conversa, que arrastar não executa atalho e que desligar não cancela uma tarefa. Reabrir após rotação e restauração de padrões. Documentar em docs/qa/android/A3c.md aparelho, versão, evidências e limitações por fabricante. Registrar separadamente o resultado da ocultação por app. Não tratar essa preferência como garantia de privacidade.
