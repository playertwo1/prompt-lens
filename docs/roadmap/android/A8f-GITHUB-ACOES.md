# A8f — Actions, notificações e acompanhamento no celular

[Índice](../V2-ANDROID.md) · [D3, D7, D12 e D13](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8d e A4d para preferências persistentes. Aplicar A4a antes de qualquer efeito externo.

## Trabalho em ordem

- [ ] **A8f.1** Exibir workflows, execuções, tentativas, jobs, etapas, checks e artefatos por SHA. Separar aguardando, em execução, sucesso, falha, cancelado, ignorado e expirado. Não atribuir à revisão atual um sucesso de outro commit.

- [ ] **A8f.2** Para falha, localizar etapa, extrair trecho limitado e mascarado e vincular ao log. Distinguir hipótese de causa comprovada. Revisar antes de enviar à IA. Não executar comandos sugeridos por logs. Reexecutar, disparar ou cancelar workflow somente após verificar permissão, revisão, parâmetros e possíveis efeitos de implantação ou cobrança.

- [ ] **A8f.3** Permitir Acompanhar no balão para PR, issue ou execução. Guardar conta, repositório, ID remoto, revisão e condição de parada. Encerrar ao concluir a condição, cancelar, perder acesso ou atingir prazo escolhido. Em sessão privada não agendar acompanhamento persistente.

- [ ] **A8f.4** Enquanto a tela estiver ativa, atualizar sob demanda e com intervalo adaptativo. Em segundo plano usar trabalho periódico único por conta com rede disponível, agrupamento e recuo. Respeitar os [limites do WorkManager](https://developer.android.com/develop/background-work/background-tasks/persistent/getting-started/define-work) e os cabeçalhos da [API de notificações](https://docs.github.com/en/rest/activity/notifications). Não prometer entrega instantânea. Não exigir PC ou servidor próprio.

- [ ] **A8f.5** Distinguir caixa de entrada GitHub de verificações específicas de CI. Deduplicar por recurso, tentativa e transição. Avisar com texto discreto e link interno para o item correto. Se notificações Android forem negadas, conservar a caixa interna. Separar silenciar localmente de marcar como lida no GitHub.

- [ ] **A8f.6** Ao detectar falha, oferecer Analisar, Preparar correção e Abrir detalhes. Revalidar D7 e D9 antes de agir. Não executar nova chamada de IA, reexecução ou merge apenas porque uma notificação chegou.

## Aceite CPA8f

Testar perda de rede, modo de economia, retorno 304, limite de API, evento repetido, novo SHA e conta desconectada. Medir horário do evento e da detecção separadamente. Confirmar um alerta por transição e nenhuma escrita por monitoramento.

Registrar em docs/qa/android/A8f.md conta anonimizada, permissões, revisão, roteiro, resultados e limitações. Separar simulação, leitura real e escrita real. Não usar repositórios pessoais para ensaios destrutivos.
