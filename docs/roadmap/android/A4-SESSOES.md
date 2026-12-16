# A4 — Sessões, autenticação e cancelamento

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A2 e matriz A0.

## Trabalho em ordem

- [ ] **A4.1** Definir AgentAdapter com capabilities, connect, disconnect, improve, start, resume, cancel e events. Declarar por conta login, melhoria, conversa, ferramentas, retomada e cancelamento. Exibir a limitação específica quando ausente. Separar modelo de melhoria do agente de destino.

- [ ] **A4.2** Manter SessionStore único para Activity e painel. Cada envio contém requestId, sessionId, providerId, accountRef, revision e contexto sanitizado. Eventos com sequência monotônica incluem Started, Delta, ApprovalRequired, Completed, Failed, Cancelled. Descartar duplicados e eventos tardios. Não persistir token nesse estado.

- [ ] **A4.3** Fluxo de referência em outro app → balão → Melhorar → revisar → Enviar ao agente → confirmar destino, projeto e conteúdo → acompanhar resposta → fazer pergunta adicional → copiar trecho. Permitir conversar sem melhorar. Não duplicar entregas. Aplicar A4c para nova tentativa após recusa comprovada.

- [ ] **A4.4** Em login móvel autorizado usar navegador do sistema, cliente próprio registrado, Authorization Code com PKCE S256, state de uso único, callback exato e App Link verificado quando suportado. Validar emissor e nonce para OIDC. Testar retorno duplicado, cancelado, expirado, app morto e callback de outro provedor. Sem WebView ou segredo de cliente embarcado.

- [ ] **A4.5** Guardar tokens apenas no ambiente responsável pela autenticação. No Android cifrar com chave do Keystore, excluir de backup e telemetria. Serializar refresh por conta. Ao sair revogar quando disponível, limpar dados de sessão e cancelar operações locais. Não reaproveitar conversa entre contas.

- [ ] **A4.6** Em 401 tentar renovação uma vez, em 403 explicar restrição, em 429 respeitar Retry-After, em queda consultar estado antes de reenviar. Se desconhecido, mostrar status incerto. Trocar provedor exige confirmação com custo e nova prévia. Aprovação de ação expira com a sessão e exige detalhe da operação. Aplicar a matriz de A4a antes de executar ferramentas.

- [ ] **A4.7** Criar FakeAgent com relógio controlável e roteiros de sucesso, duplicata, erro parcial, aprovação e perda de rede. Exercitar concorrência entre tela e balão. Distinguir pedido de cancelamento de confirmação remota. Se não houver execução em segundo plano autorizada, sinalizar interrupção e permitir retomar.

## Aceite CPA4

Dois toques rápidos geram uma requisição. Reabrir painel durante streaming preserva ordem e sessão. Logout impede atualização tardia. Logs, backup e notificação sem prompt ou credencial.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A4.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
