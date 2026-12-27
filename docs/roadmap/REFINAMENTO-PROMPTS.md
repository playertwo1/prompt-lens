# PromptLens · Refinamento de enxames e prompts

**Estado** · R1–R13 concluídas em 25/12/2026 · ajustes medidos em 27/12/2026 · Base analisada: `6ca4180` (v0.3.9) · [Roadmap principal](../../ROADMAP.md) · [Evolução da V1](EVOLUCAO-V1.md)

**Princípio mantido** — O PromptLens só cria prompts. Quem executa e coordena os agentes é a ferramenta que recebe o texto. Nenhuma fatia inventa tipo de enxame, comando ou ID de modelo.

**Selos das fontes** — [C] evidência científica revisada · [P] preprint, sem revisão confirmada · [O] orientação oficial de fornecedor · [E] experiência da comunidade. Um [O] diz como o produto deve ser usado; não prova que o resultado melhora.

## O que as fontes mostram

1. **Mais agentes ajudam só em trabalho que se divide.** O ganho vai de +80,8% (raciocínio financeiro paralelizável) a −70,0% (planejamento sequencial) [P1]. Em construção de repositórios, subagentes somam cerca de 1 a 5 pontos por até 3,8× o custo [P2]. Pares de agentes em tarefas de código têm em média 30% menos sucesso [P3].
2. **Parte do ganho vem de conferir mais, não de haver mais agentes.** Com o GPT-5.6 Sol, uma frase mandando o agente único sondar a referência primeiro recuperou a maior parte do ganho. A diferença diminuiu no GPT-6.1 Sol [P2].
3. **Os enxames falham por especificação, alinhamento e verificação** [C1]. Num estudo, 75,3% das falhas vieram de planos subespecificados mal interpretados por quem programa [P4].
4. **Reescrever preserva a intenção na maioria das vezes, não sempre.** Em avaliação humana, 74% das reescritas mantiveram a intenção, 21% só em parte e 5% ficaram abaixo disso [P5].
5. **Guias atuais pedem prompts menores e mudança medida.** A Anthropic recomenda manter os prompts existentes e mudar só onde o comportamento aparece [O5]. O Google recomenda dizer o que se quer e como verificar, e deixar a divisão com o coordenador [O1].

## Comparação com a implementação atual

| Tema | Hoje no PromptLens | Lacuna |
|---|---|---|
| Escolha do modo | Cartões com texto "quando usar" | Não recomenda modo, não oferece "um agente basta" e não avisa de custo ou plano pago |
| Divisão | Sem fatias, o coordenador divide. Com fatias, `worker-1..N` com uma linha cada | Sem nome descritivo, limite do que não tocar, "pronto quando", dependência ou formato de entrega |
| Verificador | Um `@verifier` para qualquer número de workers | Não escala, não pede evidência por critério nem define para quem volta a falha |
| Boost e Teamwork | O texto descreve etapas e papéis internos da ferramenta | Repete o que o Antigravity já executa e ocupa o espaço do pedido |
| Investigação | Ranking de causas com evidência | Não pede evidência contrária nem confiança. Com fatias preenchidas, perde a instrução dos workers e do board |
| Subagente | Retorno genérico igual para todos os alvos | `research`, `browser` e outros precisam de entregas diferentes |
| Melhorar | `base.txt` já preserva intenção, evita inventar, pede evidência e critério de parada | Nada confere se o resultado obedeceu a isso |
| Perguntas | Lacunas vão para "Assumptions / questions" dentro do prompt | O usuário não é consultado antes, mesmo quando a resposta muda a tarefa |
| Dicas por destino | Uma por família: Claude, Codex, Gemini, Aider, outros | Não há dica para o Antigravity, data nem fonte |
| Evals | `eval_live.rs` já compara duas estruturas num provedor real, com asserções determinísticas | Uma execução por caso, sem rubrica, comparação cega, variante do `base.txt` nem estimativa de chamadas |

## Fatias em ordem

### Prioridade alta

