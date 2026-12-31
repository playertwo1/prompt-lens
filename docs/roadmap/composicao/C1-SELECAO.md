# C1 — Seleção verificável de skills

**Concluída (prova local)** · CPC1 · [Índice](../COMPOSICAO.md) · [Evidências](EVIDENCIAS.md) · [Registro CPC1](../../qa/composicao/C1/CPC1.md)

**Resultado** — O gerador dedicado identifica corretamente o que foi sugerido, fornecido e confirmado. O editor mantém o fluxo de diretivas.

**Pré-requisito** — CPC0.

## Trabalho em ordem

- [x] **C1.1** Em [Rust](../../../crates/promptlens-core/src/skills/enhance.rs) e [Kotlin](../../../android/app/src/main/java/io/github/playertwo1/promptlens/skills/SkillPromptEnhancer.kt), capturar o conjunto elegível efetivamente incluído na requisição. Manter o formato de resposta de cada cliente.
- [x] **C1.2** Em Manual e Combinado preservar a escolha resolvida. Descartar alegações fora dela. Em Auto aceitar zero e filtrar pelo conjunto enviado. Deduplicar na ordem original. Desligado não atribui skill. Separar ausência de cabeçalho de uma lista vazia válida.
- [x] **C1.3** Mostrar aviso local para divergência sem apagar o Markdown válido. Distinguir «sugerida pelo resumo», «instruções incluídas» e «invocação confirmada» somente com evidência do destino. Não deduzir execução de uma resposta do modelo.
- [x] **C1.4** Verificar a tela dedicada Windows, a Biblioteca Android e restauração da prévia. No editor comum manter a composição única sem exigir cabeçalho. Usar o [parser do enxame](../../../crates/promptlens-core/src/swarm/enhance.rs) como precedente de seleção explícita.

## CPC1

Com seleção manual planejar e resposta revisar-prompt, fantasma, planejar, planejar, só planejar é elegível e há aviso. Em Auto vazio não há atribuição. Respostas legadas sem cabeçalho preservam o texto. Zero chamadas adicionais e nenhuma execução inferida.

Registrar em `docs/qa/composicao/C1/` a revisão, o caso, o resultado esperado e observado e a evidência por cliente. Separar prova local, execução no destino e aceite humano. Usar NOT_RUN com motivo para o que não foi verificado.

[Uso e pré-carga](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/.claude/agents/weather-agent.md) · [Exibição Windows](../../../crates/promptlens-app/src/views/skills.rs)
