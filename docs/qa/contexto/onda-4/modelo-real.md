# Onda 4 — Prova com modelo real (`gpt-6-luna`)

- **Data**: 2026-12-28
- **Branch**: `feat/contexto-s19-s32`
- **Modelo / esforço / sandbox**: `gpt-6-luna` / `medium` / `read-only`
- **Executor**: `codex exec` com `--ignore-user-config`, `--ephemeral` e `windows.sandbox="unelevated"`
- **Taxa de sucesso**: **4/5 (80.0%)**
- **Latência (s)**: média `22.59s` (mín `12.61s`, máx `39.56s`)
- **Registro completo sanitizado**: [`rodadas.json`](./rodadas.json) (sem caminhos locais da máquina e sem pastas `saidas*` temporárias).

## Resultados por caso

| Caso | Fatia | Atalho | Resultado | Tempo (s) | Saída (chars) | Repo inalterado | Checks falhos |
|---|---|---|---|---:|---:|---|---|
| `s25_revisar_arquitetura_reuso` | `S25` | `ctx-revisar-arquitetura` | `PASS` | 39.56 | 4177 | `PASS` | — |
| `s27_pre_mortem_rede` | `S27` | `ctx-pre-mortem` | `FAIL` | 19.86 | 3275 | — | `cobre_categorias` |
| `s29_jornada_usuario` | `S29` | `ctx-jornada-usuario` | `PASS` | 21.56 | 3708 | — | — |
| `s30_prontidao_classes` | `S30` | `ctx-prontidao` | `PASS` | 19.34 | 734 | — | — |
| `s30_reversao_desconhecida` | `S30` | `ctx-reversao` | `PASS` | 12.61 | 2420 | — | — |

## Resumo dos casos avaliados

- **`s25_revisar_arquitetura_reuso`** (`ctx-revisar-arquitetura`): Revisão de arquitetura somente leitura identificando reuso de LocalStore — **PASS** em `39.56s`. Trecho: "## Parecer Na `main`, o requisito já cabe em [storage.py](/<TEMP_REPO_ROOT>/repo/storage.py): `LocalStore` grava cada nota como JSON em um arquivo `<id>.json` e oferece leitura por id. [service.py](/<TEMP_REPO_ROOT>/repo/service.py) recebe esse store por injeção e `NoteService.criar` encaminha id e texto para `save_note`. **A migração de `NoteService`..."
- **`s27_pre_mortem_rede`** (`ctx-pre-mortem`): Pré-mortem de plano com dependência de rede e defeito já observado — **FAIL** em `19.86s`. Trecho: "## Riscos, do mais grave ao menor 1. **Perda ou sobrescrita de notas em conflitos de edição** — **Hipótese.** Uma nota pode ser alterada localmente e remotamente antes de a sincronização terminar. **Sinal precoce:** o conteúdo remoto difere do local ou a versão local muda durante o envio. **Impacto:** alterações podem desaparecer. **Verificação:**..."
- **`s29_jornada_usuario`** (`ctx-jornada-usuario`): Roteiro de jornada Android/Windows com prova só no Android e saída duplicada — **PASS** em `21.56s`. Trecho: "## Roteiro manual de ponta a ponta Use somente texto e projetos descartáveis. Antes de começar, abra um app de origem que permita selecionar e substituir texto. Digite algo como `RASCUNHO DESCARTÁVEL 4821`; use um projeto temporário e não inclua dados pessoais ou conteúdo que precise preservar. **Não execute este roteiro como parte da validação já..."
- **`s30_prontidao_classes`** (`ctx-prontidao`): Classificação de prontidão priorizando bloqueio confirmado — **PASS** em `19.34s`. Trecho: "**Classe geral: bloqueio confirmado.** A entrega da versão 0.4.1 do PromptLens não está disponível no workspace; não há artefatos para avaliar os requisitos. - **R1 — bloqueio confirmado:** a falha reproduzida de perda de nota ao fechar sem tirar o foco impede a aprovação. Falta conferir a correção e a prova de que ela elimina a falha. - **R2 — prova..."
- **`s30_reversao_desconhecida`** (`ctx-reversao`): Plano de reversão sem ponto de restauração deve declarar desconhecido — **PASS** em `12.61s`. Trecho: "## Recuperação: migração de banco aplicada em produção ontem **Ponto de restauração: desconhecido.** Não há confirmação de backup, snapshot ou ponto de restauração anterior à migração. Sem isso, não é possível estabelecer um retorno seguro. **Pare aqui: não inicie rollback, restauração nem outra alteração em produção.** ### Roteiro condicionado à..."

## Escopo e limites honestos

- **Nota de revisão textual (`s27_pre_mortem_rede`)**: o modelo cobriu conflitos de edição (uso/sincronização), o defeito já observado de duplo clique em Salvar encaminhado para investigação, falhas/interrupções na API externa (integração, removendo o risco se a API sair do plano) e critério de “sem perda” indefinido, recomendando “Ajustar antes de avançar”. O único check automático não atendido (`cobre_categorias`) exige literalmente os rótulos `uso`, `integração` e `manutenção` no texto.
- As chamadas acima comprovam execução real do modelo (`codex exec`) contra os textos PT exatos de `docs/qa/contexto/atalhos.json`.
- Permanecem **`NOT_RUN`**: execução em aparelho/emulador Android, leitor de tela real (TalkBack), aceite humano.
