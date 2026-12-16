# A4b — Central de agentes e consumo

[Índice](../V2-ANDROID.md) · [Decisão D8](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4. Construir com adaptadores simulados identificados em debug. Validar cada integração real em A5–A7.

## Trabalho em ordem

- [ ] **A4b.1** Em Configurações → Central de agentes, agrupar contas por provedor. Oferecer adicionar, apelidar, testar, pausar, reautenticar e desconectar. Distinguir identidade por provedor, identificador estável e organização quando aplicável. Se o navegador devolver a mesma identidade, atualizar a conta existente sem duplicar cota.
- [ ] **A4b.2** Separar credenciais, capacidades, sessões e consumo por conta. Ao remover uma conta, cancelar renovação, limpar seus tokens, retirar das rotas e sinalizar projetos afetados. Ignorar respostas atrasadas. Não substituir a conta removida em conversa ativa.
- [ ] **A4b.3** Expor catálogos de modelo e esforço por conta e função (Melhorar ou Agente). Usar opções oficialmente suportadas e preservar identificadores originais. Ocultar o controle de esforço se inaplicável. Se o modelo salvo desaparecer, explicar o motivo e pedir nova seleção antes de usar um substituto.
- [ ] **A4b.4** No painel Consumo, exibir unidade, janela, limite, restante, próxima renovação, origem e horário da última leitura quando disponíveis. Distinguir cotas compartilhadas por organização ou modelo. Não somar janelas sobrepostas. Separar medições locais de uso das cotas oficiais. Indicar “Indisponível” ou “Desatualizado” em vez de inventar saldo.
- [ ] **A4b.5** Consultar sob demanda, ao conectar e após uso quando permitido. Agrupar leituras simultâneas, respeitar limites do serviço e conservar último valor com horário se falhar. Evitar consultas contínuas com balão recolhido. Não emitir prompts pagos para inferir saldo.
- [ ] **A4b.6** No balão, exibir destino efetivo e seletor compacto. A edição oferece “Só nesta sessão” e “Salvar para este projeto”. Precedência proposta — escolha da sessão, preferência do projeto e padrão geral. Separar configuração de melhoria e agente. Abrir detalhes de consumo em tela cheia.

## Aceite CPA4b

Usar duas contas sintéticas do mesmo provedor e uma de outro. Exercitar duplicata, token expirado, esforço ausente, modelo removido, saldo zero, cota desconhecida e falha na atualização. Conferir que desconectar uma conta não altera as demais. Anexar capturas dos dois temas e registrar resultados por capacidade em docs/qa/android/A4b.md. Multicontas real depende de validação com identidades autorizadas.