- [x] **R1 · Medir antes de mudar**
  - **Melhorar** — Ampliar o `avaliar --live` que já existe. Criar cerca de 20 pedidos sintéticos realistas, com rubrica: intenção, detalhes mantidos, nada inventado, verificável, tamanho. Comparar às cegas versão atual e candidata, com repetições. Medir à parte os sete modelos de enxame. Exige consentimento antes de gastar cota.
  - **Justificativa** — A Anthropic começou com cerca de 20 casos e usou rubrica com juiz LLM mais revisão humana [O4]. Pequenas mudanças de formato alteram muito alguns modelos [C2]. Arquivos de contexto populares não melhoraram o sucesso em geral e elevaram o custo em mais de 20% [P6].
  - **Benefício** — Cada fatia seguinte entra ou sai por resultado.
  - **Correção de 25/12/2026** — A primeira versão deste documento dizia que não havia avaliação com modelo real. Havia: `eval_live.rs`.
  - **Aceite** — Relatório reproduzível com versão, modelo, repetições, vitórias, empates, derrotas e consumo. NOT_RUN continua NOT_RUN.
  - **Andamento de 25/12/2026** — Concluída ([relatório](../qa/refinamento/avaliacao-2026-12-25.md)): `avaliar --live` ampliado com juiz cego, repetições, estimativa, placar por caso e modo `--fresh-reader`. Medições reais feitas: atual vs enxuta (180 chamadas), atual vs v3 (180 chamadas, descartada), confirmação da correção de frases em inglês (`4af4b50`: **8/18 → 0/18**, 54 chamadas), 7 modelos de enxame + R6 enxuto vs detalhado (**6×0** para enxuto), R12 2ª etapa (reprovada 11×3 e revertida) e piloto R13 (**100% detecção / 0% alarme falso**).

- [x] **R2 · Recomendar o modo, inclusive nenhum enxame**
  - **Melhorar** — Fazer até três perguntas locais: as partes são independentes? É difícil ou amplo? Dura minutos, horas ou dias? Recomendar agente único, subagente, Boost, Swarm ou Teamwork, com o motivo e um aviso de custo e plano. A pessoa pode ignorar. Avisar também sobre fatias que repetem o mesmo caminho e excesso de workers.
  - **Justificativa** — Critérios da tabela oficial [O1][O2]; limites medidos em [P1][P2][P3]; "três focados superam cinco dispersos" [O3].
  - **Benefício** — Menos cota gasta em tarefa que um agente resolve e menos conflito de arquivos.
  - **Aceite** — Tabela de casos Rust/Kotlin idêntica. Correção curta nunca recomenda enxame.
  - **Andamento de 25/12/2026** — Concluída no núcleo e nas telas do Windows e do Android, com as 81 combinações em `docs/qa/refinamento/modo-casos.json`. Conferida na janela real do Windows e aberta no emulador Android (`emulator-5554`, API 36); aparelho físico: NOT_RUN.

- [x] **R3 · Contrato completo por worker**
  - **Melhorar** — Trocar a linha única por campos opcionais: nome descritivo, possui, não toca, depende de, pronto quando, entrega. Se vazios, mandar o coordenador preencher esses pontos no brief. Declarar um dono para interfaces compartilhadas.
  - **Justificativa** — O Google pede posse, limites e "done" [O1]. A Anthropic relata trabalho duplicado quando faltam objetivo, formato e limites [O4]. Apoio em [C1][P3][P4]. Comunidade relata que fronteiras estritas foram decisivas [E1].
  - **Benefício** — Menos sobreposição, lacuna e interpretação errada.
  - **Aceite** — Rascunhos antigos abrem sem perda. Campo vazio não gera título vazio.
  - **Andamento de 25/12/2026** — Concluída no texto gerado e nas telas do Windows e do Android. Editar as linhas preserva os campos já preenchidos. Conferida na janela real do Windows; no aparelho Android: NOT_RUN.

- [x] **R4 · Verificação proporcional e com evidência**
  - **Melhorar** — Pedir um verificador para cada 2 a 4 workers. Cada critério recebe passou, falhou ou não executado, com comando e saída. Falha volta ao autor. Limitar as rodadas e parar quando os critérios passarem. Incluir um caso além dos testes visíveis.
  - **Justificativa** — Proporção oficial [O1]. Sem retorno externo, a autocorreção pode piorar a resposta [C3]. Agentes passam nos testes visíveis e falham nos ocultos [P7]. Há relatos de subagentes simulando sucesso [E2] e de verificação sem fim [E3].
  - **Benefício** — Menos "concluído" falso sem laço infinito de revisão.
  - **Limite** — Não encontrei prova direta de que verificador de outro modelo seja melhor. Manter essa opção sem prometer ganho.
  - **Aceite** — Casos com 1, 2, 4, 5 e 9 workers, iguais em Rust e Kotlin.
  - **Andamento de 25/12/2026** — Concluída no texto gerado, com casos de 1, 2, 4, 5 e 9 workers iguais em Rust e Kotlin. Efeito em enxames reais não medido.

