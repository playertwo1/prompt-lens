# A6 — Entrar com Claude via OAuth no Android

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Condicional a CPA0**

**Pré-requisito** — A4, A8 para execução real e rota permitida comprovada.

## Trabalho em ordem

- [ ] **A6.1** Revalidar [condições oficiais](https://code.claude.com/docs/en/legal-and-compliance) para o produto e a distribuição. Na consulta de planejamento a Anthropic restringe oferecer login Claude.ai em app de terceiro e intermediar credenciais de assinatura. Manter OAuth direto desabilitado sem autorização específica.

- [ ] **A6.2** Verificar se existe integração oficial autorizada para Android com a assinatura do usuário. Se depender de Claude Code em computador ou servidor próprio, registrar indisponibilidade e encerrar essa rota. Não extrair credenciais nem redirecionar tokens para a API.

- [ ] **A6.3** Se viável, mostrar onde entrar, aguardar confirmação do cliente e verificar sessão com conversa sintética. Se inviável mostrar explicação e ação Copiar. API com cobrança separada exige decisão explícita e não satisfaz OAuth.

- [ ] **A6.4** Testar cliente ausente, login vencido, usuário diferente, sessão interrompida, permissão negada e desconexão local. Indicar quando sair do PromptLens não encerra login no cliente oficial.

- [ ] **A6.5** Em Configurações → Provedores de IA → Claude, planejar a opção “Entrar com Claude” (OAuth) separada de “Chave de API”. Usar como referência de experiência o Segunda Mente (`lib/ui/settings/widgets/model_config_edit_page.dart`, `_buildClaudeAuthSection` e `_startClaudeAuth`). Enquanto A6.1–A6.2 não comprovarem autorização, mostrar a indisponibilidade e o motivo, sem abrir login ou coletar dados.

- [ ] **A6.6** Com rota autorizada para o PromptLens, abrir o navegador do sistema, mostrar “Aguardando autorização” com cancelamento e retornar à mesma tela. Usar registro próprio, PKCE e validação de state por tentativa. Rejeitar retorno expirado, repetido ou de outra sessão. Não reutilizar identificadores ou tokens do Segunda Mente ou do Claude Code.

- [ ] **A6.7** Exibir conta conectada com identificação mascarada, reconectar e desconectar. Proteger credenciais por conta com Android Keystore, restaurar sessão válida na reabertura e remover acesso local ao sair. Atualizar A4b/A4c sem selecionar outra conta ou migrar para API paga automaticamente.

- [ ] **A6.8** Reproduzir em testes os casos de `test/data/services/oauth_callback_services_test.dart` do Segunda Mente (cancelamento, state incorreto, erro, código ausente e sucesso). Incluir retorno duplicado e reinício. Exigir zero sessões novas em falha e uma única sessão para um retorno válido.

## Aceite CPA6

Sem autorização, comprovar zero chamadas OAuth e manter CPA6 bloqueado. Com autorização, demonstrar no celular sem PC login, dois turnos com continuidade, reabertura e desconexão que impeça novo envio. Separar prova de autenticação da prova de inferência e omitir tokens, códigos e dados pessoais do relatório.


Documentar método efetivo e evidência de uso permitido. Se só houver entrega manual, manter integração bloqueada.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A6.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
