# E5 — Catálogo Claude por conta

**Estado** · Código pronto, [aceite real BLOCKED](../../qa/evolucao-v1/E5.md) · **Checkpoint** CPE5 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Selecionar apenas modelos compatíveis com o destino.

**Pré-requisito** — CPE4 aprovado com evidência.

**Onde trabalhar** — agent/claude/ClaudeAdapter.kt, AgentImprover, AgentUseCases, AccountResolution, RoutingEngine e seletores da conversa. Conferir a seção Claude em BASE antes de usar a autorização existente.

## Fatias em ordem

- [x] **E5.1 · Inventário de provedores** — Distinguir Anthropic API, assinatura, CLI e intermediário. Documentar para cada um credencial aceita, autorização de terceiros, endpoint e capacidades. Não imitar cliente oficial nem reaproveitar token de outra finalidade. Se a assinatura não autorizar o app, oferecer API oficial separada.

- [x] **E5.2 · Descoberta** — Substituir CLAUDE_MODELS por descoberta autenticada suportada. Para API Anthropic seguir GET /v1/models com paginação e deduplicação. Preservar ID exato e display name. Filtrar modalidade e parâmetros pela operação. Não fabricar IDs a partir de nomes.

- [x] **E5.3 · Cache e seleção** — Separar cache por provedor, base URL, conta e organização. Atualizar ao conectar, trocar e sob demanda. Ignorar resposta tardia. Mostrar estado vazio, sem rede ou catálogo expirado e desabilitar escolha não confirmada. Invalidar ao desconectar.

- [x] **E5.4 · Envio** — Resolver o mesmo identificador em Melhorar, conversa, revisão, reenvio e cada trabalhador. Conferir compatibilidade de esforço, ferramentas e limites de saída. Se o ID sumir, manter histórico, orientar nova seleção e impedir substituição silenciosa.

- [ ] **E5.5 · Prova 5.5** — Registrar catálogo sanitizado com data, provedor, autorização e resultado por família. Com autorização para consumo, validar mensagem mínima em cada modelo candidato. Distinguir não listado, negado, sem cota, erro transitório e inferência válida.

## Telas de referência

<a href="telas/escuro/A13.png"><img src="telas/escuro/A13.png" width="310" alt="Catálogo Claude · escuro"></a> <a href="telas/claro/A13.png"><img src="telas/claro/A13.png" width="310" alt="Catálogo Claude · claro"></a>

[Comparar temas](TELAS.html#A13) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E5.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Catálogo Claude | [Abrir](telas/escuro/A13.png) | [Abrir](telas/claro/A13.png) |

## Aceite CPE5

- [ ] Simular duas páginas, ID repetido, catálogo vazio, conta trocada e modelo retirado. O ID enviado coincide com o selecionado.
- [ ] Validar uma conta com acesso e outra sem acesso ou registrar o cenário real como NOT_RUN. Nenhum teste simulado comprova 5.5.
- [ ] Repetir o envio no chat, editor e, em E6, como executor e revisor.

Registrar em `docs/qa/evolucao-v1/E5.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE5 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
