# A4l — Retenção, favoritos e limpeza seletiva

[Índice](../V2-ANDROID.md) · [D12 e D20](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4d. Usar o mesmo armazenamento do histórico e da memória. Esta fatia não depende do MCP.

## Trabalho em ordem

- [ ] **A4l.1** Em Configurações → Armazenamento mostrar espaço ocupado, limite escolhido, espaço disponível e data da última limpeza. Separar conversas, memórias e resumos, capturas tratadas, OCR, cópias de documentos, registros de atividade e cache. Contar uma cópia compartilhada uma única vez. Identificar referências externas sem contabilizá-las como arquivos removíveis.
- [ ] **A4l.2** Por categoria oferecer somente sessão, prazo em dias ou até exclusão manual. Exibir a data de vencimento. Proposta técnica — contar desde a última alteração de conteúdo, sem renovar por mera leitura. Antes de reduzir prazo, mostrar quantos itens existentes venceriam e pedir confirmação. Sem configuração explícita, não expirar automaticamente dados persistentes existentes.
- [ ] **A4l.3** Oferecer Preservar favoritos e mostrar quais itens ficarão protegidos. Distinguir a conversa favorita dos anexos com prazo próprio. Permitir proteger anexos individualmente. Ao desmarcar proteção de item vencido, mostrar a consequência antes de confirmar. O modo privado de A4d prevalece sobre qualquer preferência.
- [ ] **A4l.4** Permitir configurar o limite do armazenamento local. Ao atingir o limite, liberar cache regenerável e itens vencidos elegíveis. Não excluir automaticamente itens válidos para abrir espaço. Se ainda faltar espaço, oferecer limpeza seletiva ou continuar sem persistir o novo anexo. Informar o tamanho mínimo ocupado por itens protegidos.
- [ ] **A4l.5** Filtrar por projeto, categoria, período e tamanho. Mostrar prévia da seleção com quantidade, espaço estimado, itens protegidos e dependências. Exigir confirmação para exclusão manual. Revalidar a seleção antes de excluir. Nunca remover originais do aparelho, repositórios, credenciais ou arquivos remotos. Cancelar a prévia não produz alterações.
- [ ] **A4l.6** Reutilizar A4d.6 para limpar derivados e índice. Remover o arquivo compartilhado somente após o último vínculo autorizado ser removido. Não remover entradas em uso por tarefas ativas. Reavaliar ao concluir. Em interrupção retomar sem repetir exclusões nem alcançar itens criados depois da confirmação. Mostrar volume efetivamente liberado e falhas parciais.

## Aceite CPA4l

Com relógio simulado, criar dois projetos, uma sessão privada, uma conversa favorita e um documento compartilhado. Avançar até o vencimento exato, cancelar uma limpeza e confirmar outra. Testar limite menor que o volume protegido, retomada após interrupção e troca de prazo. Conferir originais, referências restantes, busca e resumos. Registrar resultados e medições em docs/qa/android/A4l.md.
