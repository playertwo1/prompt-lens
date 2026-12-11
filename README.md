<p align="center">
  <img src="assets/promptlens-icon.png" alt="Ícone do PromptLens" width="88">
</p>

<h1 align="center">PromptLens</h1>

<p align="center"><strong>Melhore seus prompts com o contexto do projeto sem sair da janela em que você está.</strong></p>

<p align="center">Windows · Rust + GPUI · Português e inglês</p>

<p align="center">
  <a href="https://github.com/playertwo1/prompt-lens/releases/download/v0.1.1/PromptLens-v0.1.1-windows-x64.exe"><img src="https://img.shields.io/badge/Baixar%20v0.1.1-Windows%20x64-FB923C?style=for-the-badge" alt="Baixar PromptLens v0.1.1 para Windows x64 (.exe)"></a>
</p>


<p align="center">
  <a href="#instalação-no-windows">Instalação</a> ·
  <a href="#primeiro-prompt">Primeiro prompt</a> ·
  <a href="#três-modos-de-uso">Modos de uso</a> ·
  <a href="#atalhos">Atalhos</a>
</p>

![PromptLens no Windows com o compositor, os oito slots de Quick Prompts e o botão Mini ao lado dos controles da janela](docs/design/promptlens-flutuante-windows.png)

O **PromptLens** é um aplicativo de bandeja para quem usa agentes de IA no terminal, no editor ou no navegador. Abra pelo atalho global, escreva o que quer fazer e escolha quanto contexto incluir. Você pode revisar o resultado e colá-lo de volta no aplicativo em que estava, sem enviar a mensagem automaticamente.

## Instalação no Windows

Para instalar como programa do Windows, baixe o [ZIP com instalador](https://github.com/playertwo1/prompt-lens/releases/download/v0.1.1/PromptLens-v0.1.1-windows-x64.zip), extraia todos os arquivos e execute na pasta extraída:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install-local.ps1
```

Consulte as [notas da versão e os hashes SHA-256](https://github.com/playertwo1/prompt-lens/releases/tag/v0.1.1) se quiser verificar o download.

### Compilar a partir do código-fonte


Você precisa de **Git**, **Rust/Cargo** e das ferramentas de compilação **MSVC** com o **Windows SDK**. No PowerShell:

```powershell
git clone https://github.com/playertwo1/prompt-lens.git
cd prompt-lens
cargo build --release --locked
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-local.ps1
```

Abra **PromptLens** pelo Menu Iniciar, pelo atalho na Área de Trabalho ou com `Win+R` → `promptlens`. O instalador registra o programa em **Aplicativos instalados** e coloca o executável em `%LOCALAPPDATA%\PromptLens`.

Para atualizar a partir de um clone, rode `git pull --ff-only` e repita o build e a instalação. Para iniciar junto com o Windows na bandeja, ative a opção em **Configurações**. A desinstalação pelo Windows preserva os dados em `%APPDATA%\PromptLens`.

## Primeiro prompt

1. Abra **Modelos** no Workbench. Selecione **Claude Code**, **Codex CLI** ou **Agy CLI** já configurado na sua máquina, ou adicione um provedor por API. Escolha modelo e esforço conforme as opções do agente.
2. Volte ao seu editor ou terminal e pressione **Ctrl+Shift+Espaço**, o atalho global padrão. Se ele estiver ocupado, grave outra combinação em **Configurações**.
3. Escolha um projeto ou use **Sem projeto**. Digite um pedido como “Investigue por que os filtros somem ao reabrir o app. Preserve os dados salvos e proponha um teste de regressão.”
4. Pressione **Enter** para melhorar. Revise a resposta e pressione **Ctrl+Enter** para colar na janela anterior. Se a colagem automática falhar, cole manualmente da área de transferência.

## Três modos de uso

| Modo | Quando usar |
| --- | --- |
| **Flutuante** | Escrever e melhorar um prompt com poucos cliques. A barra abre centralizada com o compositor, os presets e os slots rápidos. |
| **Workbench** | Use **Expandir** para abrir a janela completa e gerenciar modelos, regras, estruturas, histórico, atalhos e Quick Prompts. |
| **Mini** | Clique em **Mini**, ao lado de minimizar e fechar, para encaixar o PromptLens em um dos quatro cantos. Com **Auto-ocultar** ativo, a janela recolhe quando está ociosa e reaparece ao passar o mouse sobre a aba do canto. |

## Contexto, modelos e Quick Prompts

- **Contexto do projeto.** Selecione um dos cinco níveis, de `Off` a `Max`. Conforme o nível, o PromptLens inclui informações como estrutura de arquivos, regras do repositório e mudanças no Git. Revise a seleção antes de enviar.
- **Modelos e fallback.** Monte uma ordem de preferência com CLIs, provedores por API e endpoints locais compatíveis. O fallback pode tentar o próximo modelo quando o atual responde com erro recuperável.
- **Quick Prompts.** Organize modelos de texto em pastas globais ou por projeto e fixe até oito atalhos por escopo. Use `{{branch}}`, `{{workspace}}` e `{{clipboard}}` para preencher campos dinamicamente. A expansão dos Quick Prompts é local e dispensa uma chamada ao modelo.
- **Dados e privacidade.** O PromptLens mantém configurações e histórico no computador, guarda chaves no Gerenciador de Credenciais do Windows e mascara segredos reconhecidos no contexto. A melhoria via serviço remoto envia ao agente escolhido o prompt e o contexto selecionado. A sincronização opcional usa um arquivo JSON e exclui as chaves de API.

## Atalhos

| Atalho | Ação |
| --- | --- |
| `Ctrl+Shift+Espaço` | Abre a janela flutuante. Configurável. |
| `Enter` | Melhora o prompt. |
| `Ctrl+Enter` | Cola o resultado na janela anterior. |
| `Ctrl+T` | Abre o menu de agentes para execução em terminal externo. |
| `Ctrl+/` | Abre as skills do projeto. |
| `Ctrl+1` a `Ctrl+8` | Aciona um slot de Quick Prompt. |
| `Shift` + clique em um Quick Prompt | Acrescenta o texto ao rascunho. |
| `Ctrl+Shift+E` | Alterna entre a janela flutuante e o Workbench ou sai do Mini. |
| `Esc` | Fecha a sobreposição ativa ou recolhe a janela para a bandeja. |

## Desenvolvimento

| Crate | Responsabilidade |
| --- | --- |
| [promptlens-core](crates/promptlens-core) | Contexto, prompts, provedores, fallback, Quick Prompts e armazenamento. |
| [promptlens-platform](crates/promptlens-platform) | Integração com o Windows, incluindo bandeja, atalho global, colagem e credenciais. |
| [promptlens-app](crates/promptlens-app) | Interface GPUI e os três modos de janela. |

```powershell
cargo test --workspace --locked
```

- [Arquitetura](docs/ARCHITECTURE.md)
- [Design](DESIGN.md)
- [Roadmap](ROADMAP.md)
- [Decisões do projeto](docs/questionario/2026-12-10-prompt-lens.md)

O PromptLens nasceu do fork [Orca Enhance Prompt](https://github.com/playertwo1/orca-enhance-prompt) e incorporou ideias de [Orca Quick Prompts](https://github.com/yohangwak/orca-quick-prompts). O manifesto Cargo declara licença MIT.
