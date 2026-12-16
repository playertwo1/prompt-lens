# A8h — Planejamento e especialidades do enxame

[Índice](../V2-ANDROID.md) · [D3, D7, D9, D12–D14](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4a–A4e, A4h e A8a. Coordenar no Android sem PC ou servidor intermediário próprio.

## Trabalho em ordem

- [ ] **A8h.1** Adicionar Iniciar enxame ao balão e à tela completa. Preservar conversa individual. Mostrar objetivo, projeto, revisão inicial, entregas, restrições e critérios de aceite editáveis antes de iniciar.

- [ ] **A8h.2** Criar um plano de tarefas com ID, papel, dependências, arquivos permitidos, saídas esperadas, ferramentas, orçamento e critério de conclusão. Rejeitar ciclos, subtarefas sem escopo e referências ausentes. O coordenador no celular valida o plano antes de despachar.

- [ ] **A8h.3** Disponibilizar perfis de arquitetura, implementação, testes, revisão e auditoria. Permitir ajustar instruções, conta, modelo e esforço conforme A4b. Integrar perfis e revisões fixadas de A4h. Usar apenas papéis necessários. Relatar quando a separação é entre sessões do mesmo modelo.

- [ ] **A8h.4** Definir contrato de entrega com revisão base, proposta de alteração, comandos executados, resultados, arquivos afetados, limitações e próximos passos. Marcar evidência ausente como NOT_RUN. Texto gerado não substitui o resultado de um teste.

- [ ] **A8h.5** Construir contexto mínimo por tarefa. Mostrar ao usuário o que cada destino receberá. Exigir confirmação de transferência conforme D9 e D12. Não delegar credenciais, aprovações ou a conversa inteira. Proibir que um filho crie novos agentes fora do plano aprovado.

- [ ] **A8h.6** Exemplo de referência — após diagnóstico, implementação e escrita dos testes podem avançar em paralelo em arquivos distintos. Integrar as duas propostas antes de executar os testes finais. Revisar e auditar a mesma revisão integrada. Se uma dependência falhar, bloquear apenas os descendentes.

## Aceite CPA8h

Com agentes simulados, rejeitar plano cíclico, testar uma ramificação independente e verificar que cada agente recebe apenas as fontes autorizadas.

Registrar em docs/qa/android/A8h.md aparelho, versão, roteiro, evidências sanitizadas e limitações. Separar simulação de execução real por provedor e distinguir PASS, FAIL, BLOCKED e NOT_RUN.
