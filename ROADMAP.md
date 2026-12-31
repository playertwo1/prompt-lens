# Roadmap — PromptLens

## Próxima trilha · Composição de prompts, skills e enxames

**Em andamento em [C3 — Catálogo e ativação](docs/roadmap/composicao/C3-CATALOGO.md)** · C0 ([CPC0](docs/qa/composicao/C0/CPC0.md)), C1 ([CPC1](docs/qa/composicao/C1/CPC1.md)) e C2 ([CPC2](docs/qa/composicao/C2/CPC2.md)) concluídas em prova local · Próximo aceite **CPC3** · [Índice C0–C5](docs/roadmap/COMPOSICAO.md) · [Investigação e fontes](docs/roadmap/composicao/EVIDENCIAS.md)

| Ordem | Entrega | Condição para avançar |
|---|---|---|
| 1 · [C0](docs/roadmap/composicao/C0-BASE.md) | Congelar os casos de Windows e Android e registrar divergências | CPC0 com evidência por fluxo |
| 2 · [C1](docs/roadmap/composicao/C1-SELECAO.md) e [C2](docs/roadmap/composicao/C2-COMANDOS.md) em paralelo | Validar a seleção de skills e preservar comandos, escopo e argumentos | CPC1 e CPC2 independentes |
| 3 · [C3](docs/roadmap/composicao/C3-CATALOGO.md) | Avaliar quando ativar, combinar ou dispensar skills | CPC3 com comparação contra a base |
| 4 · [C4](docs/roadmap/composicao/C4-CONTRATOS.md) | Vincular métodos e entregas aos papéis no mesmo prompt | CPC4 com prévia validada |
| 5 · [C5](docs/roadmap/composicao/C5-COLABORACAO.md) | Comparar acordo de interface e reconciliação por versão | CPC5 com decisão de adotar ou descartar por perfil |

