# E7 — Aceite integrado Android

**Estado** · Código pronto, [aceite real BLOCKED](../../qa/evolucao-v1/E7.md) · **Checkpoint** CPE7 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Liberar a etapa Windows somente após validar Android.

**Pré-requisito** — CPE6 aprovado com evidência.

**Onde trabalhar** — App debug isolado, suítes app, core e codex e aparelho autorizado. Executar os comandos de BASE e guardar anexos sanitizados. [Balão](../../design/android/escuro/38.png).

## Fatias em ordem

- [ ] **E7.1 · Jornada principal** — Criar Atlas, vincular Drive e GitHub, explorar no Brainstorm, aprofundar no Grill Me e salvar decisões. Matar o processo, retomar no balão e gerar plano no editor. Executar Teamwork, corrigir uma objeção e salvar o resultado como prompt.

- [ ] **E7.2 · Resiliência** — Repetir sem rede, com modelo retirado, skill indisponível, permissão revogada e trabalhador interrompido. Conferir recuperação sem duplicação. Verificar ausência de dados privados após reinício.

- [ ] **E7.3 · Regressão V1** — Revalidar Melhorar sem skill, atalhos, biblioteca, compartilhamento, seleção, anexos, mascaramento, cancelamento, histórico e painel. Medir abertura de histórico grande e rolagem em aparelho real.

- [ ] **E7.4 · Revisão visual** — Executar critique, layout, typeset, animate e polish nos estados vazio, carregando, ativo, erro e retomado. Verificar temas, fonte ampliada, TalkBack, alvos de toque, teclado, janela estreita e movimento reduzido.

## Telas de referência

<a href="telas/escuro/A19.png"><img src="telas/escuro/A19.png" width="310" alt="Resultado revisado · escuro"></a> <a href="telas/claro/A19.png"><img src="telas/claro/A19.png" width="310" alt="Resultado revisado · claro"></a>

[Comparar temas](TELAS.html#A19) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E7.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Resultado revisado | [Abrir](telas/escuro/A19.png) | [Abrir](telas/claro/A19.png) |

## Aceite CPE7

- [ ] E1–E6 possuem provas rastreáveis e o cenário cruza duas inicializações com os mesmos IDs.
- [ ] Registrar resultados por dispositivo e provedor. Falta de credencial não equivale a aprovação.
- [ ] Anexar matriz de regressão, capturas e lista de desvios. Sem CPE7 não iniciar código Windows.

Registrar em `docs/qa/evolucao-v1/E7.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE7 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
