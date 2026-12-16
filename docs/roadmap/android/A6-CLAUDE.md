# A6 — Claude e limites do login por assinatura

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Condicional a CPA0**

**Pré-requisito** — A4, A8 para execução real e rota permitida comprovada.

## Trabalho em ordem

- [ ] **A6.1** Revalidar [condições oficiais](https://code.claude.com/docs/en/legal-and-compliance) para o produto e a distribuição. Na consulta de planejamento a Anthropic restringe oferecer login Claude.ai em app de terceiro e intermediar credenciais de assinatura. Manter OAuth direto desabilitado sem autorização específica.

- [ ] **A6.2** Verificar se existe integração oficial autorizada para Android com a assinatura do usuário. Se depender de Claude Code em computador ou servidor próprio, registrar indisponibilidade e encerrar essa rota. Não extrair credenciais nem redirecionar tokens para a API.

- [ ] **A6.3** Se viável, mostrar onde entrar, aguardar confirmação do cliente e verificar sessão com conversa sintética. Se inviável mostrar explicação e ação Copiar. API com cobrança separada exige decisão explícita e não satisfaz OAuth.

- [ ] **A6.4** Testar cliente ausente, login vencido, usuário diferente, sessão interrompida, permissão negada e desconexão local. Indicar quando sair do PromptLens não encerra login no cliente oficial.

## Aceite CPA6

Documentar método efetivo e evidência de uso permitido. Se só houver entrega manual, manter integração bloqueada.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A6.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
