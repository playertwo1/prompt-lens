<p align="center">
  <img src="assets/promptlens-icon.png" alt="PromptLens" width="92">
</p>

<h1 align="center">PromptLens</h1>

<p align="center"><strong>Escreva uma ideia, escolha o contexto, comande agentes e leve o resultado de volta ao seu editor — no Windows e no Android.</strong></p>

<p align="center">
  <a href="https://github.com/playertwo1/prompt-lens/releases/tag/v0.3.0"><img src="https://img.shields.io/badge/Release-v0.3.0-F97316?style=for-the-badge" alt="Release v0.3.0"></a>
  <a href="docs/roadmap/V3-WINDOWS.md"><img src="https://img.shields.io/badge/Windows%20V3-Rust%20%2B%20GPUI-FB923C?style=for-the-badge" alt="Windows V3 Rust GPUI"></a>
  <a href="docs/roadmap/V2-ANDROID.md"><img src="https://img.shields.io/badge/Android%20V2-Codex%20%2B%20Claude%20OAuth-38BDF8?style=for-the-badge" alt="Android V2 Codex + Claude OAuth"></a>
  <a href="ROADMAP.md"><img src="https://img.shields.io/badge/Spec--Driven-S0%E2%80%93S5%20%C2%B7%20Verificador-10B981?style=for-the-badge" alt="Spec-Driven S0-S5"></a>
</p>

<p align="center">
  <a href="#arquitetura-3d">Arquitetura 3D</a> ·
  <a href="#o-que-o-promptlens-faz">O que faz</a> ·
  <a href="#galeria-visual--windows-e-android-v2">Galeria Visual</a> ·
  <a href="#como-usar-no-windows">Como usar no Windows</a> ·
  <a href="#como-usar-no-android-v2">Como usar no Android</a> ·
  <a href="docs/MANUAL-MCP-E-GITHUB.md">Manual MCP &amp; GitHub (para iniciantes)</a> ·
  <a href="#desenvolvimento-orientado-a-especificações">Spec-Driven</a>
</p>

---

## Arquitetura 3D

<p align="center">
  <img src="docs/design/promptlens-arquitetura-3d.svg" alt="Arquitetura 3D em 4 camadas do PromptLens (Windows GPUI e Android V2)" width="100%">
</p>

```mermaid
flowchart LR
    subgraph UI["Camada de Interface"]
        W["Windows GPUI V3<br/>Flutuante · Workbench (Alt+7 Agentes) · Mini"]
        A["Android V2<br/>Balão · Painel · Teclado · Captura"]
    end

    subgraph CORE["Núcleo & Orquestração"]
        CTX["Motor de Contexto<br/>5 níveis + .specify/feature.json"]
        AUT["Autonomia (W1 / A4a)<br/>Supervisionado · Moderado · Avançado"]
        ROT["Roteamento & Cotas (W2 / A4b-c)<br/>Reservas · Fallback · Simulador"]
        SWM["Enxame (W7 / A8h-k)<br/>Paralelismo · Isolamento · Auditoria"]
    end

    subgraph CONN["Conectores & Segurança"]
        CODEX["Codex + Claude OAuth (PKCE)<br/>+ CLIs / APIs / Local"]
        PROJ["Projetos & Diff (W4 / A8a)<br/>Conflito · Backup · Sandbox"]
        GH["GitHub Integrado (W5 / A8b-g)<br/>PRs · Issues · Checks · Releases"]
        SEC["Credential Mgr / Keystore<br/>Redação de Segredos · MCP (W6 / A4i-k)"]
    end

    W --> CTX
    W --> AUT
    A --> CTX
    A --> AUT
    CTX --> ROT
    AUT --> SWM
    ROT --> CODEX
    SWM --> PROJ
    SWM --> GH
    CODEX --> SEC
    PROJ --> SEC
    GH --> SEC

    classDef accent fill:#fb923c,color:#161213,stroke:#c65d13,stroke-width:2px
    classDef core fill:#0284c7,color:#f0f9ff,stroke:#0369a1
    classDef sec fill:#059669,color:#ecfdf5,stroke:#047857
    class W,A accent
    class CTX,AUT,ROT,SWM core
    class SEC sec
```

---

## O que o PromptLens faz

