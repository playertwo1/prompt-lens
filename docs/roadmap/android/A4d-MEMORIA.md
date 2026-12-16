# A4d — Memória local, histórico e modo privado

[Índice](../V2-ANDROID.md) · [D7, D10–D12](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A2 e A4. Definir o modo privado antes de persistir conversas. Integrar anexos com A3a e A3b.

## Trabalho em ordem

- [ ] **A4d.1** Em Biblioteca → Memória, separar Global, Projeto atual, Histórico e Favoritos. No balão oferecer Retomar, Nova sessão privada e Ver contexto. Indicar o projeto e o modo ativo por texto e ícone. Trocar de projeto não move conversas.
- [ ] **A4d.2** Criar armazenamento local versionado para sessões, mensagens, prompts, regras, decisões, tarefas, resumos e referências de documentos. Registrar ID, escopo, origem, revisão, datas, validade e vínculos com as fontes. Usar ID estável de projeto e separar conta e sessão remota. Nunca incluir credenciais ou aprovações de ferramentas na memória.
- [ ] **A4d.3** Permitir favoritar prompts e sessões, renomear, editar regras, corrigir decisões e acompanhar tarefas pendentes, concluídas ou canceladas. Distinguir regra global escolhida pelo usuário de informação específica do projeto. Promover conteúdo para Global só após revisão explícita.
- [ ] **A4d.4** Implementar busca local por texto, projeto, período, tipo e favoritos. Aplicar o escopo antes de produzir resultados, contagens ou trechos. Atualizar o índice ao editar, expirar ou excluir. Proteger banco, índice e arquivos derivados em armazenamento privado, com chaves protegidas pelo Keystore e exclusão de backup automático.
- [ ] **A4d.5** Em Configurações → Armazenamento (A4l), separar retenção de conversas, capturas tratadas, OCR e documentos. Exibir prazo e espaço ocupado. Oferecer manter apenas nesta sessão, prazo configurável ou até exclusão manual. Favoritar não estende o prazo silenciosamente. Distinguir vínculo de cópia local. Se a permissão expirar, solicitar nova seleção sem procurar outros arquivos.
- [ ] **A4d.6** Ao excluir, mostrar itens afetados. Remover cópias internas, miniaturas, índice e derivados exclusivos. Invalidar e recalcular resumos de fontes múltiplas sem o trecho excluído. Não apagar o documento original do usuário. Impedir que uma resposta atrasada recrie material excluído. Verificar vencimentos antes de consultar e ao reabrir o app.
- [ ] **A4d.7** No modo privado não consultar nem alimentar a memória persistente automaticamente. Impedir histórico, favoritos, indexação, resumos persistentes e restauração de conteúdo após morte do processo. Manter estado volátil ao recolher o balão. Ao encerrar, cancelar operações pendentes e descartar temporários. Explicar que o modo privado local não elimina dados já enviados ao provedor ou alterações feitas em arquivos.

## Aceite CPA4d

Usar dois projetos homônimos, duas contas e marcadores distintos. Confirmar isolamento de busca, favoritos e recentes. Avançar relógio de teste, reiniciar e verificar expiração inclusive no índice e nas miniaturas. Em sessão privada recolher, reabrir e encerrar. Procurar o marcador em banco, cache, registros e estado salvo. Testar migração com dados sintéticos sem perda de favoritos. Registrar evidências em docs/qa/android/A4d.md.
