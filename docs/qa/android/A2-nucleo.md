# A2.1 — Núcleo Rust para Android: mapa, build, fixtures e contrato Kotlin

Base: `2266574` (branch `feat/android-v2`). Nada commitado. Roteiro de origem: `docs/roadmap/android/A2-EDITOR.md`, item A2.1.

Reproduzir: `cargo run --locked -p promptlens-core --example exportar_fixtures` (exemplo em `crates/promptlens-core/examples/exportar_fixtures.rs`). Duas execuções geraram os mesmos SHA-256 (§4).

## 1. Mapa da API pura

Celular = entra no porte Kotlin. FS = filesystem; proc = processo.

| Módulo | Função / tipo | Entrada → saída | FS / proc / SQLite | Celular |
|---|---|---|---|---|
| `prompts::assemble` | `build_enhance_input`, `finish_output`, `finish_continuation_output` | `EnhanceParams` → `EnhanceInput{system,user,bypass,...}`; texto bruto → texto final | não | sim |
| `prompts` | `build_system_prompt`, `Style` (9), `agent_hint`, `sdd_phase_hint`, `structure_shape` | `SystemPromptInput` → `String` | não | sim |
| `prompts::language` | `detect_language`, `plainly_not_english`, `language_name` | texto → código ISO ou `None` | não | sim |
| `prompts::command` | `split_lead_command`, `is_bare_command`, `strip_think`, `clean_output`, `stitch_continuation` | texto → comando/resto/texto | não | sim |
| `rules` | `applicable_rules`, `rule_applies`, `project_scope`, `sanitize_rules`, `sanitize_structures`, `find_structure` | regras + workspace + projeto → textos | não | sim |
| `quick` | `sanitize_library`, `resolve_slots`, `assign_slot`, `run_quick`, `starter_pack`, `merge_*`, `*_inline_trigger*`, `append_to_draft` | biblioteca → biblioteca/slots/texto | não (`starter_pack` usa `i18n`) | sim |
| `quick` | `export_*`, `parse_imported_snippets`, `QuickSearchIndex` | JSON/YAML ↔ biblioteca | não (serde) | sim, sem prioridade |
| `variables` | `expand`, `expand_all`, `expand_structure`, `extract_cursor` | texto + `Variables` → texto/offset | não | sim |
| `variables` | `read_branch_fast`, `Variables::from_project`, `current_date_time` | caminho → branch / relógio | FS (`.git/HEAD`), relógio | não (o celular não tem repo) |
| `context::format` | `fit_budget`, `format_project_context`, `as_material`, `escape_attr`, `build_user_message_with_refinement`, `priority` | itens → itens/XML/mensagem | não | sim |
| `context::secrets` | `redact_secrets_detailed`, `redact_secrets_with_entries`, `redact_code_with_entries`, `redact_attachment_detailed`, `redact_file_with_entries`, `contains_secret`, `is_config_file`, `mask_key_tails` | texto → texto mascarado + entradas | não | sim (A2.5 obrigatório) |
| `context` | `Level` (5 variantes), `budget`, `relevant_files` | nível → constantes | não | sim |
| `context` | `ContextEngine::gather`, `Request`, `Options` | repo → `ContextBlock` | FS, git (proc), `ignore`, threads | não (só o `ContextBlock` é consumido) |
| `attachments` | `classify`, `sniff_image`, `sanitize_file_name`, limites | bytes/nome → tipo ou erro | não na função pura; `read_attachment_file`, `AttachmentStore` usam FS/tokio | parcial (A2.4: classificar; leitura pelo Android) |
| `presets`; `pipeline`, `providers`, `fallback`, `cli_runner`, `stream`, `storage`, `evals` | perfil → URL/chave; chamadas HTTP, CLIs, SQLite | `EnvKeyFallback` lê env; `is_local_url` em providers | rede / proc / SQLite | não (provedor, fora do A2.1) |

## 2. Compilação para Android (literal)

