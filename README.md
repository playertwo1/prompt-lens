<p align="center">
  <img src="assets/promptlens-icon.png" alt="" width="84">
</p>

<h1 align="center">PromptLens</h1>

<p align="center"><strong>Escreva uma ideia, escolha o contexto e leve o prompt de volta ao seu editor.</strong></p>

<p align="center">
  <a href="https://github.com/playertwo1/prompt-lens/releases/latest"><strong>Baixar a versão mais recente para Windows x64</strong></a>
</p>

<p align="center">
  <a href="https://github.com/playertwo1/prompt-lens/releases/latest"><img src="https://img.shields.io/badge/Instalar%20no%20Windows-ZIP%20%C2%B7%20Latest-FB923C?style=for-the-badge" alt="Baixar ZIP com instalador da versão mais recente do PromptLens"></a>
  <a href="https://github.com/playertwo1/prompt-lens/releases/latest"><img src="https://img.shields.io/badge/Executar%20direto-EXE%20%C2%B7%20Latest-475569?style=for-the-badge" alt="Baixar executável da versão mais recente do PromptLens"></a>
</p>

<p align="center">
  <a href="#instalação">Instalação</a> ·
  <a href="#primeiro-uso">Primeiro uso</a> ·
  <a href="#contexto-do-projeto">Contexto</a> ·
  <a href="#quick-prompts">Quick Prompts</a> ·
  <a href="#atalhos">Atalhos</a>
</p>

O **PromptLens** é um aplicativo para Windows que ajuda você a escrever instruções para agentes de IA. Imagine que você esteja no terminal e precise explicar um bug. Com <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Espaço</kbd>, abra o PromptLens, descreva o sintoma e selecione a pasta do projeto. O app pode reunir regras, trechos de código e mudanças do Git para ajudar o modelo a reformular seu pedido — e detecta automaticamente terminais comuns para colar de volta com `Ctrl+Shift+V`.

Você revisa o texto e decide quando colar. Para tarefas recorrentes, pode reutilizar uma instrução salva com um atalho, mesmo sem um modelo configurado.

![Janela flutuante no Windows com um pedido de investigação e os atalhos Revisão, Testes e Resumo](docs/design/promptlens-flutuante-windows.png)

## Um exemplo de ponta a ponta

**Rascunho**

> Os filtros somem quando reabro o app. Investigue a causa e proponha um teste de regressão.

**Uma possível reformulação** com o estilo **Bug Fix** e o contexto **Profundo**

> Reproduza o problema aplicando um filtro, fechando o app e abrindo-o de novo. Verifique onde a seleção é salva e em que ordem a tela carrega as preferências. Confira se alguma mudança recente alterou essa sequência. Identifique a causa com referências aos arquivos e proponha um teste que falhe quando o filtro for perdido. Preserve as demais preferências do usuário.

O exemplo é ilustrativo. O resultado depende do modelo, das instruções e dos arquivos selecionados. O PromptLens prepara o pedido. A investigação começa quando você o envia ao agente.

```mermaid
flowchart LR
    A["Rascunho"] --> B["Melhorar com IA"]
    C["Contexto selecionado"] --> B
    B --> D["Revisar e editar"]
    E["Quick Prompt local"] --> D
    D --> F["Copiar"]
    D --> G["Colar na janela anterior"]
    classDef accent fill:#fb923c,color:#161213,stroke:#c65d13
    class D accent
```

## Instalação

