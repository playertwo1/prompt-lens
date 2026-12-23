# E9 — Regressão e aceite final

**Estado** · Código pronto, aceite real BLOCKED · [Evidências](../../qa/evolucao-v1/E9.md) · **Checkpoint** CPE9 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Documentar equivalência funcional e limites conhecidos.

**Pré-requisito** — CPE8 aprovado com evidência.

**Onde trabalhar** — Matriz cruzada dos checkpoints E1–E8. Usar referências visuais das duas plataformas e comandos de BASE. Não publicar nem modificar contas compartilhadas.

## Fatias em ordem

- [x] **E9.1 · Matriz** — Uma linha por habilidade, modo, fonte, catálogo, recuperação e fluxo legado. Colunas Android e Windows com build, status, prova, limitação e responsável. Comparar decisões e artefatos, sem exigir pixels idênticos.

- [x] **E9.2 · Dados** — Testar atualização a partir da V1 com perfil de laboratório, restauração de cópia, retenção, favoritos e modo privado. Interromper se houver perda, exposição ou duplicação de efeitos. Exercitar retorno à versão anterior em cópia.

- [ ] **E9.3 · Revisão final** — Conferir licenças, consentimento, limites de cota, catálogo por conta e acessibilidade. Anotar problemas adjacentes sem ampliar escopo. Vincular logs e imagens reais separados das referências de design.

- [ ] **E9.4 · Entrega** — Produzir relatório com resultado por plataforma, arquivos, pesquisa, situação 5.5, comandos e saídas, pendências externas e riscos. Manter itens sem evidência em aberto. Publicação e limpeza de dados ficam fora desta etapa.

## Telas de referência

<a href="telas/escuro/A19.png"><img src="telas/escuro/A19.png" width="310" alt="Resultado revisado · escuro"></a> <a href="telas/claro/A19.png"><img src="telas/claro/A19.png" width="310" alt="Resultado revisado · claro"></a>

[Comparar temas](TELAS.html#A19) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E9.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Resultado revisado | [Abrir](telas/escuro/A19.png) | [Abrir](telas/claro/A19.png) |
| Resultado revisado | [Abrir](telas/escuro/W09.png) | [Abrir](telas/claro/W09.png) |

## Aceite CPE9

- [ ] Cada critério tem prova nas duas plataformas ou impedimento explícito. Aceite integral requer todos os obrigatórios aprovados.
- [x] Repetir fluxo simples da V1 sem nenhuma conta adicional e verificar que os dados anteriores continuam legíveis.

Registrar em `docs/qa/evolucao-v1/E9.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE9 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