Ambiente: `rustup target add aarch64-linux-android` (instalado). NDK `28.2.13676358`, clang `aarch64-linux-android26-clang.cmd`, `llvm-ar.exe`. Variáveis `CC_aarch64_linux_android`, `CXX_…`, `AR_…` apontando para o NDK. `CARGO_TARGET_DIR` mantido em `C:/Users/notefael/.cache/cargo-target`.

```
cargo check -p promptlens-core --target aarch64-linux-android --locked
    Compiling ring v0.17.14 / libsqlite3-sys v0.41.0 (C via NDK clang)
    Checking reqwest v0.12.28 / Checking promptlens-core v0.2.0
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 10m 52s
EXIT=0   (0 warnings)
```

Limite: é `check`, sem link nem execução em aparelho. Não medi tamanho de `.so`. O tempo inclui espera por lock do diretório de build compartilhado com outros agentes.

## 3. Recomendação: porte Kotlin (não JNI) para o subconjunto puro

Evidência: o core compila para Android, então JNI é tecnicamente viável. Mesmo assim, recomendo Kotlin para o subconjunto puro (prompts, rules, quick, variables, secrets, context::format):

- O subconjunto é texto + regex, sem FS, processo nem rede no caminho de cálculo. O crate inteiro traz `rusqlite` (C), `reqwest`/rustls e `tokio`/`process`, peso sem uso no celular.
- JNI exige cadeia NDK no CI e nos releases (`cargo-ndk`) e uma ponte de tipos. O risco real é o dialeto de regex, coberto pelas fixtures (§5.1).
- Plano B: se as fixtures acusarem divergência de regex que não se resolva com flags, criar um crate `promptlens-text` só com o subconjunto e expô-lo por JNI. Isso exige mudança de `Cargo.toml`, fora deste item.

## 4. Fixtures (`docs/qa/android/fixtures/`)

SHA-256 (duas execuções idênticas):

```
ec0a6d49fe161e90b3387b915ce75398653a203f79325fd798c48c96be9fd1b3  niveis.json   (15 KB)
5047c4361e6bd416941544b0e01cca155dc3f1d689a0dd1d7fb02d34f0ad8237  prompts.json  (106 KB)
193142a279f4e63ae455338b9a3c40d2686e70042408dceda17a6fffee166a26  quick.json    (21 KB)
da800cf763c4b0174e3fa3526c662bddf7e34a218a6847dbf1479fdbed72716a  regras.json   (8 KB)
a691a660ae69b36878a32fff6668c5b759e263a013f8364c60b8c452cfc5cc12  segredos.json (64 KB)
417ed96811f8c42e356b5d309f3a9572fcc1708c78a5f619d9164bfdc3e3fae7  variaveis.json (4 KB)
```

| Arquivo | Casos | Conteúdo |
|---|---|---|
| `prompts.json` | 58 | 13 modos (Auto, Bug Fix, Feature Spec, Refactor, Review, Concise, Detailed, Feature, Plan, Custom e estruturas brief/steps/plan) × 4 combinações de idioma. Mais bypass, comando, refinamento, continuação, catálogo de skills, anexo. `system` guardado como `base` (uma vez) + `system_sufixo`. Também: 7 detecções de idioma, 9 comandos, 6 saídas do modelo, 3 continuações, 3 costuras, neutralização e escape XML |
| `niveis.json` | 5 + 2 + 1 | Níveis Off a Max sobre projeto sintético; sem projeto; `allow_project_files=false`; caso Deep com `config/app.yaml` mascarado. 5 casos de `fit_budget` (ordem, trimmed, pular item, fronteira, orçamento 0) |
| `segredos.json` | 52 | Um caso por padrão de `SECRET_PATTERN_SPECS` (17), PEM e cauda de diff, contextuais (URL, Bearer, Authorization, AccountKey, `-u`, flag, atribuição, JSON, literal), 10 negativos, múltiplos por linha e por categoria, CRLF, unicode, arquivo. Cada caso tem saídas tipada, código, arquivo e anexo. Entrada só como `entrada_partes` (fragmentos concatenados em tempo de execução). Também `arquivos_config` (7) e `marcas_existentes` (3) |
| `variaveis.json` | 12 + 7 + 2 + 1 + 3 | `expand` (caixa, espaços, desconhecida, sem fechamento, aninhada, valor não reexpandido), `extract_cursor` (offset em bytes), `expand_all`, `expand_structure`, `read_branch_fast` (HEAD em ref, destacado, sem git) |
| `quick.json` | 7 + 11 → 8 + 4 + 2 | Gatilhos; biblioteca com 11 prompts e 5 pastas saneadas para 8 e 2; slots global e projeto; 4 atribuições; 2 execuções (insert/send); pacotes iniciais pt/en; mesclagem; gatilho inline |
| `regras.json` | 7 + 4 + 7 | Regras global/projeto/legado/desativada/vazia; contextos aplicáveis; `rule_applies`; saneamento com limites; estruturas (conflito com embutida, seção vazia, 15 seções); busca; trecho de regras no sistema |

