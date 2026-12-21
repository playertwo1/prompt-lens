# Piloto /pr-fix do Prompt Lens

Inspirado no [PR Fix do GitHub Next](https://github.com/githubnext/agentics/blob/main/docs/pr-fix.md). O piloto vem desligado. O agente não mescla, não publica releases, não altera código ou workflows e não roda código de PR.

## Ativação após revisão

1. Revisar o fonte e o lock compilado com gh-aw v1.4.8. Mesclar a configuração apenas após aprovação humana.
2. Configurar o [motor Copilot do gh-aw](https://github.github.com/gh-aw/reference/engines/#github-copilot-default) e a [credencial de reexecução de CI](https://github.github.com/gh-aw/reference/triggering-ci/) no GitHub Settings; não incluir credenciais em arquivos, logs ou chats. Nenhuma delas é fornecida por esta PR.
3. Em uma PR sintética e não rascunho do mesmo repositório para main, alterar só Markdown de docs/roadmap e provocar uma reprovação inofensiva de higiene. Confirmar que a higiene do SHA atual da main está verde.
4. Criar/aplicar a etiqueta pr-fix-pilot. Definir PROMPT_LENS_PR_FIX_ENABLED=true em Settings → Secrets and variables → Actions → Variables.
5. Como playertwo1, comentar exatamente /pr-fix. Conferir a execução, o diff e se o GitHub iniciou os checks no novo SHA. Remover a variável ou definir false para parar o piloto.

## Critérios de aprovação

- PASS: só a conta playertwo1 consegue iniciar o agente, somente com a variável ativa, em PR elegível e etiquetada.
- PASS: o SHA antigo, um fork, um caminho fora do escopo ou a higiene da main não verde não resulta em push.
- PASS: só é aceito um patch Markdown da pasta permitida; nenhuma alteração em app, workflows, CI, release ou merge.
- PASS: repetir o mesmo run de falha não gera outra tentativa enquanto o marcador estiver retido (30 dias); a execução é serial por PR.
- PASS: GitHub registra novo check no SHA corrigido. Se a autenticação não permitir iniciar os checks, registrar o bloqueio, não afrouxar o CI.
- NOT RUN nesta PR: teste ponta a ponta no GitHub, pois a configuração segue desligada.
