# A8j — Isolamento, integração e auditoria independente

[Índice](../V2-ANDROID.md) · [D3, D7, D9, D12–D14](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8i, A8a e A8c. Aplicar A8e ao trabalhar com PRs. Coordenar no Android sem PC ou servidor intermediário próprio.

## Trabalho em ordem

- [ ] **A8j.1** Congelar a revisão de origem e registrar alterações locais preexistentes. Disponibilizar cópia privada de trabalho ou conjunto de alterações separado por agente. Se faltar espaço, serializar ou pausar. Nunca usar o projeto original como área de escrita concorrente.

- [ ] **A8j.2** Validar a lista de arquivos e a revisão de cada proposta. Impedir escrita fora do escopo. Se houver sobreposição, mostrar as duas versões e a base comum. Não escolher pelo último agente a terminar. Rejeitar proposta obsoleta ou refazê-la sobre a nova revisão.

- [ ] **A8j.3** Somente o coordenador aplica resultados integrados. Criar candidato em área descartável, atribuir identificador de conteúdo e executar verificações compatíveis de A8c. Preservar arquivos recusados e trabalho externo. Revalidar D7 antes de gravar ou enviar.

- [ ] **A8j.4** Abrir sessão de auditoria separada, sem permissão de edição. Fornecer requisitos, diferenças integradas e evidências brutas sanitizadas. Registrar o que foi reproduzido e o que foi apenas declarado. Se auditor independente estiver indisponível, manter auditoria pendente.

- [ ] **A8j.5** Vincular achados a arquivo, trecho, impacto e critério de aceite. Devolver correções ao responsável, limitar novas tentativas ao orçamento e invalidar pareceres após mudança do candidato. Auditoria aprovada não autoriza automaticamente merge nem publicação.

- [ ] **A8j.6** Consolidar um relatório com tarefas, custos conhecidos, alterações aceitas e rejeitadas, testes e pendências. Verificar novamente a revisão de destino antes de aplicar. Liberar cópias temporárias sem apagar originais nem resultados pendentes de recuperação.

## Aceite CPA8j

Simular duas alterações conflitantes e edição externa. Confirmar que nada é sobrescrito. Introduzir falha detectável, exigir correção e nova auditoria. Verificar que o candidato auditado coincide com o aplicado.

Registrar em docs/qa/android/A8j.md aparelho, versão, roteiro, evidências sanitizadas e limitações. Separar simulação de execução real por provedor e distinguir PASS, FAIL, BLOCKED e NOT_RUN.