## 5. Contrato do porte Kotlin

### 5.1 Regras gerais

- Contagem de caracteres é de **code points** (`chars().count()`), não de UTF-16. Use `codePointCount`. Vale para `fit_budget`, saneamento e limites.
- `extract_cursor` devolve offset em **bytes UTF-8** (fixture `ção {{cursor}}!` → 6).
- CRLF e LF são preservados. Nenhum passo normaliza quebras; `Tracker::mask` (`secrets.rs:120-178`) reemite as quebras do trecho mascarado.
- Regex: use `Pattern.UNICODE_CHARACTER_CLASS` (para `\w`, `\b`, `\s` Unicode, como no Rust). `$` do Rust (fim do texto) vira `\z` em Kotlin, pois o `$` Java casa antes de `\n` final.
- `(?i)` do Rust é case-fold Unicode: use `CASE_INSENSITIVE | UNICODE_CASE`. `\p{Han}` vira `\p{IsHan}`.
- Ordem de iteração e de entradas de redação segue a tabela de padrões, não a posição no texto (fixture `multiplos-por-linha`).

### 5.2 Assinaturas sugeridas

```kotlin
fun buildSystemPrompt(i: SystemPromptInput): String          // prompts/mod.rs:270
fun buildEnhanceInput(p: EnhanceParams): EnhanceInput        // assemble.rs:73; finishOutput:135; finishContinuationOutput:145
fun splitLeadCommand(prompt: String, known: List<String>, listRead: Boolean): LeadCommand?  // command.rs:76
fun detectLanguage(text: String): String?                    // language.rs:269
fun applicableRules(rules: List<Rule>, workspace: String, project: String?): List<String> // rules.rs:121
fun fitBudget(items: List<Item>, budget: Int): List<Item>    // format.rs:24
fun expand(text: String, v: Variables): String               // variables.rs:180
fun extractCursor(text: String): Pair<String, Int?>          // variables.rs:207 (offset em bytes)
fun sanitizeLibrary(lib: QuickLibrary): QuickLibrary         // quick.rs:184
fun resolveSlots(prompts: List<QuickPrompt>, project: String?): Array<QuickPrompt?> // quick.rs:269
fun assignSlot(prompts: MutableList<QuickPrompt>, id: String, slot: Int?, now: Long): Boolean // quick.rs:298
fun redactSecretsDetailed(text: String): RedactionReport     // secrets.rs:850
fun redactCodeWithEntries(text: String): RedactionReport     // secrets.rs:873
fun redactFileWithEntries(path: String, text: String): RedactionReport // secrets.rs:914
fun redactAttachmentDetailed(name: String, text: String): RedactionReport // secrets.rs:902
```

### 5.3 Algoritmos que não são óbvios

