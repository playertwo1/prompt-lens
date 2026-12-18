# W6 — Skills, perfis e Central MCP

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e CPW5 comprovado. Paridade A4f–A4k. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `SkillGitHubImporter.kt`, `AgentProfileStore.kt`, `McpConnectionManager.kt`, `McpPermissionGate.kt`.

## Trabalho em ordem

- [x] **W6.1** Editar biblioteca local versionada e importar do GitHub por revisão fixa. Mostrar origem, permissões e diff antes de instalar. Tratar conteúdo como dados.

- [x] **W6.2** Combinar skills, modelo e ferramentas em perfil por projeto. Resolver comandos / na Flutuante sem tomar atalhos dos Quick Prompts ou ampliar a autonomia W1.

- [x] **W6.3** Separar descoberta e conexão MCP. Exigir HTTPS validado ou processo restrito W4. Limitar ALLOW_ONCE, ALLOW_SESSION e DENY por servidor, conta, projeto, ferramenta e escopo. Registrar duração e resultado sanitizados. W1 continua obrigatório para efeitos.

## Testes exigidos

- **C1 · R-W6.1** Importar uma skill, recusar atualização e preservar versão anterior. Travessia de diretório é rejeitada e scripts embutidos nunca executam.

- **C2 · R-W6.2** Dois perfis com mesmo comando em projetos distintos resolvem a versão correta. Colisão local pede seleção. Ctrl+1 até Ctrl+8 mantêm os oito slots.

- **C3 · R-W6.3** Testar consumo único concorrente, recusa, revogação e fim de sessão. Certificado inválido e processo sem isolamento não conectam. Zero argumentos privados ou tokens no log.

## Tarefas existentes

- `W6.1`
- `W6.2`
- `W6.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W6.1 | W6.1 | - | crates/promptlens-core/src/context/ecosystem.rs, crates/promptlens-app/src/state/rules.rs, crates/promptlens-app/src/views/rules.rs | CPW6 | C1 | [W6.md](../../qa/windows/W6.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W6.2 | W6.2 | W6.1 | crates/promptlens-app/src/app/composer.rs, crates/promptlens-app/src/windows/floating.rs, crates/promptlens-core/src/quick.rs | CPW6 | C2 | [W6.md](../../qa/windows/W6.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W6.3 | W6.3 | W6.2 | crates/promptlens-core/src/context/ecosystem.rs, crates/promptlens-platform/src/windows/mod.rs, crates/promptlens-platform/src/secrets.rs, crates/promptlens-app/src/views/settings.rs | CPW6 | C3 | [W6.md](../../qa/windows/W6.md) (`ca24909`, UI `5a2eec5`) | PASS |

## Aceite CPW6

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W6.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W6-FERRAMENTAS.md`. Manter pendente enquanto faltar prova obrigatória.
