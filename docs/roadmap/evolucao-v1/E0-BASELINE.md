# E0 — Diagnóstico e contratos

**Estado** · Concluída · [Evidências](../../qa/evolucao-v1/E0.md) · **Checkpoint** CPE0 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Fixar a linha de base e as fronteiras de dados.

**Pré-requisito** — nenhum. Trabalhar em perfil de teste e com dados sintéticos.

**Onde trabalhar** — Android em AppGraph, LensApp, EditorSession e SessionStore. Windows em state/agent.rs, state/enhance.rs e engine.rs. Conferir o [questionário Android](../../questionario/2026-12-15-android.md), D6 e D12–D20.

## Fatias em ordem

- [x] **E0.1 · Mapa de alcance** — Seguir Início → Melhorar, Biblioteca → prompt, Agentes → conversa, balão → sessão e Projetos → contexto. Para cada ação distinguir tela acionável, componente isolado, simulação debug e adaptador real. Comparar com Workbench e janela flutuante.

- [x] **E0.2 · Amostra reproduzível** — Criar dois projetos Atlas e Boreal, duas contas sintéticas e uma conversa privada. Registrar antes/depois da reinicialização e o que chegou ao provedor simulado. Nunca copiar bases reais.

- [x] **E0.3 · Contratos** — Definir exemplos JSON versionados de sessão, decisão de entrevista, referência de fonte, catálogo por conta e plano com dependências. Incluir versão desconhecida e campos extras. Compartilhar exemplos entre Kotlin e Rust sem exigir um runtime comum.

- [x] **E0.4 · Regressão inicial** — Registrar as suítes indicadas em BASE, versões de SDK e Rust, falhas anteriores e disponibilidade das contas. Separar evidência local da integração real. Não alterar a numeração histórica P, A ou W.

## Telas de referência

<a href="telas/escuro/A00.png"><img src="telas/escuro/A00.png" width="310" alt="Editor com Brainstorm · escuro"></a> <a href="telas/claro/A00.png"><img src="telas/claro/A00.png" width="310" alt="Editor com Brainstorm · claro"></a>

[Comparar temas](TELAS.html#A00) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E0.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Editor com Brainstorm | [Abrir](telas/escuro/A00.png) | [Abrir](telas/claro/A00.png) |

## Aceite CPE0

- [x] A tabela identifica cada ação, seu ponto de entrada e o armazenamento efetivo.
- [x] Duas execuções com os mesmos dados produzem a mesma ordem de eventos e nenhum efeito remoto.

Registrar em `docs/qa/evolucao-v1/E0.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE0 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