**Sistema (prompts/mod.rs:270-…).** Ordem fixa: `BASE` → (estrutura com seções **ou** `style.rule`, nunca os dois) → dica de agente → comando ativo **ou**, sem comando, catálogo de skills → dica SDD → idioma → instrução personalizada → regras. Juntado com `"\n\n"`. `build_enhance_input` devolve `bypass` quando o prompt é só um comando e não há anexos (assemble.rs:73-90).

**Idioma (mod.rs:244-268).** `auto` chama `detectLanguage`; se nulo e `plainlyNotEnglish`, manda o modelo usar o idioma do `<request>`. Nome e cabeçalhos traduzidos só quando o idioma não é inglês.

**Comando inicial (command.rs:6-100).** `LEAD = ^([/$@][A-Za-z][A-Za-z0-9._:-]{0,63})(?:\s+([\s\S]*))?$`. Casa com a lista conhecida (case-insensitive, `-`/`_`/`:` viram `.`, `$` aceita nome de skill `^[a-z][a-z0-9-]*$`). Sem lista lida, só `/` com `TOOL_NAMESPACED` (`speckit|openspec|bmad|ecc|impeccable`) ou `ns:nome`, excluindo `FILE_EXT`.

**Limpeza (command.rs:162-171, 173-206).** Remove `<think>…</think>`, preâmbulo `Here's|Here is … prompt|version:`, cerca ``` externa e tags `<request>|<prompt>|<final_prompt>` externas. Depois `restore_lead_command` recoloca o comando sem duplicar.

**Costura de continuação (command.rs:208-260).** Sobreposição entre prefixo e sufixo só é removida se: contém espaço, **ou** tem ≥3 caracteres e o próximo é fronteira (espaço ou pontuação ASCII), **ou** tem ≥5 caracteres. Sem espaço no sufixo, `"abcdef"+"defghi"` **não** deduplica (fixture).

**Orçamento (format.rs:24-50).** Ordena por prioridade (estável; `priority` em format.rs:9-19). Para cada item: se cabe, entra. Se não cabe e `restante > 400`, entra cortado: `head = room chars`, `room = restante - 17 - 1`, conteúdo `head + "\n…(trimmed to fit)"`, `note="trimmed"`, e o orçamento se esgota. Se não cabe e `restante ≤ 400`, **pula** o item e continua com os menores.

**Níveis (context/mod.rs).** Budgets: Off 0, Basic 1000, Standard 12000, Deep 28000, Max 45000 (99-107). Relevantes: Deep 6, Max 10 (110-116). Snippet 1400/1800 e diff 5000/9000 (132-138). Gating: Off devolve bloco vazio (535-539); sem permissão de arquivos rebaixa para Basic com `note.project_files_off` (543-546); sem raiz `note.no_project` (567); arquivos do projeto a partir de Standard (577); git e relevância a partir de Deep (587, 704). Fixture: Deep e Max dão o mesmo resultado em projeto pequeno.

**Redação (secrets.rs).** Passo do texto (`redact_secrets_cow`, 713-728): DASHED `(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}` (só se houver `sk-`/`pk-`/`rk-`) → `mask_formats` (613-… em 548-572: bloco PEM se houver `PRIVATE KEY-----`, depois cauda, depois os 17 padrões na ordem da tabela) → contextuais (`mask_contextual_secrets`, 614-711): URL (se `://` e `@`), Bearer, Authorization, AccountKey, `-u`, depois, a partir das palavras-segredo (`secret_word_hits`, 541), flag, quoted, atribuição. Código (`redact_code_cow_with_hits`, 746-793): DASHED só com dígito e `!continues_name` (730-741), depois `mask_formats`, depois só o literal (`SECRET_LITERAL_SUFFIX`). Config (`redact_code_and_config_cow`, 799-830): código, depois DASHED sem exigir dígito e contextuais. Anexo (902-912): config se `is_config_file(nome)` **ou** não for fonte reconhecida.

