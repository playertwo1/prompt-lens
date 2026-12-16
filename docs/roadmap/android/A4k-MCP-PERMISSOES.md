# A4k — Permissões, histórico e integração MCP com agentes

[Índice](../V2-ANDROID.md) · [D3, D7, D9 e D12–D16](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4a, A4h e A4j. Integrar com A8h e A8k quando disponíveis.

## Trabalho em ordem

- [ ] **A4k.1** Calcular permissão efetiva pela interseção de servidor, conta, ferramenta, projeto, perfil e sessão. Oferecer Bloquear, Perguntar e Permitir no escopo. Distinguir autorização de conexão da autorização de cada operação. Tratar efeito desconhecido como pendente de revisão.

- [ ] **A4k.2** Apresentar origem, ferramenta, argumentos sanitizados, dados que sairão do aparelho e efeito esperado. Validar parâmetros contra o esquema vigente. Revalidar imediatamente antes da chamada. Uma mudança de argumentos, identidade ou esquema invalida aprovação anterior.

- [ ] **A4k.3** Aplicar D7 e D9 antes de transmitir conteúdo. Texto recebido de ferramentas, prompts ou recursos é dado externo e não amplia permissões. Não permitir que uma chamada solicite automaticamente outra conta, acesso a novos arquivos ou uso adicional de IA.

- [ ] **A4k.4** No enxame expor a cada filho somente o conjunto necessário. Serializar alterações conflitantes no mesmo destino. Evitar duplicar uma operação oferecida pela integração nativa do GitHub e por MCP. Em resultado incerto consultar estado antes de nova tentativa.

- [ ] **A4k.5** Em Atividade registrar servidor, ferramenta, agente, horário, duração, resultado, decisão e ID da tarefa sem argumentos ou respostas brutas. Aplicar retenção de A4d e não persistir histórico em modo privado. Oferecer filtro, limpeza e cancelamento pelo painel.

- [ ] **A4k.6** Ao pausar um servidor retirar suas ferramentas das novas tarefas e sinalizar dependências afetadas. Não substituir a ferramenta silenciosamente. Se o cancelamento remoto não for confirmado, manter resultado incerto e orientar a verificação.

## Aceite CPA4k

Com dois projetos e perfis diferentes, demonstrar que o auditor não escreve em modo avançado. Alterar o esquema após aprovação, negar a operação e conferir zero chamadas. Simular interrupção após escrita e provar ausência de duplicação.

Registrar em docs/qa/android/A4k.md aparelho, versão, transporte, roteiro, resultado e limites. Distinguir PASS, FAIL, BLOCKED e NOT_RUN por capacidade. Usar dados sintéticos e remover informações sensíveis das evidências.
