# Compatibilidade de provedores e Android — A0.2 e A0.3 (documental)

Consulta em 2026-12-15 (revisão de trilha open source em 2026-12-16). Base: `feat/android-v2` @ `2266574`. Nenhuma conta foi usada: todo teste com conta real está **NOT_RUN** (sem conta do dono autorizada; nenhum login tentado).

Legenda: **suportado** = frase oficial lida sustenta; **bloqueado** = frase oficial proíbe ou não há rota documentada; **desconhecido** = não documentado nas páginas lidas; **NOT_RUN** = não executado.

Aviso de método: as citações vieram de WebFetch, que resume a página com um modelo. Conferir o texto literal antes de decisão de produto.

## 1. Matriz (capacidades nas linhas)

| Capacidade | Codex / ChatGPT, trilha open source (OpenAI) | Claude (Anthropic) | Antigravity (Google) |
|---|---|---|---|
| Data da consulta | 2026-12-15 / 2026-12-16 | 2026-12-15 | 2026-12-15 |
| URL oficial | developers.openai.com/siwc/token-sharing-open-source (e /sign-in, /profiles-and-sessions, /models-and-inference, /token-reference, /errors-and-recovery, /preview-limitations, /codex-app-server); /siwc/quickstart; /siwc/native-mobile | code.claude.com/docs/en/legal-and-compliance; /agent-sdk/overview; /authentication | antigravity.google/docs/getting-started/?tab=sdk; /docs/sdk/ ; /docs/sdk/authentication/ |
| Versão / SDK | Sem data nem versão nas páginas. App-server: versão "specific to the Codex version you ran" | Agent SDK: versão não lida | SDK Python v0.1.24 alpha (PyPI, mostrado na página); app v2.41.1 |
| Registro de cliente | **suportado**: registro dinâmico. Primeiro registro com `client_id=dynamic_agent_client`; "the callback returns its issued `client_id`". Cliente público: "No client secret is required." | **bloqueado**: terceiros não podem oferecer login Claude.ai em seu app | **desconhecido**: nenhum OAuth de cliente documentado |
| Login | **suportado**: PKCE `S256`; redirect só em loopback `http://127.0.0.1` ("Do not substitute with `localhost`"); só a porta pode variar | **bloqueado** (mesma frase de terceiros) | **bloqueado**: só API key e ADC documentados |
| Inferência pela assinatura | **suportado para apps open source e locais**: "These docs explain ChatGPT plan usage for open-source and locally hosted apps." Elegibilidade depende de ser open source (ver §3). Mobile: não citado nem excluído pelas páginas open source | **bloqueado**: "route requests through Free, Pro, Max, or Ultra plan credentials" proibido | **bloqueado**: sem rota documentada |
| Endpoint de inferência | **suportado**: `POST https://api.openai.com/v1/responses` com Bearer; `store: false` e `stream: true`; sucesso só após `response.completed`. Não usar `backend-api` | n/a | n/a |
| Histórico da conversa | **parcial**: `previous_response_id` deve ser omitido sobre HTTP, o que implica reenviar o histórico do cliente (inferência; a página não diz "resend" literalmente). Mensagem `system` explícita é rejeitada | **bloqueado** (rota) | **desconhecido**: SDK é harness Python local |
| Ferramentas | **parcial**: não suportadas: image generation, file search, Code Interpreter, native computer use, hosted MCP/connectors, Responses `tool_search`, áudio/vídeo, Files API, transcrição. **Function tools e custom tools: não confirmadas** (nenhuma página as lista como suportadas nem como vetadas) | **bloqueado** (rota) | **desconhecido** |
| Modelos | **suportado**: `GET https://api.openai.com/v1/models` com o mesmo token; manter `visibility: "list"`. Ids inconsistentes nas páginas (`gpt-6.1-sol` no curl, `gpt-6.2-sol` nos SDKs) | **bloqueado** (rota) | **desconhecido**: Gemini API keys, sem assinatura |
| Esforço (reasoning) | **desconhecido** (não citado) | **bloqueado** (rota) | **desconhecido** |
| Cancelamento | **desconhecido** para inferência; sign-in tem "stop the attempt" em `access_denied` | **bloqueado** (rota) | **desconhecido** |
| Multicontas | **suportado**: "Your app needs to manage multiple account registrations"; "Switching accounts does not require signing out of every other saved account." Cada registro tem client_id e credenciais próprios | **bloqueado** (rota) | **desconhecido** |
| Tokens | **suportado com dados**: access `expires_in: 3600` (1 h); refresh válido 30 dias, rotativo ("returns a replacement refresh token with a fresh 30-day lifetime"); refresh serializado por sessão | **bloqueado** | **desconhecido** |
| Revogação | **parcial**: "Stop using the tokens and clear them locally after revocation."; sucesso = HTTP 200 vazio. **Nome do endpoint não encontrado** em nenhuma página lida (`revocation_endpoint` não confirmado). Falha de refresh: não descrita | n/a | n/a |
| Cotas consultáveis | **desconhecido**: seção "ChatGPT plan usage" (só título lido) | **bloqueado** (rota) | **desconhecido** |
| Limites | **suportado como restrição**: os limites "apply to ChatGPT plan usage through Sign in with ChatGPT and `https://api.openai.com/v1`". 429 `subscription_sharing_usage_limit_exceeded`: pausar; "Do not assume the entire plan is empty or infer a reset time". **Janela de 5 h do Plus não encontrada** | n/a | n/a |
| Erros | **suportado**: 401/403 no admission; 503 com backoff limitado; 400 não repetir o mesmo corpo; "Do not erase credentials solely because of a temporary network or infrastructure failure." | n/a | n/a |
| Cobrança | Login ChatGPT usa créditos do plano; API key usa preço de API ("When you sign in with an API key, Codex uses standard API pricing..."). Paga ou hospedada remotamente: formulário de interesse | Assinatura para terceiros: **bloqueado**. API paga: decisão do dono | **desconhecido** para assinatura |
| Distribuição | **condicionado**: open source / local; "The standard OAuth app review applies." (native-mobile); preview | **bloqueado** por termos; nome/logo Claude Code proibidos | **desconhecido** |
| Execução no Android | **bloqueado para app-server**: é processo filho `codex app-server --listen stdio://`; Android não executa binário fora do APK (W^X, §4). Fluxo de login e inferência HTTP não depende disso | **desconhecido**: Agent SDK executa binário Claude Code; sem Android documentado | **desconhecido**: wheels só macOS, Linux e Windows |

