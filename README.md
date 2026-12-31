<p align="center">
  <img src="assets/promptlens-icon.png" alt="Ícone do PromptLens" width="92">
</p>

<h1 align="center">PromptLens</h1>

<p align="center"><strong>Escreva uma ideia curta, receba um prompt pronto e cole de volta no app em que você estava. No Windows e no Android.</strong></p>

<p align="center">
  <a href="https://github.com/playertwo1/prompt-lens/releases/tag/windows-v0.5.2"><img src="https://img.shields.io/badge/Windows-0.5.2-FB923C?style=for-the-badge" alt="Baixar para Windows, versão 0.5.2"></a>
  <a href="https://github.com/playertwo1/prompt-lens/releases/tag/android-v0.5.2"><img src="https://img.shields.io/badge/Android-0.5.2-FB923C?style=for-the-badge" alt="Baixar para Android, versão 0.5.2"></a>
  <a href="https://github.com/playertwo1/prompt-lens/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/playertwo1/prompt-lens/ci.yml?branch=main&style=for-the-badge&label=CI" alt="Estado do CI na branch main"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/Licen%C3%A7a-MIT-475569?style=for-the-badge" alt="Licença MIT"></a>
</p>

![PromptLens no Windows: a ideia original à esquerda e o prompt melhorado à direita](docs/design/readme/windows-resultado.png)

O PromptLens pega um pedido como *"Corrija o erro de login"* e devolve um prompt com investigação, requisitos e restrições. Ele usa a IA que você já tem e, se você quiser, o contexto do seu projeto. Você revisa o resultado antes de usar.

## Sumário

