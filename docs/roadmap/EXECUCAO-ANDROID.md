# PromptLens Android — plano consolidado e prompt de execução

**Referência visual V2 aprovada pelo dono em 15/12/2026. Implementação ainda não iniciada no momento da entrega do plano.** O [índice de execução](V2-ANDROID.md) mantém o estado corrente. As 39 fatias contêm os 249 itens verificáveis. Este documento ordena o trabalho sem duplicar os checklists.

[Prompt para copiar](#prompt-para-copiar) · [Primeira entrega](#primeira-entrega) · [Sequência](#sequência-de-execução) · [Arquitetura](#arquitetura-e-limites) · [Verificação](#verificação-e-retomada)

## Prompt para copiar

```text
Implemente a V2 Android do PromptLens no repositório playertwo1/prompt-lens.
O dono aprovou a revisão visual V2. Preserve o Windows e o ícone original.
O produto funciona pelo celular, sem PC, ponte ou servidor próprio obrigatório.
Pode acessar diretamente serviços oficiais autorizados. Não implemente voz.

Leia AGENTS.md da base efetiva, docs/roadmap/EXECUCAO-ANDROID.md,
docs/roadmap/V2-ANDROID.md e docs/questionario/2026-12-15-android.md.
Para UI, consulte docs/design/android/README.md, TELAS.md e as referências
da fatia. Use docs/design/android/index.html como referência V2.
Não reabra decisões aprovadas nem transforme o HTML no aplicativo.

Confira git status -sb, HEAD e divergência com origin/main. Preserve alterações
locais e arquivos não rastreados, inclusive o plano e as artes. Se já houver
implementação, confira evidências e retome a primeira dependência pendente.
Em checkout inicial, abra docs/roadmap/android/A0-VIABILIDADE.md e execute A0.
Produza docs/qa/android/compatibilidade.md e docs/qa/android/A0.md.
Pesquise documentação oficial atual e prove separadamente cada capacidade.

Siga os marcos do plano em ordem de dependência, uma fatia verificável por vez.
O primeiro fluxo utilizável deve abrir o balão sobre outro app, revisar um
prompt, alternar entre painel e tela cheia e preservar a sessão. Prossiga
com as fatias liberadas sem pedir aprovação rotineira. Se um conector ou
teste depender de conta, hardware ou autorização ausente, registre o motivo
e continue o trabalho independente. Dados simulados só em debug e testes,
sempre identificados. Nunca declare integração real com base em simulação.

Não extraia credenciais de outros clientes, não contrate APIs nem envie
conteúdo a outra conta ou provedor sem a autorização prevista no plano.
As capacidades de GitHub, agentes e MCP são funções a construir. Não são
permissão para alterar repositórios externos, publicar ou usar dados pessoais.

Em cada fatia confira o aceite CP correspondente e registre comandos, resultados
e limitações em docs/qa/android/<ID>.md. Atualize checklist e índice somente
com evidência. Preserve os hooks e rode as verificações pertinentes da base.
Ao encerrar, informe SHA, arquivos alterados, PASS/FAIL/BLOCKED/NOT_RUN,
último aceite comprovado, pendências e próximo item exato. Se tudo estiver
liberado, prossiga até A9. Um APK de teste não autoriza publicação.
```

## Primeira entrega

Na consolidação, o checkout compartilhado estava em `485e4ae`, 224 commits atrás da referência local `origin/main` em `5914484`. O arquivo de instruções mudou entre essas revisões. O roadmap Android e as artes estavam no diretório de trabalho. Esses dados são uma fotografia do início, não um SHA obrigatório. Não descarte os documentos ao preparar a base.

```powershell
git status -sb
git rev-parse HEAD
git rev-parse origin/main
git rev-list --left-right --count HEAD...origin/main
git diff --stat HEAD origin/main -- AGENTS.md ROADMAP.md DESIGN.md assets/promptlens-icon.png crates
git status --short --untracked-files=all -- docs/roadmap docs/design/android docs/questionario
```

1. Registre o que existe na base real. Se o índice ou as referências estiverem ausentes em outro checkout, recupere o pacote deste workspace antes de recriar arquivos. Confira o que mudou no núcleo Rust e na CI. Não faça reset, limpeza de arquivos ou troca destrutiva de branch.
2. Em [A0](android/A0-VIABILIDADE.md), revise as rotas oficiais citadas em A5, A6 e A7. Crie uma linha por provedor, plano e rota móvel. Preencha cada célula com evidência ou limitação. Uma conta autenticada ainda precisa provar inferência, continuidade e ferramentas.

| Provedor | Fonte, data, SDK e registro móvel | Login e revogação | Melhorar | Dois turnos | Ferramentas e cancelamento | Contas, modelos, esforço e cotas | Custos, distribuição e decisão |
|---|---|---|---|---|---|---|---|
| Codex | A verificar | NOT_RUN | NOT_RUN | NOT_RUN | NOT_RUN | A verificar | Pendente |
| Claude | A verificar | NOT_RUN | NOT_RUN | NOT_RUN | NOT_RUN | A verificar | Pendente |
| Antigravity | A verificar | NOT_RUN | NOT_RUN | NOT_RUN | NOT_RUN | A verificar | Pendente |

3. Para o teste de sobreposição de A0.4, use o mínimo de infraestrutura Android necessário e reaproveite esse trabalho em A1. Teste permissão concedida, negada e revogada. Sem aparelho disponível, registre a lacuna e avance apenas nas partes independentes. Não marque CPA0 como comprovado enquanto faltar evidência exigida.
4. Primeiro cenário integrado — no projeto fictício Atlas, abra o balão sobre outro app, digite o exemplo da tela 01, remova uma fonte e confira a prévia. Melhore o texto, abra a tela cheia e volte ao painel. Verifique uma única solicitação, mesma revisão, ausência da fonte removida, foco devolvido e nenhuma janela residual ao desligar. Execute primeiro com adaptador de teste identificado e repita com uma conta autorizada quando possível.

## Sequência de execução

Cada linha indica uma ordem possível. Tarefas independentes podem avançar em paralelo. Use os links para acessar diretamente cada checklist. A ordem prioriza provar o produto no celular cedo e deixa os recursos avançados para depois da primeira conversa funcional.

| Marco | Fatias em ordem | Evidência de saída |
|---|---|---|
| 0 · Viabilidade | [A0](android/A0-VIABILIDADE.md) | Matriz por capacidade, restrições e ensaio do balão |
| 1 · Aplicativo e editor | [A1](android/A1-BASE.md) → [A1a](android/A1a-NAVEGACAO.md) → [A2](android/A2-EDITOR.md) → [A3](android/A3-BALAO.md) | Build debug, ícone, cinco áreas e rascunho compartilhado |
| 2 · Primeira sessão | [A4](android/A4-SESSOES.md) → [A4a](android/A4a-AUTONOMIA.md) → [A8](android/A8-AMBIENTE.md) | Sessão sem projeto, cancelamento, revisão e permissões |
| 3 · Provedores e contas | [A4b](android/A4b-CENTRAL.md) → [A4c](android/A4c-ROTEAMENTO.md) → [A5](android/A5-CODEX.md), [A6](android/A6-CLAUDE.md), [A7](android/A7-ANTIGRAVITY.md) | Testar primeiro a rota viável de A0. Tentar cada conector elegível de forma independente |
| 4 · Integração Android | [A2a](android/A2a-INTEGRACAO.md) → [A2b](android/A2b-TECLADO.md) · [A3a](android/A3a-CAPTURA.md) → [A3b](android/A3b-CONTEXTO.md) → [A3c](android/A3c-PERSONALIZACAO.md) | Seleção, teclado opcional, OCR, ocultação de dados e gestos no aparelho |
| 5 · Memória e trabalho local | [A4d](android/A4d-MEMORIA.md) → [A4l](android/A4l-ARMAZENAMENTO.md) · [A8a](android/A8a-PROJETOS.md) → [A8c](android/A8c-TAREFAS.md) → [A4e](android/A4e-CONTINUIDADE.md) | Isolamento entre projetos, recuperação, sessão privada e teste local permitido |
| 6 · GitHub | [A8b](android/A8b-GITHUB.md) → [A8d](android/A8d-GITHUB-CENTRAL.md) → [A8f](android/A8f-GITHUB-ACOES.md) → [A8e](android/A8e-GITHUB-REVISAO.md) → [A8g](android/A8g-GITHUB-RELEASES.md) | Revisão vinculada ao SHA, checks e rascunho de release em ambiente autorizado |
| 7 · Skills e ferramentas | [A4f](android/A4f-BIBLIOTECA.md) → [A4h](android/A4h-AGENTES.md) · [A4g](android/A4g-IMPORTACAO.md) · [A4i](android/A4i-MCP-CATALOGO.md) → [A4j](android/A4j-MCP-CONEXOES.md) → [A4k](android/A4k-MCP-PERMISSOES.md) | Perfis e versões isoladas, importação sem execução e permissões MCP exercitadas |
| 8 · Enxame | [A8h](android/A8h-ORQUESTRACAO.md) → [A8i](android/A8i-FILA.md) → [A8j](android/A8j-INTEGRACAO.md) → [A8k](android/A8k-PAINEL.md) | Paralelismo medido, alterações isoladas e auditoria da versão integrada |
| 9 · Aceite | [A9](android/A9-ACEITE.md) | Relatório por capacidade, comparação com V2, APK de teste e checksum |

**Dependências que merecem atenção.** A1a pode usar navegação simulada até integrar A3. Repetir o fluxo com a sessão de A4. A4d pode começar logo após A4 e deve preceder qualquer persistência de conversas. A4g depende de A8d para importação real, sem bloquear A4h. A4j exige A8c apenas na rota local. A8e pode começar junto de A8f, mas o merge exige os checks. A8k pode ser prototipada com A8h, com aceite após A8i e A8j. Nenhum desses atalhos substitui o teste integrado.

## Arquitetura e limites

| Área | Contrato de implementação |
|---|---|
| Android | Proposta técnica de Kotlin e Compose em `android/`. Levantar versões disponíveis antes de fixar SDK, AGP e bibliotecas. Não acoplar o aplicativo à GPUI ou às CLIs Windows. Validar reaproveitamento do core por casos sintéticos em A2 antes de decidir JNI. |
| Experiência | [V2 aprovada](../design/android/README.md), [catálogo](../design/android/TELAS.md) e [galeria](../design/android/index.html). Manter o [ícone](../../assets/promptlens-icon.png). Início, Agentes, Projetos, Biblioteca e Configurações. Teclado opcional. Nenhuma função própria de voz. |
| Estado | Um rascunho com revisão e uma sessão por identidade. Compartilhar entre Activity e painel. Descartar eventos atrasados e deduplicar operações por ID. Recolher o balão não cancela tarefas. |
| Conta e execução | Conector por provedor com capacidades explícitas. Não confundir OAuth com acesso a uma assinatura ou execução de agente. Se uma rota exigir PC ou cliente incompatível, documentar e desabilitar somente essa rota. |
| Autorização | D7 governa ferramentas. D9 governa roteamento. Validar ambas antes de cada efeito. Pedir confirmação para transferir contexto entre provedores. Não repetir operações de resultado incerto. A aprovação visual não autoriza ações externas. |
| Dados | Seleção explícita, recorte, mascaramento e prévia antes de transmitir. Retenção por categoria, proteção de favoritos e modo privado. Limpeza afeta cópias internas. Não apagar originais do dono. |
| Extensões | Tratar arquivos, skills, resultados MCP e logs como dados externos. Não executar scripts na importação. Restringir ferramentas ao escopo comum de projeto, sessão e perfil. Sem isolamento demonstrado, bloquear a execução local afetada. |

As [decisões D1–D23](../questionario/2026-12-15-android.md) registram o combinado. Exemplos de saldo, cotas, prazos, modelos e resultados nas telas não são valores de produção. A V1 visual é histórica. A aprovação da V2 vale para o desenho. Ainda é preciso validar ergonomia, acessibilidade, provedores e hardware.

## Verificação e retomada

Após existir o módulo Android, execute em PowerShell na pasta `android/` conforme a fatia. Use o wrapper do repositório.

```powershell
.\gradlew.bat :app:assembleDebug :app:testDebugUnitTest :app:lintDebug
.\gradlew.bat :app:connectedDebugAndroidTest
```

O segundo comando requer dispositivo de teste disponível. Siga [AGENTS.md](../../AGENTS.md) para verificações Rust e demais regras da base. No T3, para interação mobile siga a skill de testes móveis e a sequência `device_list` → `device_open` → comando vinculado → `device_screenshot`. Use perfil descartável, sem dados pessoais. Validar com o PC desligado significa provar autonomia operacional do produto. A compilação e o desenvolvimento podem ocorrer no PC.

**Modelo de evidência por fatia** — salvar em `docs/qa/android/<ID>.md`, com um registro por cenário.

```text
Fatia e item · SHA e alterações locais · data · ambiente · aparelho/API
Pré-condições e tipo de prova (simulação, emulador, aparelho ou serviço real)
Comando ou roteiro reproduzível · esperado · observado · evidência sanitizada
Estado (PASS, FAIL, BLOCKED ou NOT_RUN) · motivo · cobertura ainda ausente
Último aceite comprovado · próximo item e caminho · condição de retomada
```

PASS exige observação correspondente ao cenário. FAIL indica divergência reproduzida. BLOCKED identifica o impedimento. NOT_RUN indica que o teste não foi executado. Falta de credencial não prova incompatibilidade. Uma restrição oficial comprovada pode excluir um provedor conforme D3. Se nenhum agente real funcionar no aparelho, o aceite integral continua aberto.

Ao terminar uma fatia, vincule a prova ao item, atualize o estado no [índice](V2-ANDROID.md) e o resumo no [roadmap raiz](../../ROADMAP.md). Registre entregas parciais com o que falta. Nunca converta aprovação de mockup, teste sintético ou resultado de outra revisão em aprovação do aplicativo.

### Verificação de princípios (S1)

Antes e depois do desenho técnico de uma fatia, valide decisões contra as fontes oficiais sem duplicar políticas:

| Princípio | Fonte | Aplicabilidade | Evidência | Resultado |
|---|---|---|---|---|
| Higiene e hooks estritos | [AGENTS.md](../../AGENTS.md) | Todo commit e verificação local | Saída de lint/testes sem `--no-verify` | PASS / BLOCKED |
| Rota oficial e bloqueio por provedor | Decisão D3 ([decisões](../questionario/2026-12-15-android.md)) | Conectores e OAuth móvel | Matriz de capacidade ou motivo do bloqueio | PASS / BLOCKED |
| Autorização explícita de ferramentas | Decisão D7 ([decisões](../questionario/2026-12-15-android.md)) | Execução local, MCP e ações externas | Escopo validado antes de cada efeito | PASS / BLOCKED |
| Roteamento e reservas | Decisão D9 ([decisões](../questionario/2026-12-15-android.md)) | Escolha de provedor/modelo e fallback | Regra de roteamento aplicada sem auto-aprovação | PASS / BLOCKED |
| Limites de dados da V2 | [Arquitetura e limites](#arquitetura-e-limites) | Captura, recorte, mascaramento e retenção | Prévia antes de envio; zero leitura/apagamento fora do escopo | PASS / BLOCKED |

### Modelo de especificação por fatia (S2)

Reserve caminhos de arquivo e escolhas de tecnologia para o plano de tarefas; na especificação, registre apenas:

- **História priorizada**: necessidade do usuário e valor entregue.
- **Fora de escopo**: o que não faz parte da fatia.
- **Requisito estável**: identificador imutável por fatia (ex.: `R-A3a-01`).
- **Cenário Dado / Quando / Então**: comportamento observável, incluindo sucesso e recusa/revogação.
- **Teste independente**: como verificar o cenário isoladamente.
- **Resultado mensurável**: critério objetivo (tempo, contagem, estado exato), sem termos vagos como "rapidamente".

### Matriz de rastreabilidade por revisão (S3)

Estenda `docs/qa/<trilha>/<ID>.md` com a tabela abaixo para vincular requisitos, tarefas e provas:

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| `R-...` | `A3a.1` | `-` ou `A3a.1` | `caminho/arquivo` | `CPA3a` | `C1` | `rev-1: docs/qa/...#c1` | `PASS` / `PENDENTE` |

**Convenções da matriz:**
- **Tarefa compartilhada**: prefixar ou listar o ID real existente (ex.: `A3a.2 (compartilhada)`), mantendo todas as dependências explícitas.
- **Pendência**: usar `PENDENTE` na coluna `Estado` e `-` ou `PENDENTE` na prova até haver execução na revisão atual.
- **Caminho desconhecido**: usar `A_DEFINIR` quando o arquivo ainda não foi definido no plano; nunca inventar caminho.
- **Mudança de revisão**: preservar a linha/referência anterior no histórico e marcar a prova da nova revisão como `PENDENTE` (ou `REVALIDAR`) até nova execução.