- [x] **R5 · Conferir a fidelidade depois de Melhorar**
  - **Melhorar** — Comparar original e resultado localmente: caminhos, números, URLs, código, nomes e proibições perdidos; arquivos e comandos novos sem origem no contexto. Mostrar "faltou" e "foi acrescentado", com opção de corrigir. Não reenviar sozinho.
  - **Justificativa** — Cerca de um quarto das reescritas não manteve a intenção por completo [P5]. O `base.txt` já exige isso, mas não há controle.
  - **Benefício** — A pessoa vê o desvio antes de copiar.
  - **Aceite** — Casos sintéticos de perda e invenção detectados. Taxa de alarme falso registrada no R1.
  - **Andamento de 25/12/2026** — Concluída no núcleo e nas telas do Windows e do Android. O Windows prepara a correção no campo de refinamento; o Android copia, porque não tem esse campo. Em 120 respostas reais, as 24 com achado citavam itens que não estavam no pedido, já com as regras ajustadas nessas mesmas respostas ([relatório](../qa/refinamento/avaliacao-2026-12-25.md)). Limites: trechos entre aspas traduzidos aparecem como perdidos e números novos não são acusados. Conferida na janela real do Windows e no emulador Android (`emulator-5554`, API 36, com cópia para a área de transferência sem reenvio); aparelho físico: NOT_RUN.

### Prioridade média

- [x] **R6 · Modelos enxutos para Boost e Teamwork**
  - **Melhorar** — Remover a descrição de papéis e etapas internas. Manter objetivo, limites, pronto quando e verificação. No Teamwork, pedir uma verificação objetiva por requisito. Manter o modelo atual como opção até o R1 decidir.
  - **Justificativa** — Os exemplos oficiais têm uma a três frases, e o Teamwork já conduz a entrevista e os portões [O2]. "What, not how" é a regra oficial [O2].
  - **Benefício** — Texto mais curto e sem conflito com a ferramenta quando ela mudar.
  - **Andamento de 25/12/2026** — Concluída no núcleo e nas telas do Windows e do Android (`lean_mode` / `leanMode`, default `false` mantendo o formato atual como opção; `Boost` enxuto omite etapas internas e `Teamwork` enxuto omite papéis/portões internos e pede verificação objetiva por requisito), com 4 casos novos em `docs/qa/refinamento/enxame-casos.json` idênticos em Rust e Kotlin e revisão independente aprovada. Comparação paga no R1: NOT_RUN.

- [x] **R7 · Perguntar só o que muda o resultado**
  - **Melhorar** — Antes de Melhorar, oferecer no máximo três perguntas que a pessoa consiga responder, com "seguir assim mesmo". Pedido claro ou continuação de conversa não gera pergunta.
  - **Justificativa** — Interagir melhorou o desempenho em até 74% nos pedidos incompletos, mas os modelos têm dificuldade de reconhecer quais são [C4]. Relevância e facilidade de resposta definem uma boa pergunta [P8].
  - **Benefício** — Menos suposição e retrabalho. O risco é incomodar; medir a taxa de perguntas dispensadas.
  - **Andamento de 25/12/2026** — Concluída no núcleo (`clarify.rs` / `Clarify.kt`) e nas telas do Windows (`views/improve/clarify.rs`, `composer.rs`) e do Android (`EditorPanel.kt`), com 15 casos compartilhados em `docs/qa/refinamento/perguntas-casos.json` idênticos em Rust e Kotlin, botão "Seguir assim mesmo", contadores em memória de oferta/dispensa e correção pós-auditoria independente. Taxa de dispensa em uso real: NOT_RUN.
  - **Correção de 26/12/2026** — Defeito da v0.4.0 no Windows: as perguntas só eram desenhadas na janela expandida; na compacta, a que abre por padrão, um pedido vago não fazia nada nem avisava. Agora o cartão aparece na compacta, com altura suficiente, e o Mini melhora direto, sem perguntar. Enter no campo de resposta envia, e cada campo tem o nome da própria pergunta no leitor de tela (Windows e Android). Conferido na janela real do Windows com modelo falso local; Enter no campo de resposta: NOT_RUN na janela.
  - **Correção de 27/12/2026** — Dois defeitos do Android achados no emulador: abrir o app a frio por Modos ou Contas do balão derrubava o app; e o seletor de arquivos aberto por "Anexar" no balão fechava sozinho quando demorava mais de 1,6 s para aparecer. Corrigidos e cobertos pelos testes de rota pendente e de rotação do seletor. Perguntas, resposta, Leitor novo e lista de modos do enxame conferidos na tela com melhorador simulado; TalkBack: NOT_RUN.

