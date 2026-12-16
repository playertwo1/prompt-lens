# A3 — Botão flutuante e painel sobre outros apps

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A1, integrar com A2.

## Trabalho em ordem

- [ ] **A3.1** Em Configurações criar Ativar balão com ilustração da finalidade e opção Agora não. Abrir ACTION_MANAGE_OVERLAY_PERMISSION e reconsultar Settings.canDrawOverlays em onResume. Separar POST_NOTIFICATIONS a partir da API 33. Negativa mantém tela completa e compartilhamento.

- [ ] **A3.2** Iniciar OverlayService somente por ação em Activity visível. Validar tipo de serviço em primeiro plano e permissões por SDK antes de publicar. Para specialUse documentar justificativa, subtipo no manifest e revisão de distribuição. Promover imediatamente com canal próprio, texto genérico e ações Abrir e Desligar. Sem reinício automático no boot.

- [ ] **A3.3** Em overlay/OverlayWindowController manter uma janela TYPE_APPLICATION_OVERLAY por vez. Recolhida tem apenas a área da lente com padrão de 56 dp e ajustes de A3c, FLAG_NOT_FOCUSABLE e descrição Abrir PromptLens. Diferenciar toque de arrasto pelo touchSlop. Grudar na borda próxima, guardar lado e fração vertical, recalcular limites por rotação, recorte e barras.

- [ ] **A3.4** No toque simples padrão de A3c, expandir LensPanel com abas Melhorar e Agente, botão de tela cheia, recolher e fechar. Limitar à área útil, largura compacta inicial de até 420 dp e redimensionamento conforme A3c. Habilitar foco só no painel, acomodar IME e rolagem. Voltar fecha teclado antes de recolher. Ao recolher devolver foco ao app de baixo. Não interceptar toques fora dos limites.

- [ ] **A3.5** Se usar ComposeView no serviço fornecer donos de lifecycle, saved state e ViewModelStore, descartar composição e remover janela ao parar. Tratar SecurityException, revogação, bloqueio da tela, app que oculta overlays e processo morto. Ocultar painel em login, pagamentos e permissões sob controle do app. Nunca contornar bloqueios do sistema.

- [ ] **A3.6** Recolher conserva sessão. Desligar remove janela e serviço e informa o estado da tarefa. Distinguir cancelar tarefa de esconder UI. Exibir ponto de atividade, concluído ou erro com descrição, sem conteúdo privado. Disponibilizar reposicionar por menu para TalkBack.

- [ ] **A3.7** Avaliar BubbleMetadata apenas para conversa elegível com atalho de longa duração, MessagingStyle e Activity redimensionável. Testar canal e bolhas desativados. Não inventar interlocutor. Se inelegível, registrar motivo e manter overlay e notificação comum. Evitar dois balões simultâneos.

## Aceite CPA3

Em aparelho real abrir sobre outro app, arrastar, digitar, alternar abas e recolher 20 vezes. Conferir uma janela, teclado liberado, sessão intacta e app inferior utilizável. Revogar permissão, girar, bloquear e desligar sem crash nem janela residual.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A3.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