**Rótulo e placeholder (secrets.rs:62-84, 120-178).** Rótulo: ASCII alnum em maiúsculas, separadores viram `_` único, aparado, máximo 48, vazio → `SECRET`. Nomeado (variável antes do `=`/`:` na mesma linha, `preceding_var_name` 86-110, candidato ≥3 letras, não padrão de segredo): `[REDACTED_<LABEL>]`, agregado por rótulo. Não nomeado: `[REDACTED_<LABEL>_<n>]` com sequência por rótulo, uma entrada por ocorrência. Sem tipo: `[redacted]`. Exclusões: `is_count` (345: `tokens\s*$` com `^[0-9]+[\]})]*$`), valor com `(` (função), já mascarado (49-53), marcador exato (54-60).

### 5.4 Padrões de formato (`secrets.rs:219-265`, ordem da tabela)

| Rótulo | Regex (Rust = Kotlin, com `\z` no lugar de `$`) |
|---|---|
| STRIPE_KEY | `\b(?:sk\|pk\|rk)_(?:live\|test)_[A-Za-z0-9]{16,}` |
| GITHUB_TOKEN | `\bgh[pousr]_[A-Za-z0-9]{20,}` ; `\bgithub_pat_[A-Za-z0-9_]{20,}` |
| GITLAB_TOKEN | `\bglpat-[A-Za-z0-9_-]{20,}` |
| NPM_TOKEN | `\bnpm_[A-Za-z0-9]{36}\b` |
| GOOGLE_API_KEY | `\bAIza[0-9A-Za-z_-]{35}(?:$\|([^A-Za-z0-9_-]))` (fronteira no grupo 1) |
| AWS_ACCESS_KEY | `\b(?:AKIA\|ASIA)[0-9A-Z]{16}\b` |
| SLACK_TOKEN | `\b(?:xox[abprs]\|xapp)-[A-Za-z0-9-]{10,}` |
| JWT_TOKEN | `\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}` |
| HF_TOKEN | `\bhf_[A-Za-z0-9]{30,}\b` |
| XAI_API_KEY | `\bxai-[A-Za-z0-9]{32,}` |
| GROQ_API_KEY | `\bgsk_[A-Za-z0-9]{32,}` |
| SENDGRID_KEY | `\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}` |
| WEBHOOK_SECRET | `\bwhsec_[A-Za-z0-9+/=]{24,}` |
| DIGITALOCEAN_TOKEN | `\bdo[por]_v1_[a-f0-9]{64}\b` |
| TELEGRAM_BOT_TOKEN | `\b[0-9]{8,10}:AA[A-Za-z0-9_-]{33}(?:$\|([^A-Za-z0-9_-]))` (fronteira no grupo 1) |
| SLACK_WEBHOOK | `\bhooks\.slack\.com/services/[A-Za-z0-9_/-]{20,}` |

Contextuais e auxiliares (`secrets.rs`): `KEY_BLOCK` 211 `-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)`; `KEY_END` 214 e `KEY_LINE` 216 (cauda); `SECRET_WORD` 295 `(?:(?:api|private|access|auth|encryption|signing)[_-]?key|token|secret|passw(?:or)?d|credential)` (i); `URL_PASSWORD` 301 `\b([a-z][a-z0-9+.-]{1,20}://[^\s:@/]*:)([^\s@/]+)@` (i); `BEARER` 303 `\b(Bearer[ \t]+)([A-Za-z0-9._~+/=-]{16,})`; `AUTH_HEADER` 304 `\b(authorization["']?[ \t]*[:=][ \t]*["']?(?:[A-Za-z]+[ \t]+)?)([^\s"',;]{6,})` (i); `ACCOUNT_KEY` 307 `\b(AccountKey[ \t]*=[ \t]*)([^\s"',;]{6,})` (i); `USER_FLAG` 309 `((?:^|\s)(?:-u|--user|--proxy-user)[ =]+["']?[^\s:"']+:)([^\s"']+)`; `SECRET_ASSIGNMENT_SUFFIX` 315 `\A(["']?\s*[:=]\s*["']?)([^\s"',;]{6,})`; `SECRET_QUOTED_SUFFIX` 313; `SECRET_FLAG_SUFFIX` 311; `SECRET_LITERAL_SUFFIX` 320 (código, valor entre aspas ≥12 com letra e dígito e não-URL); `PLAIN_URL` 325; `CONFIG_ENDING` 329 e `SOURCE_ENDING` 332 (extensões); `CONFIG_NAME` 338.

