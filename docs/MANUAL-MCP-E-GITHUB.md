# Manual Prático para Iniciantes — Central MCP & GitHub API no PromptLens

> **Para quem é este guia?** Para qualquer pessoa — mesmo sem experiência técnica — que queira entender **o que são MCP e GitHub API**, **por que eles existem** e **como usar os dois no PromptLens (Android e Windows)** em poucos minutos, com segurança total.

---

## Sumário

1. [Visão geral em 30 segundos](#1-visão-geral-em-30-segundos)
2. [Parte 1 — Central MCP (Model Context Protocol)](#2-parte-1--central-mcp-model-context-protocol)
   - [O que é MCP? (Analogia do cabo USB-C)](#21-o-que-é-mcp-analogia-do-cabo-usb-c)
   - [Como funciona no PromptLens](#22-como-funciona-no-promptlens)
   - [Passo a passo: conectando seu primeiro servidor MCP](#23-passo-a-passo-conectando-seu-primeiro-servidor-mcp)
   - [Os 3 níveis de permissão (você sempre no controle)](#24-os-3-níveis-de-permissão-você-sempre-no-controle)
   - [Exemplos prontos de uso no dia a dia](#25-exemplos-prontos-de-uso-no-dia-a-dia)
3. [Parte 2 — Integração com GitHub API](#3-parte-2--integração-com-github-api)
   - [O que é a GitHub API? (Analogia do controle remoto)](#31-o-que-é-a-github-api-analogia-do-controle-remoto)
   - [Passo a passo: gerando seu Token seguro no GitHub](#32-passo-a-passo-gerando-seu-token-seguro-no-github)
   - [Como conectar no PromptLens (Android e Windows)](#33-como-conectar-no-promptlens-android-e-windows)
   - [Fluxo diário: da ideia ao Pull Request sem medo](#34-fluxo-diário-da-ideia-ao-pull-request-sem-medo)
   - [Travas automáticas de segurança](#35-travas-automáticas-de-segurança)
4. [Galeria visual do app em ação](#4-galeria-visual-do-app-em-ação)
5. [Solução rápida de problemas (FAQ)](#5-solução-rápida-de-problemas-faq)

---

## 1. Visão geral em 30 segundos

<p align="center">
  <img src="design/promptlens-arquitetura-3d.svg" alt="Arquitetura do PromptLens com MCP e GitHub" width="100%">
</p>

| Recurso | Em palavras simples | O que você ganha |
|---|---|---|
| **Central MCP** | "Tomada universal" para plugar ferramentas externas na IA (Notion, banco de dados, agenda, servidor próprio) | A IA deixa de apenas conversar e passa a **consultar e agir** em ferramentas reais, sempre pedindo sua permissão |
| **GitHub API** | "Controle remoto seguro" dos seus projetos no GitHub | Você lê arquivos, propõe correções, cria branches, abre Pull Requests e confere testes **pelo celular ou pelo Windows**, sem risco de quebrar a `main` |

---

## 2. Parte 1 — Central MCP (Model Context Protocol)

### 2.1 O que é MCP? (Analogia do cabo USB-C)

Imagine uma inteligência artificial comum: ela só sabe o que você **digita ou cola** na conversa. Ela não consegue olhar suas notas, seu banco de dados ou um sistema interno da sua empresa.

O **MCP (*Model Context Protocol*)** é como um **cabo USB-C universal para IAs**:
- Antes do MCP, cada aplicativo precisava criar uma integração diferente para cada serviço.
- Com o MCP, qualquer serviço que fale o padrão MCP pode ser "plugado" no PromptLens com **uma URL HTTPS e um token**.
- A IA enxerga automaticamente a lista de ferramentas disponíveis naquele servidor (por exemplo: `buscar_notas`, `criar_tarefa`, `consultar_pedido`) e **pede a sua aprovação** antes de usar qualquer uma delas.

### 2.2 Como funciona no PromptLens

```mermaid
sequenceDiagram
    actor Voce as Você (PromptLens)
    participant Agente as Agente de IA
    participant Gate as Trava de Permissão (MCP Gate)
    participant Server as Servidor MCP (HTTPS)

    Voce->>Agente: "Veja minhas tarefas abertas de hoje"
    Agente->>Gate: Pede para chamar ferramenta `listar_tarefas`
    Gate->>Voce: Mostra nome da ferramenta e parâmetros (sem segredos)
    Voce->>Gate: Escolhe: Permitir 1 vez / Sessão / Negar
    Gate->>Server: Envia chamada JSON-RPC 2.0 sobre HTTPS + Token do Cofre
    Server-->>Agente: Retorna a lista real de tarefas
    Agente-->>Voce: Responde organizado e registra log sanitizado
```

### 2.3 Passo a passo: conectando seu primeiro servidor MCP

1. **Consiga os 2 dados do servidor MCP:**
   - **URL HTTPS** (obrigatório começar com `https://` — conexões `http://` inseguras são bloqueadas automaticamente).
   - **Token de acesso (Bearer)**, se o servidor exigir autenticação.
2. **Abra a Central MCP no PromptLens:**
   - **No Android:** abra o app → menu **Ferramentas / Central MCP** → toque em **Adicionar servidor**.
   - **No Windows (`v0.3.0+`):** abra o Workbench → pressione **`Alt+7`** (**Agentes**) → **Contas e ferramentas** → sub-aba **Skills & MCP**.
3. **Preencha os campos:**
   - **Nome amigável:** ex. `Meu Notion` ou `Servidor da Empresa`.
   - **URL:** ex. `https://mcp.seudominio.com/rpc`.
   - **Token:** cole o token (ele é salvo **somente no cofre criptografado** do Android Keystore ou Windows Credential Manager — nunca aparece em logs).
4. **Teste a conexão:**
   - O PromptLens valida o certificado HTTPS e lista as ferramentas disponíveis.
   - Pronto! Agora o agente pode sugerir o uso dessas ferramentas quando você pedir algo relacionado.

### 2.4 Os 3 níveis de permissão (você sempre no controle)

O PromptLens **nunca** deixa a IA sair executando ferramentas MCP escondida. Toda chamada passa pela trava `McpPermissionGate`:

| Opção | O que faz | Quando usar |
|---|---|---|
| **Permitir uma vez (`ALLOW_ONCE`)** | Autoriza **somente aquela chamada exata**. Se a IA tentar chamar de novo, pergunta novamente. | Ações que alteram dados (criar tarefa, enviar mensagem, atualizar registro). |
| **Permitir nesta sessão (`ALLOW_SESSION`)** | Autoriza aquela ferramenta enquanto a conversa atual estiver aberta. Ao fechar ou trocar de sessão, expira. | Leituras repetidas (buscar notas, consultar documentação). |
| **Negar (`DENY`)** | Bloqueia a chamada na hora e incrementa o contador de chamadas bloqueadas no painel. | Quando a IA pediu algo que você não queria. |

### 2.5 Exemplos prontos de uso no dia a dia

- **Produtividade:** *"Use o MCP do Notion para buscar minhas anotações da reunião de ontem e transforme em 5 tarefas curtas."*
- **Suporte / Operação:** *"Consulte no MCP de tickets os 3 chamados mais antigos sem resposta e rascunhe uma resposta educada para cada um."*
- **Desenvolvimento:** *"Consulte o MCP de documentação interna e verifique qual é o padrão de erro da nossa API de pagamentos."*

---

## 3. Parte 2 — Integração com GitHub API

### 3.1 O que é a GitHub API? (Analogia do controle remoto)

A **GitHub API** é a porta oficial que permite ao PromptLens conversar direto com a sua conta do GitHub (`https://api.github.com`) de forma segura, **sem precisar clonar gigabytes de código no celular** e **sem precisar abrir o notebook**.

Com ela você consegue:
- Ler apenas os arquivos relevantes de um repositório.
- Criar uma **branch de trabalho** separada (nunca na `main`).
- Abrir um **Pull Request (PR)** com a alteração revisada por você.
- Conferir se os **testes/checks** do PR passaram.
- Acompanhar **Issues** e criar **rascunhos de Release** com verificação SHA-256.

### 3.2 Passo a passo: gerando seu Token seguro no GitHub

Para conectar sua conta sem dar poder total demais, use um **Fine-Grained Personal Access Token** (recomendado pelo próprio GitHub):

1. Acesse [github.com/settings/tokens?type=beta](https://github.com/settings/tokens?type=beta) (ou no GitHub: clique na sua foto → **Settings** → **Developer settings** → **Personal access tokens** → **Fine-grained tokens**).
2. Clique em **Generate new token**.
3. Preencha:
   - **Token name:** `PromptLens`
   - **Expiration:** escolha `30 days` ou `90 days`.
   - **Repository access:** escolha **Only select repositories** e marque apenas os projetos que você quer usar no PromptLens *(dica: comece com um repositório de teste!)*.
4. Em **Repository permissions**, libere apenas o necessário:
   - **Contents:** `Read and write` (para ler arquivos, criar branch e commitar na branch de trabalho)
   - **Pull requests:** `Read and write` (para abrir e revisar PRs)
   - **Issues:** `Read and write` (se quiser gerenciar issues)
   - **Actions / Checks:** `Read-only` (para ver se os testes passaram)
5. Clique em **Generate token** e **copie o código** que começa com `github_pat_...` (o GitHub só mostra uma vez).

### 3.3 Como conectar no PromptLens (Android e Windows)

- **No Android:** abra o PromptLens → vá em **Projetos / GitHub** → toque em **Conectar GitHub** → cole o token `github_pat_...` → salve.
- **No Windows (`v0.3.0+`):** abra o Workbench → pressione **`Alt+7`** (**Agentes**) → **Contas e ferramentas** → sub-aba **Projeto & GitHub** (credenciais protegidas pelo Windows Credential Manager).

> **Segurança:** o token é gravado exclusivamente no cofre do sistema operacional (Android Keystore / Windows Credential Manager) e **mascarado automaticamente** caso apareça em qualquer prévia ou log.

### 3.4 Fluxo diário: da ideia ao Pull Request sem medo

```mermaid
flowchart LR
    A["1. Escolhe o repositório"] --> B["2. Pede a correção ao Agente"]
    B --> C["3. Revisa o Diff (Antes e Depois)"]
    C --> D{"4. Você aprova?"}
    D -- "Não" --> E["Nada é enviado (0 efeitos)"]
    D -- "Sim" --> F["5. Cria branch automática"]
    F --> G["6. Abre Pull Request único"]
    G --> H["7. Confere Checks e faz merge quando quiser"]
```

**Exemplo prático no celular ou Windows:**
1. Selecione o repositório `meu-usuario/meu-site`.
2. Peça ao agente: *"Leia o arquivo README.md e corrija os erros de português sem mudar os links."*
3. O PromptLens mostra exatamente **o que mudou (diff)** linha por linha.
4. Se gostar, toque em **Aprovar e abrir PR**.
5. O app cria uma branch nova (ex.: `promptlens/fix-readme`), envia a alteração e abre um Pull Request limpo para você revisar no GitHub.

### 3.5 Travas automáticas de segurança

Mesmo se a IA sugerir algo errado, o PromptLens **bloqueia por código**:
- **Proibido escrever direto na branch principal (`main` / `master`)** — toda mudança vai para uma branch nova.
- **Proibido `force-push`** — seu histórico do Git nunca é apagado.
- **Aprovação única por conteúdo exato** — se 1 único byte mudar após sua aprovação, o envio é cancelado.
- **Zero segredos vazados** — chaves (`sk-...`, `ghp_...`, `github_pat_...`) são mascaradas antes de ir para a IA ou logs.

---

## 4. Galeria visual do app em ação

### Controle de autonomia e prévia antes do envio (Android V2)

| Autonomia (Claro) | Autonomia (Escuro) | Prévia antes de enviar |
|---|---|---|
| ![Autonomia Claro](qa/android/capturas/A4a-autonomia-claro.png) | ![Autonomia Escuro](qa/android/capturas/A4a-autonomia-escuro.png) | ![Prévia Escuro](qa/android/capturas/A8-previa-escuro.png) |

### Balão flutuante com agente e chip de segurança

| Balão com chip (Claro) | Balão com chip (Escuro) | Segredo mascarado |
|---|---|---|
| ![Balão Claro](qa/android/capturas/A8-balao-chip-claro.png) | ![Balão Escuro](qa/android/capturas/A8-balao-chip-escuro.png) | ![Segredo Mascarado](qa/android/capturas/A2-segredo-mascarado.png) |

---

## 5. Solução rápida de problemas (FAQ)

| Problema | Causa mais comum | Como resolver em 10 segundos |
|---|---|---|
| **MCP recusou a URL** | A URL começa com `http://` em vez de `https://` | Use sempre um endpoint `https://` com certificado TLS válido. |
| **MCP deu erro 401 / 403** | Token expirado ou sem permissão | Gere um novo token no serviço MCP e atualize na Central MCP do PromptLens. |
| **MCP bloqueou a ferramenta na 2ª tentativa** | Você escolheu **Permitir uma vez (`ALLOW_ONCE`)** | Comportamento esperado de segurança! Aprove novamente ou use **Permitir nesta sessão** para leituras. |
| **GitHub deu erro 404 ou 403** | O token Fine-Grained não incluiu aquele repositório ou permissão `Contents: Read and write` | Edite o token no GitHub e marque o repositório + `Contents` e `Pull requests`. |
| **Quero testar sem arriscar meus projetos reais** | Boa prática! | Crie um repositório privado chamado `teste-promptlens` no GitHub, dê acesso ao token só para ele e faça seu primeiro PR de teste lá. |

---

<p align="center">
  <a href="../README.md">← Voltar para o README principal</a> ·
  <a href="https://github.com/playertwo1/prompt-lens/releases/latest">Baixar última versão (Windows & Android)</a>
</p>
