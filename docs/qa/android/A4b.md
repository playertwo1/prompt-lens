# A4b — Central de agentes: registro de evidência (A4b.1 a A4b.3)

Roteiro de referência: `docs/roadmap/android/A4b-CENTRAL.md`, itens A4b.1 a A4b.3 apenas. Estados: PASS, PARCIAL, FAIL, BLOCKED, NOT_RUN. Estado de cada item na tabela abaixo; não marquei nenhum item do roteiro como concluído.

**Base**: SHA `2266574`, alterações locais não commitadas (mesma base de [A4.md](A4.md); HEAD `8f31515` só acrescenta `LICENSE`). Data: 2026-12-16.

**Tipo de prova**: código (testes unitários do `SessionStore`, `AgentImprover` e `LoginFlow`), emulador (suíte instrumentada, `am instrument` em `emulator-5554`), e captura de tela da tela 26 pelo agent-device. **Sem provedor real**: a central só tem o adaptador simulado. Os itens que dependem de conta real de OAuth, cota real ou remoção de credencial real não podem ser provados aqui.

## Itens

| Item | Estado | Evidência | Lacuna |
| --- | --- | --- | --- |
| A4b.1 Contas agrupadas por provedor | PARCIAL | Captura `A4-26-claro.png`: seções Simulado, Claude e Antigravity, cada uma com a sua linha. | Só há um provedor com conta. |
| A4b.1 Pausar e desconectar | PARCIAL | Botões "Pausar" e "Desconectar" na captura da conta simulada. Desconexão no meio da transmissão e a conversa que permanece na mesma conta: `SessionStoreTest` (`disconnectDuringStreamingCancelsAndIgnoresLateResponse`, `disconnectKeepsTheConversationOnTheSameAccountAndRefusesToSendElsewhere`) e `AgentFlowTest` (desconexão de conta). | Comportamento de pausar não tem teste próprio nesta rodada. |
| A4b.1 Adicionar, apelidar, testar, reautenticar | PARCIAL | "Adicionar conta" aparece com conta conectada (`ContasSelecaoTest.connectedAccountStillOffersAddAccount`). Reautenticação leva a `AccountRef` da conta e reutiliza o mesmo identificador (`CodexEndToEndTest.reauthenticationReusesTheSameAccount`). | Apelidar e testar não existem. Sem provedor real, o caminho de reautenticação é só o servidor falso. |
| A4b.1 Identidade por provedor; mesma identidade não duplica cota | NOT_RUN | Não há fluxo de login real. | Depende de provedor real. |
| A4b.2 Ignorar respostas atrasadas | PASS (código) | `SessionStoreTest.disconnectDuringStreamingCancelsAndIgnoresLateResponse`; `AgentFlowTest` com desconexão. | Sem provedor real, a resposta atrasada é simulada. |
| A4b.2 Não substituir a conta removida em conversa ativa | PASS (código) | `SessionStoreTest.disconnectKeepsTheConversationOnTheSameAccountAndRefusesToSendElsewhere`; `AgentFlowTest.disconnectingTheAccountRemovesItAndKeepsTheConversationOnIt` (suíte 29/29 em duas execuções). | Nenhuma. |
| A4b.2 Separar credenciais, capacidades, sessões e consumo por conta | PARCIAL | Sessões são separadas por conta (`disconnectOfOneAccountDoesNotTouchAnotherAccountsSession`). Capacidades aparecem na linha da conta. | Consumo por conta não existe: a linha mostra "Cota: indisponível". Credenciais não existem (simulado). |
| A4b.2 Limpar tokens, cancelar renovação, retirar das rotas, sinalizar projetos | NOT_RUN | Sem tokens reais, sem renovação e sem módulo de projetos nesta fatia. | Depende de provedor real e de projetos. |
| A4b.3 Catálogo de modelos por conta e função | PARCIAL | Captura `A4-seletor-modelo.png`: conta e modelo marcados, outro modelo listado. Escolha observada na hora: `ContasSelecaoTest.tappingAModelShowsItSelectedRightAway`. Modelo com falha de rede: `AgentImproverTest.modelsNetworkErrorIsAFailureNotARemovedModel`. | Só o provedor simulado tem modelos. |
| A4b.3 Modelo salvo que desaparece: explicar e pedir nova escolha | PASS (código) | `AgentImproverTest.savedModelThatDisappearedAsksForANewChoiceInsteadOfSubstituting` (falha `ModelRemoved`, sem substituto silencioso). | Não há UI verificada para esse estado. |
| A4b.3 Esforço por conta e função; ocultar se inaplicável | NOT_RUN | O campo `effort` existe no contrato e fica nulo. Não há controle de esforço na tela. | Depende de provedor real com opções de esforço. |

Testes que sustentam os itens PASS (código): `SessionStoreTest` (31 testes no total, incluindo desconexão, resposta atrasada e resposta incerta), `AgentImproverTest` (6), `LoginFlowTest` (1: só URL `https://` é aberta). Todos passam em `:app:testDebugUnitTest` (186 de 186 no total do app, na rodada final).

## Limites desta evidência

- Nenhuma conta real foi conectada. Nenhuma credencial foi lida, gravada ou exibida. A conta "Simulado" é um adaptador de teste (`src/debug`), e a release tem lista vazia de adaptadores simulados.
- Os itens NOT_RUN dependem de provedor real. Eles não foram marcados como cumpridos.
- A captura `A4-26-claro.png` mostra o estado real da tela, incluindo a ausência de anel de cota (ver divergências em [A4.md](A4.md)).

## Como ligar um provedor real (A4b)

Mesmo caminho descrito em A4.md: implementar `AgentAdapter` e registrar em `ProviderRegistry.realAdapters()`. Para os itens de identidade e de remoção de credenciais, o adaptador precisa devolver `AccountRef` estável e cancelar tokens no `disconnect`.

## Rodada do brief Codex (2026-12-16)

- Suíte instrumentada inteira: `OK (49 tests)` em duas execuções seguidas no `emulator-5554` (ver [A4.md](A4.md), seção da rodada).
- Capturas da central: `A4-seletor-modelo.png` (conta e modelo marcados) e `A4-enviar-ao-agente.png` (destino mostrado antes do envio).
- Nada disto usa conta real. Itens NOT_RUN da tabela continuam NOT_RUN.

## Rodada CPA4b (2026-12-18 — Simulação JVM)

- **Testes simulados (`A4bCentralTest`)**: `PASS` (4/4 testes em `:app:testDebugUnitTest`):
  - 2 contas sintéticas do mesmo provedor + 1 de outro provedor, compartilhando cota por `sharedScope`/`organizationId` sem duplicar leitura.
  - Agrupamento de leituras simultâneas (`QuotaStore.refresh`) e preservação do último valor com `isStale = true` em falha.
  - Cota desconhecida (`Indisponível`), saldo zero, token expirado (`ReauthRequired`) e esforço ausente (`supportedEfforts` vazio).
  - Precedência `Sessão > Projeto > Global` separando `Improve` e `Agent`, e desconexão de 1 conta sem afetar as demais.
- **Contas reais**: `NOT_RUN` (aguarda integração real em A5–A7).
