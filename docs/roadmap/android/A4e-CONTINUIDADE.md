# A4e — Resumos automáticos e continuidade entre agentes

[Índice](../V2-ANDROID.md) · [D5, D9 e D12](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4c e A4d. Integrar as referências de arquivos com A8a quando disponível.

## Trabalho em ordem

- [ ] **A4e.1** Gerar resumo incremental local ao encerrar uma sessão com memória ativa ou atingir o orçamento de contexto. Incluir objetivo, decisões confirmadas, pendências, arquivos e revisões, testes executados e próximos passos. Distinguir sugestões de decisões e tentativas de resultados. Não disparar chamada paga ou transferência a outro provedor para resumir.
- [ ] **A4e.2** Associar cada item à mensagem ou tarefa de origem. Reprocessar apenas revisões novas. Ignorar eventos duplicados, cancelados ou de sessões privadas. Se não houver evidência, marcar como desconhecido. Oferecer corrigir, remover e abrir a fonte. Uma resposta do agente não cria permissão nem regra global.
- [ ] **A4e.3** Ao retomar, mostrar última atividade, projeto, conta, tarefas e arquivos possivelmente desatualizados. Conferir revisão e acesso antes de reutilizar documentos. Se o provedor não retomar a conversa original, oferecer nova sessão com resumo revisado. Nunca repetir comandos, commits ou envios pendentes ao restaurar.
- [ ] **A4e.4** Compor a prévia conforme o nível de contexto de A2. Separar regras globais selecionadas, regras do projeto, resumo e anexos. Permitir desmarcar cada fonte, mostrar estimativa e avisar sobre cortes. Sinalizar decisões contraditórias para revisão. Nenhuma memória altera D7 ou D9.
- [ ] **A4e.5** Em Continuar com outro agente abrir nova sessão vinculada localmente à anterior. Mostrar conta de destino e resumo editável já filtrado. Excluir histórico bruto, anexos, tokens, identificadores remotos e aprovações. Confirmar cada transferência de contexto entre contas ou provedores. Revalidar o destino se o roteamento mudar. Cancelar preserva a origem sem enviar nada.
- [ ] **A4e.6** Criar cenário reproduzível com um teste falho, uma correção proposta e uma tarefa pendente. Simular uma semana, alterar o arquivo externamente e retomar. O resumo deve preservar a falha, sinalizar a divergência e manter a tarefa aberta. Testar também remoção de uma fonte após a prévia e antes do envio.

## Aceite CPA4e

Inspecionar o conteúdo enviado ao adaptador simulado. Só os itens revisados podem chegar ao destino. Recusar transferência deve gerar zero chamadas. Repetir com dois provedores autorizados quando disponíveis e registrar separadamente quaisquer limitações em docs/qa/android/A4e.md.
