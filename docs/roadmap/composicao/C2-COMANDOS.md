# C2 — Descoberta e argumentos preservados

**Concluída (prova local)** · CPC2 · [Índice](../COMPOSICAO.md) · [Evidências](EVIDENCIAS.md) · [Registro CPC2](../../qa/composicao/C2/CPC2.md)

**Resultado** — Coleta e montagem chegam à mesma capacidade, preservando os argumentos e os limites do pedido.

**Pré-requisito** — CPC0, independente de C1.

## Trabalho em ordem

- [x] **C2.1** Comparar [classificação e busca](../../../crates/promptlens-core/src/context/ecosystem.rs) com [comando inicial](../../../crates/promptlens-core/src/prompts/command.rs) e [Command.kt](../../../android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/Command.kt). Resolver primeiro a grafia exata, depois o alias único dentro do tipo e escopo. Exibir as origens quando houver colisão.
- [x] **C2.2** Indexar SKILL.md em subpastas dentro das raízes permitidas. Conservar caminho, nome declarado e gatilho efetivo separados. Testar os três exemplos de presentation, o nome time-agent-pkt e uma segunda raiz agent-teams. Nunca misturar projetos aninhados por coincidência de nome.
- [x] **C2.3** Proteger os argumentos declarados, aspas, ordem e valores durante geração, refinamento e continuação. Preservar texto livre editável. Tratar argument-hint como ajuda visual. Manter a troca de prefixo quando a pessoa mudar explicitamente o modelo de enxame.
- [x] **C2.4** Testar /frontend-polish com /frontend:polish como único candidato, dois aliases concorrentes, comando isolado, desconhecido e $skill. Conferir que a coleta usa o corpo certo e que nenhum argumento vira instrução executada.
- [x] **C2.5** Nos testes da geração, encurtar um pedido condicionado sem perder a ordem, a exceção ou a autorização prévia. Para formatos rígidos comparar um exemplo mínimo com a versão sem exemplo. Descartar o exemplo se contaminar o resultado.

## CPC2

Uma mesma entrada nunca seleciona corpos diferentes entre coleta e montagem. Colisões não têm desempate silencioso. O caso de arquivo com espaço mantém aspas e ordem. Uma resposta curta continua curta. Nenhum comando é executado ao ser descoberto.

Registrar em `docs/qa/composicao/C2/` a revisão, o caso, o resultado esperado e observado e a evidência por cliente. Separar prova local, execução no destino e aceite humano. Usar NOT_RUN com motivo para o que não foi verificado.

[Comandos](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/best-practice/claude-commands.md) · [Agente de apresentações](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/.claude/agents/presentation-vibe-coding.md) · [Fidelidade](../../../crates/promptlens-core/src/fidelity.rs)
