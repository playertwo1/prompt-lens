# A8g — Releases, changelog e artefatos

[Índice](../V2-ANDROID.md) · [D3, D7, D12 e D13](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8d e A8f. Aplicar A4a antes de qualquer efeito externo.

## Trabalho em ordem

- [ ] **A8g.1** Listar versões, tags, prévias, rascunhos e artefatos. Separar download de release do artefato temporário de CI. Mostrar origem, validade, tamanho e checksum quando disponíveis. Nunca executar um arquivo baixado automaticamente.

- [ ] **A8g.2** Selecionar tag anterior e revisão alvo. Montar changelog editável com PRs, alterações, correções, incompatibilidades e links verificáveis. Sinalizar intervalo incompleto. Não incluir conteúdo privado de outros projetos.

- [ ] **A8g.3** Validar versão do projeto, tag existente, SHA, checks, regras de proteção e proveniência dos binários. Se a tag já aponta para outro commit, parar. Distinguir criar tag de publicar release. Avisar quando uma tag pode acionar automação de entrega.

- [ ] **A8g.4** Preparar prévia local. Para rascunho remoto, criação de tag e publicação, mostrar conta, repositório, visibilidade, versão, destino e anexos. Solicitar autorização específica para efeitos externos. Não substituir artefatos existentes nem publicar automaticamente na conclusão do CI.

- [ ] **A8g.5** Após interrupção, consultar release e anexos existentes antes de repetir. Conferir URL, estado, tag, commit e integridade dos arquivos. Registrar uploads incompletos sem marcar entrega concluída. Esta capacidade do produto não autoriza publicar o próprio PromptLens durante a implementação.

## Aceite CPA8g

Em dados sintéticos testar tag divergente, binário de outro SHA, upload interrompido e recusa. Usar repositório descartável autorizado para validar rascunho. Relatar publicação real separadamente se autorizada.

Registrar em docs/qa/android/A8g.md conta anonimizada, permissões, revisão, roteiro, resultados e limitações. Separar simulação, leitura real e escrita real. Não usar repositórios pessoais para ensaios destrutivos.
