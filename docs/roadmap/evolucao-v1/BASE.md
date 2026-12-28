# Base técnica e pesquisa · 20/12/2026

[Índice das fases](../EVOLUCAO-V1.md) · [Fluxos](GALERIA.md) · [Decisões Android](../../questionario/2026-12-15-android.md) · [Decisões da V1](../../questionario/2026-12-10-prompt-lens.md)

> A `main` mudou depois desta inspeção e removeu módulos citados abaixo (enxame, skills, roteamento, memória e outros). O estado conferido em 22/12/2026 está no [E0](../../qa/evolucao-v1/E0.md#divergências-da-basemd).

## Ponto de partida

Inspeção do checkout `dd2f236`. A pasta Prompts contém dois textos de exemplo. O produto que reúne estes fluxos é o PromptLens. A raiz ainda descreve V2 como não iniciada e V3 como concluída. Há código Android e componentes Windows que precisam de prova de integração. Conservar os marcos anteriores e auditar alcance em E0.

| Área | Android · Kotlin e Compose | Windows · Rust e GPUI |
|---|---|---|
| Entrada | AppGraph monta dependências, LensApp navega, InicioScreen mantém atalhos desativados. EditorSession → PayloadBuilder → AgentImprover. | state/enhance.rs registra o pedido e despacha RunJob em engine.rs. Conferir também continuidade, refino e streaming. |
| Conversa | SessionStore mantém mapa em memória e StateFlow compartilhado entre Activity e balão. O histórico enviado é limitado a 24 mensagens e 100 mil caracteres. Não confundir janela do modelo com retenção. | AgentHubState usa AgentSessionStore em memória com ID derivado do projeto. storage/agent_history.rs já distingue SQLite opt-in e modo privado. O histórico de melhorias tem outra finalidade. |
| Skills | SkillStore, SkillRecord e AgentProfileStore podem catalogar versões e compatibilidade. Verificar a ligação à Biblioteca. | Conferir views/agent.rs e painel de ferramentas. Reproduzir o comportamento com os mesmos exemplos de entrada e saída. |
| Projetos | ProjectRepository e SAF cuidam das pastas. GitHubRepository já oferece device flow, seleção de repositório, árvore e leitura seletiva. O cofre usa Keystore. | state/project.rs, github_ops.rs e Credential Manager são pontos de integração. Sem prova de fluxo Drive ponta a ponta nas duas plataformas. |
| Enxame | SwarmScheduler possui validação, reserva, pausa, cancelamento e proteção de efeitos. SwarmIntegrator e painel precisam estar ligados às ações reais. | swarm.rs possui plano, dependências e registro de efeitos. O botão de pausa em views/agent.rs não comprova execução de agentes. |

Os projetos compartilham conceitos, materiais visuais e contratos desejados. Não foi identificada uma biblioteca de execução única entre Kotlin e Rust. Preferir exemplos de contrato versionados e testes de conformidade. Paridade não implica sincronização de conversas entre dispositivos.

## Skills e questionário

Os questionários em docs/questionario são decisões do produto. A skill local questionario descreve a entrevista usada no planejamento. Não foi localizada uma tela executável equivalente nos caminhos inspecionados. Em E0 conferir outros nomes e rotas. Em E2 aproveitar o mecanismo encontrado ou codificar a mesma dinâmica sem depender da instalação de skills no computador.

| Referência verificada | Aplicação proposta |
|---|---|
| [obra/superpowers](https://github.com/obra/superpowers) e [brainstorming](https://github.com/obra/superpowers/blob/main/skills/brainstorming/SKILL.md) | Investigar contexto, comparar alternativas, validar a escolha antes de planejar e dividir em entregas testáveis. |
| [mattpocock/skills](https://github.com/mattpocock/skills) | Grill Me para investigar dependências entre decisões e lacunas. Reaproveitar a ideia de cortes verticais e escrita para agentes. |
| [sickn33/agentic-awesome-skills](https://github.com/sickn33/agentic-awesome-skills) | O [endereço informado](https://github.com/sickn33/agentic-awesome-skillsalem) não foi acessível. O [nome anterior](https://github.com/sickn33/antigravity-awesome-skills) redirecionou para este catálogo. Usar como curadoria para planejamento e revisão de prompts. |
| [anthropics/skills](https://github.com/anthropics/skills) | Referência para metadados, instrução sob demanda e compatibilidade. Não empacotar ferramentas ou documentos de terceiros em lote. |

As três primeiras raízes consultadas indicam MIT. Verificar origem e licença por arquivo e revisão antes de copiar, especialmente em agregadores. As licenças da coleção Anthropic variam. A proposta usa roteiros próprios. Em eventual redistribuição registrar SHA, licença, avisos e atribuição. Excluir materiais sem autorização clara.

**Exemplo de continuidade** — “Preciso reduzir o tempo de atendimento.” Brainstorm compara triagem, respostas prontas e busca. A pessoa escolhe triagem. Grill Me pergunta como tratar urgências. Questionário registra a decisão, deixa o prazo aberto e pausa. Na volta, Planejar gera uma fatia de piloto. Revisar prompt mantém a restrição de atendimento humano. A versão salva inclui as decisões e não supõe prazo.

## Claude e autorização

Na análise original do Android, o antigo caminho de `ClaudeAdapter.kt` (ausente no checkout atual, ver [evidências de E5](../../qa/evolucao-v1/E5.md)) indicava que o adaptador devolvia CLAUDE_MODELS com Sonnet, Opus e Haiku 4.5 e Sonnet 4 datado. Esse método não consulta o catálogo da conta. No Windows, [models.rs](../../../crates/promptlens-app/src/views/models.rs) sugere Opus, Sonnet e Haiku 5.5 para Claude Code e IDs próprios para outros perfis. [providers.rs](../../../crates/promptlens-core/src/providers.rs) já trata catálogos HTTP. A sugestão da CLI não comprova oferta nem acesso.

A [documentação da Anthropic](https://platform.claude.com/docs/en/about-claude/models/overview) menciona **Opus 5.5 e Sonnet 5.5**. Haiku 5.5 não foi confirmado nesta consulta. A [API de modelos](https://platform.claude.com/docs/en/api/models/list) é a referência para credenciais compatíveis. Não houve consulta autenticada à conta do app. A disponibilidade efetiva permanece **NOT_RUN**. Registrar separadamente oferta documentada, retorno do catálogo, execução e data. Não inferir acesso de uma assinatura a partir da API de outra conta.

- [Google Android](https://developers.google.com/identity/authorization/android), [escopos Drive](https://developers.google.com/workspace/drive/api/guides/api-specific-auth) e [aplicativos instalados](https://developers.google.com/identity/protocols/oauth2/native-app) orientam autorização incremental e clientes separados. Validar o seletor compatível com o escopo mínimo. Conta conectada e seleção manual de URI são estados distintos.
- [GitHub OAuth](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps) orienta device flow. Confirmar registro e habilitação pelo proprietário, limites de consulta e permissões concedidas. Não incluir segredos de cliente no binário.

## Referências do enxame

[Google Antigravity Swarm](https://antigravity.google/docs/swarm/) e [orquestradores](https://antigravity.google/docs/subagents/) distinguem trabalho amplo, problema difícil e colaboração de longa duração. Adaptar o quadro compartilhado ao Paralelo, a sequência propor → desafiar → corrigir → verificar ao Boost e a entrevista com papéis e auditoria por marco ao Teamwork. Debate é uma extensão proposta. [CrewAI](https://github.com/crewAIInc/crewAI) inspira a separação de papel e tarefa. [LangGraph](https://github.com/langchain-ai/langgraph) orienta a representação por estados e retomada. Usar esses padrões nos agendadores existentes, sem incorporar os runtimes externos.

**Exemplo de falha** — duas fatias A e B independentes alimentam C. A termina, B perde autorização. Marcar C bloqueada e liberar a reserva de B. Após reconexão validar conta, SHA e versão do plano. Repetir apenas B se A continuar válida. Se o documento de A mudou, invalidar A e seu parecer antes de consolidar.

## Verificações planejadas

Comandos para a implementação futura. Nenhum resultado anterior valida estas fases.

~~~powershell
# Na pasta android
.\gradlew.bat :core:test :codex:test :app:testDebugUnitTest :app:assembleDebug
# Só com aparelho de teste autorizado e perfil descartável
.\gradlew.bat :app:connectedDebugAndroidTest
# Na raiz, com toolchain Windows MSVC
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
~~~

| Critério | Prova mínima futura |
|---|---|
| Histórico e privacidade | E1, E7, E8 · matar e reiniciar com fixture conhecida e verificar isolamento |
| Skills e questionário | E2, E8 · iniciar em cada superfície, editar decisão, pausar e exportar |
| Drive e GitHub | E3, E4, E8 · consentimento, revisão, revogação e troca de contas reais de teste |
| Claude | E5, E6, E8 · catálogo e ID efetivamente usado por função e conta |
| Modos e revisão | E6, E8 · sequência de eventos, artefatos, cancelamento e consumo |
| Compatibilidade | E0, E7, E9 · repetir jornada da V1 e comparar com a linha de base |

Para cada prova registrar build, sistema, entrada sintética, evento esperado, evento observado, saída relevante e evidência sanitizada. Simulações, integrações reais e aceite humano ficam em colunas separadas.