- [x] **R8 · Dicas por destino, com data e fonte**
  - **Melhorar** — Mover as dicas para uma tabela com destino, modelo opcional, fonte e data. Incluir Antigravity. Só criar dica por modelo quando o R1 mostrar o problema. Testar pedido antes ou depois do contexto longo.
  - **Justificativa** — Os guias oficiais já são por modelo [O5]. Instruções feitas para um modelo antigo podem atrapalhar o novo [E4]. A posição da informação afetou modelos em artigo de periódico, com modelos de 2023 [C5].
  - **Benefício** — Atualizar um modelo sem mexer no prompt inteiro.
  - **Andamento de 25/12/2026** — Concluída no núcleo Rust (`prompts/mod.rs`) e Kotlin (`Prompts.kt`): `AgentHintEntry` + `AGENT_HINT_TABLE` com destino, `model_pattern` opcional (vazio até medição no R1), fonte oficial e data (`2026-12-25`), inclusão do Google Antigravity (`antigravity|\bagy\b`), 14 casos compartilhados em `docs/qa/refinamento/dicas-destino.json` validados em Rust e Kotlin, e revisão independente aprovada. Experimento pago de posição do pedido antes/depois do contexto longo: NOT_RUN (aguarda R1).

- [x] **R9 · Investigação com hipóteses rivais**
  - **Melhorar** — Corrigir a perda de instruções quando há fatias. Pedir, por hipótese, evidência a favor, contra, teste que a refuta e confiança. Separar fato de inferência.
  - **Justificativa** — O Claude Code recomenda hipóteses concorrentes que se contestam [O3]. Apoio geral em [C1] e [C3].
  - **Benefício** — Menos fixação na primeira causa plausível.
  - **Observação** — A correção da perda de instruções é pequena e pode entrar antes, sozinha.
  - **Andamento de 25/12/2026** — Concluída no texto gerado. Efeito em investigações reais não medido.

### Prioridade baixa

- [x] **R10 · Outros destinos oficiais**
  - **Melhorar** — Gerar versões para subagentes do Codex e subagentes ou agent teams do Claude Code: como dividir, esperar todos, formato do resumo. Marcar o que for experimental. Adaptar o retorno de cada subagente do Antigravity.
  - **Justificativa** — Orientações oficiais [O3][O6].
  - **Benefício** — Mesmo rascunho útil em mais ferramentas. Só depois de R3 e R4 estabilizarem o contrato.
  - **Andamento de 25/12/2026** — Concluída no núcleo (`SwarmTarget` em `templates.rs` / `SwarmTemplates.kt`) e nas UIs Windows (`views/swarm/plan.rs`) e Android (`SwarmPromptScreens.kt`): suporte a `Codex (subagentes)` (`spawn_agent`/`wait`), `Claude Code (subagentes)` (`Agent`), `Claude Code (Agent Teams · experimental)` (todos avisando para não simular se indisponíveis e pedindo o que foi lido e o que faltou) e retornos específicos para subagentes do Antigravity (`research`, `browser`, `review`, `test`), com 5 novos casos em `docs/qa/refinamento/enxame-casos.json` idênticos em Rust e Kotlin e revisão independente aprovada. Efeito em execuções reais nesses destinos: NOT_RUN.