- [O que ele faz](#o-que-ele-faz)
- [Windows](#windows): [instalar](#instalar-no-windows) · [usar](#usar-no-windows) · [atalhos](#atalhos)
- [Android](#android): [instalar](#instalar-no-android) · [usar](#usar-no-android) · [balão flutuante](#balão-flutuante)
- [Skills e Enxame](#skills-e-enxame)
- [Contexto e privacidade](#contexto-e-privacidade)
- [Novidades da 0.5.2](#novidades-da-052)
- [Como funciona](#como-funciona)
- [Compilar e contribuir](#compilar-e-contribuir)

## O que ele faz

| | Windows | Android |
|---|---|---|
| **Abrir sobre outro app** | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Espaço</kbd> | Balão flutuante, menu de texto selecionado, Compartilhar ou teclado do PromptLens |
| **IA usada** | Claude Code, Codex CLI ou Agy CLI já instalados, APIs e servidores locais | Codex com a conta do ChatGPT (experimental), Claude API ou Gemini API |
| **Melhorar prompt** | Prompt de usuário ou de sistema, refinar, ver alterações e comparar A/B | Prompt de usuário ou de sistema |
| **Quick Prompts** | Trechos prontos, sem IA e sem rede, com 8 slots | Também com 8 slots, na Biblioteca |
| **Skills e Enxame** | Sim | Sim |
| **Agentes, projetos e GitHub** | Sim | Sim |

## Windows

### Instalar no Windows

1. Abra a [versão 0.5.2](https://github.com/playertwo1/prompt-lens/releases/tag/windows-v0.5.2), baixe `PromptLens-v0.5.2-windows-x64.zip` e extraia tudo em uma pasta.
2. No PowerShell, dentro dessa pasta, execute:

   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File .\install-local.ps1
   ```

O instalador copia o app para `%LOCALAPPDATA%\PromptLens` e cria atalhos no Menu Iniciar e na Área de Trabalho. Para só experimentar, baixe o `.exe` da mesma página e abra direto.

### Usar no Windows

1. **Escolha a IA.** Clique em **Expandir** e abra **Modelos** (<kbd>Alt</kbd>+<kbd>3</kbd>). O app detecta as CLIs instaladas. Também dá para cadastrar uma API ou um servidor local.
2. **Chame o app.** Em qualquer janela, pressione <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Espaço</kbd> e escreva a ideia.
3. **Inclua o projeto, se precisar.** <kbd>Ctrl</kbd>+<kbd>O</kbd> escolhe a pasta e <kbd>Ctrl</kbd>+<kbd>L</kbd> muda o nível de contexto.
4. **Melhore.** Pressione <kbd>Enter</kbd>. Se faltar algo importante, o app pode perguntar antes; responda ou clique em **Seguir assim mesmo**.
5. **Cole.** <kbd>Ctrl</kbd>+<kbd>Enter</kbd> coloca o resultado na janela em que você estava, sem enviar.

<table>
  <tr>
    <td width="66%" align="center"><img src="docs/design/readme/windows-flutuante.png" alt="Janela flutuante com a ideia, os modos e os slots de Quick Prompts"><br><sub><strong>Flutuante:</strong> abre com o atalho global</sub></td>
    <td width="34%" align="center"><img src="docs/design/readme/windows-mini.png" alt="Modo Mini com o pedido, o resultado e o botão Colar"><br><sub><strong>Mini:</strong> o essencial em um canto da tela</sub></td>
  </tr>
</table>

![Tela Quick Prompts com slots, busca e cartões prontos para usar](docs/design/readme/windows-quick-prompts.png)

### Atalhos

| Atalho | Ação |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Espaço</kbd> | Abrir o PromptLens |
| <kbd>Enter</kbd> | Melhorar |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Colar de volta |
| <kbd>Ctrl</kbd>+<kbd>R</kbd> | Gerar de novo |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Quick Prompts |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> a <kbd>8</kbd> | Usar um slot |
| <kbd>Ctrl</kbd>+<kbd>/</kbd> | Skills |
| <kbd>Ctrl</kbd>+<kbd>O</kbd> / <kbd>Ctrl</kbd>+<kbd>L</kbd> | Escolher a pasta / mudar o nível de contexto |
| <kbd>Alt</kbd>+<kbd>0</kbd> a <kbd>9</kbd> | Trocar de tela (o número aparece no menu lateral) |
| <kbd>Esc</kbd> | Fechar para a bandeja |

## Android

<table>
  <tr>
    <td width="25%" align="center"><img src="docs/design/readme/android-inicio.png" alt="Início do app com o rascunho e o seletor de modo"><br><sub><strong>Início</strong></sub></td>
    <td width="25%" align="center"><img src="docs/design/readme/android-contexto.png" alt="Tela Contexto no nível Padrão, com limite de 3000 tokens"><br><sub><strong>Contexto</strong></sub></td>
    <td width="25%" align="center"><img src="docs/design/readme/android-biblioteca.png" alt="Biblioteca com prompts rápidos, regras e Skills"><br><sub><strong>Biblioteca</strong></sub></td>
    <td width="25%" align="center"><img src="docs/design/readme/android-ajustes.png" alt="Configurações com tema, balão flutuante e contas"><br><sub><strong>Ajustes</strong></sub></td>
  </tr>
</table>

### Instalar no Android

Precisa de Android 8.0 ou mais novo.

1. No celular, abra a [versão 0.5.2](https://github.com/playertwo1/prompt-lens/releases/tag/android-v0.5.2) e baixe `PromptLens-v0.5.2-android.apk`.
2. Abra o arquivo e permita a instalação por essa fonte quando o Android perguntar.

### Usar no Android

1. **Conecte uma IA** em **Ajustes → Contas e modelos**:
   - **Codex (experimental):** entra com sua conta do ChatGPT pelo navegador. O app não vê sua senha.
   - **Claude (API)** ou **Gemini (API):** cole uma chave de API.
2. **Escreva a ideia** no Início e gire o seletor para escolher o modo. **Auto** decide pelo texto.
3. **Ajuste o contexto**, se precisar, no indicador do canto superior.
4. **Toque no centro do seletor** para melhorar.

A assinatura do Claude e o Antigravity aparecem como indisponíveis no Android. Para usar o Claude, conecte uma chave de API.

### Balão flutuante

Ligue em **Ajustes → Balão flutuante** e permita a sobreposição a outros apps.

- **Toque** para abrir o painel sobre o app atual.
- **Segure** para ver os atalhos **Melhorar**, **Agente** e **Abrir app**.
- **Arraste** para mudar de lugar; ele fica preso na borda.

O Android esconde o balão em algumas telas protegidas, como as Configurações do sistema.

<table>
  <tr>
    <td width="33%" align="center"><img src="docs/design/readme/android-balao-atalhos.png" alt="Balão sobre o app Relógio com os atalhos Melhorar, Agente e Abrir app"><br><sub><strong>Segurar:</strong> atalhos</sub></td>
    <td width="33%" align="center"><img src="docs/design/readme/android-balao-painel.png" alt="Painel do PromptLens aberto sobre a tela inicial do celular"><br><sub><strong>Tocar:</strong> painel</sub></td>
    <td width="33%" align="center"><img src="docs/design/readme/android-contas.png" alt="Tela Contas e modelos com Codex, Claude API e Gemini API"><br><sub><strong>Contas e modelos</strong></sub></td>
  </tr>
</table>

## Skills e Enxame

**Skills** ajudam a amadurecer a ideia antes do prompt final: Questionário, Grill Me, Brainstorm, Avaliar ideia, Investigar bug, Planejar e Revisar prompt, entre outras.

**Enxame** gera um prompt que divide o trabalho entre vários agentes. São 7 padrões, como implementação paralela, verificação entre modelos e correção de testes. O PromptLens só escreve o prompt: nenhum agente é iniciado por essa tela.

Ao gerar, escolha como aplicar: **Manual** (você seleciona), **Combinado** (junta mais de um) ou **Automático** (a IA escolhe pelo pedido).

<table>
  <tr>
    <td width="40%" align="center"><img src="docs/design/readme/windows-skills.png" alt="Tela Skills no Windows com a skill Questionário aberta"><br><sub><strong>Skills no Windows</strong></sub></td>
    <td width="40%" align="center"><img src="docs/design/readme/windows-enxame.png" alt="Tela Enxame no Windows com o padrão Implementação paralela"><br><sub><strong>Enxame no Windows</strong></sub></td>
    <td width="20%" align="center"><img src="docs/design/readme/android-enxame.png" alt="Escolha do padrão de enxame no Android"><br><sub><strong>Enxame no Android</strong></sub></td>
  </tr>
</table>

## Contexto e privacidade

O nível define quanto do projeto pode ir junto com o pedido:

| Nível | Limite aproximado |
|---|---|
| Desligado | nada |
| Básico | 250 tokens |
| Padrão | 3.000 tokens |
| Profundo | 7.000 tokens |
| Máximo | 11.250 tokens |

- Segredos reconhecidos, como chaves e tokens, são mascarados antes do envio. Confira a prévia: nenhuma detecção é perfeita.
- Suas chaves ficam no Gerenciador de Credenciais do Windows ou cifradas no Android com o Keystore.
- O texto vai para a IA que você escolheu. Com um servidor local no Windows, ele não precisa sair do computador.
- Nos agentes, você define a autonomia: Supervisionado, Moderado ou Avançado.

Para ligar o GitHub ou servidores MCP, siga o [manual passo a passo para iniciantes](docs/MANUAL-MCP-E-GITHUB.md).

## Novidades da 0.5.2

- **Prompts longos** (Windows e Android): um pedido já detalhado é editado, em vez de reescrito, e tende a sair mais curto e mais rápido.
- **Geração em segundo plano** (Android): Melhorar, Skills e Enxame continuam quando você sai do app, com uma notificação enquanto trabalham.
- **Texto ao gerar** (Android): você acompanha o que a IA já escreveu, e Skills e Enxame têm botão **Cancelar**.
- **Roda de modos** (Android): girar o seletor não move mais a página.
- **Skills e Enxame** (Android): as opções escolhidas continuam lá ao voltar para a tela, e um plano novo não apaga outro que você ainda não viu.
- **Notificações** (Android): a do login e a do balão não se substituem mais.

### Novidades da 0.5.1

- **Menu lateral legível** (Windows): os nomes aparecem inteiros e os ícones agora são desenhos, não caracteres de texto.
- **Campos e botões ajustados** (Windows): sem moldura dupla, botões esticados ou nomes de projeto e slot cortados.
- **Atalho global no rodapé** (Windows): mostra o atalho ativo ou avisa que não há nenhum.
- **Barra de status visível** (Android): hora e bateria não somem mais com o app no tema claro e o celular no escuro.
- **Árvore de arquivos mais fácil de tocar** (Android): pastas com área de toque maior e estado lido pelo leitor de tela.
- **Skills** (Android): o teclado fecha na hora certa e a lista curta de sugestões é automática.
- **Histórico de enxames antigos** (Android): continua disponível, agora só para leitura.

### Novidades da 0.5.0

> A 0.5.0 saiu só para Android. No Windows, estes itens chegam junto com a 0.5.1.

- **Seleção verificável de Skills (C1)** (Windows e Android): valida IDs contra o conjunto elegível enviado, deduplica na ordem original, distingue lista vazia válida de resposta legada sem cabeçalho e separa proveniência («sugerida pelo resumo», «instruções incluídas» e «invocação confirmada pelo destino»).
- **Descoberta unificada e argumentos preservados (C2)** (Windows e Android): coleta e montagem usam a mesma resolução exata → alias único (`- _ :` ↔ `.`) com detecção de colisão sem desempate silencioso; indexa `SKILL.md` aninhados, frontmatter `name:` e segunda raiz `agent-teams` (Windows); protege argumentos com espaços/aspas, ordem, dependências condicionais e autorização prévia.
- **Catálogo inteligente, shortlist e conflitos (C3)** (Windows e Android): separa resumo visível de gatilhos positivos/negativos, entradas, entregas e incompatibilidades nas 8 skills embutidas; inclui filtro contextual, shortlist local, conflitos explícitos em modo Combinado, referências textuais sob orçamento e diagnóstico local do catálogo.
- **Skills por papel e entregas encadeadas (C4)** (Windows e Android): vincula `SkillRef` opcional a cada papel com produtor, consumidor, entradas obrigatórias, prova de aceite e condição de parada, validando ciclos, inversão de ordem, conflito de escrita, versão/digest e suporte de delegação por destino.
- **Conselheiro estendido e pilotos de colaboração (C5)** (Windows e Android): conselheiro considera dependências, conversa direta entre pares, orçamento e suporte do destino (favorecendo agente único em empate/restrição); inclui perfis piloto opt-in *Acordo de interface* e *Reconciliação sobre versão fixa*.

Também chegaram desde a 0.4.7:

- **Visual novo e perguntas antes de melhorar** (Android, 0.4.9): telas atualizadas e cartão redesenhado.

- **Prompt de sistema** (Windows e Android): melhora prompts de sistema, Skills e arquivos de regras.
- **Contagem de tokens** (Windows e Android): por família de modelo, com orçamento de contexto personalizado.
- **Skills e Enxame** (Windows e Android): dá para cancelar a geração, e o rascunho não é sobrescrito.
- **Gatilhos por aplicativo** (Windows): cada snippet pode valer só em alguns programas.
- **Desfazer expansão** (Windows): <kbd>Backspace</kbd> logo após expandir um gatilho traz de volta o que você digitou.

## Como funciona

```mermaid
flowchart LR
    I["Sua ideia"] --> C["Contexto do projeto<br/>(opcional)"]
    C --> M["Mascarar segredos"]
    M --> P["IA escolhida<br/>CLI, API ou local"]
    P --> R["Você revisa"]
    R --> E["Colar no app de origem"]
```

| Pasta | Conteúdo |
|---|---|
| `crates/promptlens-core` | Regras de prompt, contexto e provedores, em Rust |
| `crates/promptlens-platform` | Integração com o sistema operacional |
| `crates/promptlens-app` | Interface do Windows, em Rust com GPUI |
| `android/` | App Android, em Kotlin com Jetpack Compose |

Mais detalhes em [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Compilar e contribuir

**Windows:** com o [Rust](https://rustup.rs) instalado (a versão certa vem de `rust-toolchain.toml`):

```powershell
cargo test --workspace --locked
cargo build --release --locked
```

**Android:** com JDK 21 e o Android SDK:

```powershell
cd android
.\gradlew.bat :app:testDebugUnitTest :app:assembleDebug --console=plain
```

Antes de abrir um pull request, leia o [AGENTS.md](AGENTS.md), que traz as verificações exigidas. O que já foi feito e o que vem a seguir está no [ROADMAP.md](ROADMAP.md), com páginas para [Windows](docs/roadmap/V3-WINDOWS.md), [Android](docs/roadmap/V2-ANDROID.md) e [especificações](docs/roadmap/SPEC-KIT.md).

## Licença

[MIT](LICENSE). Parte do projeto vem do [Orca Enhance Prompt](https://github.com/cattfan/orca-enhance-prompt), de cattfan.