## 2. Citações decisivas

**Codex / ChatGPT (trilha open source)**
- "These docs explain ChatGPT plan usage for open-source and locally hosted apps." — https://developers.openai.com/siwc/token-sharing-open-source
- "Choose and persist this host's `ext_agent_host_id` before its first sign-in, or reuse its existing value for the same host." — https://developers.openai.com/siwc/token-sharing-open-source/sign-in
- "Use an HTTP loopback callback on `127.0.0.1` from initial registration onward." e "Do not substitute with `localhost`." — mesma URL
- "`code_challenge_method` as `S256`." — mesma URL
- "Identity scopes: `openid profile email`." e "ChatGPT plan usage scopes: `offline_access resource.invoke chatgpt.tokens.use.direct`." — mesma URL. "A valid ID token alone does not authorize ChatGPT plan usage." — mesma URL
- "Send `store: false` and `stream: true` on each HTTP inference request in this flow." — https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference (citação via resumo: "Set `store` to `false` and `stream` to `true`...")
- "Access tokens are valid for one hour (`expires_in: 3600`)." e "Refresh tokens are valid for 30 days." — https://developers.openai.com/siwc/token-sharing-open-source/token-reference
- "Your app needs to manage multiple account registrations so users can choose an existing ChatGPT account or add another." — https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions
- "Do not assume the entire plan is empty or infer a reset time from this code alone." — https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery
- "Configurations that emit Responses `tool_search` will fail." e "Your app must refresh the OAuth token." — https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations
- "Let users sign in with ChatGPT and use their ChatGPT plan for eligible AI requests in your app." — https://developers.openai.com/siwc (geral)
- "Users sign in through the system browser and return to your mobile app." — https://developers.openai.com/siwc/quickstart (fluxo móvel geral, não a trilha loopback)
- "Access tokens are intended for trusted scripts, schedulers, and private CI runners." — https://learn.chatgpt.com/docs/auth (redirecionado de developers.openai.com/codex/auth)

**Claude**
- "Anthropic does not permit third-party developers to offer Claude.ai login into their own applications, or to route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users." — https://code.claude.com/docs/en/legal-and-compliance
- "Unless previously approved, Anthropic does not allow third party developers to offer claude.ai login or rate limits for their products, including agents built on the Claude Agent SDK." — https://code.claude.com/docs/en/agent-sdk/overview
- "The Claude Code binary must not be modified." — https://code.claude.com/docs/en/legal-and-compliance

**Antigravity**
- "The Python SDK runs the Antigravity agent harness as a local process under your application's control." — https://antigravity.google/docs/sdk/
- "Authenticate with Gemini API keys, Gemini Enterprise Express or Standard ADC, custom gateways, or offline local models." — https://antigravity.google/docs/sdk/
- "the platform wheels for macOS, Linux, and Windows bundle the compiled local runtime binary." — https://antigravity.google/docs/getting-started/?tab=sdk

