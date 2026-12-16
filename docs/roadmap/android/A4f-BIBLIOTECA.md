# A4f — Biblioteca local e editor de skills

[Índice](../V2-ANDROID.md) · [D7, D9 e D12–D15](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A2 e A4d.

## Trabalho em ordem

- [ ] **A4f.1** Em Biblioteca separar Skills, Agentes e Quick Prompts. Permitir buscar por nome, comando, origem, categoria e compatibilidade. Incluir favoritas, recentes, duplicar, editar, desativar e remover. Manter os slots 1–8 do editor.

- [ ] **A4f.2** Representar skill por ID estável, nome, descrição, instruções, comando opcional, entradas, recursos necessários, origem e revisão. Separar os metadados internos do arquivo original. Uma skill descreve um procedimento. Um perfil de agente escolhe quem o realiza.

- [ ] **A4f.3** Criar editor Markdown com prévia, rascunho, validação de campos e histórico de revisões. Validar nomes e variáveis duplicadas, informar a linha do erro e preservar a última versão válida. Permitir testar a composição com dados fictícios sem enviar à IA.

- [ ] **A4f.4** Importar pelo seletor do Android um arquivo Markdown ou uma pasta com SKILL.md. Ler metadados declarativos quando presentes. Preservar campos desconhecidos sem executá-los. Oferecer mapeamento manual para arquivos sem descrição. Resolver referências relativas apenas dentro da pasta concedida.

- [ ] **A4f.5** Classificar cada revisão como compatível, parcial ou bloqueada. Listar referências ausentes, scripts e dependências de CLI, sistema ou serviço. Se o procedimento depender de um recurso indisponível, impedir execução integral. Permitir criar uma cópia adaptada com limitações explícitas.

- [ ] **A4f.6** Manter originais do usuário intactos. Ao remover, listar vínculos com projetos e perfis e permitir cancelar. Não trocar automaticamente por uma skill de mesmo nome. Não carregar instruções completas no contexto até a seleção.

## Aceite CPA4f

Importar exemplos sintéticos de Markdown simples, SKILL.md com referências e pacote com dependência de desktop. Testar duplicata, arquivo ausente, edição inválida, restauração e abertura offline. Demonstrar zero execução de scripts e zero envio durante a importação.

Registrar em docs/qa/android/A4f.md revisão, origem, aparelho, passos, resultados e limitações. Distinguir compatibilidade de leitura, composição de instruções e execução real das ferramentas.