### 5.5 Variáveis, rascunho, saneamento

- `expand` (variables.rs:180-205): uma passada. Nome = `trim` + minúsculas ASCII. Só as pontas são aparadas (a doc diz "espaços internos", o código não). Desconhecido ou `None` mantém o texto literal, incluindo `{{`. O primeiro `}}` fecha. Valor inserido não é reexpandido.
- `extractCursor` (207-229): primeiro `{{cursor}}` (trim + ignore case). Remove e devolve o offset em bytes.
- `sanitizeLibrary` (quick.rs:184-240): trim de id; prompt sem id ou com texto em branco sai; título vazio vira primeira linha cortada em 40; pin fora de 1..8 vira null; **um pin por (escopo, slot)**, o primeiro vence; **um gatilho por (escopo, minúsculas)**, o primeiro vence; pasta inexistente zera `folderId`.
- `resolveSlots` (269-296): para cada slot, candidatos com `pin==n` aplicáveis; escopo projeto vence global; dentro do grupo, maior `updatedAt`, empate → menor `id`.
- `assignSlot` (298-318): slot fora de 1..8 ou id inexistente → false. Desafixa quem ocupava o slot **no mesmo escopo**.
- Gatilho (`sanitizeTrigger`, 172): trim, recusa espaço interno, corta em 32 caracteres.
- `ruleApplies` (rules.rs:110): escopo vazio = global; `project:<chave>` só no projeto exato (chave = `project_scope`, 101-107, trunca o caminho em 192); outro valor = workspace legado.
- `applicableRules` (121): só `enabled`, texto não-branco, aplicável; devolve textos aparados na ordem de cadastro. `ruleApplies` **não** checa `enabled` nem texto (fixture `regra_aplica`).
- `sanitizeRules` (130): texto aparado e cortado em 500 caracteres; escopo cortado em 200 (sem aparar); descarta id ou texto vazio; máximo 1000.
- `sanitizeStructures` (143): ids de embutidas são rejeitados; seções aparadas, vazias removidas, máximo 12; máximo 20 estruturas.

## 6. Divergências, achados e não coberto

- **Achado (segurança, A2.4/A2.5):** `redactFileWithEntries("notas.txt", "token=…")` **não** mascara (caminho de código, sem aspas). `redactAttachmentDetailed` mascara (trata `.txt` como config). Anexos devem usar a função de anexo.
- **Achado (falso positivo):** modo tipado/texto mascara `meu-sk-cardapio…` e `token = "https://…"`. O modo código não. A prévia do celular deve escolher a função pelo tipo de conteúdo.
- **Achado:** `ruleApplies` ignora `enabled`; use `applicableRules`.
- **Divergência:** `Level` tem 5 variantes (Off, Basic, Standard, Deep, Max). A UI "1–5" (A2.5) precisa de mapeamento explícito; a decisão é do usuário.
- **Não existe no core:** validação de variáveis obrigatórias (A2.3). `restantes_no_exemplo` em `variaveis.json` é derivado no exemplo e não é função do core.
- **Não exportado:** presets, providers, pipeline, storage, cli_runner, evals, `attachments` com FS. Não cobertos pelas fixtures.
- **Não coberto por fixture:** projeto com git (status/log/diff), arquivos relevantes com palavra-chave em profundidade, `Options.always_include`, leitura real de anexos, busca de quick prompts (`search_quick_prompts`).
- **Não coberto pela compilação:** link e execução no aparelho; tamanho de `.so`.
- **Operacional:** o diretório de build é compartilhado com outros agentes, e a compilação esperou lock por vários minutos. O exemplo foi reformatado durante a tarefa por outra execução de rustfmt. Os hashes foram conferidos após a última alteração.
