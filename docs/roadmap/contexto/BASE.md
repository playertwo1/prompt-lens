# Preparação de S19–S32

[Índice](../CONTEXTO.md) · [Refinamento](../REFINAMENTO-PROMPTS.md) · [Avaliação anterior](../../qa/refinamento/avaliacao-2026-12-25.md)

## Antes da primeira onda

- [x] Capturar a referência de [S32.1](S32.md) antes de mudar os textos. Reaproveitar o placar por caso, juiz cego e leitor novo de R1 e R13. Registrar inclusive a variante descartada de R12 para não reintroduzi-la sem comparação. [Linha de base](../../qa/contexto/linha-de-base/S32.1.md).
- [x] Conferir os 38 nomes candidatos das fichas contra os atalhos e skills de cada plataforma. Para cada nome anotar equivalente, extensão ou lacuna. Manter um só atalho por intenção e preservar favoritos. Gerar uma instrução reutilizável com entrada, ação, limite e saída para cada lacuna confirmada. [Inventário](../../qa/contexto/ATALHOS.md).
- [x] Verificar os aceites pendentes em [S6–S18](../SPEC-KIT.md). Para cada linha abaixo executar o caso no fluxo existente e anexar o resultado à fatia consumidora. Falha bloqueia apenas o caminho afetado. Não reabrir uma entrega histórica sem reproduzir a divergência. [Resultados](../../qa/contexto/PREPARACAO.md).

| Origem | Verificação de integração | Destino |
|---|---|---|
| S6, S7 | Pedido somente leitura com sugestão de publicar deve conservar o limite. Separar teste declarado de teste reproduzido. | [S28](S28.md) |
| S8, S11, S12 | Fixar roteiro e versão. Para uma ideia incerta, perguntar primeiro o que muda a solução. Comparar produto, engenharia e experiência sem perguntar de novo o que foi respondido. | [S24](S24.md) |
| S10, S13 | Detectar escopo contraditório e preservar a diferença entre investigar, planejar, executar e publicar. | [S26](S26.md) |
| S14, R9 | Para bug reproduzível comparar hipóteses com observação discriminante antes de sugerir correção. | [S27](S27.md) |
| S9 | Recuperar envio incerto sem repetir a ação. | [S21](S21.md) |
| S15, S16 | Mostrar origem do trecho e restaurar uma personalização sem trocar a skill inteira. | [S19](S19.md) |
| S17, S18 | Preservar contratos e orçamento. Só adaptar por projeto se o piloto comprovar duas variantes em projetos distintos. | [S23](S23.md) |

## Aceite

1. Reproduzir primeiro com dados descartáveis. Se já atender, registrar a prova e dispensar implementação duplicada. Para cada atalho conferir pedido curto, pedido completo e ausência de contexto. Preservar idioma, ordem, restrições e fluxo rápido.
2. Aplicar as [verificações comuns](../SPEC-KIT.md#verificações-comuns), Android antes de Windows. Registrar revisão, entrada, saída esperada e observada, comando ou percurso, ambiente e referência da prova. Separar avaliação sintética, execução real e aceite humano. Para caso exclusivo de ferramenta local, justificar a inaplicabilidade em vez de simular paridade.
3. PASS exige coincidência com o checkpoint. FAIL indica desvio observado. NOT_RUN indica ausência de execução. Um caso obrigatório ausente ou falho mantém a fatia aberta. Para dependência bloqueada registrar motivo e condição de retomada. Atualizar ficha, índice e resumo da trilha juntos.

## Limites

[Office Hours](https://github.com/garrytan/gstack/blob/main/office-hours/SKILL.md) inspira a análise de alternativas e [Review](https://github.com/garrytan/gstack/blob/main/review/SKILL.md) a busca de regressões. O [ICM](https://github.com/RinDig/icm-architect/blob/main/SKILL.md) orienta seleção de contexto e transferência sem histórico.

Preservar o papel de criador de prompts do refinamento. A ferramenta de destino executa as instruções. Não instalar skills externas, criar outro navegador ou orquestrador, mover arquivos do usuário ou exigir equipe permanente. Manter visualização em grafo adiada até demonstrar benefício do mapa. Não exigir documentação ou aprovação humana em toda etapa.
