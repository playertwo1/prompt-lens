# E8 — Paridade Windows em Rust e GPUI

**Estado** · Código pronto, aceite real [BLOCKED](../../qa/evolucao-v1/E8.md) · **Checkpoint** CPE8 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Reproduzir as jornadas aprovadas no desktop.

**Pré-requisito** — CPE7 aprovado com evidência.

**Onde trabalhar** — crates/promptlens-app/src/state e views, engine.rs, promptlens-core/src/storage/agent_history.rs, agent_session.rs, github_ops.rs, providers.rs, swarm.rs e promptlens-platform. [Modelos](../../design/promptlens-modelos.png).

## Fatias em ordem

- [x] **E8.1 · Sessões** — Conectar AgentHubState ao AgentHistoryStore SQLite. Respeitar consentimento PersistentOptIn e modo privado. Separar session_id de project_key para várias conversas. Restaurar turnos em ordem e enviar o contexto autorizado no RunJob. Sincronizar Workbench e janela flutuante sem duplicar histórico.

- [x] **E8.2 · Skills** — Levar os cinco roteiros de E2 ao editor, comandos rápidos e conversa, com as mesmas versões de decisão, revisão, desfazer e exportação. Oferecer seleção por teclado, Escape para cancelar e foco de retorno.

- [x] **E8.3 · Drive** — Usar OAuth de aplicativo instalado com navegador do sistema, PKCE, state e retorno loopback local efêmero. Proteger credenciais pelo Windows Credential Manager. Revalidar escopos e exportação de Docs. Nunca sincronizar tokens do Android.

- [x] **E8.4 · GitHub** — Usar autorização oficial de dispositivo ou fluxo nativo registrado. Integrar github_ops e seletor de conta, repo, SHA e caminho ao projeto. Repetir as provas de isolamento de E4. Vínculo remoto independe da pasta local.

- [x] **E8.5 · Modelos** — Em views/models.rs distinguir chips de sugestões e catálogo real. Substituir IDs presumidos pelo mecanismo suportado por perfil. Na API respeitar paginação e escopo da chave. Na CLI validar aliases e conta ativa sem prometer equivalência entre Claude Code e Antigravity.

- [x] **E8.6 · Enxame** — Ligar seleção de modo em views/agent.rs ao plano em swarm.rs e ao executor assíncrono. Reutilizar fixtures de E6 para validar passagem de artefatos, concorrência, cota, revisão, cancelamento e falha. Não congelar GPUI enquanto aguarda rede.

- [ ] **E8.7 · Ergonomia** — Validar alternância mini/flutuante/Workbench, atalhos, bandeja, DPI, alto contraste, leitor de tela e retorno de foco após OAuth. Manter V1 utilizável com integrações desligadas.

## Telas de referência

<a href="telas/escuro/W00.png"><img src="telas/escuro/W00.png" width="760" alt="Editor com Brainstorm · escuro"></a> <a href="telas/claro/W00.png"><img src="telas/claro/W00.png" width="760" alt="Editor com Brainstorm · claro"></a>

[Comparar temas](TELAS.html#W00) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E8.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Editor com Brainstorm | [Abrir](telas/escuro/W00.png) | [Abrir](telas/claro/W00.png) |
| Retomada após interrupção | [Abrir](telas/escuro/W01.png) | [Abrir](telas/claro/W01.png) |
| Questionário | [Abrir](telas/escuro/W02.png) | [Abrir](telas/claro/W02.png) |
| Brainstorm | [Abrir](telas/escuro/W03.png) | [Abrir](telas/claro/W03.png) |
| Seleção no Drive | [Abrir](telas/escuro/W04.png) | [Abrir](telas/claro/W04.png) |
| Arquivos por revisão | [Abrir](telas/escuro/W05.png) | [Abrir](telas/claro/W05.png) |
| Catálogo Claude | [Abrir](telas/escuro/W06.png) | [Abrir](telas/claro/W06.png) |
| Escolha do modo | [Abrir](telas/escuro/W07.png) | [Abrir](telas/claro/W07.png) |
| Teamwork | [Abrir](telas/escuro/W08.png) | [Abrir](telas/claro/W08.png) |
| Resultado revisado | [Abrir](telas/escuro/W09.png) | [Abrir](telas/claro/W09.png) |

## Aceite CPE8

- [x] Repetir jornada E7 após fechar de fato o processo Windows. Uma janela apenas oculta não comprova persistência.
- [x] Duas conversas por projeto e uma privada, sem mistura entre janelas ou contas.
- [x] Comparar os quatro modos e cinco skills pelos mesmos exemplos sem exigir textos idênticos do modelo.
- [ ] Confirmar login, revogação e catálogo com credenciais próprias do desktop.

Registrar em `docs/qa/evolucao-v1/E8.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE8 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
