# A4i — Central MCP, catálogo e importação

[Índice](../V2-ANDROID.md) · [D3, D7, D9 e D12–D16](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4d e A4h.

## Trabalho em ordem

- [ ] **A4i.1** Em Biblioteca → MCP separar Servidores, Ferramentas e Atividade. Exibir origem, transporte, conta, projetos vinculados, compatibilidade e última verificação. Oferecer cadastrar, editar, testar, pausar, desconectar e remover. O cadastro começa desativado.

- [ ] **A4i.2** Permitir cadastro manual de URL HTTPS ou seleção de runtime local compatível. Importar arquivo JSON escolhido pelo usuário. Mapear entradas reconhecidas de mcpServers e declarar formatos efetivamente testados. Sinalizar campos desconhecidos, nomes repetidos, variáveis ausentes e dependências de desktop. Não alterar o arquivo de origem.

- [ ] **A4i.3** Mostrar prévia por entrada antes de salvar. Descartar valores secretos do arquivo e solicitar configuração pelo fluxo próprio. Não expandir variáveis, executar comandos, baixar pacotes, iniciar login ou contatar servidores durante a importação. Tratar argumentos e cabeçalhos como potencialmente sensíveis.

- [ ] **A4i.4** Separar definição do servidor, credencial, política de acesso e catálogo descoberto. Usar ID estável do servidor e nome original da ferramenta para evitar colisões. Trocar destino ou identidade invalida permissões, catálogo e aprovações anteriores.

- [ ] **A4i.5** Depois de conectar, listar ferramentas com paginação, descrição, parâmetros e disponibilidade. Mostrar recursos e prompts somente se suportados. Atualizar a lista sob demanda e ao receber aviso compatível. Marcar ferramentas novas ou alteradas para revisão antes do uso.

- [ ] **A4i.6** Conectar o catálogo à biblioteca de skills. Uma skill com dependência ausente deve indicar qual servidor ou ferramenta falta. No balão, exibir ferramentas permitidas para o perfil ativo. Usar exemplos sintéticos até comprovar integração real com cada serviço.

## Aceite CPA4i

Importar configuração mista com endpoint válido, entrada local incompatível, segredo fictício e nomes repetidos. Conferir zero chamadas e zero processos durante a importação. Testar remoção e duas ferramentas homônimas de servidores diferentes.

Registrar em docs/qa/android/A4i.md aparelho, versão, transporte, roteiro, resultado e limites. Distinguir PASS, FAIL, BLOCKED e NOT_RUN por capacidade. Usar dados sintéticos e remover informações sensíveis das evidências.