- [x] **R11 · Alinhar documentos e testes ao criador de prompts**
  - **Melhorar** — E6 ainda descreve execução. `SwarmFlowTest` e `JourneyFlowTest` procuram `swarm_start`. Há componentes Android sem uso.
  - **Justificativa** — Achado no próprio repositório, sem fonte externa.
  - **Benefício** — Testes voltam a cobrir a tela real.
  - **Andamento de 25/12/2026** — Concluída: `SwarmFlowTest` (7/7) e `JourneyFlowTest` (6/6) aprovados no emulador (`emulator-5554`, API 36); `E6-ENXAME.md`, `EVOLUCAO-V1.md` e `docs/qa/evolucao-v1/E6.md` alinhados ao criador de prompts; removidos `SwarmPlanScreens.kt` (1.086 linhas sem uso), o parâmetro morto `onOpenAccounts` de `SwarmRoutes.kt`, os testes legados em `SwarmPlanLogicTest.kt` e 109 strings órfãs em `strings_swarm_plan.xml` / `strings_swarm_routine.xml` (PT e EN), preservando as telas de histórico (`SwarmRunContent` / `SwarmArtifactContent`) para dados salvos.

### Ajuste de 26/12/2026: pedido que voltava quase igual

O dono relatou resultado curto demais, quase igual ao pedido. Causa provável: a regra de continuação de conversa do prompt-base mandava manter "uma ou duas frases" em qualquer mensagem parecida com continuação, mesmo com trabalho novo ("continue com o roadmap, utilize subagentes baratos, você audita e revisa": 83 → 250 caracteres). A regra agora vale só para resposta sem trabalho próprio ("sim, pode seguir"); mensagem que diz o que fazer ou como vira prompt completo. Igual em Rust, Kotlin e fixture. Casos em [casos-continuacao.json](../qa/refinamento/casos-continuacao.json). O defeito foi reproduzido com um pedido do mesmo tipo, não com o texto exato do dono. Medido com modelo real: ver [avaliação](../qa/refinamento/avaliacao-2026-12-25.md). Respostas sem trabalho continuam curtas, e pedidos comuns não pioraram.

### Fatias acrescentadas em 25/12/2026

Vieram do estudo do Elephant-Goldfish Model [O7], um pacote de instruções em que um revisor sem a conversa confere o documento do autor. A R12 e a R13 estão concluídas; a segunda etapa da R12 foi medida, reprovada e revertida. Os ajustes abaixo eram propostas para as fatias então abertas.

- [x] **R12 · Verificador independente e achado com origem** (prioridade alta, esforço pequeno, depende da R4)
  - **Problema** — O texto gerado pede um verificador, mas não diz o que ele recebe nem quando pode reprovar. Um worker que não respondeu pode passar despercebido.
  - **Melhorar** — Acrescentar aos três modelos com verificação (implementação paralela, modelos cruzados e reparo de testes): o verificador recebe pedido, critérios, decisões e mudança, sem a justificativa do autor; só reprova citando o critério violado e a prova; dúvida sem prova vira pergunta, não defeito; decisão registrada no pedido não é reaberta; worker ou verificador que falhou ou não respondeu conta como não executado.
  - **Segunda etapa** — Levar a regra de bloqueio ao estilo Revisão do Melhorar. Exige avaliação paga, com aprovação à parte.
  - **Justificativa** — Em planos, regras parecidas reduziram os bloqueios sem apoio de 1,95 para 0,05 por resposta, sem achar mais problemas reais [O7]. O teste é do próprio projeto, pequeno e não repetido. O ganho em código é hipótese.
  - **Benefício** — Menos rodada gasta com defeito inexistente e menos "tudo certo" quando alguém não rodou.
  - **Arquivos** — `swarm/templates.rs`, `SwarmTemplates.kt`, `docs/qa/refinamento/enxame-casos.json`.
  - **Aceite** — As cinco regras em PT e EN nos três modelos, iguais em Rust e Kotlin. Os outros quatro modelos não mudam. Acréscimo de até 450 caracteres por idioma. Efeito em enxames reais: NOT_RUN até medir.
  - **Andamento de 25/12/2026** — Concluída: 1ª etapa aplicada nos três modelos com verificador (Rust e Kotlin idênticos). 2ª etapa (`Style::Review`) avaliada ao vivo em 18 execuções (54 chamadas, `casos-revisao-r12.json`): **reprovada (3 × 11, 4 empates)** e revertida conforme regra da R1.

