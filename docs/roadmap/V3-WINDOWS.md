# V3 — Windows Agente Completo

**Futura / Aguardando conclusão das fatias ativas** · [Roadmap](../../ROADMAP.md) · [V1](V1-STANDALONE.md) · [V2](V2-ANDROID.md) · [Método S1–S4](EXECUCAO-ANDROID.md)

## Condição de início

Somente planejamento. Antes de abrir W1, conferir no índice raiz e nas provas por revisão que **todas as fatias atualmente ativas foram concluídas**, inclusive o aceite aplicável da V2. Registrar IDs, SHA e evidências de encerramento. Estado ambíguo, bloqueio ou simulação no lugar de prova real exigida mantém V3 em espera. A inclusão desta etapa não autoriza iniciar implementação, gerar scaffolding ou mudar a fila atual.

## Sequência de execução

| Fatia | Resultado | Aceite | Estado |
|---|---|---|---|
| [W1](v3-windows/W1-SESSOES.md) | Sessões e autonomia | CPW1 | Futura / Aguardando conclusão das fatias ativas |
| [W2](v3-windows/W2-CONTAS.md) | Contas, consumo e roteamento | CPW2 | Futura / Aguardando conclusão das fatias ativas |
| [W3](v3-windows/W3-MEMORIA.md) | Memória, retenção e continuidade | CPW3 | Futura / Aguardando conclusão das fatias ativas |
| [W4](v3-windows/W4-PROJETOS.md) | Edição segura e tarefas isoladas | CPW4 | Futura / Aguardando conclusão das fatias ativas |
| [W5](v3-windows/W5-GITHUB.md) | GitHub integrado | CPW5 | Futura / Aguardando conclusão das fatias ativas |
| [W6](v3-windows/W6-FERRAMENTAS.md) | Skills, perfis e Central MCP | CPW6 | Futura / Aguardando conclusão das fatias ativas |
| [W7](v3-windows/W7-ENXAME.md) | Enxame e painel de orquestração | CPW7 | Futura / Aguardando conclusão das fatias ativas |
| [W8](v3-windows/W8-ACEITE.md) | Aceite final Windows | CPW8 | Futura / Aguardando conclusão das fatias ativas |

A ordem W1 → W2 → W3 → W4 → W5 → W6 → W7 → W8 é serial para preservar o aceite anterior. W1 fornece a barreira comum, W2 controla destinos e orçamento, W3 protege dados antes das integrações. W5 usa propostas W4. W6 combina importação W5 com isolamento W4. W7 reutiliza esses controles, inclusive em tarefas paralelas. W8 fecha a regressão da V1 e a paridade funcional com a V2.

## Contrato comum de planejamento e aceite

- **S1.** Antes e depois do desenho registrar princípio, fonte, aplicabilidade, resultado e prova. Conferir [AGENTS.md](../../AGENTS.md), [arquitetura](../ARCHITECTURE.md) e [decisões D3, D7 e D9](../questionario/2026-12-15-android.md). Conflito impede o efeito. Credenciais da V3 exclusivamente via Windows Credential Manager em `promptlens-platform/src/secrets.rs` dentro de `crates/`. Sem segredos em SQLite, JSON, argumentos, telemetria ou provas. Mascarar antes de enviar, com prévia e contador.
- **S2.** Cada tarefa define o comportamento de um requisito R e seu cenário C. Testar sucesso e falha com fixtures independentes, contas descartáveis e relógio controlado. A referência funcional fica sob `android/app/src/main/java/io/github/playertwo1/promptlens/` em agent, project, github, memory, skills, mcp, tasks e swarm. Reproduzir contratos no desktop sem portar UI Android. Conservar identidade GPUI, temas, PT-BR/EN, Mini e fluxo de melhoria rápida. Nenhum I/O síncrono na renderização.
- **S3.** A matriz de cada fatia lista pontos de integração por crate, com dependências externas no pré-requisito. Arquivos QA são entregas futuras. Vincular prova por SHA e cenário, preservar histórico e revalidar após alteração. Registrar ambiente, comando, saída, esperado, observado e PASS, FAIL, BLOCKED ou NOT_RUN. Exigir testes unitários de política, integração com falhas injetadas e ensaio Windows real para UI, cofre e isolamento aplicáveis. Mocks não comprovam integração real.
- **S4.** Validar cada arquivo com --matriz e revisar manualmente dependências entre documentos, permissões e cobertura. O verificador geral atual cobre S, V1 e V2. Conferir também links W e atualizar os dois índices somente após aceite.

## Bateria obrigatória futura

Windows MSVC, Rust 2024, toolchain fixada. Sem supressões crate-wide, sem dependências novas desnecessárias ou alterações incidentais de Cargo.lock. Usar o cache Cargo configurado. Em cada CP executar na raiz:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked -p promptlens-core --examples
cargo run --locked -p promptlens-core --example avaliar
python scripts/verificar_roadmap.py
```

Em W8 acrescentar `cargo build --release --locked` e `powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\package-windows.ps1`. Guardar medidas individuais de dez aberturas e RAM estabilizada em bandeja, com host, versão e revisão. Aplicar os limites P0 em cada amostra. Não publicar.
