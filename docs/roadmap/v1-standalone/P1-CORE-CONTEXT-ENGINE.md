# P1 — Motor de Contexto (`promptlens-core`)

**Estado:** Concluída 10/12. **Checkpoint:** CP1 (APROVADO). **Índice:** [V1-STANDALONE](../V1-STANDALONE.md).

**Resultado:** Todo o pipeline de coleta de contexto do fork `playertwo1/orca-enhance-prompt` portado para Rust puro em `promptlens-core::context`, assíncrono, cancelável e validado contra fixtures do plugin original.

**Pré-requisito:** CP0 aprovado.

## Subfases
- [x] **P1.1** Extrair fixtures de referência diretamente do fork `playertwo1/orca-enhance-prompt` em `docs/fork-reference/CONTEXT-SPEC.md` e `fixtures-eval.json`. (Anti-meta de qualidade)
- [x] **P1.2** Portar caminhamento de arquivos, `.gitignore` e árvore de projeto usando crate `ignore` com limites configuráveis e suporte a modo "Sem projeto". (D5, D8)
- [x] **P1.3** Portar detecção de stack, instruções do repositório (`AGENTS.md`, `CLAUDE.md`, regras locais) e ecossistema/skills. (D8)
- [x] **P1.4** Portar coleta Git assíncrona (`branch`, `status`, `diff`) com `CREATE_NO_WINDOW` no Windows. (D9)
- [x] **P1.5** Portar busca de relevância de código e máscara de segredos com itens selecionáveis e contagem exata (0 vazamentos). (D8)
- [x] **P1.6** Implementar cancelamento cooperativo + 39 testes determinísticos em `promptlens-core` (44 no workspace; nível `Deep` em ~500 arquivos: **~155 ms** em debug). (D2, Anti-metas)

## Aceite (CP1)
- `cargo test -p promptlens-core` passa 100%, incluindo testes de paridade dos 5 níveis de contexto contra as fixtures do fork.
- Coleta no nível 4 (`Deep`) em um repositório médio (~500 arquivos) completa em **< 500 ms** e respeita cancelamento imediato.
- Máscara de segredos detecta e redige chaves comuns (OpenAI, Anthropic, AWS, tokens Bearer, `.env`) com 0 vazamentos nos testes.
- O que NÃO pode ter acontecido: nenhuma dependência de `gpui` ou APIs Win32 dentro de `promptlens-core`; nenhum arquivo escrito dentro do repositório alvo.
