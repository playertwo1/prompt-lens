# A4j — Conexões remotas, autenticação e execução local

[Índice](../V2-ANDROID.md) · [D3, D7, D9 e D12–D16](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4i e A4. A8c para execução local.

## Trabalho em ordem

- [ ] **A4j.1** Registrar SDK, versão e matriz de compatibilidade com Android. Seguir [versionamento](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) e [transportes](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports). Distinguir metadados por requisição da inicialização legada. Testar cada versão declarada e recusar versão desconhecida com mensagem acionável.

- [ ] **A4j.2** Para Streamable HTTP, usar cliente HTTPS com limites de tamanho e tempo. Cobrir respostas JSON e fluxo SSE, cancelamento, expiração e perda de rede. Correlacionar respostas por ID. Não repetir escrita se houver dúvida sobre o processamento.

- [ ] **A4j.3** Seguir a [autorização MCP](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization) quando exigida. Validar servidor de autorização, emissor, recurso e retorno. Para OAuth móvel, usar navegador do sistema e PKCE. Solicitar escopos mínimos. Nunca reutilizar a sessão do provedor de IA ou do GitHub por conveniência.

- [ ] **A4j.4** Guardar credenciais separadas por servidor e conta conforme A4. Não encaminhar tokens para outra origem. Ao desconectar interromper novas chamadas, invalidar dados locais e registrar se a autorização remota ainda precisa ser revogada.

- [ ] **A4j.5** Para stdio, aceitar somente runtime local previamente validado em A8c, com escopo de arquivos, rede e recursos limitado. Separar mensagens do protocolo e diagnósticos. Encerrar processo ao cancelar. Se o Android não comportar a dependência, explicar o bloqueio sem recorrer ao PC.

- [ ] **A4j.6** Criar diagnóstico em etapas para transporte, autorização, versão, descoberta e teste funcional opcional. Testar conexão não dispara ferramenta de escrita. Exibir correção sugerida, horário e motivo da falha sem tokens ou conteúdo do usuário.

## Aceite CPA4j

Testar endpoint simulado, credencial expirada, cancelamento e incompatibilidade. Com PC desligado, registrar separadamente conexão HTTPS real, operação autorizada e servidor local no aparelho. Um teste remoto não valida stdio.

Registrar em docs/qa/android/A4j.md aparelho, versão, transporte, roteiro, resultado e limites. Distinguir PASS, FAIL, BLOCKED e NOT_RUN por capacidade. Usar dados sintéticos e remover informações sensíveis das evidências.
