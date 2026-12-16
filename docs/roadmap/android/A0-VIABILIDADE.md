# A0 — Validar cada agente no Android sem PC

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — Nenhum. D3 exige funcionamento sem PC.

## Trabalho em ordem

- [ ] **A0.1** Registrar SHA de trabalho, git status e diferenças em relação a origin/main. O índice V1 permanece concluído. Conferir AGENTS.md, DESIGN.md, assets/promptlens-icon.png e docs/design/stitch/stitch_promptlens_desktop_ui_kit. Preservar o produto Windows.

- [ ] **A0.2** Criar docs/qa/android/compatibilidade.md com linha por provedor e rota móvel. Colunas para data, URL oficial, versão, registro público, login, direito de inferência, conversa contínua, execução de ferramentas, cancelamento, multicontas, modelos, esforço, cotas consultáveis, regras de roteamento, limites, cobrança e restrições de distribuição. Usar suportado, bloqueado ou desconhecido com justificativa.

- [ ] **A0.3** Para cada integração consultar as fontes de A5–A7. Distinguir conta identificada, texto gerado e agente em execução. Reproduzir o menor teste permitido em projeto descartável. Sem conta autorizada, marcar NOT_RUN. Não incluir tokens, URLs de retorno com parâmetros ou dados pessoais nas evidências.

- [ ] **A0.4** Prototipar permissão e janela em aparelho de teste. Usar uma Activity mínima reutilizável em A1. Se faltar aparelho, registrar NOT_RUN e permitir a preparação independente de A1 sem fechar CPA0. Conferir [Bubbles](https://developer.android.com/develop/ui/views/notifications/bubbles), [sobreposição](https://developer.android.com/reference/android/provider/Settings#canDrawOverlays(android.content.Context)) e [tipos de serviço](https://developer.android.com/develop/background-work/services/fgs/service-types). Registrar comportamento com permissão negada, contexto de conversa e requisitos de distribuição.

- [ ] **A0.5** Fechar arquitetura por provedor com local de execução, responsável pelo token, fronteira de dados e forma de revogação. Se faltar rota permitida, bloquear só o conector. Não inventar endpoints, substituir assinatura por API paga ou declarar sucesso por login.

- [ ] **A0.6** Criar primeira história de teste com texto “Reescreva a mensagem de erro do cadastro”, segredo fictício, conta de teste e projeto vazio. Definir a verificação de remoção do anexo com dados sintéticos. Executar a validação na interface em A2.5.

## Aceite CPA0

Matriz revisada com fontes e decisões por conta, plano do overlay validado e pendências nomeadas. A1–A3 podem avançar com dados sintéticos enquanto provedores estiverem bloqueados.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A0.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
