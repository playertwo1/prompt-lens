# A4c — Roteamento e fallback

[Índice](../V2-ANDROID.md) · [Decisões D5, D7, D8 e D9](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4a e A4b. A autonomia de ferramentas e a autorização para compartilhar contexto são independentes.

## Trabalho em ordem

- [ ] **A4c.1** Criar uma lista ordenável de destinos autorizados por projeto e função. Cada entrada identifica provedor, conta, modelo e esforço compatível. Permitir desativar, reordenar e testar a decisão sem enviar dados. Oferecer seleção fixa ou automática. Seleção fixa indisponível pausa o envio.
- [ ] **A4c.2** Antes do primeiro envio automático, filtrar por autorização, sessão válida, capacidades exigidas (inclusive imagens e limites de anexos de A3b), restrições do serviço e disponibilidade conhecida. Aplicar as regras de reserva e classificação abaixo antes de selecionar. Não interpretar cota desconhecida como esgotada ou ilimitada. Mostrar destino e motivo na prévia. Não contornar restrições do provedor.
- [ ] **A4c.3** Se não houver candidato, manter rascunho e indicar motivos por destino. Separar autenticação vencida, modelo incompatível, limite temporário e indisponibilidade. Respeitar Retry-After. Um erro 429 isolado não comprova esgotamento da assinatura.
- [ ] **A4c.4** Se houver falha após o envio, consultar o estado antes de tentar outra rota. Não repetir automaticamente turnos com execução incerta, resposta parcial ou efeito externo. Em recusa comprovada antes do processamento, propor o próximo destino sem repetir candidatos. Permitir nova tentativa automática no mesmo provedor apenas para pedido inicial sem histórico nem anexos, com contas explicitamente autorizadas para essa função e reenvio habilitado. Nos demais casos, pedir confirmação. A troca de provedor sempre exige prévia e confirmação conforme D5 e A4.6.
- [ ] **A4c.5** Ao confirmar troca, mostrar o conteúdo sanitizado que sairá do aparelho. Abrir sessão independente sem transferir tokens, identificador remoto, histórico, anexos ou aprovações anteriores. Incluir apenas o contexto escolhido para o novo envio. Preservar a conversa de origem.
- [ ] **A4c.6** Registrar motivo, horário, destino abreviado e resultado de cada tentativa sem credenciais ou prompts. No balão oferecer Ver detalhes, Cancelar e Escolher destino. Cancelar interrompe toda a fila de tentativas.

- [ ] **A4c.7** Em Central → Roteamento, criar, duplicar, desativar e restaurar regras. Separar Melhorar de Agente. Exibir a origem de cada configuração herdada. Permitir definir faixas de tarefa, modelos preferidos, esforço e prioridade por conta. O usuário pode corrigir a classificação antes do envio. Não enviar o prompt a outro serviço para classificá-lo.
- [ ] **A4c.8** Incluir simulador local com saldo, horário de renovação, tarefa e falha sintéticos. Mostrar candidatos em ordem, motivos de exclusão e quando será necessária confirmação. Salvar a versão da regra usada na decisão. Antes de enviar, revalidar autorização e saldo conhecido, inclusive se outra sessão acabou de usar a mesma conta.

## Ordem de decisão proposta

1. Resolver preferência da sessão, depois do projeto e por fim global. Uma preferência não amplia o conjunto autorizado. Uma seleção fixa não muda sozinha de destino.
2. Filtrar pelas capacidades obrigatórias e pela política de compartilhamento. Separar as opções por tipo de tarefa. Exemplo configurável — revisão textual usa modelo econômico, análise de vários arquivos usa modelo mais capaz. Não elevar esforço ou custo sem regra autorizada.
3. Configurar reserva por janela de cota na unidade informada pelo serviço. Bloquear seleção automática quando o saldo estiver no piso ou abaixo dele em qualquer janela aplicável. Se houver previsão confiável de consumo, avaliar o saldo projetado. Sem previsão, informar que uma única tarefa pode ultrapassar a reserva. Compartilhar a mesma leitura entre contas que consomem uma cota comum.
4. Com reserva ativa e leitura ausente ou vencida, tentar atualizar uma vez. Se continuar desconhecida, retirar da escolha automática e oferecer decisão manual. Sem reserva, exibir a incerteza. Nunca converter tokens locais em porcentagem de assinatura.
5. Ordenar por prioridade explícita. Entre destinos de mesma prioridade, permitir preferir a renovação mais próxima com data conhecida. Desempatar pela ordem salva. Se todos forem excluídos, preservar o pedido e indicar a próxima renovação conhecida.
6. Separar autorização de rota e de conteúdo. Permitir desativar fallback, restringir ao mesmo provedor ou listar provedores alternativos em ordem. Antes de cruzar provedores, mostrar conta, modelo, esforço, custo conhecido ou desconhecido, texto e anexos selecionados. Recusar encerra a tentativa sem enviar dados.

## Casos de referência para testes

| Entrada sintética | Resultado esperado |
|---|---|
| A com 15% e piso de 15%, B com 40% e mesmo piso | Selecionar B |
| A com 16%, consumo projetado confiável de 2 pontos e piso de 15% | Excluir A |
| A e B empatadas, B renova antes, desempate por renovação ativo | Selecionar B |
| A com saldo semanal suficiente e janela curta esgotada | Excluir A |
| A com saldo vencido e reserva ativa, atualização falha | Solicitar decisão manual se não houver alternativa |
| Modelo fixo indisponível, outro modelo disponível | Pausar sem substituição |
| Alternativa de outro provedor, usuário recusa | Nenhum envio ao destino alternativo |

## Aceite CPA4c

Com relógio e provedores simulados, testar ordem personalizada, conta pausada, cota zero, cota desconhecida, retorno da conexão, destino duplicado e todos indisponíveis. Simular timeout após criação de PR e provar ausência de segundo envio. Recusar troca e conferir zero chamadas ao destino alternativo. Registrar em docs/qa/android/A4c.md os destinos esperados e observados e separar validação real de simulação.
