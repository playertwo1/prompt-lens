# Avaliação de 25/12/2026: prompt-base atual contra versão enxuta

**Pergunta** · Um `base.txt` menor escreve prompts tão bons quanto o atual?

**Resposta** · A enxuta venceu mais comparações, mas a diferença não é conclusiva. Ela escreveu menos e acrescentou menos coisas não pedidas. Em contrapartida, perdeu nas tarefas maiores de código. O aplicativo continua com a versão atual. Uma terceira versão, medida depois, perdeu para a atual ([segunda rodada](#segunda-rodada-terceira-versão-v3)).

## Condições

| Item | Valor |
|---|---|
| Aplicativo | 0.3.9 |
| Versão A | `base.txt` atual, 7.207 caracteres, SHA-256 `fd71daede0ec` |
| Versão B | [base-enxuta.txt](base-enxuta.txt), 2.722 caracteres, SHA-256 `468d68f1694f` |
| Casos | 20 pedidos sintéticos de [casos-melhorar.json](casos-melhorar.json), 3 repetições |
| Geração | `claude-opus-5-5`, esforço médio, pelo Claude Code |
| Juiz | `claude-sonnet-5-6`, sem saber qual versão é qual, com a ordem alternada |
| Chamadas | 180 (120 de geração e 60 de juiz), sem erro de provedor |
| Consumo | Cerca de 257 mil tokens, estimados pelo tamanho dos textos. Não inclui o raciocínio interno do modelo |

Comando, com o arquivo de perfis fora do repositório:

```
avaliar --live --profiles-file perfis.json --profile gera --judge-profile juiz --base-b docs/qa/refinamento/base-enxuta.txt --repeat 3 --timeout 240 --cases docs/qa/refinamento/casos-melhorar.json --json-out relatorio.json --confirmar
```

A rodada foi dividida em quatro processos, com cinco casos cada.

## Resultado

| Medida | Atual (A) | Enxuta (B) |
|---|---|---|
| Comparações vencidas, de 60 | 22 | 31 |
| Casos vencidos por maioria, de 20 | 7 | 10 |
| Verificações automáticas | 164 de 168 | 163 de 168 |
| Tamanho médio da resposta | 1.399 caracteres | 1.073 caracteres |
| Respostas com acréscimo sem origem no pedido | 20 de 60 | 4 de 60 |

Houve 6 empates e 1 resposta do juiz fora do formato. Três casos ficaram sem maioria.

- **A enxuta foi melhor** em plano, números e URLs, comando `/tdd`, comando de terminal e bug em inglês (3 de 3 em cada).
- **A atual foi melhor** em exportação e texto citado com injeção (3 de 3), e em pedido grande, refatoração, bug com erro e feature em inglês (2 de 3).
- **A enxuta errou o idioma** em 4 respostas, 2 delas no pedido grande: deixou em inglês, num prompt em português, as duas frases que mandam terminar a tarefa inteira. O juiz não citou isso. A atual também errou, em 5 respostas (ver a segunda rodada).
- **As duas falharam** no limite de 1.500 caracteres do caso "vago", em todas as repetições.

## Limites

- Com 10 casos a 7, o placar pode ser acaso (teste do sinal, p ≈ 0,63).
- O juiz preferiu a primeira posição 30 vezes e a segunda 23. A ordem alternada reduz esse efeito, mas não o elimina.
- O juiz é um modelo da mesma família do gerador. Não houve revisão humana.
- Foi medido o texto do prompt, não o trabalho do agente que o recebe.
- Os casos não trazem contexto de projeto. O resultado pode mudar com arquivos reais.

## Conferência de fidelidade (R5)

As mesmas 120 respostas passaram pela conferência local, sem chamadas novas.

| Momento | Respostas com achado | Leitura manual |
|---|---|---|
| Antes do ajuste | 39 | As 3 perdas acusadas eram falsas. Parte dos acréscimos também era, como `README.md` num pedido que dizia "README" |
| Depois do ajuste | 24 | Todos os achados são itens que não estavam no pedido |

Os casos reais viraram testes em [fidelidade-casos.json](fidelidade-casos.json). O ajuste foi feito e medido nas mesmas respostas, então a taxa em textos novos só aparece na [segunda rodada](#fidelidade-em-textos-novos). Item sem origem não é sinônimo de erro: citar `package.json` pode ajudar.

## Segunda rodada: terceira versão (v3)

A v3 ([base-v3.txt](base-v3.txt), SHA-256 `58599504bb19`) junta a enxuta às regras de tarefa grande da atual. Mesmos casos, modelos, repetições e comando, com `--base-b docs/qa/refinamento/base-v3.txt`. Foram 180 chamadas, sem erro de provedor, e cerca de 271 mil tokens estimados.

| Medida | Atual (A) | v3 (B) |
|---|---|---|
| Comparações vencidas, de 60 | 35 | 21 |
| Casos vencidos por maioria, de 20 | 13 | 4 |
| Verificações automáticas | 164 de 168 | 166 de 168 |
| Tamanho médio da resposta | 1.348 caracteres | 967 caracteres |
| Respostas com acréscimo sem origem no pedido | 17 de 60 | 3 de 60 |

Houve 4 empates, e 3 casos ficaram sem maioria. **A v3 não substitui a atual.**

- **A atual foi melhor** em 13 casos, com 3 de 3 em proibição e plano. Nas razões que li, o juiz citou critérios de pronto e verificação mais completos.
- **A v3 foi melhor** em correção curta, refatoração, bug com erro e comando de terminal, sempre por 2 de 3.
- **As falhas automáticas** foram de tamanho: caso "vago" nas duas versões e uma vez "texto-ui" na atual.
- **A diferença está no limite** (teste do sinal por caso, p ≈ 0,049). Como é a segunda candidata testada nos mesmos casos, isso não conta como prova forte. As duas rodadas não comparam a enxuta com a v3 diretamente.

### Defeito na versão atual: frases em inglês

O `base.txt` pede as duas frases de "terminar tudo" no idioma do prompt, mas as mostra em inglês. O modelo às vezes copia. Contagem nas respostas a pedidos em português:

| Versão | Respostas com a frase em inglês |
|---|---|
| Atual, primeira rodada | 5 de 54 |
| Atual, segunda rodada | 5 de 54 |
| Enxuta | 4 de 54 |
| v3 | 0 de 54 |

A v3 diz de forma explícita para nunca deixar frase em inglês num prompt em outro idioma. Depois desta rodada, a versão atual recebeu uma instrução equivalente, no `base.txt` e no Android (`4af4b50`).

#### Confirmação da correção (`fd71daede0ec` vs `bf744a5a0621` / `4af4b50`)

- **Escopo:** os 6 casos em português em que o erro apareceu (`feature-exportar`, `revisao`, `pedido-grande`, `refatoracao`, `vago`, `comando-terminal`), 3 repetições cada (18 execuções válidas, 54 chamadas efetivas: 2 execuções iniciais antes do limite de 5h + 16 execuções às 21:45 somando 48 chamadas e ~103.889 tokens nos 3 lotes faltantes), mesmo gerador (`claude-opus-5-5`) e juiz (`claude-sonnet-5-6`).

| Medida | Antes (`fd71daede0ec`) | Depois (`bf744a5a0621` · `4af4b50`) |
|---|---|---|
| Respostas com frases em inglês | 8 de 18 | **0 de 18** |
| Comparações vencidas no juiz cego (de 18) | 8 (2 empates) | 8 (2 empates) |
| Verificações automáticas | 39 de 42 | 39 de 42 |
| Tamanho médio da resposta | 2.268,6 caracteres | 2.268,7 caracteres |

- **Resultado:** a correção eliminou as frases em inglês na amostra (**8/18 → 0/18**: `feature-exportar` 3/3 → 0/3, `refatoracao` 2/3 → 0/3, `revisao` 2/3 → 0/3, `pedido-grande` 1/3 → 0/3), sem perda de qualidade no juiz cego (8–2–8), sem regressão nas asserções (39/42) e com o mesmo tamanho médio. **Correção confirmada e mantida.**

### Fidelidade em textos novos

A conferência da R5 acusou 18 das 60 respostas da atual e 3 das 60 da v3. Foram 20 respostas com itens que não estavam no pedido e 1 com perda. A perda era alarme falso: o pedido dizia para não enviar nada de verdade nos testes, e a resposta manteve isso com outras palavras. É a primeira taxa medida em respostas que não serviram para ajustar as regras: 1 alarme falso de perda em 120. Os acréscimos não foram classificados como úteis ou ruins.

### R12 (2ª etapa) — Regra de bloqueio com prova no estilo `Review`

- **Escopo:** 6 casos em [casos-revisao-r12.json](casos-revisao-r12.json) (3 PT, 3 EN), 3 repetições cada (18 execuções, 54 chamadas, ~106.753 tokens), comparando `Style::Review` original (`A`) vs com frase adicional de bloqueador/dúvida/decisão (`B`), `claude-sonnet-5-6` em geração e juiz cego.
- **Resultado:** **A 11 × 3 B** (4 empates; asserções 42/42 em ambas).
  - Por caso: `r12-pt-decisao-registrada` (A 3–0 B), `r12-pt-bloqueio-com-prova` (A 2–1 B), `r12-pt-migracao-sem-editar` (1–1–1), `r12-en-stated-decision` (A 1–0 B, 2 empates), `r12-en-evidence-only-blocker` (A 3–0 B), `r12-en-readability-and-tests` (1–1–1).
- **Decisão:** 2ª etapa **reprovada e revertida**; mantida apenas a 1ª etapa da R12 nos 3 modelos de enxame com verificador.

### Piloto R13 — Teste do leitor novo cego (`--fresh-reader`)

- **Escopo:** 12 pares congelados em [leitor-novo-casos.json](leitor-novo-casos.json) (24 prompts: 12 fiéis + 12 com desvio semântico invisível à R5, validado por teste unitário), 3 repetições cada (72 execuções, 144 chamadas, ~101.800 tokens), `claude-sonnet-5-6`.
- **Critério congelado:** detecção ≥ 70%, alarme falso ≤ 10%, zero execuções inválidas.
- **Resultado:** **DETECÇÃO 100,0% (36/36)** · **ALARME FALSO 0,0% (0/36)** · **0 inválidos** → **PASSOU**.
- **Decisão:** implementado o botão opcional **"Leitor novo"** sob demanda após Melhorar no Windows e no Android (`289f56f`), sem alterar nem reenviar o prompt sozinho.

### R1 / R6 — Medição dos 7 modelos de enxame e comparação enxuto vs detalhado

- **7 modelos de enxame** (escala 0–10 pelo juiz `claude-sonnet-5-6` sobre os casos da fixture `enxame-casos.json`): `investigacao_com_fatias` (7/10, 813 chars), `paralelo_2_workers` (4/10, 1.237 chars), `entre_modelos_2` (4/10, 1.254 chars), `boost_enxuto_com_fatias` (4/10, 225 chars), `subagente_antigravity_research` (4/10, 368 chars), `reparo_1_completo` (3/10, 1.227 chars), `teamwork_enxuto_com_fatias` (2/10, 544 chars). As notas baixas refletem o objetivo sintético curto de 3 palavras da fixture ("Refatorar o login"), enquanto fronteiras de arquivo e protocolos de verificação foram elogiados.
- **Comparação cega R6 (3 repetições cada, ordem alternada):**
  - **Boost:** **Enxuto 3 × 0 Detalhado** (225 vs 472 chars, −52%).
  - **Teamwork:** **Enxuto 3 × 0 Detalhado** (544 vs 625 chars, −13%).

### Pedido que voltava quase igual (26 e 27/12/2026)

- **Defeito reproduzido:** com a base anterior (`bf744a5a0621`), "pode começar pelo windows e depois use o emulador no android" voltou com 57 a 82 caracteres na maioria das execuções, quase a mesma frase.
- **Tentativas:** a 1ª regra nova exagerou (até 2.408 caracteres, juiz 3 × 12); a 2ª acertou o tamanho, mas não mudou o pedido acima. A 3ª (`6dcc9d1e0b8f`) foi mantida.
- **Condições:** `claude-opus-5-5` médio na geração, `claude-sonnet-5-6` como juiz cego, [casos-continuacao.json](casos-continuacao.json) com 3 repetições. Seis casos (`n-*`) foram escritos antes da medição da 3ª regra e não serviram para ajustá-la. Um desligamento do PC interrompeu parte das execuções; os seis casos afetados foram refeitos por inteiro.
- **Tamanho em mensagens com trabalho novo:** de 60–507 para 509–1.539 caracteres. Uma das 24 execuções ainda voltou quase igual (64 caracteres).
- **Respostas curtas** ("sim, pode seguir", "manda ver", "gostei mais da segunda", "opção 2"): continuam curtas, até 83 caracteres.
- **Juiz cego nessas mensagens:** prefere a base anterior na maioria dos casos, por achar proporcional devolver a frase quase intacta. A decisão segue o relato do dono, que pediu mais alteração, e não o juiz.
- **Pedidos comuns** (20 de [casos-melhorar.json](casos-melhorar.json), 1 repetição): nova 13 × 5 anterior, 2 empates, sem piora nas asserções. Com uma repetição, serve só para afastar piora grande.
- **Consumo de todas as rodadas:** 317 chamadas, cerca de 542 mil tokens.

## Não executado

- Comparação com outros provedores além do Claude CLI local: NOT_RUN.
