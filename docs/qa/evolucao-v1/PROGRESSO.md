# Progresso da evolução da V1

**Objetivo** · Executar E0 a E9 do [roadmap](../../roadmap/EVOLUCAO-V1.md), Android antes do Windows.
**Branch** · `feature/evolucao-v1-agentes`, a partir de `81d5a88`.

| Fase | Checkpoint | Estado |
|---|---|---|
| E0 | CPE0 | PASS · [Evidências](E0.md) |
| E1 | CPE1 | Implementada. Faltam provas visuais e fechamento da suíte |
| E2 a E9 | — | Não iniciadas |

## Decisões

- Conversas em SQLite nativo, com o registro em JSON versionado e colunas de índice. Sem dependência nova.
- Módulos removidos da `main` só voltam se ligados a uma ação real.
- O adaptador Claude que imita o cliente oficial não é ampliado. A E5 oferece a API oficial com chave do usuário.

## Dependências externas

| Checkpoint | O que falta |
|---|---|
| CPE3 | Cliente OAuth Android no Google Cloud (pacote e certificado) e uma conta Google de teste para o consentimento |
| CPE4 | `GITHUB_OAUTH_CLIENT_ID` público com device flow habilitado e um repositório privado de teste |
| CPE5, CPE6 | Chave da API Anthropic e autorização para uma mensagem mínima por modelo |
