# Progresso da evolução da V1

**Objetivo** · Executar E0 a E9 do [roadmap](../../roadmap/EVOLUCAO-V1.md), Android antes do Windows.
**Branch** · `feature/evolucao-v1-agentes`, a partir de `81d5a88`.

| Fase | Checkpoint | Estado |
|---|---|---|
| E0 | CPE0 | PASS · [Evidências](E0.md) |
| E1 | CPE1 | PASS · [Evidências](E1.md) |
| E2 | CPE2 | PASS · [Evidências](E2.md) |
| E3 | CPE3 | BLOCKED no aceite real, código pronto · [Evidências](E3.md) |
| E4 | CPE4 | BLOCKED no aceite real, código pronto · [Evidências](E4.md) |
| E5 | CPE5 | BLOCKED no aceite real, código pronto · [Evidências](E5.md) |
| E6 | CPE6 | BLOCKED no aceite real, código pronto · [Evidências](E6.md) |
| E7 | CPE7 | BLOCKED no aceite real, código pronto · [Evidências](E7.md) |
| E8 | CPE8 | BLOCKED no aceite real, código pronto · [Evidências](E8.md) |
| E9 | CPE9 | BLOCKED no aceite real, código pronto · [Evidências](E9.md) |

## Decisões

- Conversas em SQLite nativo, com o registro em JSON versionado e colunas de índice. Sem dependência nova.
- Módulos removidos da `main` só voltam se ligados a uma ação real.
- O adaptador Claude que imitava o cliente oficial foi removido. O app usa a API oficial com a chave da pessoa.
- Em 22/12/2026 o dono liberou a E8 antes do CPE7 e vai resolver as credenciais depois. CPE3 a CPE7 continuam BLOCKED até o aceite real.

## Dependências externas

| Checkpoint | O que falta |
|---|---|
| CPE3 | Projeto no Google Cloud com Drive API e Picker, cliente OAuth Android (pacote e SHA-1 do certificado) e uma conta Google de teste para o consentimento |
| CPE4 | `GITHUB_OAUTH_CLIENT_ID` público com device flow habilitado, ou token refinado de leitura, e um repositório privado de teste |
| CPE8 | Cliente OAuth do Google para computador, client ID do GitHub com device flow e a mesma chave da Anthropic. Detalhes em [E8](E8.md) |
| CPE5, CPE6 | Chave da API Anthropic e autorização para uma mensagem mínima por modelo |
