# Roadmap — PromptLens

| Etapa | Objetivo | Estado | Índice |
|---|---|---|---|
| V1 Standalone | Transformar `playertwo1/orca-enhance-prompt` no app nativo Rust/GPUI Windows-first (modo híbrido, contexto 5 níveis, CLIs/LLM fallback, entrega universal + Quick Prompts) | Concluída 11/12 (P0–P5) | [V1-STANDALONE.md](docs/roadmap/V1-STANDALONE.md) |
| V2 Android | Interface híbrida adaptativa com acesso pelo balão flutuante personalizável, menu de seleção, compartilhamento e teclado opcional, preservando ícone e design. Assistente contextual com capturas, OCR, documentos e memória local por projeto e retenção configurável. Interação por texto, sem voz. Skills e agentes personalizados, individuais ou em enxame, com autonomia por sessão, central multicontas, roteamento avançado, OAuth, projetos, centrais do GitHub e MCP e tarefas locais isoladas, sem PC. | Visual V2 aprovado · A0 não iniciada | [Plano e prompt](docs/roadmap/EXECUCAO-ANDROID.md) · [V2-ANDROID.md](docs/roadmap/V2-ANDROID.md) · [Guia visual](docs/design/android/README.md) |
| V3 — Windows Agente Completo | Portar as capacidades de agente da V2 ao Rust/GPUI preservando V1 e S5 | Futura / Aguardando conclusão das fatias ativas | [W1–W8](docs/roadmap/V3-WINDOWS.md) |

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
