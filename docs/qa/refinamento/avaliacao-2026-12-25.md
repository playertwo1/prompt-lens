# Avaliação de 25/12/2026: prompt-base atual contra versão enxuta

**Pergunta** · Um `base.txt` menor escreve prompts tão bons quanto o atual?

**Resposta** · A enxuta venceu mais comparações, mas a diferença não é conclusiva. Ela escreveu menos e acrescentou menos coisas não pedidas. Em contrapartida, perdeu nas tarefas maiores de código. O aplicativo continua com a versão atual.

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
- **A enxuta errou o idioma** em 2 das 3 respostas do pedido grande: deixou em inglês, num prompt em português, as duas frases que mandam terminar a tarefa inteira. O juiz não citou isso.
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

Os casos reais viraram testes em [fidelidade-casos.json](fidelidade-casos.json). O ajuste foi feito e medido nas mesmas respostas, então a taxa em textos novos continua desconhecida. Item sem origem não é sinônimo de erro: citar `package.json` pode ajudar.

## Não executado

- Medição dos sete modelos de enxame: NOT_RUN.
- Comparação com outros provedores: NOT_RUN.