## 3. Decisão de arquitetura por provedor

**Codex / ChatGPT — rota candidata, habilitar em desenvolvimento (decisão do supervisor).**
- Arquitetura: laço de agente próprio no aparelho. Function tools sobre Responses (ainda não confirmadas). Login por Custom Tab/navegador do sistema e servidor loopback `127.0.0.1` dentro do app. Sem servidor próprio (D3).
- Token: guardado pelo app no armazenamento privado do app, cifrado (Keystore: recomendação minha, não lida em fonte oficial). `~/.codex/auth.json` é desktop e não se aplica. Um registro protegido por `client_id` e identidade verificada da conta.
- Fronteira de dados: o texto e o histórico vão para a OpenAI. Contexto transferido de outro provedor exige confirmação (D9/D12).
- Revogação: logout local limpa tokens e chama a revogação. Endpoint não confirmado; sem ele, a revogação remota fica como pendência.
- Risco de design (inferência, NOT_RUN): o listener loopback precisa sobreviver enquanto o usuário está no navegador. O Android pode encerrar o processo nesse intervalo.

Ressalvas explícitas:
1. Mobile: as páginas open source não citam nem excluem Android. O fluxo móvel de login citado (`/siwc/quickstart`, `/siwc/native-mobile`) é outro, com callback direto no app.
2. Isto **não é** o runtime Codex/app-server. A5.3 (thread/turn do app-server) segue sem rota móvel, porque o app-server é processo filho por stdio.
3. Inferência, continuidade e ferramentas = **NOT_RUN** até haver conta do dono autorizada. Nada aqui é PASS de execução.
4. Elegibilidade depende de o projeto ser open source. O repositório é público (`origin` = github.com/playertwo1/prompt-lens) e `Cargo.toml` declara `license = "MIT"`, mas **não há arquivo LICENSE na raiz**. Pendência do dono.

Destrava: (a) conta do dono e licença publicada; (b) confirmação de function tools; (c) endpoint de revogação; (d) comportamento de refresh com falha; (e) teste no aparelho do loopback com o navegador.

**Claude — bloquear o conector.**
- Login e inferência pela assinatura são proibidos a terceiros. A integração não pode extrair, guardar nem repassar credenciais de Claude.ai.
- Destrava só com autorização escrita da Anthropic ("unless previously approved"). API paga da Console é alternativa que exige decisão do dono. Não substitui a assinatura.

**Antigravity — bloquear o conector.**
- Nenhum OAuth pessoal documentado. Caminhos: API key, ADC e modelos locais. SDK é harness Python local, sem wheel para Android.
- Login Google genérico não comprova acesso ao Antigravity.
- Destrava: superfície OAuth oficial de cliente e runtime oficial para Android. Não reutilizar client IDs de IDE ou CLI.

## 4. Android

