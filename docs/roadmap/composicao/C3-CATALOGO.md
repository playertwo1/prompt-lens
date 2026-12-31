# C3 — Ativação contextual e conflitos

**Concluída (prova local)** · CPC3 · [Índice](../COMPOSICAO.md) · [Evidências](EVIDENCIAS.md) · [Registro CPC3](../../qa/composicao/C3/CPC3.md)

**Resultado** — Reduzir ativações indevidas e expor o método que cada escolha acrescenta.

**Pré-requisito** — CPC1 e CPC2.

## Trabalho em ordem

- [x] **C3.1** Separar resumo visível de condições de uso, contraexemplos, entradas, entrega e incompatibilidades. Manter a leitura de catálogos antigos, a origem, a versão e o digest de [SkillRef](../../../crates/promptlens-core/src/skills/catalog.rs).
- [x] **C3.2** Aplicar primeiro escopo, destino e forma de uso. Distinguir presença no menu de seleção pelo modelo e pré-carga pelo agente. Reaproveitar regras por caminho. Metadados de ferramentas não concedem permissões.
- [x] **C3.3** Comparar a seleção atual por resumo com uma lista curta local. Incluir casos positivos, negativos e ambíguos de cada uma das oito skills. Medir falsos positivos, omissões, nenhuma seleção correta e tamanho do contexto. Registrar quando uma referência não couber.
- [x] **C3.4** Revisar as oito skills conforme a [matriz de ativação](EVIDENCIAS.md#6-recomendações-para-skills). Em Combinado manter um responsável por entrega, fundir checagens repetidas e explicar conflitos que exigem escolha. Uma restrição explícita prevalece.
- [x] **C3.5** Oferecer exemplos e referências textuais escolhidos sob demanda, dentro de um orçamento conjunto. Não buscar links, seguir caminhos externos ou rodar scripts na importação. Uma segunda chamada de seleção precisa ser contabilizada e comparada com a opção local.
- [x] **C3.6** Confrontar as três capacidades propostas com [atalhos existentes](../../qa/contexto/ATALHOS.md). Começar como diagnóstico local ou extensão. Criar nova skill apenas se o gatilho e a saída forem distintos.

## CPC3

Catálogo legado continua utilizável. A prévia explica inclusões e exclusões, aceita nenhuma skill e aponta material omitido. Adotar o novo ranking apenas se reduzir erros no conjunto congelado sem perder casos obrigatórios. Caso contrário manter o ranking anterior e os diagnósticos.

Registrar em `docs/qa/composicao/C3/` a revisão, o caso, o resultado esperado e observado e a evidência por cliente. Separar prova local, execução no destino e aceite humano. Usar NOT_RUN com motivo para o que não foi verificado.

[Gatilhos e referências](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/tips/claude-thariq-tips-17-mar-26.md) · [Skill interna](https://github.com/shanraisshan/claude-code-best-practice/blob/c7b51261e3baf4d31fdaf348f8bdd6212460c3db/.claude/skills/weather-fetcher/SKILL.md)
