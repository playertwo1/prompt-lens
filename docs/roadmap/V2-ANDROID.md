# V2 — PromptLens para Android

**Visual V2 aprovado · implementação não iniciada · 15/12/2026** · [Roadmap](../../ROADMAP.md) · [Decisões D1–D23](../questionario/2026-12-15-android.md)

[**Comece pelo plano consolidado e prompt de execução**](EXECUCAO-ANDROID.md) · 39 fatias · 253 tarefas · 10 marcos.

Usar o editor e comandar um agente completo pelo balão, com acesso a projetos autorizados, GitHub e tarefas locais isoladas quando compatíveis. Preservar o ícone e o design. Se uma rota OAuth for inviável, registrar o bloqueio por provedor e manter o restante utilizável.

| Fatia | Resultado | Aceite | Estado |
|---|---|---|---|
| [A0](android/A0-VIABILIDADE.md) | Validar cada agente no Android sem PC | CPA0 | Não iniciada |
| [A1](android/A1-BASE.md) | Aplicativo e identidade | CPA1 | Não iniciada |
| [A1a](android/A1a-NAVEGACAO.md) | Interface híbrida e navegação adaptativa | CPA1a | Não iniciada |
| [A2](android/A2-EDITOR.md) | Melhorar, revisar e entregar | CPA2 | Não iniciada |
| [A2a](android/A2a-INTEGRACAO.md) | Seleção, compartilhamento e balão | CPA2a | Concluída (simulado) |
| [A2b](android/A2b-TECLADO.md) | Teclado opcional e substituição segura | CPA2b | Concluída (simulado) |
| [A3](android/A3-BALAO.md) | Botão flutuante e painel sobre outros apps | CPA3 | Não iniciada |
| [A3a](android/A3a-CAPTURA.md) | Captura pontual, recorte e ocultação | CPA3a | Concluída (simulado) |
| [A3b](android/A3b-CONTEXTO.md) | OCR, documentos e perguntas sobre imagens | CPA3b | Concluída (simulado) |
| [A3c](android/A3c-PERSONALIZACAO.md) | Balão personalizável, gestos e redimensionamento | CPA3c | Concluída (simulado) |
| [A4](android/A4-SESSOES.md) | Sessões, autenticação e cancelamento | CPA4 | Não iniciada |
| [A4a](android/A4a-AUTONOMIA.md) | Autonomia por sessão e padrão por projeto | CPA4a | Concluída (simulado) |
| [A4b](android/A4b-CENTRAL.md) | Central de agentes, modelos e consumo | CPA4b | Concluída (simulado) |
| [A4c](android/A4c-ROTEAMENTO.md) | Roteamento avançado, reservas e fallback | CPA4c | Concluída (simulado) |
| [A4d](android/A4d-MEMORIA.md) | Memória local, busca e modo privado | CPA4d | Concluída (simulado) |
| [A4e](android/A4e-CONTINUIDADE.md) | Resumos e continuidade entre agentes | CPA4e | Concluída (simulado) |
| [A4f](android/A4f-BIBLIOTECA.md) | Biblioteca local e editor de skills | CPA4f | Concluída (simulado) |
| [A4g](android/A4g-IMPORTACAO.md) | Importação pelo GitHub e atualização de skills | CPA4g | Concluída (simulado) |
| [A4h](android/A4h-AGENTES.md) | Perfis personalizados, combinações e comandos do balão | CPA4h | Concluída (simulado) |
| [A4i](android/A4i-MCP-CATALOGO.md) | Central MCP, catálogo e importação | CPA4i | Concluída (simulado) |
| [A4j](android/A4j-MCP-CONEXOES.md) | Conexões remotas, autenticação e execução local | CPA4j | Concluída (simulado) |
| [A4k](android/A4k-MCP-PERMISSOES.md) | Permissões, histórico e integração MCP com agentes | CPA4k | Concluída (simulado) |
| [A4l](android/A4l-ARMAZENAMENTO.md) | Retenção, favoritos e limpeza seletiva | CPA4l | Concluída (simulado) |
| [A5](android/A5-CODEX.md) | Codex e conta ChatGPT | CPA5 | Validada (real no SM-S938B) |
| [A6](android/A6-CLAUDE.md) | Entrar com Claude via OAuth em Provedores de IA | CPA6 | Bloqueada (aguarda autorização da Anthropic) |
| [A7](android/A7-ANTIGRAVITY.md) | Antigravity e autorização Google | CPA7 | Bloqueada (OAuth proibido) |
| [A8](android/A8-AMBIENTE.md) | Sessão móvel e documentos do celular | CPA8 | Concluída |
| [A8a](android/A8a-PROJETOS.md) | Projetos e edição de código | CPA8a | Concluída |
| [A8b](android/A8b-GITHUB.md) | GitHub pelo celular | CPA8b | Concluída (simulado) |
| [A8c](android/A8c-TAREFAS.md) | Execução local isolada e aprovações | CPA8c | Concluída |
| [A8d](android/A8d-GITHUB-CENTRAL.md) | Contas, repositórios, issues e branches | CPA8d | Concluída (simulado) |
| [A8e](android/A8e-GITHUB-REVISAO.md) | Revisão de PRs, conflitos e auditoria antes do merge | CPA8e | Concluída (simulado) |
| [A8f](android/A8f-GITHUB-ACOES.md) | Actions, notificações e acompanhamento no celular | CPA8f | Concluída (simulado) |
| [A8g](android/A8g-GITHUB-RELEASES.md) | Releases, changelog e artefatos | CPA8g | Concluída (simulado) |
| [A8h](android/A8h-ORQUESTRACAO.md) | Planejamento e especialidades do enxame | CPA8h | Concluída (simulado) |
| [A8i](android/A8i-FILA.md) | Paralelismo, cotas e recuperação | CPA8i | Concluída (simulado) |
| [A8j](android/A8j-INTEGRACAO.md) | Isolamento, integração e auditoria independente | CPA8j | Concluída (simulado) |
| [A8k](android/A8k-PAINEL.md) | Painel do enxame e controles pelo balão | CPA8k | Concluída (simulado) |
| [A9](android/A9-ACEITE.md) | Validação integrada e entrega | CPA9 | Concluída (simulado) |

[Galeria refinada V2](../design/android/index.html) · [61 telas nos dois temas](../design/android/TELAS.md) · [Sistema visual e animações](../design/android/README.md) · V2 aprovada. A V1 foi removida da árvore rastreada e permanece disponível no histórico Git (commit `937567d`) apenas para comparação.

## Execução e evidências

Consulte a [ordem de integração](EXECUCAO-ANDROID.md#sequência-de-execução). Abra a fatia atual para executar e registrar o aceite. Para retomar uma entrega, confira a evidência antes de atualizar o estado acima. Comece por [A0](android/A0-VIABILIDADE.md) se não houver execução anterior.