| Tema | Regra (fonte) | Consequência para o projeto |
|---|---|---|
| Overlay | `ACTION_MANAGE_OVERLAY_PERMISSION`: "Show screen for controlling which apps can draw on top of other apps." `canDrawOverlays`: "As of API level 23, an app cannot draw on top of other apps unless it declares `SYSTEM_ALERT_WINDOW` in its manifest, *and* the user specifically grants the app this capability. To prompt the user ... the app must send an intent with the action `ACTION_MANAGE_OVERLAY_PERMISSION`." (developer.android.com/reference/android/provider/Settings) | Concessão feita pelo usuário na tela de sobreposição. Comportamento com permissão negada: NOT_RUN. |
| Play e overlay | Página de permissões restritas: "Direct users to the system settings page for approval of special permissions (for example, `SYSTEM_ALERT_WINDOW`)." (support.google.com/googleplay/android-developer/answer/16558241). Texto de declaração específico de SAW não encontrado. | Fluxo de aprovação pela tela do sistema. Declaração no Play: pendente, texto não localizado. |
| Bubbles | "Notification bubbles are enabled by the user." API 30+ exige "conversation requirements". Activity com `resizeableActivity` e `allowEmbedded`. "When the bubble is collapsed or dismissed, the activity is destroyed." (developer.android.com/develop/ui/compose/notifications/bubbles) | Bubble é opt-in e precisa de shortcut e Person. A página não exige permissão de overlay (inferência por ausência). Estado da sessão no SessionStore, porque o processo pode morrer ao recolher. |
| Foreground service, tipos | API 34+: tipo obrigatório. `specialUse`: "Covers any valid foreground service use cases that aren't covered by the other foreground service types." `dataSync`: "Transfer data between a device and the cloud over a network." Nenhum tipo cobre overlay. | Turno de IA em andamento: `dataSync` (candidato, inferência). Overlay sem tipo próprio. |
| `dataSync`, limite (API 35+) | "The system permits `dataSync` and `mediaProcessing` foreground services to run for a total of 6 hours in a 24-hour period, after which the system calls ... `onTimeout`." Limite compartilhado por app; reinicia quando o app volta ao primeiro plano. Ao estourar: "the service has a few seconds to call `stopSelf()`"; senão, "Fatal Exception: android.app.RemoteServiceException". Com limite esgotado: `ForegroundServiceStartNotAllowedException`. (developer.android.com/develop/background-work/services/fgs/timeout) | Sessão de agente em `dataSync` não pode ser contínua em segundo plano: teto de 6 h por 24 h, com parada forçada. Turnos longos precisam ser fragmentados e salvos. Iniciar a partir de ação do usuário no app dá o teto completo depois que o app vai ao segundo plano (fonte: mesma página, item 3). |
| `specialUse`, Play | "you may declare the foreground service `TYPE_SPECIAL_USE` type" em "rare cases". "All foreground service types are subject to review." Para cada tipo: "Include a link to a video demonstrating each foreground service feature." Para usos não listados: "For certain use cases, we suggest using alternative APIs." (support.google.com/googleplay/android-developer/answer/13392821) | `specialUse` é possível, mas é raro e revisado, com vídeo de demonstração. Risco de rejeição alto para overlay. |
| Início em segundo plano | API 31+: não iniciar FGS em segundo plano, salvo exceções. Exceções: "The user performs an action on a UI element related to your app ... bubble, notification, widget, or activity." e "Your app holds the SYSTEM_ALERT_WINDOW permission." Em API 35+: "the app must currently have a visible overlay window." | Iniciar o FGS a partir de toque no balão ou notificação. Não iniciar sessão do segundo plano sozinha. |
| Bateria | "The user turns off battery optimizations for your app." é exceção. | Opcional; não garante execução. |
| Teclado | "Your app is the device's current input method." é exceção de início. | D10 (teclado) é outro produto: IME. |
| Execução local (W^X) | API 29+: "Execution of files from the writable app home directory is a W^X violation." "Apps should load only the binary code that's embedded within an app's APK file." "Untrusted apps that target Android 10 cannot invoke `execve()` directly on files within the app's home directory." (developer.android.com/about/versions/10/behavior-changes-10) | Binário baixado e executado do diretório do app: bloqueado. Binário empacotado no APK: o caminho que a página endossa. `nativeLibraryDir` e `extractNativeLibs`: só fontes da comunidade, não confirmadas. Isolamento e AVF: não abertos. Codex/Claude CLI no aparelho: bloqueado nesta forma. |
| Captura de tela | `mediaProjection` FGS: `createScreenCaptureIntent()` mostra consentimento ao usuário antes de criar o serviço. | D11 (captura pontual). Captura contínua fora (D5). |

## 5. Testes com conta real e no aparelho

Todos **NOT_RUN**: não há conta autorizada; nenhum login foi tentado; nenhum token foi lido. Também **NOT_RUN**: overlay, bubble, FGS, W^X, loopback no aparelho e permissão negada (sem aparelho nesta consulta).

## 6. Lacunas

- Não abertos: Android Virtualization Framework; `isolatedProcess`; texto de declaração de SYSTEM_ALERT_WINDOW no Play.
- Codex: confirmar function tools; endpoint de revogação; comportamento de refresh com falha; Plus 5 h (não encontrado); esforço de raciocínio; cancelamento de inferência; planos incluídos; sessão thread/turn. O app-server veio truncado (168 KB, lidos 100 KB).
- Codex: `developers.openai.com/codex/*` redireciona para `learn.chatgpt.com/docs/*`; registro a mudança.
- Codex: ids de modelo inconsistentes nas páginas (`gpt-6.1-sol` e `gpt-6.2-sol`).
- Codex: páginas open source não tratam de mobile.
- Claude: versão do Agent SDK não lida; sem menção a Android.
- Antigravity: página de autenticação do SDK lida parcialmente.
- Citações via WebFetch: conferir literal antes de decisão.

## 7. Registro

Único arquivo deste trabalho: `docs/qa/android/compatibilidade.md` (e `docs/qa/android/A0.md`, registro da fatia). Sem alterações em código ou em outros arquivos. A0.3 documental concluída, com NOT_RUN para toda prova com conta. A0.4 (aparelho) e A0.5 (arquitetura final) seguem pendentes para o supervisor e o dono.