A nova trilha reaproveita R1–R13 e S17–S32. Não altera o aceite das entregas anteriores. O [prompt de execução E0–E9](#prompt-para-o-claude) permanece exclusivo daquela evolução.

## Histórico e frentes de validação

| Etapa | Objetivo | Estado | Índice |
|---|---|---|---|
| V1 Standalone | Transformar `playertwo1/orca-enhance-prompt` no app nativo Rust/GPUI Windows-first (modo híbrido, contexto 5 níveis, CLIs/LLM fallback, entrega universal + Quick Prompts) | Concluída 11/12 (P0–P5) | [V1-STANDALONE.md](docs/roadmap/V1-STANDALONE.md) |
| V2 Android | Interface híbrida adaptativa com acesso pelo balão flutuante personalizável, menu de seleção, compartilhamento e teclado opcional, preservando ícone e design. Assistente contextual com capturas, OCR, documentos e memória local por projeto e retenção configurável. Interação por texto, sem voz. Skills e agentes personalizados, individuais ou em enxame, com autonomia por sessão, central multicontas, roteamento avançado, OAuth, projetos, centrais do GitHub e MCP e tarefas locais isoladas, sem PC. | Publicada na v0.3.6 · evolução em E0–E9 | [Plano e prompt](docs/roadmap/EXECUCAO-ANDROID.md) · [V2-ANDROID.md](docs/roadmap/V2-ANDROID.md) · [Guia visual](docs/design/android/README.md) |
| V3 — Windows Agente Completo | Portar as capacidades de agente da V2 ao Rust/GPUI preservando V1 e S5 | Concluída (W1–W8) | [W1–W8](docs/roadmap/V3-WINDOWS.md) |
| Evolução da V1 · E0–E9 | Conversas, skills, Drive, GitHub, Claude e enxame. Android antes do Windows. | E0–E2 PASS · E3–E9 com aceite real bloqueado · [Progresso](docs/qa/evolucao-v1/PROGRESSO.md) | [Fases e checkpoints](docs/roadmap/EVOLUCAO-V1.md) · [Telas de referência](docs/roadmap/evolucao-v1/GALERIA.md) · [Prompt para o Claude](#prompt-para-o-claude) |
| Refinamento · R1–R13 | Medir, recomendar o modo, detalhar o contrato dos workers, verificar com evidência e conferir a fidelidade dos prompts. | Concluído em 25/12/2026; ajustes de 27/12/2026 medidos | [Fatias, comparação e fontes](docs/roadmap/REFINAMENTO-PROMPTS.md) |
| Especificações · S0–S5 | Regras, cenários, provas e funcionalidade ativa | Concluída | [Índice S0–S5](#desenvolvimento-orientado-a-especificações) |
| Spec Kit · S6–S18 | Editor, entrevistas, diagnóstico e rotinas | S6–S7 concluídas · S8–S18 revalidadas em `78b1568` (0 falhas automatizadas; `.4` aberta apenas para `NOT_RUN` de aparelho/TalkBack/Narrador/aceite humano e piloto S18) | [Índice e evidências](docs/roadmap/SPEC-KIT.md) |
| Contexto e qualidade · S19–S32 | Revisão, medição, retomada, QA e aprendizagem | Ondas 1 a 5 concluídas em prova sintética (variante por projeto S23 bloqueada; execução real e aceite humano NOT_RUN) | [Índice por onda](docs/roadmap/CONTEXTO.md) · [Preparação](docs/roadmap/contexto/BASE.md) |

**Pendências das trilhas anteriores** — Para a evolução, consultar o [aceite E3](docs/qa/evolucao-v1/E3.md). Na trilha S, fechar as verificações .4 pendentes conforme as dependências. Na trilha S19–S32, a [linha de base S32.1](docs/qa/contexto/linha-de-base/S32.1.md) está capturada e todas as cinco ondas (S19–S32) estão concluídas em prova sintética e auditadas, restando apenas execução real/aceite humano (`NOT_RUN`) e o piloto de variante por projeto de S23. O prompt do Claude abaixo continua restrito a E0–E9.

## Desenvolvimento orientado a especificações

Trilha transversal S, independente da numeração P e A. [Referência estudada](https://github.com/github/spec-kit/tree/ef49c03881f773da55019f50bc41156a6334ec43). Usar os documentos atuais como fonte de verdade. Nenhuma instalação do Spec Kit é necessária.

| Fatia | Resultado | Aceite | Estado |
|---|---|---|---|
| [S0](#s0) | Conferir o ponto de retomada | CPS0 | Concluída |
| [S1](#s1) | Aplicar as regras às decisões técnicas | CPS1 | Concluída |
| [S2](#s2) | Especificar cenários verificáveis | CPS2 | Concluída |
| [S3](#s3) | Vincular requisitos, tarefas e provas | CPS3 | Concluída |
| [S4](#s4) | Detectar inconsistências antes de executar | CPS4 | Concluída |
| [S5](#s5) | Reconhecer a funcionalidade ativa no núcleo Rust | CPS5 | Concluída |

Executar S0 → S1 → S2 → S3 → S4 → S5 antes de retomar os marcos Android. S5 depende apenas de S2 e do core da V1. Nenhuma S exige aparelho ou conta. Usar o modelo de [evidência](docs/roadmap/EXECUCAO-ANDROID.md#verificação-e-retomada) em `docs/qa/spec-kit/<ID>.md`, vinculando cada prova ao item. Para os pilotos usar cópias sintéticas, sem mudar aceites históricos. Aplicar o método às fatias abertas conforme forem iniciadas.

### S0

**Pré-requisito** — Checkout atual. Objetivo de distinguir trabalho existente de aceite comprovado.

#### Trabalho em ordem

- [ ] **S0.1** Criar verificador local somente leitura em `scripts/verificar_roadmap.py`. Partir deste índice, cruzar IDs de V1 e V2 com arquivos, marcos, CP e registros de QA. Tratar arquivo local não versionado separadamente de arquivo ausente.
- [ ] **S0.2** Emitir por ID a origem do estado e divergências com arquivo e linha. Não inferir PASS da existência de relatório. Distinguir falta de prova de tarefa futura e conclusão sem prova. Expor saída legível e JSON.

#### Aceite CPS0

Rodar `python scripts/verificar_roadmap.py` no checkout e registrar o inventário sem alterações nos arquivos lidos. Em cópias mínimas, índice coerente retorna 0, link quebrado ou conclusão sem suporte retorna 1 e identifica o ID. Repetir com o mesmo conteúdo produz a mesma saída.

### S1

**Pré-requisito** — S0. Objetivo de detectar decisões incompatíveis antes de implementar.

#### Trabalho em ordem

- [ ] **S1.1** Acrescentar ao guia de execução uma tabela curta de princípio, fonte, aplicabilidade, evidência e resultado. Referenciar AGENTS.md, decisões D3/D7/D9 e limites de dados da V2 sem copiar políticas para outra constituição.
- [ ] **S1.2** Aplicar a tabela antes e depois do desenho técnico de A8c. Registrar isolamento, alternativas rejeitadas e impacto de mudança de revisão. Conflito com regra obrigatória bloqueia a ação afetada.

#### Aceite CPS1

Demonstrar no piloto que uma ferramenta tipada em cópia isolada pode seguir para teste e que uma alteração posterior para shell irrestrito é barrada com fonte e motivo. Não conceder CPA8c por análise documental.

### S2

**Pré-requisito** — S1. Objetivo de separar a necessidade do usuário da solução técnica.

#### Trabalho em ordem

- [ ] **S2.1** Incluir no guia um modelo curto com história priorizada, fora de escopo, requisito estável por fatia, cenário dado/quando/então, teste independente e resultado mensurável. Reservar caminhos e tecnologia para o plano.
- [ ] **S2.2** Aplicar a A3a em exemplo sintético de recorte e revogação. Registrar dúvidas por impacto, hipótese reversível ou decisão com fonte. Revisar clareza, limites e falhas antes de escrever tarefas. Nunca presumir consentimento.

#### Aceite CPS2

Mostrar duas histórias verificáveis isoladamente, uma de sucesso e uma de recusa. A revisão deve detectar “capturar rapidamente” sem medida e ausência de regra para revogação. Corrigir o exemplo e mostrar o antes e depois sem marcar teste de aparelho.

### S3

**Pré-requisito** — S2. Objetivo de permitir retomada por requisito sem outra fila de tarefas.

#### Trabalho em ordem

- [ ] **S3.1** Estender o modelo de evidência com uma tabela Markdown de requisito, ID de tarefa existente, dependências explícitas, caminhos de escrita, CP, cenário e referência da prova por revisão. Definir como representar tarefa compartilhada, pendência e caminho ainda desconhecido.
- [ ] **S3.2** Mapear os cenários de S2 aos itens reais de A3a. Identificar trabalho paralelo apenas com dependências satisfeitas e escritas disjuntas. Após mudança de revisão sinalizar provas afetadas para revalidação, preservando o histórico.

#### Aceite CPS3

Percorrer cada cenário até a prova e voltar ao requisito. Demonstrar duas tarefas independentes e uma serializada por arquivo comum. Ao mudar a revisão de uma entrada, a prova anterior continua consultável e deixa de comprovar a nova versão.

### S4

**Pré-requisito** — S3. Objetivo de verificar a cobertura do plano sem editar documentos automaticamente.

#### Trabalho em ordem

- [ ] **S4.1** Adicionar ao verificador de S0 um modo `--matriz <arquivo>` para a tabela de S3. Detectar requisito sem tarefa, tarefa inexistente, ciclo, paralelismo incompatível e PASS sem prova da revisão. Limitar a análise automática a campos explícitos.
- [ ] **S4.2** Criar testes em `scripts/tests/test_verificar_roadmap.py` com um caso válido e uma mutação por falha. Documentar revisão humana de contradições de significado e manter documentos antigos sem matriz fora dessa exigência.

#### Aceite CPS4

`python -m unittest discover -s scripts/tests -p test_verificar_roadmap.py` passa. Cada mutação retorna 1 com ID, linha e causa. Matriz válida retorna 0. Comparar conteúdo antes e depois e confirmar ausência de escrita nas entradas.

### S5

**Pré-requisito** — P1 e S2. Objetivo de selecionar a especificação certa mesmo em branch genérica.

#### Trabalho em ordem

- [ ] **S5.1** Em `crates/promptlens-core/src/context/ecosystem.rs` e chamadores, reconhecer `feature_directory` de `.specify/feature.json` para um diretório relativo `specs/<slug>` do projeto. Preferir a seleção válida à inferência pela branch, sem mesclar funcionalidades. Ausência mantém o comportamento atual, inclusive OpenSpec.
- [ ] **S5.2** Restringir a arquivos conhecidos dentro da raiz autorizada. Rejeitar travessia, caminho absoluto, escape por link e JSON inválido sem selecionar outra funcionalidade silenciosamente. Reutilizar limites, máscara e deduplicação. Não gravar o apontador nem executar conteúdo.
- [ ] **S5.3** Adicionar casos sintéticos em `crates/promptlens-core/src/context/tests.rs` para main, conflito com branch, ausência, entrada inválida, segredo e limite de arquivos. Verificar o contexto final entregue ao construtor de prompt.

#### Aceite CPS5

Em main com duas funcionalidades, apenas a selecionada contribui com spec, plano e tarefas no coletor de especificações. Nos casos de escape nenhum conteúdo externo chega ao prompt. Demonstrar regressão antes e sucesso depois com `cargo test --locked -p promptlens-core` e rodar o avaliador offline. Registrar limitações de plataforma dos testes de links.

## Prompt para o Claude

Copie o bloco completo para executar as fases E0 a E9 da [evolução da V1](docs/roadmap/EVOLUCAO-V1.md).

```text
# MISSÃO — PROMPTLENS | EVOLUÇÃO COMPLETA DA V1

Execute integralmente o roadmap de evolução da V1 do PromptLens, da fase E0 até a E9, sem parar entre as fases e sem solicitar confirmação para continuar após cada etapa.

Você é responsável pela implementação, integração, testes, revisão, correção de regressões, documentação e validação final.

A tarefa é implementar o roadmap inteiro. Não encerre o trabalho após elaborar um plano, concluir uma fase isolada ou apresentar um relatório parcial.

# 1. LOCALIZAÇÃO DO PROJETO

Repositório:
C:\Users\notefael\projetos\prompt-lens

Repositório remoto:
https://github.com/playertwo1/prompt-lens

Documentos principais:

- AGENTS.md
- ROADMAP.md
- DESIGN.md
- docs/roadmap/EVOLUCAO-V1.md
- docs/roadmap/evolucao-v1/BASE.md
- docs/roadmap/evolucao-v1/GALERIA.md
- docs/roadmap/evolucao-v1/TELAS.html

Questionários e decisões existentes:

- docs/questionario/2026-12-10-prompt-lens.md
- docs/questionario/2026-12-15-android.md

Referências visuais:

- docs/roadmap/evolucao-v1/telas/escuro/
- docs/roadmap/evolucao-v1/telas/claro/
- docs/design/android/
- docs/design/stitch/stitch_promptlens_desktop_ui_kit/

Leia inicialmente o AGENTS.md, o índice do roadmap, o BASE.md e as decisões relevantes.

Depois, carregue o documento da fase em execução e suas dependências necessárias.

Evite desperdiçar contexto relendo documentos inteiros que já foram assimilados.

# 2. ORDEM OBRIGATÓRIA DE EXECUÇÃO

Execute todas as fases na seguinte sequência:

E0 → E1 → E2 → E3 → E4 → E5 → E6 → E7 → E8 → E9

Documentos:

E0 — Diagnóstico e contratos
docs/roadmap/evolucao-v1/E0-BASELINE.md

E1 — Persistência das conversas
docs/roadmap/evolucao-v1/E1-SESSOES.md

E2 — Skills e entrevistas
docs/roadmap/evolucao-v1/E2-SKILLS.md

E3 — Google Drive
docs/roadmap/evolucao-v1/E3-DRIVE.md

E4 — GitHub
docs/roadmap/evolucao-v1/E4-GITHUB.md

E5 — Atualização dos modelos Claude
docs/roadmap/evolucao-v1/E5-MODELOS.md

E6 — Evolução do enxame
docs/roadmap/evolucao-v1/E6-ENXAME.md

E7 — Aceite integrado Android
docs/roadmap/evolucao-v1/E7-ACEITE-ANDROID.md

E8 — Paridade Windows
docs/roadmap/evolucao-v1/E8-WINDOWS.md

E9 — Regressão, auditoria e aceite final
docs/roadmap/evolucao-v1/E9-PARIDADE.md

São 10 fases e 52 fatias de implementação.

Leia todas as fatias da fase atual e execute cada uma delas até atender aos seus critérios de aceite.

Os checkpoints CPE0 até CPE9 são gates técnicos de qualidade. Não são pedidos de autorização para continuar.

Quando um checkpoint for aprovado, avance automaticamente para a próxima fase.

Não pergunte:

- Posso continuar?
- Deseja que eu execute a próxima fase?
- Devo prosseguir com a implementação?
- Quer que eu faça os testes?
- Posso corrigir os problemas encontrados?

Essas atividades já estão autorizadas dentro do escopo desta missão.

A implementação Windows somente pode começar após a aprovação técnica do CPE7, conforme estabelecido no roadmap.

# 3. PRINCÍPIOS OBRIGATÓRIOS

- Priorize Android.
- Preserve as funcionalidades existentes da V1.
- Preserve os dados dos usuários.
- Respeite a arquitetura existente.
- Aproveite componentes, serviços, adaptadores e mecanismos de armazenamento existentes.
- Evite criar sistemas paralelos para funcionalidades que o projeto já possui.
- Preserve o funcionamento independente do Android, sem exigir um computador conectado.
- Respeite as diferenças entre Kotlin/Compose e Rust/GPUI.
- Mantenha equivalência funcional entre as plataformas.
- Não introduza dependências desnecessárias.
- Não faça refatorações amplas sem relação com o roadmap.
- Registre problemas adjacentes sem ampliar indevidamente o escopo.
- Não remova funcionalidades anteriores para facilitar a implementação.
- Não utilize mocks, dados fictícios ou respostas simuladas como substitutos de funcionalidades reais em produção.
- Não declare uma integração funcional apenas porque sua interface foi criada.
- Não declare um teste aprovado se ele não foi executado.

As referências visuais contêm dados ilustrativos. Não copie indiscriminadamente modelos, contas, cotas, nomes ou resultados fictícios para o código de produção.

# 4. MÉTODO DE EXECUÇÃO POR FASE

Para cada fase, execute o seguinte ciclo automaticamente:

1. Leia o documento da fase.
2. Identifique pré-requisitos e critérios de aceite.
3. Inspecione o código existente e seus consumidores.
4. Identifique componentes reutilizáveis.
5. Confirme as limitações técnicas e as APIs oficiais.
6. Defina a implementação mínima que satisfaça integralmente os requisitos.
7. Implemente cada fatia.
8. Crie ou atualize os testes necessários.
9. Execute testes focados.
10. Execute testes de integração aplicáveis.
11. Execute verificações de regressão.
12. Compare a interface implementada com as referências visuais.
13. Faça revisão técnica das alterações.
14. Corrija os problemas encontrados.
15. Execute novamente as verificações afetadas.
16. Registre as evidências.
17. Atualize o checklist e o estado do roadmap.
18. Faça o commit da fase.
19. Faça push da branch de trabalho.
20. Inicie imediatamente a fase seguinte.

Não interrompa o desenvolvimento para apresentar relatórios extensos entre as fases.

Envie apenas atualizações curtas de progresso, indicando a fase, as entregas concluídas e os bloqueios relevantes.

# 5. SKILLS E ESPECIALISTAS

Respeite o AGENTS.md e as skills disponíveis no ambiente.

Utilize a especialidade adequada para cada tarefa, evitando executar múltiplos frameworks equivalentes sem necessidade.

Quando disponíveis, priorize:

- android-premium-craft para interface Android.
- mobile-app-testing para validação mobile.
- agent-device e os mecanismos de dispositivo do T3 para interação com o aparelho.
- ARTEMIS para exploração e investigação de fluxos mobile, conforme as regras do projeto.
- mattpocock-skills:diagnosing-bugs para diagnósticos não triviais.
- mattpocock-skills:tdd quando aplicável.
- ponytail-review para revisão geral das alterações.
- impeccable para os aspectos de design compatíveis.
- post-commit-sync-prune para os procedimentos pós-commit definidos pelo projeto.

Se alguma skill não estiver disponível, utilize uma abordagem equivalente compatível com o ambiente e registre a limitação.

Não instale ferramentas ou plugins externos desnecessariamente.

# 6. DESIGN E REFERÊNCIAS VISUAIS

As referências visuais fazem parte dos requisitos de implementação.

Existem 60 imagens PNG de referência:

- 20 telas Android em tema escuro.
- 20 telas Android em tema claro.
- 10 telas Windows em tema escuro.
- 10 telas Windows em tema claro.

Android:

A00 — Editor com Brainstorm
A01 — Histórico de conversas
A02 — Retomada após interrupção
A03 — Catálogo de skills
A04 — Questionário
A05 — Grill Me
A06 — Brainstorm
A07 — Revisão do prompt
A08 — Fontes do projeto
A09 — Seleção no Google Drive
A10 — Prévia de contexto
A11 — Repositórios GitHub
A12 — Arquivos por revisão
A13 — Catálogo Claude
A14 — Escolha do modo de enxame
A15 — Paralelo
A16 — Boost
A17 — Teamwork
A18 — Debate
A19 — Resultado revisado

Windows:

W00 — Editor com Brainstorm
W01 — Histórico e retomada
W02 — Questionário
W03 — Brainstorm
W04 — Google Drive
W05 — GitHub
W06 — Modelos Claude
W07 — Planejamento do enxame
W08 — Teamwork
W09 — Resultado revisado

Antes de implementar cada interface, abra e examine as imagens correspondentes.

Preserve:

- Identidade visual do PromptLens.
- Ícone original.
- Paleta de cores.
- Tipografia.
- Hierarquia de informações.
- Componentes existentes.
- Navegação.
- Espaçamentos.
- Superfícies e bordas.
- Comportamento dos temas claro e escuro.
- Acessibilidade.
- Responsividade.
- Uso do teclado e gerenciamento de foco.
- Comportamento do balão flutuante.
- Experiência nativa de cada plataforma.

Evite redesenhar o aplicativo inteiro.

Para cada fatia que envolva interface, execute as seguintes rodadas de refinamento:

1. critique — identificar problemas de experiência e clareza.
2. layout — corrigir composição, alinhamento e responsividade.
3. typeset — revisar tipografia, legibilidade e hierarquia.
4. animate — implementar transições funcionais e feedback visual.
5. polish — revisar acabamento, estados e consistência.

Valide também os estados:

- Vazio.
- Carregando.
- Sucesso.
- Erro.
- Offline.
- Conta desconectada.
- Permissão revogada.
- Conteúdo extenso.
- Fonte ampliada.
- Execução interrompida.
- Retomada.
- Cancelamento.

Compare screenshots reais da implementação com as referências.

Não considere a existência de uma imagem de referência como evidência de que a interface foi implementada.

# 7. REQUISITOS ESPECÍFICOS POR ÁREA

## 7.1. Persistência das conversas

Implemente conversas duráveis e recuperáveis.

O usuário deve conseguir:

- Iniciar uma conversa.
- Fechar o aplicativo.
- Reabrir o aplicativo.
- Encontrar a conversa anterior.
- Continuar o diálogo com o contexto necessário.
- Manter várias conversas por projeto.
- Utilizar skills ao longo de várias sessões.
- Construir progressivamente uma ideia, um prompt ou um plano.

Preserve decisões, perguntas, respostas, agentes, contas, modelos, referências de fontes e estado da sessão conforme o roadmap.

Trate encerramento inesperado, falhas durante streaming, dados incompletos, migrações e indisponibilidade de modelos.

Nunca reenvie automaticamente uma solicitação cujo resultado seja desconhecido.

Mantenha o modo privado sem persistência.

Não persista tokens, credenciais, permissões temporárias ou conteúdos sensíveis desnecessários.

## 7.2. Skills

Consulte e valide as referências:

https://github.com/obra/superpowers
https://github.com/mattpocock/skills
https://github.com/sickn33/agentic-awesome-skills
https://github.com/anthropics/skills

Implemente inicialmente:

- Nosso Questionário.
- Grill Me.
- Brainstorm.
- Planejar.
- Revisar prompt.

Integre as skills ao editor, biblioteca, conversa, perfis de agentes e demais superfícies previstas.

O Questionário deve:

- Pesquisar o contexto previamente autorizado.
- Fazer uma pergunta por vez.
- Apresentar recomendação quando pertinente.
- Permitir resposta livre.
- Registrar decisões antes de avançar.
- Permitir revisar decisões anteriores.
- Manter pendências explícitas.
- Permitir pausar e continuar em outra sessão.
- Gerar documentação e prompts com as decisões consolidadas.

Grill Me deve identificar lacunas, ambiguidades, riscos, contradições e pressupostos frágeis.

Brainstorm deve explorar alternativas, comparar vantagens e desvantagens e permitir que o usuário escolha ou combine caminhos.

As skills precisam produzir comportamentos efetivos dentro do aplicativo.

Evite transformar a implementação em uma simples coleção de arquivos Markdown ou botões que apenas adicionam texto genérico ao prompt.

Respeite as licenças e registre as origens dos materiais reutilizados.

## 7.3. Google Drive

Implemente conexão real utilizando os mecanismos oficiais de autorização.

Permita:

- Conectar conta.
- Selecionar documentos autorizados.
- Vincular documentos aos projetos.
- Consultar arquivos e revisões.
- Selecionar trechos.
- Revisar o contexto.
- Utilizar conteúdos em prompts, conversas e enxames.
- Atualizar vínculos.
- Desvincular fontes.
- Reconectar contas.

Preserve privilégios mínimos, isolamento entre projetos e armazenamento seguro.

Trate alterações externas, revogação, expiração, limites de API e indisponibilidade de conexão.

Uma importação manual pelo seletor de arquivos não substitui a integração de conta Google solicitada.

## 7.4. GitHub

Aproveite as implementações existentes antes de criar novos clientes.

Implemente o fluxo completo de:

- Autorização oficial.
- Conexão de conta.
- Seleção de repositórios.
- Seleção de branches.
- Identificação de commits e SHA.
- Navegação de arquivos.
- Seleção de arquivos relevantes.
- Vinculação aos projetos.
- Prévia de contexto.
- Atualização de revisão.
- Recuperação de falhas.
- Desconexão.

Preserve os mecanismos existentes de revisão, aprovação e publicação.

A leitura de um repositório não autoriza alterações remotas.

Não crie commits, branches, PRs ou releases em repositórios vinculados como parte dos testes de integração.

Essa restrição não impede os commits e pushes da própria implementação na branch de trabalho do PromptLens.

## 7.5. Modelos Claude

Investigue a implementação real antes de modificar as listas.

Consulte novamente a documentação oficial atualizada da Anthropic e dos provedores utilizados.

Verifique especificamente a situação dos modelos Claude 5.5 e das versões posteriores disponíveis no momento da execução.

Diferencie:

- Modelo anunciado.
- Modelo documentado.
- Modelo listado pelo provedor.
- Modelo autorizado para a conta.
- Modelo compatível com a operação.
- Modelo efetivamente utilizado em uma inferência.

Remova a dependência de listas fixas desatualizadas quando existir descoberta oficial compatível.

Implemente catálogo dinâmico, cache separado por conta e provedor, atualização manual, tratamento de erros e recuperação de modelos removidos.

Aplique a mesma resolução de modelos em:

- Melhorar prompt.
- Conversas.
- Skills.
- Questionários.
- Revisões.
- Enxames.
- Executores.
- Revisores.
- Integradores.

Não invente IDs de modelos.

Não faça substituição silenciosa de modelo.

Não apresente modelos como disponíveis sem a confirmação apropriada do provedor.

Não contorne restrições de autenticação, assinatura ou acesso.

## 7.6. Enxame de agentes

Consulte novamente:

https://antigravity.google/docs/swarm/
https://antigravity.google/docs/subagents/
https://github.com/crewAIInc/crewAI
https://github.com/langchain-ai/langgraph

Aproveite o agendador e os componentes existentes.

Implemente quatro modos funcionais e distintos.

### Paralelo

- Divisão de tarefas independentes.
- Execução concorrente real.
- Limite de concorrência.
- Distribuição por disponibilidade e cota.
- Compartilhamento de resultados.
- Integração determinística.
- Verificação de cobertura.

### Boost

- Geração de solução inicial.
- Identificação de problemas e contraexemplos.
- Correção da proposta.
- Nova verificação.
- Iterações limitadas por orçamento.
- Detecção de ausência de progresso.
- Consolidação das objeções restantes.

### Teamwork

- Entrevista inicial de escopo.
- Divisão de responsabilidades.
- Definição de marcos.
- Executor independente.
- Revisor independente.
- Passagem de artefatos versionados.
- Devolução de correções.
- Nova revisão.
- Aprovação por marco.
- Consolidação final.

Deve ser possível escolher um agente para executar uma tarefa e outro agente para revisar o resultado.

Quando ambos forem compatíveis e autorizados, permitir utilizar contas, modelos ou provedores diferentes para cada papel.

### Debate

- Geração independente de alternativas.
- Argumentação.
- Contrapontos.
- Avaliação das evidências.
- Arbitragem.
- Registro de divergências.
- Consolidação da decisão.
- Retorno de perguntas ao usuário quando necessário.

### Recursos comuns

Implementar:

- Seleção de modalidade.
- Plano editável antes da execução.
- Seleção de agentes e modelos.
- Papéis especializados.
- Dependências entre tarefas.
- Comunicação entre agentes.
- Passagem de resultados.
- Controle de cotas.
- Orçamento.
- Progresso individual.
- Painel de execução.
- Pausa.
- Cancelamento.
- Tratamento de falhas.
- Retomada.
- Auditoria.
- Histórico.
- Consolidação.
- Prevenção de efeitos duplicados.
- Aprovação de operações sensíveis.

Os modos devem alterar a orquestração real.

Não implemente quatro opções visuais que executem internamente o mesmo fluxo.

# 8. TESTES E VALIDAÇÃO

Utilize as ferramentas e os testes disponíveis no projeto.

Crie testes adicionais para todos os comportamentos novos relevantes.

Para correções de bugs, sempre que possível, demonstre:

- Teste falhando antes da correção.
- Correção implementada.
- Mesmo teste aprovado após a correção.

Utilize dados sintéticos, provedores simulados e perfis descartáveis para testes automatizados.

Separe testes simulados de integrações reais.

## Android

Execute os comandos aplicáveis a partir de android:

.\gradlew.bat :core:test :codex:test :app:testDebugUnitTest
.\gradlew.bat :app:assembleDebug
.\gradlew.bat :app:connectedDebugAndroidTest

Execute também lint e demais verificações configuradas pelo projeto, quando disponíveis.

Antes de testes mobile:

- Consulte as skills de teste pertinentes.
- Verifique os dispositivos disponíveis.
- Respeite as regras do T3 Device Panel.
- Utilize ARTEMIS conforme as instruções do projeto.
- Explore os fluxos antes de escrever testes de interface.
- Garanta isolamento dos dados.
- Não desinstale a versão utilizada pelo usuário.
- Não limpe os dados existentes.
- Não substitua uma instalação de produção por uma build incompatível.
- Utilize perfil ou aplicação debug isolada quando apropriado.

Teste a persistência encerrando efetivamente o processo e reabrindo o aplicativo.

Apenas navegar para outra tela não comprova persistência.

## Windows

Execute as verificações aplicáveis:

cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked

Respeite o toolchain fixado pelo repositório.

Respeite CARGO_TARGET_DIR e as regras de armazenamento compartilhado de builds.

Valide o funcionamento da interface GPUI, das janelas, do painel flutuante, dos atalhos e do armazenamento.

Não confunda minimizar para a bandeja com encerrar o processo.

## Cenários obrigatórios de ponta a ponta

1. Criar conversa, fechar aplicativo, reabrir e continuar.
2. Iniciar Questionário, responder, interromper e retomar.
3. Utilizar Brainstorm, escolher alternativa e aprofundar com Grill Me.
4. Gerar plano e salvar como prompt.
5. Vincular documento Google Drive e utilizá-lo no contexto.
6. Vincular repositório GitHub e utilizar arquivos selecionados.
7. Atualizar uma revisão externa.
8. Revogar uma permissão e verificar o tratamento.
9. Selecionar Claude e verificar o modelo efetivamente enviado.
10. Retomar conversa cujo modelo foi removido.
11. Executar enxame Paralelo.
12. Executar Boost com uma correção real.
13. Executar Teamwork com executor e revisor.
14. Executar Debate com alternativas divergentes.
15. Interromper um trabalhador do enxame.
16. Retomar apenas o trabalho necessário.
17. Cancelar uma execução.
18. Confirmar isolamento entre projetos e contas.
19. Confirmar ausência de persistência em modo privado.
20. Repetir os fluxos essenciais da V1.
21. Verificar equivalência funcional entre Android e Windows.

# 9. AUDITORIA TÉCNICA

Ao concluir cada fase, revise:

- Correção funcional.
- Segurança.
- Privacidade.
- Persistência.
- Migração.
- Tratamento de erros.
- Concorrência.
- Cancelamento.
- Consumo de recursos.
- Compatibilidade.
- Acessibilidade.
- Experiência visual.
- Cobertura de testes.
- Código morto.
- Duplicação desnecessária.
- Regressões.

Sempre que utilizar subagentes, siga as regras de roteamento, cota e isolamento definidas no ambiente e no AGENTS.md.

Você pode dividir tarefas independentes entre subagentes quando isso trouxer benefício real.

Não permita que dois agentes editem simultaneamente os mesmos arquivos sem coordenação.

Sempre audite as entregas dos subagentes antes de integrá-las.

Não aceite o relatório do subagente como substituto da inspeção das alterações e da validação necessária.

# 10. GIT, COMMITS E PUSH

Antes de começar:

- Execute git status.
- Confira a branch atual.
- Identifique alterações existentes.
- Preserve todo o trabalho de outras sessões.
- Confira o estado remoto.
- Verifique as instruções específicas do repositório.

Utilize uma branch de trabalho apropriada para a evolução.

Sugestão:

feature/evolucao-v1-agentes

Caso já exista uma branch adequada em andamento, continue nela após verificar seu estado.

Ao concluir cada fase aprovada:

- Atualize o roadmap.
- Registre as evidências.
- Execute git diff --check.
- Revise os arquivos modificados.
- Adicione somente os arquivos relacionados à fase.
- Faça commit.
- Faça push da branch de trabalho.
- Confirme que o commit está disponível no remoto.
- Continue automaticamente para a fase seguinte.

Sugestão de commits:

E0 — docs: establish evolution baseline and contracts
E1 — feat(android): persist agent conversations and restore sessions
E2 — feat(android): integrate skills and guided interviews
E3 — feat(android): connect Google Drive project sources
E4 — feat(android): integrate GitHub project sources
E5 — feat(android): discover and validate Claude models
E6 — feat(android): implement multi-agent collaboration modes
E7 — test(android): validate integrated agent workflows
E8 — feat(windows): deliver agent feature parity
E9 — test: validate cross-platform parity and regressions

Utilize commits menores adicionais quando necessário para manter as alterações revisáveis.

Não utilize:

- git reset --hard sobre trabalho existente.
- git clean destrutivo.
- force push.
- --no-verify.
- Exclusão indiscriminada de arquivos.
- Alteração do histórico compartilhado.

Não faça merge na main, publicação de release ou distribuição do aplicativo sem autorização específica.

# 11. ATUALIZAÇÃO CONTÍNUA DO ROADMAP

Mantenha os documentos atualizados durante toda a execução.

Atualize:

- ROADMAP.md
- docs/roadmap/EVOLUCAO-V1.md
- Documento individual de cada fase e suas fatias.

Registre evidências em:

docs/qa/evolucao-v1/E0.md
docs/qa/evolucao-v1/E1.md
docs/qa/evolucao-v1/E2.md
docs/qa/evolucao-v1/E3.md
docs/qa/evolucao-v1/E4.md
docs/qa/evolucao-v1/E5.md
docs/qa/evolucao-v1/E6.md
docs/qa/evolucao-v1/E7.md
docs/qa/evolucao-v1/E8.md
docs/qa/evolucao-v1/E9.md

Cada documento de evidência deve conter:

- Fase.
- Fatias implementadas.
- Arquivos modificados.
- Decisões técnicas.
- Testes criados.
- Comandos executados.
- Resultados observados.
- Evidências visuais.
- Problemas encontrados.
- Correções realizadas.
- Limitações.
- Pendências.
- Identificação dos commits correspondentes.

Utilize os estados:

PASS — executado e aprovado.
FAIL — executado e reprovado.
NOT_RUN — não executado.
BLOCKED — existe impedimento identificado.

Nunca transforme NOT_RUN ou BLOCKED em PASS.

Marque uma fatia como concluída somente quando seus critérios forem atendidos.

Não altere os critérios de aceite para acomodar uma implementação incompleta.

# 12. TRATAMENTO DE BLOQUEIOS

Se algum comando falhar:

1. Identifique a causa.
2. Consulte logs e mensagens de erro.
3. Corrija o problema dentro do escopo.
4. Tente novamente.
5. Utilize alternativa compatível quando necessário.
6. Continue as atividades independentes.

Não encerre o trabalho na primeira falha.

Se faltar uma credencial ou configuração externa:

- Investigue os mecanismos já disponíveis.
- Verifique se existem integrações oficiais configuradas.
- Não exponha tokens ou segredos.
- Não solicite credenciais pelo chat.
- Implemente tudo o que for possível sem a credencial.
- Prepare os fluxos reais de autorização.
- Crie testes automatizados com dados sintéticos.
- Documente precisamente o requisito externo.
- Continue todas as atividades independentes permitidas pelo roadmap.

Se uma integração real exigir aprovação humana, autenticação, confirmação de dispositivo ou autorização para consumo pago, informe exatamente o que é necessário.

Não invente uma integração funcional para contornar uma dependência externa.

Não ultrapasse um checkpoint técnico obrigatório enquanto seus critérios obrigatórios estiverem pendentes.

Somente interrompa a execução quando existir um bloqueio real que impeça qualquer avanço autorizado restante.

# 13. CONTINUIDADE E GERENCIAMENTO DE CONTEXTO

Esta é uma tarefa longa.

Não abandone a missão por causa do tamanho do contexto.

Mantenha um arquivo de continuidade em:

docs/qa/evolucao-v1/PROGRESSO.md

Atualize-o ao concluir cada fatia relevante, antes de compactações de contexto e antes de operações demoradas.

Registre:

- Objetivo original.
- Branch atual.
- Último commit confirmado.
- Fase atual.
- Última fatia concluída.
- Próxima fatia.
- Arquivos modificados ainda não commitados.
- Testes aprovados.
- Testes pendentes.
- Bloqueios reais.
- Decisões que precisam ser preservadas.

Após compactação ou retomada de contexto:

- Leia PROGRESSO.md.
- Confira o estado real do Git.
- Confira o roadmap.
- Valide o que já foi concluído.
- Continue da próxima fatia pendente.

Não reinicie fases concluídas sem necessidade.

Não interprete compactação de contexto como conclusão da tarefa.

# 14. CRITÉRIOS DE CONCLUSÃO DA MISSÃO

A missão estará concluída quando:

- Todas as 52 fatias estiverem tratadas.
- Todos os checkpoints obrigatórios estiverem aprovados.
- As conversas forem persistentes e retomáveis.
- As cinco skills estiverem integradas.
- O Questionário funcionar ao longo de várias sessões.
- Google Drive e GitHub estiverem integrados aos projetos.
- Os modelos Claude forem resolvidos corretamente por provedor e conta.
- A situação do Claude 5.5 estiver documentada com evidências atuais.
- Os quatro modos de enxame apresentarem comportamentos distintos.
- O fluxo executor → revisor → correção → aprovação funcionar.
- A versão Android estiver validada.
- A versão Windows estiver funcionalmente equivalente.
- As funcionalidades anteriores estiverem preservadas.
- As regressões encontradas estiverem corrigidas.
- As referências visuais estiverem respeitadas.
- Os testes obrigatórios estiverem executados.
- Os documentos estiverem atualizados.
- Os commits estiverem organizados e enviados à branch remota.
- O estado real do repositório estiver conferido.

# 15. RELATÓRIO FINAL

Somente após concluir toda a execução, entregue um relatório consolidado contendo:

1. Resumo executivo.
2. Resultado das fases E0 até E9.
3. Estado das 52 fatias.
4. Funcionalidades implementadas no Android.
5. Funcionalidades implementadas no Windows.
6. Matriz de paridade entre plataformas.
7. Arquitetura e componentes modificados.
8. Skills implementadas.
9. Integrações Google Drive e GitHub.
10. Modelos Claude efetivamente disponíveis.
11. Funcionamento dos quatro modos de enxame.
12. Testes executados e resultados quantitativos.
13. Evidências visuais e caminhos das screenshots.
14. Comparação com as referências de design.
15. Lista de commits e estado do push.
16. Configurações externas necessárias.
17. Problemas adjacentes encontrados.
18. Limitações ou pendências comprovadas.
19. Localização dos artefatos de build.
20. Parecer final de prontidão.

# INSTRUÇÃO FINAL

Comece agora pela inspeção do repositório e pela fase E0.

Informe em uma única linha o que vai iniciar e execute imediatamente.

Não permaneça apenas no planejamento.

Não pare entre fases aprovadas.

Não aguarde minha autorização para atividades rotineiras já previstas.

Implemente, teste, audite, corrija, documente, faça commit, faça push da branch de trabalho e avance automaticamente.

Continue até concluir integralmente a fase E9 e todos os critérios obrigatórios da missão, respeitando os limites de segurança, dados, autorização e checkpoints técnicos estabelecidos.
```