O **PromptLens** transforma ideias curtas em prompts estruturados com contexto real do seu projeto e permite **comandar agentes de IA diretamente por uma janela ou balão flutuante**, sem trocar de aplicativo e sem depender de um PC quando você está no celular.

| Capacidade | Windows Standalone (V1 + V3 Agente) | Android V2 (`v0.3.0`) |
|---|---|---|
| **Acesso rápido sobre qualquer app** | Atalho global (`Ctrl+Shift+Espaço`), Flutuante, Workbench e Mini | Balão flutuante personalizável (`SYSTEM_ALERT_WINDOW`), `ACTION_PROCESS_TEXT`, compartilhamento e teclado opcional |
| **Motor de contexto (5 níveis)** | Desligado até 45k chars + Git diff + `.specify/feature.json` | Documentos do celular, captura pontual com recorte/tarja, OCR e pastas via SAF |
| **Segurança e privacidade** | Máscara automática de segredos e Credential Manager | Android Keystore, redação de segredos, prévia obrigatória antes do envio e modo privado |
| **Provedores de IA** | Claude Code CLI, Codex CLI, Agy CLI, APIs e LM Studio | **Codex OAuth (ChatGPT)** validado em aparelho real *(Claude/Antigravity OAuth bloqueados conforme termos oficiais)* |
| **Projetos, GitHub e Enxame** | Quick Prompts (8 slots), regras e estruturas | Edição com diff/backup (`A8a`), tarefas locais em sandbox (`A8c`), GitHub completo (`A8b/A8d–A8g`), Skills/MCP (`A4f–A4k`) e Enxame (`A8h–A8k`) |

### Novidades da 0.4.8

- **Modo System prompt** (Windows e Android): otimiza prompts de sistema, Skills e arquivos de regras, além do modo padrão de prompt de usuário.
- **Gatilhos por aplicativo** (Windows): snippets e pastas aceitam listas de executáveis permitidos ou excluídos.
- **Desfazer expansão** (Windows): um Backspace logo após expandir um gatilho restaura o que foi digitado; um clique do mouse cancela essa opção. Pode ser desligado nas configurações.
- **Tokens** (Windows e Android): tokenizadores identificados por família de modelo e orçamento personalizado de contexto.
- **Skills e Enxame:** proteção contra sobrescrita de rascunho, cancelamento da geração, seletores mais robustos, resumo das diretivas ativas no balão Android e na comparação A/B do Windows.
- **Desempenho** (Windows): cache das diferenças de linha e das prévias de escopo.

---

## Galeria Visual — Windows e Android V2

### Windows Standalone (Rust + GPUI)

![Janela flutuante no Windows com pedido de investigação e atalhos rápidos](docs/design/promptlens-flutuante-windows.png)

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/design/promptlens-mini.png" alt="Modo Mini no Windows" width="100%"><br/>
      <sub><strong>Modo Mini:</strong> encaixe nos 4 cantos com auto-ocultar</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/design/promptlens-modelos.png" alt="Workbench e seleção de modelos no Windows" width="100%"><br/>
      <sub><strong>Workbench:</strong> CLIs detectadas, APIs e modelos locais</sub>
    </td>
  </tr>
</table>

![Limites de contexto em caracteres por nível (0 a 45.000)](docs/design/contexto-por-nivel.png)

### Android V2 (Kotlin + Jetpack Compose) — Temas Escuro e Claro

