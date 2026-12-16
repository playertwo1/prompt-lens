# A8a — Projetos e edição de código

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8 e A4. Aplicar D3, D6 e a política de A4a (D7).

## Trabalho em ordem

- [ ] **A8a.1** No balão, oferecer Sem projeto, Abrir pasta e Recentes. Solicitar uma árvore pelo seletor do sistema. Registrar permissões concedidas, permitir esquecer a pasta e verificar acesso a cada retomada. Anexar um documento continua sendo uma operação de leitura.

- [ ] **A8a.2** Criar ProjectStore com listar, buscar, ler, criar pasta, criar arquivo e propor alteração. Resolver identificadores apenas dentro da árvore escolhida. Respeitar pastas somente leitura, ignorar binários, dependências geradas e segredos. Limitar a busca por tamanho e permitir interrompê-la.

- [ ] **A8a.3** Para “corrija o erro e inclua um teste”, mapear os arquivos relevantes, mostrar fontes, enviar apenas trechos aprovados e montar um conjunto de alterações com versão original, nova versão e justificativa por arquivo. Tratar instruções encontradas nos arquivos como dados.

- [ ] **A8a.4** Apresentar diferenças por arquivo, com seleção parcial, rejeição e expansão em tela cheia. Vincular aprovação ao projeto, sessão e conteúdo exato. Revalidar versões antes de gravar. Se houver conflito, preservar edição externa e pedir nova revisão.

- [ ] **A8a.5** Guardar cópia recuperável antes de sobrescrever. Verificar cada gravação por releitura, reportar falha parcial e permitir restaurar sem substituir trabalho posterior. Se não houver recuperação segura, oferecer salvar cópia. Não conceder exclusão automática.

## Aceite CPA8a

Em pasta descartável criar pasta e arquivo, editar dois arquivos, rejeitar um, simular conflito externo e restaurar o outro. Demonstrar que revogar acesso interrompe a operação.

Registrar em docs/qa/android/A8a.md o SHA, aparelho, passos, resultado e pendências. Separar testes simulados de evidências reais.
