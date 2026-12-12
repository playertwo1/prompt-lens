# Ideias para futuras versões do PromptLens

Pesquisa de 12 de dezembro de 2026, com a [v0.1.1](https://github.com/playertwo1/prompt-lens/releases/tag/v0.1.1) como referência. As propostas abaixo estão abertas para avaliação.

## O que corrigir primeiro

| Observação durante a preparação do README | Como validar uma correção |
| --- | --- |
| Na aba **Modelos**, o build de depuração encerrou com `hover style already set` ao abrir a tela com uma CLI configurada. A falha foi observada em uma cópia de demonstração. | Abrir a aba com zero, uma e várias CLIs nos builds de depuração e de produção. Trocar modelo e esforço e reabrir a tela. |
| A aba **Regras & Estruturas** exibiu identificadores como `rules.tab_rules` e `rules.new` no perfil em português. | Percorrer as duas abas em português e inglês, inclusive o estado vazio, e verificar se todos os controles têm rótulos legíveis. |
| No **Mini**, o nome do provedor de reserva ficou cortado a 150% de escala. | Priorizar o nome do modelo ativo, mostrar a cadeia completa ao passar o mouse e conferir os controles em 100%, 125% e 150%. |
| O seletor indica regras no Básico e status do Git no Padrão. A coleta de regras do projeto começa no Padrão e a de status no Profundo. | Gerar a descrição do seletor a partir dos mesmos critérios do coletor e comparar os cinco níveis em um repositório de teste. [Seletor](../crates/promptlens-app/src/views/shared.rs) · [Coletor](../crates/promptlens-core/src/context/mod.rs) |

## Recursos que vale experimentar

### 1. Mostrar o peso de cada item do contexto

O Repomix mostra a contagem de tokens de cada arquivo e do repositório inteiro. O PromptLens já estima o total, mas quem está prestes a enviar um pedido precisa saber o que pode remover. [Repomix](https://github.com/yamadashy/repomix)

**Primeiro recorte.** Exibir os caracteres de cada item, a estimativa total de tokens e um aviso nos trechos truncados. Atualizar o total ao desmarcar um item. Aproveitar a contagem que o motor já calcula em [fit_budget](../crates/promptlens-core/src/context/format.rs).

**Teste de aceite.** Em um projeto com um diff grande, identificar o item mais pesado, excluí-lo e confirmar que o texto enviado e a prévia concordam.

### 2. Transformar Quick Prompts em formulários curtos

O Espanso permite pedir valores ao usuário e oferecer listas de opções na expansão de textos. O mesmo mecanismo serviria para instruções que variam em poucos pontos. [Espanso no GitHub](https://github.com/espanso/espanso) · [Formulários do Espanso](https://espanso.org/docs/matches/forms/)

**Primeiro recorte.** Permitir que o autor de um snippet defina um campo de texto e uma escolha. Por exemplo, um atalho de revisão pode perguntar qual módulo revisar e oferecer os focos “regressão”, “desempenho” e “acessibilidade”.

**Teste de aceite.** O atalho preenche o rascunho sem chamada ao modelo. Cancelar preserva o texto anterior. Os snippets existentes continuam funcionando sem perguntas adicionais.

### 3. Comparar revisões antes de colar

O Prompt Optimizer oferece testes A/B e histórico de versões. No PromptLens, o primeiro ganho seria mostrar o que mudou na reformulação que o usuário já recebeu. [Prompt Optimizer](https://github.com/linshenkx/prompt-optimizer)

**Primeiro recorte.** Incluir **Ver alterações** no Workbench, com o original e a versão melhorada lado a lado. Destacar o que foi removido e permitir restaurar o original sem consumir outra chamada.

**Teste de aceite.** Se o rascunho contém “preserve os dados” e a reformulação omite essa restrição, a remoção fica visível antes da colagem.

### 4. Selecionar o estilo pelo teclado

O PromptRefiner oferece um atalho para trocar de estilo e cores para diferenciar instruções personalizadas. O PromptLens já tem estilos na barra e atalhos de snippets. [PromptRefiner](https://github.com/sprawf/PromptRefiner)

**Primeiro recorte.** Abrir uma busca de estilos dentro do compositor. Usar as setas para escolher e confirmar com Enter. Preservar a seleção do texto e evitar conflito com os oito slots.

### 5. Medir se uma mudança nas instruções melhorou o resultado

O promptfoo compara saídas de modelos para um conjunto de casos. O PromptLens já tem [casos de referência](fork-reference/fixtures-eval.json) e pode começar com exemplos sintéticos e verificações locais. [promptfoo](https://github.com/promptfoo/promptfoo)

**Primeiro recorte.** Comparar duas versões de uma estrutura com os mesmos pedidos de teste. Verificar a presença de restrições, o idioma e a preservação de nomes de arquivos. Manter qualquer avaliação que consuma uma API como opção explícita.

## Ordem sugerida

Corrigir as telas e alinhar o seletor com o contexto real. Em seguida, priorizar a prévia por item e os formulários locais, que aproveitam os dados e o fluxo de atalhos existentes. Deixar a comparação completa e a avaliação por modelos para depois de validar os casos sintéticos.
