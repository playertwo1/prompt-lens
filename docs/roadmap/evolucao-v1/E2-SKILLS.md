# E2 — Skills e entrevistas no Android

**Estado** · [Concluída](../../qa/evolucao-v1/E2.md) · **Checkpoint** CPE2 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Usar o mesmo roteiro no editor e na conversa.

**Pré-requisito** — CPE1 aprovado com evidência.

**Onde trabalhar** — skills/SkillModels.kt, SkillStore, AgentProfileStore, ui/screens/InicioScreen.kt, LibraryScreens, PayloadBuilder, AgentImprover e AgentScreens. [Importação](../../design/android/escuro/46.png).

## Fatias em ordem

- [x] **E2.1 · Catálogo e permissões** — Registrar identificador estável, versão, origem, licença, capacidades, idioma e compatibilidade. Separar instrução de ferramentas. Mostrar conflito de versão e prévia, sem executar scripts. Preservar perfis e skills locais.

- [x] **E2.2 · Entradas reais** — Habilitar Skills no Início, Biblioteca, conversa e balão. Exibir descrição, seleção, remover e desfazer. No editor gerar rascunho editável com diff. No chat ativar para o turno ou sessão. Um texto colado não ativa comandos nem autorizações.

- [x] **E2.3 · Questionário** — Usar a dinâmica do questionário do projeto. Ler contexto autorizado, listar lacunas e perguntar uma decisão por vez com recomendação e resposta livre. Persistir resposta, motivo e pendências antes de avançar. Permitir voltar, corrigir, pular, pausar e exportar decisões em Markdown.

- [x] **E2.4 · Grill Me** — Escolher a suposição de maior impacto, apresentar contraexemplo e pedir decisão. Ao mudar resposta anterior, marcar dependentes para revisão. Encerrar quando o usuário decidir ou as lacunas críticas tiverem resposta. Não inventar consenso.

- [x] **E2.5 · Brainstorm** — Explorar alternativas viáveis com as mesmas restrições, custo, risco e reversibilidade. Aceitar combinação ou rejeição. Transferir a opção escolhida para Questionário ou Planejar sem perder as descartadas.

- [x] **E2.6 · Planejar e revisar prompt** — Converter decisões em entregas, dependências, testes e critérios. Revisar ambiguidades e conflitos com o pedido original. Mostrar diferenças antes de salvar na biblioteca ou enviar. Uma revisão não substitui o original automaticamente.

## Telas de referência

<a href="telas/escuro/A03.png"><img src="telas/escuro/A03.png" width="310" alt="Catálogo de skills · escuro"></a> <a href="telas/claro/A03.png"><img src="telas/claro/A03.png" width="310" alt="Catálogo de skills · claro"></a>

[Comparar temas](TELAS.html#A03) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E2.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Catálogo de skills | [Abrir](telas/escuro/A03.png) | [Abrir](telas/claro/A03.png) |
| Questionário | [Abrir](telas/escuro/A04.png) | [Abrir](telas/claro/A04.png) |
| Grill Me | [Abrir](telas/escuro/A05.png) | [Abrir](telas/claro/A05.png) |
| Brainstorm | [Abrir](telas/escuro/A06.png) | [Abrir](telas/claro/A06.png) |
| Revisão do prompt | [Abrir](telas/escuro/A07.png) | [Abrir](telas/claro/A07.png) |

## Aceite CPE2

- [x] Começar no editor, escolher Brainstorm, levar a opção B ao Grill Me, interromper na segunda pergunta, retomar e gerar plano com pendência explícita.
- [x] Editar decisão anterior, conferir invalidação e gerar prompt sem duplicar instruções. Verificar também o caminho iniciado pelo chat.
- [x] Importar skill incompatível e comprovar que permanece inativa sem executar scripts.

Registrar em `docs/qa/evolucao-v1/E2.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE2 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
