# E4 — Projetos e GitHub no Android

**Estado** · Código pronto, aceite real BLOCKED ([evidências](../../qa/evolucao-v1/E4.md)) · **Checkpoint** CPE4 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Selecionar arquivos de uma revisão identificável.

**Pré-requisito** — CPE3 aprovado com evidência.

**Onde trabalhar** — GitHubRepository, GitHubAccountStore, GitHubApiClient, GitHubProjectCache, KeystoreGitHubTokenStorage, GitHubScreen e LensApp. Preservar os fluxos de revisão e publicação existentes.

## Fatias em ordem

- [ ] **E4.1 · Autorização** — Ligar a interface ao fluxo de dispositivo existente com client ID público registrado. Revisar escopos atuais repo e read:user, preferir permissões mínimas de leitura de uma GitHub App quando viável. Mostrar conta e permissões antes de vincular.

- [ ] **E4.2 · Autenticação resiliente** — Respeitar interval, slow_down, expiração e recusa. Não registrar código temporário nem token. Cancelar consultas ao desconectar e ignorar resposta de conta anterior pelo epoch. Testar restauração do cofre.

- [ ] **E4.3 · Projeto e revisão** — Paginar repositórios autorizados, oferecer busca, branch, SHA e caminhos selecionados. Fixar por ID do repositório e da conta. Revalidar renomeações, branch removida e árvore truncada. Não baixar repositório inteiro.

- [ ] **E4.4 · Contexto seguro** — Usar fetchSelectiveFiles e guardar referência por projeto, conta, SHA e caminho. Bloquear travessia, binários, segredos e excesso de tamanho. Exibir diferenças entre revisões antes de atualizar o vínculo e reutilizar a prévia de E3.

- [ ] **E4.5 · Falha parcial** — Distinguir acesso revogado, limite de API, offline e item excluído. Não confundir erro com lista vazia. Permitir continuar com Drive se o usuário remover explicitamente a fonte ausente.

## Telas de referência

<a href="telas/escuro/A11.png"><img src="telas/escuro/A11.png" width="310" alt="Repositórios GitHub · escuro"></a> <a href="telas/claro/A11.png"><img src="telas/claro/A11.png" width="310" alt="Repositórios GitHub · claro"></a>

[Comparar temas](TELAS.html#A11) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E4.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Repositórios GitHub | [Abrir](telas/escuro/A11.png) | [Abrir](telas/claro/A11.png) |
| Arquivos por revisão | [Abrir](telas/escuro/A12.png) | [Abrir](telas/claro/A12.png) |

## Aceite CPE4

- [ ] Reabrir projeto com README de repositório privado de teste, comparar SHA e identificar no prompt somente o trecho escolhido.
- [ ] Trocar de conta durante download e comprovar descarte tardio. Simular 403 e 429 sem repetir indefinidamente.
- [ ] Desvincular localmente sem criar branch, commit, PR ou alteração remota.

Registrar em `docs/qa/evolucao-v1/E4.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE4 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