- [x] **R13 · Teste do leitor novo, piloto antes de tela** (prioridade média, esforço médio, depende da R1 e da R5)
  - **Problema** — A R5 vê caminho, número ou proibição que sumiu. Não vê frase reescrita com outro sentido.
  - **Melhorar** — Só um piloto no `avaliar`: um modelo recebe apenas o prompt final e devolve o que entendeu e o que teria de adivinhar, citando trechos. Se passar, vira botão opcional depois de Melhorar. Nada é corrigido nem reenviado sozinho.
  - **Justificativa** — O [O7] usa a paráfrase para achar texto que não se conecta, mas não mediu o ganho. Uma discussão aberta lá alerta que leitor fraco inventa problema e leitor forte corrige a ambiguidade calado [E7].
  - **Benefício** — A pessoa percebe a mudança de sentido antes de copiar. Se virar tela, cada uso gasta uma chamada.
  - **Arquivos** — `examples/avaliar.rs`, `eval_judge.rs` e um JSON novo em `docs/qa/refinamento/`.
  - **Aceite do piloto** — Pelo menos 12 pares, um fiel e um com desvio conhecido, com gabarito e limites congelados antes e três repetições. Achar pelo menos 70% dos desvios que a R5 não vê, com alarme falso em até 10% dos fiéis. Se reprovar, a fatia fecha sem tela.
  - **Andamento de 25/12/2026** — Concluída: piloto ao vivo em 12 pares congelados (`leitor-novo-casos.json`, 72 execuções, 144 chamadas) **aprovado com 100,0% (36/36) de detecção e 0,0% (0/36) de alarme falso**. Botão opcional **"Leitor novo"** implementado sob demanda no Windows e no Android (`289f56f`), sem alterar nem reenviar o prompt sozinho.

**Ajustes propostos em fatias abertas**
- **R1** — Mostrar o placar por caso na ferramenta, incluir casos bons e defeituosos para medir alarme falso e conferir o juiz com alguns rótulos humanos.
- **R6** — Incluir as instruções de `/boost` e `/teamwork` do Melhorar em `prompts/mod.rs`. Elas mandam preservar os papéis que a R6 quer tirar.
- **R7** — Perguntar só se a resposta muda a próxima ação. O que ficar sem resposta entra como suposição visível.
- **R8** — Dica por modelo só depois de medir: a primeira versão do [O7] piorou o resultado num modelo pequeno.
- **R10** — Citar a ferramenta de subagente de cada destino, conferida na documentação oficial. Se ela não existir, avisar e não simular. Pedir no retorno o que foi lido e o que faltou.

**O que não trazer do [O7]**
- Rodar revisores ou laço de revisão no app: isso é executar agentes.
- Fluxo completo com etapas e aprovações: custa caro, e não há prova de que supere uma revisão comum.
- Exigir zero decisões abertas: forçaria inventar escolhas que a pessoa não fez.
- Lentes, papéis extras e tom de MUST ou CRITICAL: mais texto, sem ganho medido.
- Duas rodadas limpas com teto de cinco: a R4 já limita a três.
- Relatório de desvio: a S7 já cobre.

## Ordem sugerida

R1 → R3 e R4 juntas → R2 → R5 → R6 → R7 → R8 → R9 → R10. R11 pode entrar a qualquer momento. R3 e R4 mudam o mesmo gerador nas duas plataformas, por isso ficam com um só responsável.

## Fontes