1. Baixe o **ZIP com instalador** na [última versão](https://github.com/playertwo1/prompt-lens/releases/latest) e extraia todos os arquivos na mesma pasta.
2. Se estiver atualizando, salve o rascunho aberto e escolha **Sair** no ícone da bandeja.
3. Abra o PowerShell na pasta extraída e execute o comando abaixo.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install-local.ps1
```

Abra **PromptLens** pelo Menu Iniciar, pelo atalho na Área de Trabalho ou com <kbd>Win</kbd> + <kbd>R</kbd> → `promptlens`. Em **Configurações**, você pode ativar a inicialização com o Windows, gravar outro atalho e escolher entre português e inglês.

O instalador grava o programa em `%LOCALAPPDATA%\PromptLens`. A desinstalação por **Aplicativos instalados** preserva as preferências e o histórico. Para abrir o app sem instalar, use o arquivo **EXE** da release. Os dois downloads têm hashes em [SHA256SUMS.txt](https://github.com/playertwo1/prompt-lens/releases/latest/download/SHA256SUMS.txt).

### Verificar integridade e procedência

Para conferir o hash SHA-256 no PowerShell:

```powershell
Get-FileHash .\PromptLens-vX.Y.Z-windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Para validar o atestado SLSA de procedência gerado pelo GitHub Actions (requer [GitHub CLI](https://cli.github.com/)):

```powershell
gh attestation verify .\PromptLens-vX.Y.Z-windows-x64.zip --repo playertwo1/prompt-lens
gh attestation verify .\PromptLens-vX.Y.Z-windows-x64.exe --repo playertwo1/prompt-lens
```

## Primeiro uso

1. **Escolha o modelo.** Clique em **Expandir → Modelos**. Use uma sessão autenticada do Claude Code, Codex CLI ou Agy CLI. Você também pode adicionar um provedor por API ou um servidor local compatível, como o LM Studio.
2. **Abra o app de destino.** Posicione o cursor no editor, navegador ou terminal em que quer usar o texto. Acione o atalho global do PromptLens.
3. **Escolha o contexto.** Use `Ctrl+O` para adicionar uma pasta ou **Sem projeto** para um pedido geral. Selecione um estilo como **Bug Fix**, **Refactor** ou **Code Review**.
4. **Revise e cole.** Pressione `Enter` para melhorar o texto. Leia o resultado e use `Ctrl+Enter` para colá-lo na janela anterior. O envio da mensagem fica por sua conta.

No modo **Auto** (padrão), o PromptLens detecta automaticamente terminais comuns do Windows (como Windows Terminal, WezTerm, Alacritty, Kitty, Warp e outros) para colar com `Ctrl+Shift+V`, mantendo `Ctrl+V` em editores e navegadores. Em **Configurações**, você pode adicionar executáveis extras à lista do modo Auto ou fixar `Ctrl+V` / `Ctrl+Shift+V` para todas as janelas. Você também pode usar **Copiar** e colar manualmente.

<details>
<summary>Como configurar o primeiro provedor se a lista estiver vazia</summary>

Se você já instalou uma CLI, clique em **Detectar novamente**. Para configurar uma API ou servidor local, clique em **Adicionar provedor** abaixo da lista e escolha o serviço. Ao usar uma CLI, faça login no próprio terminal antes de melhorar seu primeiro prompt.

![Workbench no primeiro uso, com as três CLIs disponíveis para detecção e o botão Adicionar provedor](docs/design/promptlens-modelos.png)

</details>

### Três maneiras de trabalhar

| Janela | Como usar |
| --- | --- |
| **Flutuante** | Abra pelo atalho global para melhorar um pedido, anexar material ou usar um dos oito atalhos rápidos. |
| **Workbench** | Clique em **Expandir** para organizar os Quick Prompts, escolher modelos, definir regras e estruturas ou recuperar um pedido no histórico. |
| **Mini** | Clique em **Mini** e escolha um dos quatro cantos pelas setas. Com **Auto-ocultar**, a janela ociosa se recolhe e reaparece quando você passa o mouse sobre a aba. |

<p align="center">
  <img src="docs/design/promptlens-mini.png" width="440" alt="Modo Mini com as quatro setas de encaixe, o rascunho e as ações Melhorar, Colar e Copiar">
</p>

## Contexto do projeto

Abra o seletor com `Ctrl+L`. Para começar, use **Padrão**. Passe para **Profundo** quando a pergunta depender das mudanças recentes no código.

![Limites de contexto em caracteres. Desligado 0, Básico 1.000, Padrão 12.000, Profundo 28.000 e Máximo 45.000.](docs/design/contexto-por-nivel.png)

| Nível | Quando escolher |
| --- | --- |
| **Desligado** | Você quer reformular apenas o pedido, sem coleta automática do projeto. |
| **Básico** | Basta identificar o projeto, a branch e o agente de destino, quando disponíveis. |
| **Padrão** | A tarefa precisa das convenções do repositório, do README, da estrutura de pastas ou das tecnologias usadas. |
| **Profundo** | Você quer investigar um bug ou revisar alterações com trechos relevantes, histórico e diferenças do Git. |
| **Máximo** | A tarefa abrange várias partes do projeto e pede mais espaço para trechos de código. O motor pode selecionar até dez arquivos relevantes. |

O gráfico mostra o espaço reservado ao conteúdo dos itens de contexto. O volume real depende da pasta, das permissões e da seleção. A interface estima tokens, enquanto o motor usa caracteres para limitar esse bloco. [Limites no código](crates/promptlens-core/src/context/mod.rs) · [Ordem de prioridade](crates/promptlens-core/src/context/format.rs)

## Quick Prompts

Abra **Expandir → Quick Prompts → Novo snippet**. Dê o título **Revisão**, cole o exemplo abaixo e fixe-o no slot **1**.

```text
Revise as alterações da branch {{branch}} em {{workspace}}.
Priorize regressões e cite o arquivo afetado em cada achado.
```

Use `Ctrl+1` para preencher o texto. Em um projeto chamado `loja` na branch `fix/filtros`, a primeira linha vira “Revise as alterações da branch fix/filtros em loja.”

- Por padrão, o texto entra no rascunho. Marque **Enviar direto** para colar na janela anterior.
- **Append** ou `Shift` + clique acrescenta o trecho ao rascunho atual.
- Os slots vão de **1 a 8**. Um atalho específico do projeto tem prioridade sobre o global de mesmo número.
- A variável `{{clipboard}}` insere o conteúdo da área de transferência. Confira o texto antes de compartilhá-lo.

A expansão acontece no computador. Você só precisa de um modelo se quiser pedir à IA que melhore o texto.

## Modelos e privacidade

Em **Modelos**, organize os agentes na ordem em que devem ser usados e escolha modelo e esforço quando disponíveis. Com **fallback automático**, o próximo provedor pode receber o pedido se o primeiro falhar. Você escolhe quais erros autorizam a troca.

- **O que vai para o modelo** inclui o pedido, as instruções e o contexto selecionado. Confira os itens marcados e os provedores de reserva, especialmente em projetos privados. O app mascara padrões de segredos reconhecidos.
- **O que fica no Windows** inclui configurações e histórico local em `%APPDATA%\PromptLens`. O histórico usa SQLite e pode ser desativado. As chaves de API salvas ficam no Gerenciador de Credenciais do Windows.
- **Sincronização opcional** permite compartilhar configurações por arquivo JSON. As chaves de API ficam fora da exportação.

## Atalhos

| Teclas | Ação |
| --- | --- |
| `Ctrl+Shift+Espaço` | Abrir o PromptLens com o atalho global padrão |
| `Ctrl+O` / `Ctrl+P` | Adicionar pasta / escolher projeto |
| `Ctrl+L` / `Ctrl+/` | Escolher nível de contexto / abrir skills |
| `Enter` / `Ctrl+Enter` | Melhorar / colar de volta |
| `Ctrl+1` a `Ctrl+8` | Usar um Quick Prompt fixado |
| `Ctrl+T` | Escolher um agente para abrir em terminal externo |
| `Ctrl+Shift+S` | Buscar estilos com as setas e confirmar com Enter |
| `Ctrl+Shift+E` | Alternar entre Flutuante e Workbench ou sair do Mini |
| `Esc` | Fechar a sobreposição ativa ou recolher a janela para a bandeja |

## Novidades da v0.1.3

A v0.1.3 traz navegação completa por teclado, contraste WCAG AA nos temas claro e escuro, janelas que se adaptam ao tamanho da tela e um Modo Mini que recolhe por evento, sem consumir CPU. Segredos são mascarados antes de qualquer envio, inclusive em anexos de texto, e o histórico ficou mais rápido e resistente a falhas. O cancelamento agora encerra também as CLIs em execução.

## Novidades da v0.1.2

Na v0.1.2, o Workbench mostra o peso dos itens de contexto e permite comparar revisões. Use `Ctrl+Shift+S` para buscar estilos. Quick Prompts aceitam campos como `{{input:modulo}}` e escolhas como `{{select:Alta,Média,Baixa}}`. [Veja o guia de uso e avaliação local](docs/REFERENCIAS-E-MELHORIAS.md#como-usar-as-novidades).

## Desenvolvimento

O PromptLens usa Rust e GPUI. Para compilar no Windows, instale Git, Rust com Cargo, as ferramentas de compilação MSVC e o Windows SDK.

```powershell
git clone https://github.com/playertwo1/prompt-lens.git
cd prompt-lens
pre-commit install
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-local.ps1
```

Antes de enviar alterações, consulte [AGENTS.md](AGENTS.md) para ver os comandos de formatação, Clippy, testes e hooks de `pre-commit` (incluindo os comandos para crates portáveis fora do Windows).

Para atualizar a partir de um clone, rode `git pull --ff-only` e repita a compilação e a instalação.

| Componente | Responsabilidade |
| --- | --- |
| [promptlens-core](crates/promptlens-core) | Contexto, prompts, provedores, fallback e armazenamento |
| [promptlens-platform](crates/promptlens-platform) | Bandeja, atalhos, colagem e credenciais do Windows |
| [promptlens-app](crates/promptlens-app) | Interface GPUI, modelos e modos de janela |

[Arquitetura](docs/ARCHITECTURE.md) · [Design](DESIGN.md) · [Roadmap](ROADMAP.md) · [Melhorias e referências](docs/REFERENCIAS-E-MELHORIAS.md) · [Decisões do projeto](docs/questionario/2026-12-10-prompt-lens.md)

O PromptLens nasceu de um fork do [Orca Enhance Prompt](https://github.com/cattfan/orca-enhance-prompt) e incorporou ideias de [Orca Quick Prompts](https://github.com/yohangwak/orca-quick-prompts). O [manifesto Cargo](Cargo.toml) declara licença MIT.
