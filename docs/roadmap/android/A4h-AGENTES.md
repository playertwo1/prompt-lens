# A4h — Perfis personalizados, combinações e comandos do balão

[Índice](../V2-ANDROID.md) · [D7, D9 e D12–D15](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A3, A4a–A4c e A4f. Integrar ao enxame em A8h sem depender da importação remota.

## Trabalho em ordem

- [ ] **A4h.1** Criar perfil com nome, ícone, função, instruções, modelo, esforço, ferramentas permitidas, skills ordenadas e projetos associados. Permitir clonar perfis predefinidos e restaurar padrões. Referenciar contas por ID sem duplicar credenciais.

- [ ] **A4h.2** Calcular permissões efetivas pela interseção entre projeto, sessão, perfil e capacidades disponíveis. Um perfil de auditor somente leitura continua sem escrita no modo avançado. A troca de perfil invalida aprovações que dependiam do anterior.

- [ ] **A4h.3** Oferecer seleção manual e automática por projeto. Priorizar comando explícito, depois regra de projeto e então correspondência com descrição. Mostrar motivo e permitir retirar sugestões. Se houver empate ou instruções incompatíveis, pedir escolha. Não disparar fluxos equivalentes em duplicidade.

- [ ] **A4h.4** Combinar skills em etapas com entradas e saídas explícitas. Exemplo — diagnóstico produz hipótese e teste reproduzível, revisão avalia a alteração. Bloquear ciclos, variáveis ausentes e estouro de orçamento. Mostrar prévia final, origem e versão de cada instrução antes do envio.

- [ ] **A4h.5** No balão e no editor, abrir sugestões ao digitar /. Oferecer /review, /audit, /bug, /design, /roadmap, /plan, /test, /pr, /release e /swarm como atalhos iniciais editáveis. Comando desconhecido permanece texto. Conteúdo colado, OCR ou respostas de IA nunca disparam comandos automaticamente.

- [ ] **A4h.6** Aplicar /review sobre a seleção ou alteração escolhida. /test abre o plano de execução de A8c. /pr e /release abrem prévias de A8b e A8g. /swarm abre o plano de A8h. Digitar um atalho não constitui autorização para executar efeitos externos.

- [ ] **A4h.7** Fixar perfil e revisões por tarefa no enxame. Mostrar especialidade, skills ativas e recursos indisponíveis em A8k. Respeitar modo privado e D9 ao trocar de conta. A memória guarda referências às versões quando permitido, sem ativar instruções antigas silenciosamente.

## Aceite CPA4h

Criar um auditor somente leitura, combinar duas skills e iniciar pelo balão. Verificar escolha automática, colisão de comandos e bloqueio de escrita. Atualizar uma skill durante execução e comprovar que somente a próxima tarefa usa a revisão nova.

Registrar em docs/qa/android/A4h.md revisão, origem, aparelho, passos, resultados e limitações. Distinguir compatibilidade de leitura, composição de instruções e execução real das ferramentas.
