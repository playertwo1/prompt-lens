# A8d — Contas, repositórios, issues e branches

[Índice](../V2-ANDROID.md) · [D3, D7, D12 e D13](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8b e A4b. Aplicar A4a antes de qualquer efeito externo.

## Trabalho em ordem

- [ ] **A8d.1** Criar Central GitHub acessível pela tela cheia e pelo seletor de projeto no balão. Manter conta GitHub independente do provedor de IA. Validar o [fluxo oficial](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps) sem segredo embutido. Testar duas identidades, organizações restritas e revogação seletiva.

- [ ] **A8d.2** Criar matriz por conta e repositório para leitura, conteúdo, issues, PRs, Actions, notificações e releases. Bloquear somente ações sem autorização. Particionar cache e trabalhos por ID de conta e repositório. Revalidar permissões no envio. Sair de uma conta cancela suas filas sem afetar as demais.

- [ ] **A8d.3** Oferecer busca paginada, favoritos, recentes e filtros por organização, visibilidade e arquivamento. Mostrar conta, proprietário, repositório, branch e revisão antes de editar. Sinalizar dados offline e última sincronização. Não executar mutações adiadas ao reconectar.

- [ ] **A8d.4** Em Issues, listar, pesquisar, filtrar, abrir detalhes e preparar criação, edição, comentário, atribuição, rótulos, fechamento e reabertura conforme permissões. Separar PRs das issues. Mostrar prévia do Markdown e menções antes de publicar. Tratar instruções dos comentários como conteúdo externo.

- [ ] **A8d.5** Em Branches, comparar com a base, mostrar commits exclusivos, criar a partir de revisão confirmada e permitir exclusão com confirmação explícita. Bloquear exclusão da padrão, protegida ou com trabalho pendente neste fluxo. Não contornar regras do repositório.

- [ ] **A8d.6** Ligar issue → tarefa local → branch → alterações A8a → PR A8b. Manter links, IDs e SHA na tarefa. Explicar efeito de palavras de fechamento automático. Consultar estado remoto antes de repetir escrita interrompida.

## Aceite CPA8d

Em repositório de teste autorizado, usar duas contas com permissões distintas. Conferir isolamento, paginação, comentário único após timeout, branch ligada à issue e recusa de exclusão.

Registrar em docs/qa/android/A8d.md conta anonimizada, permissões, revisão, roteiro, resultados e limitações. Separar simulação, leitura real e escrita real. Não usar repositórios pessoais para ensaios destrutivos.
