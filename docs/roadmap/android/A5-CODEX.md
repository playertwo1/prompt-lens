# A5 — Codex e conta ChatGPT

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Condicional a CPA0**

**Pré-requisito** — A4, A8 para execução real e elegibilidade OpenAI comprovada.

## Trabalho em ordem

- [ ] **A5.1** Conferir [login móvel](https://developers.openai.com/siwc/native-mobile) e [limitações da prévia](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations). Registrar acesso do projeto, escopos, callback, planos, modelos e condições de distribuição. Separar autenticação de autorização para inferência.

- [ ] **A5.2** Em Modelos → Codex → Conectar, retornar à conta correta e executar teste sintético com recurso autorizado. Se houver só identidade, mostrar “Conta identificada, agente indisponível”. Verificar limites e faturamento antes da primeira requisição.

- [ ] **A5.3** Validar o mecanismo oficial de sessão Codex diretamente no Android. Somente se o app-server for oficialmente compatível no próprio aparelho, mapear thread e turn para SessionStore, inclusive renovação e retomada. Uma chamada Responses isolada comprova somente geração de texto.

- [ ] **A5.4** Testar expiração durante turno, troca de conta, interrupção, retomada e revogação. Nunca ler auth.json de outra instalação.

## Aceite CPA5

Provar login e dois turnos com continuidade no Codex, além de melhoria e cancelamento medidos separadamente.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A5.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
