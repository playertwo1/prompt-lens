# A1a — Interface híbrida adaptativa: registro de evidência

Índice: [V2-ANDROID](../../roadmap/V2-ANDROID.md) · Roadmap: [A1a-NAVEGACAO](../../roadmap/android/A1a-NAVEGACAO.md) · Modelo: [EXECUCAO-ANDROID](../../roadmap/EXECUCAO-ANDROID.md)

**Fatia e item:** A1a (A1a.1 a A1a.8) e aceite CPA1a.
**SHA e alterações locais:** `2266574` (HEAD de `feat/android-v2`), com as alterações não commitadas descritas em [A1.md](A1.md).
**Data:** 2026-12-16.
**Ambiente:** emulador `promptlens_api36` (`emulator-5554`), Android 16 (API 36), 1080x2400, locale do app pt-BR. Claro e escuro pelo modo noturno do sistema.
**Tipo de prova:** testes instrumentados (execuções 7 e 8 de `connectedDebugAndroidTest`, 25 testes, 0 falhas em cada) e capturas de UI pelo agent-device.

## Capturas desta rodada

Numeração pelas telas de referência em `docs/design/android/`:

| Captura | Tela da referência | Estado |
|---|---|---|
| `capturas/A1a-01-{claro,escuro}.png` | 01 | Início com rascunho de exemplo e "Melhorar prompt" |
| `capturas/A1a-02-{claro,escuro}.png` | 02 | Resultado (Resultado, Original, Editar) |
| `capturas/A1a-03-{claro,escuro}.png` | 03 | Contexto (profundidade, fontes, orçamento, prévia) |
| `capturas/A1a-04-{claro,escuro}.png` | 04 | Modos ("Como melhorar?" e estruturas) |
| `capturas/A1a-50-{claro,escuro}.png` | 50 | Início de primeiro acesso, sem conta |

As capturas antigas (`A1a-*-texto200` e as de execuções anteriores) foram removidas por não representarem o estado atual.

## Comandos e roteiros

- `connectedDebugAndroidTest`, execuções 7 e 8: 25 testes, 0 falhas. Inclui `LensFlowTest` (4), `ShareIntentTest` (2), `DraftRecreateTest` (1), `OverlayBubbleTest` (10), `OverlayPanelStatesTest` (7) e `FixtureRunnerTest` (1).
- Aparelho: abertura com `pm clear` e locale pt-BR; navegação pelas abas e pelos botões de Contexto, Modos e Biblioteca; capturas nos dois temas.

## Itens

| Item | Estado | Evidência / motivo | Cobertura ausente |
|---|---|---|---|
| A1a.1 Início com editor em destaque; sem permissões na abertura | PASS (parcial) | Captura `A1a-50`: editor em destaque, "Conectar uma conta" e "Comece por aqui". Nenhum diálogo de permissão na abertura. Divergência de conteúdo em [A1.md](A1.md). | Retomada com sessão elegível. |
| A1a.2 Rotas centralizadas por ID estável | BLOCKED | Rotas em `LensDestination` e `LensRoutes`. Biblioteca abre Prompts rápidos e Regras. Perfis e MCP aparecem como "Em breve". | Memória compartilhada com A4d e perfis de agente (A4h) não existem nesta versão. |
| A1a.3 Layout por largura (600 e 840 dp) | NOT_RUN | Só o layout compacto (1080 px, celular em retrato). | Larguras 600 a 839 dp e 840 dp+, rotação e tela dividida. |
| A1a.4 Preservar pilha e não repetir IA | PASS | `draftSurvivesAreaSwitchAndReturn` (texto mantido ao voltar); `rotationWhileRunningDoesNotRepeatImprovement` (uma única chamada do melhorador após recriação); `DraftRecreateTest` (anexo de 1 MiB e duas recriações sem falha). Nas execuções 7 e 8. | Voltar fechando o teclado ou um painel transitório. |
| A1a.5 Balão com Melhorar e Agente | PASS (instrumentado); PARTIAL no aparelho | `OverlayBubbleTest` 10/10 e `OverlayPanelStatesTest` 7/7 nas execuções 7 e 8. Chips Melhorar, Agente e Expandir vistos no aparelho (ver [A3.md](A3.md)). | Aba Agente no aparelho. |
| A1a.6 Notificações para a tarefa original | PARTIAL | Ação "Desligar" da notificação (`turningOffFromNotificationActionRemovesWindowAndNotification`, PASS). | Notificação de conclusão e de falha no aparelho. |
| A1a.7 Tokens, estados, alvos de 48 dp, foco, movimento reduzido | PARTIAL | Movimento reduzido: teste de código (`ANIMATOR_DURATION_SCALE` = 0). Estados vazio, resultado e permissão negada vistos no aparelho. | Sem rede, erro, TalkBack, foco e 200%. |
| A1a.8 Prévias claro/escuro em 320, 412, 600 e 840 dp; pt-BR e inglês; 200%; TalkBack | NOT_RUN | Claro e escuro em pt-BR no emulador de 1080 px. | Demais larguras, inglês, 200% e TalkBack. |

**Aceite CPA1a:** PARTIAL. Início, rascunho, resultado, contexto, modos e biblioteca foram vistos no aparelho nos dois temas. O fluxo Início → projeto → skill → retorno não foi ensaiado de ponta a ponta.

## Achados desta rodada

- Rolagem aninhada no painel: removida. O painel tem um único rolamento, com altura máxima explícita. Não há rolagem vertical dentro de outra rolagem vertical no app (inventário: `DetailFrame`, `LibraryPage`, telas de Área e painel).
- Teste de loop do balão (20 abrir e recolher): falhou nas execuções 1, 4 e 5 por toque que não expandia a lente logo após recolher. Estabilizado com espera de prontidão após recolher. Nas execuções 6, 7 e 8 passou.
- Rotação durante melhoria: falhou na execução 6 por espera de um título transitório. Trocado por espera da invocação do melhorador. Passou nas execuções 7 e 8.

## Pendências e retomada

- Capturas de larguras 320, 412, 600 e 840 dp e fonte 200%.
- TalkBack e foco.
- Fluxo completo Início → projeto → skill → retorno.
- Pendente após A3 e A4: memória compartilhada (A1a.2).