<table>
  <tr>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A1a-01-escuro.png" alt="Início Android tema escuro" width="100%"><br/>
      <sub><strong>Início (Escuro)</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A1a-01-claro.png" alt="Início Android tema claro" width="100%"><br/>
      <sub><strong>Início (Claro)</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A3-lente-escuro.png" alt="Balão flutuante sobre outros apps" width="100%"><br/>
      <sub><strong>Balão Flutuante</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A3-painel-escuro.png" alt="Painel expandido sobre outros apps" width="100%"><br/>
      <sub><strong>Painel sobre Apps</strong></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A4a-autonomia-escuro.png" alt="Modos de autonomia por sessão" width="100%"><br/>
      <sub><strong>Autonomia (A4a)</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A4a-balao-autonomia-escuro.png" alt="Balão com controle de autonomia" width="100%"><br/>
      <sub><strong>Balão + Autonomia</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A8-previa-escuro.png" alt="Prévia obrigatória com máscara de segredos" width="100%"><br/>
      <sub><strong>Prévia Mascarada (A8)</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A8-balao-chip-escuro.png" alt="Balão com documento anexado" width="100%"><br/>
      <sub><strong>Balão + Anexo (Escuro)</strong></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A8-balao-chip-claro.png" alt="Balão com documento anexado tema claro" width="100%"><br/>
      <sub><strong>Balão + Anexo (Claro)</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A8-conversa-chip-escuro.png" alt="Conversa com documento anexado" width="100%"><br/>
      <sub><strong>Conversa + Chip</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A5-R8-contas-release.png" alt="Tela de Contas e Modelos" width="100%"><br/>
      <sub><strong>Contas &amp; Codex OAuth</strong></sub>
    </td>
    <td align="center" width="25%">
      <img src="docs/qa/android/capturas/A2-segredo-mascarado.png" alt="Segredo mascarado automaticamente" width="100%"><br/>
      <sub><strong>Redação de Segredos</strong></sub>
    </td>
  </tr>
</table>

---

## Como usar no Windows

### Instalação
1. Baixe o **ZIP com instalador** na [última versão](https://github.com/playertwo1/prompt-lens/releases/latest) e extraia na mesma pasta.
2. No PowerShell, execute:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install-local.ps1
```

### Fluxo diário
1. **Configure o provedor:** clique em **Expandir → Modelos** e escolha uma CLI autenticada (Claude Code, Codex CLI, Agy CLI), API ou servidor local (LM Studio).
2. **Acione em qualquer janela:** pressione <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Espaço</kbd>.
3. **Escolha o contexto:** use `Ctrl+O` para selecionar a pasta do projeto e `Ctrl+L` para ajustar o nível (`Básico`, `Padrão`, `Profundo`, `Máximo`).
4. **Revise e entregue:** pressione `Enter` para melhorar o prompt e `Ctrl+Enter` para colar diretamente na janela anterior.

### Compilar localmente (Rust)
```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --locked -p promptlens-core --example avaliar
cargo build --release --locked
```

---

## Como usar no Android V2

### Instalação e primeiro uso
1. Gere ou instale o APK de `android/`:
   ```powershell
   cd android
   .\gradlew.bat :app:assembleDebug :app:testDebugUnitTest :app:lintDebug --console=plain
   ```
2. **Conecte sua conta Codex (ChatGPT):** abra **Ajustes → Contas e modelos → Conectar (Codex)**, conclua o login OAuth no navegador e selecione o modelo desejado para **Agente** e **Melhorar**.
3. **Ative o balão flutuante:** conceda a permissão de sobreposição (`Exibir sobre outros apps`) e toque em **Ativar balão**.
4. **Use sobre qualquer app:** toque na lente flutuante para alternar entre **Melhorar prompt** e **Agente**, anexar documentos com prévia mascarada, escolher a autonomia (`Supervisionado`, `Moderado`, `Avançado`), abrir pastas via SAF (`Projetos`) ou acompanhar tarefas e enxames.

---

## Desenvolvimento orientado a especificações

O repositório inclui a trilha transversal **S0–S5** sem dependências externas:
- **Verificador local de roadmap e matriz de rastreabilidade:**
  ```powershell
  python scripts/verificar_roadmap.py
  python scripts/verificar_roadmap.py --matriz docs/qa/spec-kit/S3.md
  python -m unittest discover -s scripts/tests -p test_verificar_roadmap.py
  ```
- **Seleção explícita de funcionalidade no núcleo Rust (`S5`):** o coletor de contexto reconhece `.specify/feature.json` (`feature_directory: "specs/<slug>"`) mesmo na branch `main`, rejeitando travessia de caminho, caminhos absolutos, escapes por link e JSON inválido.

---

## Documentação e Roadmap

- [ROADMAP.md](ROADMAP.md) — índice principal (V1 Standalone, Spec-Driven S0–S5 e V2 Android)
- [docs/roadmap/V2-ANDROID.md](docs/roadmap/V2-ANDROID.md) — todas as 39 fatias do Android V2
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — arquitetura do projeto
- [AGENTS.md](AGENTS.md) — regras de build, lint e verificação local