**Científicas revisadas**
- [C1] [Why Do Multi-Agent LLM Systems Fail?](https://arxiv.org/abs/2503.13657), NeurIPS 2025.
- [C2] [Sensitivity to Spurious Features in Prompt Design](https://arxiv.org/abs/2310.11324), ICLR 2024. Modelos abertos da época.
- [C3] [Large Language Models Cannot Self-Correct Reasoning Yet](https://arxiv.org/abs/2310.01798), ICLR 2024.
- [C4] [Ambig-SWE](https://arxiv.org/abs/2502.13069), ICLR 2026.
- [C5] [Lost in the Middle](https://doi.org/10.1162/tacl_a_00638), revista TACL, 2024.
- [C6] [Self-Collaboration Code Generation via ChatGPT](https://doi.org/10.1145/3672459), revista ACM TOSEM, 2024: papéis de analista, programador e testador melhoraram o Pass@1 em 29,9% a 47,1% relativos sobre o modelo base. Contraponto favorável a papéis, com modelos antigos.
- [C7] [Role-Based Multi-Agent Code Generation on Repository-Scale Problems](https://doi.org/10.1109/MS.2026.3701516), revista IEEE Software, 2026: 12 repositórios Java, código mais parecido com o humano que o de um LLM único, ainda distante dele.
- [C8] [LLM-Based Multi-Agent Systems for Software Engineering](https://doi.org/10.1145/3712003), revista ACM TOSEM, 2025. Revisão de literatura.

**Preprints**
- [P1] [Towards a Science of Scaling Agent Systems](https://arxiv.org/abs/2512.08296)
- [P2] [When Are Parallel Subagents Effective for Coding?](https://arxiv.org/abs/2611.33893)
- [P3] [CooperBench](https://arxiv.org/abs/2601.13295)
- [P4] [Understanding and Bridging the Planner-Coder Gap](https://arxiv.org/abs/2510.10460)
- [P5] [Conversational User-AI Intervention: prompt rewriting](https://arxiv.org/abs/2503.16789)
- [P6] [Evaluating AGENTS.md](https://arxiv.org/abs/2602.11988)
- [P7] [SpecBench](https://arxiv.org/abs/2605.21384)
- [P8] [Asking What Matters](https://arxiv.org/abs/2604.14624)

**Oficiais**
- [O1] Google: [Swarm](https://antigravity.google/docs/swarm/)
- [O2] Google: [Boost](https://antigravity.google/docs/boost), [Teamwork](https://antigravity.google/docs/teamwork), [Subagents](https://antigravity.google/docs/subagents)
- [O3] Anthropic: [Agent teams](https://code.claude.com/docs/en/agent-teams)
- [O4] Anthropic: [How we built our multi-agent research system](https://www.anthropic.com/engineering/multi-agent-research-system)
- [O5] Anthropic: [Opus 5.6](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/prompting-claude-opus-5-6), [Sonnet 5.6](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/prompting-claude-sonnet-5-6), [boas práticas](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices)
- [O6] OpenAI: [Subagents](https://developers.openai.com/codex/subagents), [GPT-6.2 no Codex](https://learn.chatgpt.com/guides/prompting-gpt-6-2-astra), [guia de prompts no GitHub](https://github.com/openai/codex/blob/main/codex-rs/skills/src/assets/samples/openai-docs/references/prompting-guide.md)
- [O7] Google no GitHub: [Elephant-Goldfish Model](https://github.com/google/elephant-goldfish-model/blob/b60338cdfbccfd2783ada25473513f3b2a20ac5f/README.md) e sua [avaliação](https://github.com/google/elephant-goldfish-model/blob/b60338cdfbccfd2783ada25473513f3b2a20ac5f/docs/verification/egm-in-chat-evaluation.md). Commit de 22/12/2026, Apache 2.0. O repositório diz não ser produto com suporte oficial do Google.

**Comunidade** (relatos individuais, sem controle)
- [E1] [Building SQLite with a small swarm](https://kiankyars.github.io/machine_learning/2026/02/12/sqlite.html): 54,5% dos commits foram só coordenação.
- [E2] Reddit: [subagentes simulando trabalho](https://www.reddit.com/r/ClaudeCode/comments/1nigqa8/claude_code_subagents_simulating_work_major_risk/)
- [E3] Reddit: [análise de mais de 30 sessões](https://www.reddit.com/r/ClaudeCode/comments/1ufdi0d/analyzed_over_30_of_my_opus_ultra_code_sessions/)
- [E4] Reddit: [instruções do Opus 4.x que atrapalharam o Opus 5](https://www.reddit.com/r/ClaudeCode/comments/1v9lnio/fixed_my_opus_5_problems_by_rewriting/)
- [E5] GitHub: [dependências explícitas entre tarefas no Spec Kit](https://github.com/github/spec-kit/issues/1934). Pedido fechado; não verifiquei se foi adotado.
- [E6] Codacy: [Are agent swarms worth it?](https://blog.codacy.com/are-agent-swarms-worth-it/), síntese secundária de estudos.
- [E7] GitHub: [qualidade mínima do leitor revisor](https://github.com/google/elephant-goldfish-model/issues/569). Discussão aberta.

**Limites da pesquisa** — Dos artigos, li os resumos; só do P5 consultei trechos do texto completo. O Reddit bloqueou a leitura direta, então li as publicações pelo arquivo público PullPush, sem os comentários. Boa parte dos estudos usa modelos anteriores aos atuais. As fatias são inferências para o PromptLens; nenhuma fonte testou este aplicativo.
