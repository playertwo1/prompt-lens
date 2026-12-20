# QA A4g — Importação pelo GitHub e atualização de skills

- **Versão / Escopo:** Marco 7 (`SkillGitHubImporter`)
- **Ambiente:** JVM Unit Tests com `MockWebServer` (`Marco7SkillsMcpTest.a4g_githubImportPreviewAndLocalConflictDetection`)

| Capacidade | Status | Evidência / Observação |
|---|---|---|
| Prévia obrigatória antes de instalar/atualizar | PASS | `previewFromGitHub` resolve SHA e retorna `SkillImportPreview` |
| Registro de origem (`owner/repo/ref/path/sha`) | PASS | Persistido em `GitHubSkillOrigin` |
| Detecção de conflito com edições locais | PASS | Lança `SkillConflictException` sem sobrescrever silenciosamente |
| Importação de repositório GitHub real | NOT_RUN | Sem rede/credenciais reais nesta suíte |
