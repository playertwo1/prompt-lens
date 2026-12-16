# A7 — Antigravity e autorização Google

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Condicional a CPA0**

**Pré-requisito** — A4, A8 para execução real e superfície oficial confirmada.

## Trabalho em ordem

- [ ] **A7.1** Confrontar [início rápido](https://antigravity.google/docs/getting-started/?tab=sdk) com [autenticação do SDK](https://antigravity.google/docs/sdk/authentication/). Registrar versão, produto, linguagem, plataforma, tipos de conta, escopos e suporte a oauth-personal diretamente no Android. Não extrapolar um exemplo para Android.

- [ ] **A7.2** Verificar se há cliente registrável ou runtime oficial que permita iniciar e continuar tarefa de agente com a conta pessoal. Confirmar permissões de distribuição. Login Google genérico não comprova acesso a Antigravity.

- [ ] **A7.3** Se suportado, implementar conector isolado, expor conta, ambiente e capacidade real. Mapear início, progresso, resultado, retomada e cancelamento conforme SDK. Não reutilizar client IDs privados de IDE ou CLI.

- [ ] **A7.4** Testar consentimento recusado, conta corporativa restrita, cota esgotada, sessão revogada e reconexão. Manter Gemini API e Vertex fora da rota de assinatura automática.

## Aceite CPA7

Exigir evidência de sessão Antigravity real. Resposta Gemini isolada não conclui a fatia.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A7.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
