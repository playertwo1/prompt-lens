# A8e — Revisão de PRs, conflitos e auditoria antes do merge

[Índice](../V2-ANDROID.md) · [D3, D7, D12 e D13](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8d. Integrar checks de A8f antes de liberar merge. Aplicar A4a antes de qualquer efeito externo.

## Trabalho em ordem

- [ ] **A8e.1** Listar PRs por estado, autor, revisão solicitada e checks. Mostrar rascunho, origem, destino, SHA da base e da ponta, comentários, aprovações e conflitos. Carregar arquivos e diferenças paginados. Marcar binários, trechos truncados e arquivos não revisados.

- [ ] **A8e.2** Fixar o par de revisões para a auditoria. Revisar escopo, chamadas afetadas, regressões e testes relevantes. Para cada achado registrar impacto, arquivo, linha, evidência e sugestão. Separar testes executados localmente, resultados do CI e alegações do autor. Auditoria incompleta não recebe aprovação automática.

- [ ] **A8e.3** Preparar comentários gerais ou por linha, revisão, pedido de mudanças e aprovação. Conferir que a linha ainda pertence à revisão exibida. Manter rascunho local até autorização de publicação. Não tratar parecer da IA como aprovação humana exigida pelo GitHub.

- [ ] **A8e.4** Para conflitos, apresentar base comum e versões concorrentes. Gerar proposta editável em área isolada. Conferir marcadores residuais, testar quando compatível e enviar apenas para a branch autorizada. Se faltar base ou suporte seguro, bloquear resolução automática e preservar a proposta.

- [ ] **A8e.5** Antes do merge reconsultar base, ponta, regras, revisões, discussões, conflitos e checks obrigatórios. Nova revisão invalida parecer e confirmação anteriores. Bloquear se requisito estiver pendente ou desconhecido. Respeitar fila de merge quando exigida. Não usar exceção administrativa.

- [ ] **A8e.6** Mostrar método permitido, destino, SHA auditado e consequências. Proposta inicial — confirmar por operação. Usar a pré-condição de SHA na [API de merge](https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request). Em divergência parar e refazer auditoria. Confirmar estado remoto e SHA resultante. Enfileirada e mesclada são estados distintos.

## Aceite CPA8e

Simular novo commit entre auditoria e envio, CI pendente, revisão retirada e conflito. Demonstrar zero merge nesses cenários. Em PR descartável autorizada comprovar auditoria e resultado remoto, sem apagar branch por consequência.

Registrar em docs/qa/android/A8e.md conta anonimizada, permissões, revisão, roteiro, resultados e limitações. Separar simulação, leitura real e escrita real. Não usar repositórios pessoais para ensaios destrutivos.
