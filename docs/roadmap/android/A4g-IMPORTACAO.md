# A4g — Importação pelo GitHub e atualização de skills

[Índice](../V2-ANDROID.md) · [D7, D9 e D12–D15](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4f e A8d para a conexão GitHub real. Usar dados simulados enquanto A8d estiver pendente.

## Trabalho em ordem

- [ ] **A4g.1** Em Adicionar do GitHub, selecionar conta, repositório, referência e pasta. Resolver para SHA e listar apenas pacotes candidatos. Exibir proprietário, caminho, licença quando declarada e arquivos incluídos. Pedir somente acesso de leitura para importar.

- [ ] **A4g.2** Baixar a revisão selecionada para área temporária privada. Limitar quantidade e tamanho dos arquivos. Recusar caminhos fora da raiz, links externos e conteúdo inválido. Não seguir referências de rede nem executar scripts ou comandos de instalação.

- [ ] **A4g.3** Mostrar prévia de instruções e capacidades antes de ativar. Nome igual em outra origem cria conflito para resolução manual. Guardar repositório, caminho, SHA e resumo de integridade da revisão instalada. Não copiar credenciais para o pacote.

- [ ] **A4g.4** Ao buscar atualizações comparar revisão instalada e candidata. Mostrar diferenças de instruções, referências, comandos e ferramentas. Permitir atualizar, ignorar ou fixar versão. Exigir nova revisão para permissões adicionais. Uma atualização não amplia a autonomia concedida.

- [ ] **A4g.5** Instalar atomicamente após validação. Preservar edições locais em cópia separada e oferecer restauração da versão anterior. Sessões em curso continuam na revisão fixada. Se a origem ficar indisponível, não destruir a instalação local. Respeitar revogação de acesso e regras de retenção do projeto.

## Aceite CPA4g

Simular perda de rede durante atualização, referência movida, conflito local, script novo e reversão. Em repositório autorizado confirmar SHA e validar que a importação não efetuou escrita remota.

Registrar em docs/qa/android/A4g.md revisão, origem, aparelho, passos, resultados e limitações. Distinguir compatibilidade de leitura, composição de instruções e execução real das ferramentas.
