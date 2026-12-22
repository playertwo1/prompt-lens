# E1 — Conversas persistentes no Android

**Estado** · [Concluída](../../qa/evolucao-v1/E1.md) · **Checkpoint** CPE1 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Retomar uma conversa após fechar o aplicativo.

**Pré-requisito** — CPE0 aprovado com evidência.

**Onde trabalhar** — agent/SessionStore.kt, AgentUseCases, AppGraph, ui/agent/AgentScreens.kt e OverlayAgentTab. Reutilizar as regras de histórico e a política de retenção. [Privacidade](../../design/android/escuro/12.png).

## Fatias em ordem

- [x] **E1.1 · Persistência local** — Acoplar um repositório transacional privado ao SessionStore, com migrações aditivas e chave de sessão independente do projeto. Indexar por projeto, conta e atualização. Guardar texto mascarado, autoria, ordem, versão, modelo, skill, decisões e referência dos anexos. Excluir tokens, conteúdo bruto dos anexos e autorizações de efeitos.

- [x] **E1.2 · Envio e interrupção** — Gravar o turno do usuário e a intenção antes da rede. Consolidar deltas em lotes, concluir uma só vez por requestId e sequência. Após morte do processo, exibir parcial como interrompido. Nunca reenviar por conta própria. Pedir reconfirmação de anexo antes de repetir.

- [x] **E1.3 · Lista e continuação** — Oferecer nova conversa, busca, título, data, projeto e última atividade. Reabrir pelo mesmo ID no balão e na Activity. Preservar turnos completos na leitura e limitar o que vai ao provedor com contagem de omissões. Mostrar prévia do resumo antes de trocar de conta.

- [x] **E1.4 · Dados indisponíveis** — Abrir somente leitura quando a conta sumir. Oferecer reconexão ou escolha explícita de outro modelo. Manter perguntas e respostas se uma skill sair de catálogo. Bloquear sobrescrita de banco ilegível e avisar se faltar espaço.

- [x] **E1.5 · Privacidade** — Respeitar modo privado desde o primeiro turno, sem gravação em histórico, cache, resumo ou backup. Aplicar retenção configurada e proteção de favoritos. Mudança de sessão não herda autonomia nem aprovações pendentes.

## Telas de referência

<a href="telas/escuro/A01.png"><img src="telas/escuro/A01.png" width="310" alt="Histórico de conversas · escuro"></a> <a href="telas/claro/A01.png"><img src="telas/claro/A01.png" width="310" alt="Histórico de conversas · claro"></a>

[Comparar temas](TELAS.html#A01) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E1.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Histórico de conversas | [Abrir](telas/escuro/A01.png) | [Abrir](telas/claro/A01.png) |
| Retomada após interrupção | [Abrir](telas/escuro/A02.png) | [Abrir](telas/claro/A02.png) |

## Aceite CPE1

- [x] Enviar A, matar o processo durante B, reabrir e concluir C. Apenas A e C entram como completos, B fica identificável e nenhum envio se repete.
- [x] Retomar duas conversas do mesmo projeto e uma de outro sem mistura. A privada não reaparece.
- [x] Testar migração, falta de espaço, troca de conta e desconexão com fixture antiga intacta.

Registrar em `docs/qa/evolucao-v1/E1.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE1 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
