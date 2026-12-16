# A8 — Sessão móvel e documentos do celular

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — D3 confirmada e A4.

## Trabalho em ordem

- [ ] **A8.1** Criar o fluxo Sem projeto. Abrir o balão, melhorar e conversar usando só texto, sem exigir permissão de arquivos, computador ou pareamento.

- [ ] **A8.2** Em Anexar, abrir o seletor do Android pela Activity. Vincular a URI concedida à revisão atual. Se o usuário cancelar, retornar ao painel sem alterar o rascunho. Não solicitar acesso amplo ao armazenamento.

- [ ] **A8.3** Separar permissão de leitura, inclusão no contexto e envio ao provedor. Mostrar nome, tamanho, destino e prévia mascarada antes de enviar. Remover um chip deve retirar seu conteúdo do próximo payload.

- [ ] **A8.4** Exibir capacidades por conta. Desabilitar ferramentas que exijam CLI de desktop, ponte ou cliente incompatível. Nesta fatia, anexar não autoriza escrita. Implementar edição em A8a e separar autorizações para GitHub e execução local em A8b e A8c.

- [ ] **A8.5** Testar perda de rede durante um turno e troca entre Wi-Fi e dados móveis. Consultar o estado quando suportado. Caso contrário, informar incerteza e pedir confirmação antes de repetir. Preservar texto e contexto sem trocar de provedor.

- [ ] **A8.6** Exercitar arquivo removido, acesso revogado, troca de conta e tentativa de reutilizar anexo de outra sessão. Verificar que nenhuma URI ou conteúdo é transferido implicitamente entre contas.

## Aceite CPA8

Demonstrar no celular, sem PC, uma sessão só com texto e outra com documento selecionado. Conferir que o original ficou intacto, que o anexo removido não foi enviado e que não há dependência de um serviço intermediário próprio.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A8.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
