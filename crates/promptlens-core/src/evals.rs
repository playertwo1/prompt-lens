//! Evals determinísticos do P2 (CP2), guiados por `docs/fork-reference/fixtures-eval.json`.
//!
//! Sem modelo real: o que se valida é tudo o que o PromptLens controla —
//! 1. os casos determinísticos (`prompts-commands-and-language`, `providers-cli-and-llm`);
//! 2. a montagem do system+user dos 8 casos de eval (arquivos, comandos e regras reais do contexto
//!    chegam ao modelo; comando inicial, idioma, dica do agente e fase SDD corretos);
//! 3. o pós-processamento (limpeza, comando restaurado) contra os `globalChecks` do fork;
//! 4. fallback automático ponta a ponta, 0 chaves em texto puro e busca FTS5 do histórico.

use crate::cli_runner::{CliKind, cli_args};
use crate::context::{CancellationToken, CapKind, Capability, ContextBlock, Item};
use crate::error::{ErrorCode, LlmError};
use crate::fallback::{
    BoxFuture, ChainOptions, ChainProfile, Completer, CompletionRequest, DefaultCompleter,
    ErrorClass,
};
use crate::pipeline::{Attachments, run_enhance};
use crate::presets::Profile;
use crate::prompts::{
    BASE, EnhanceInput, EnhanceParams, Style, build_enhance_input, clean_output, detect_language,
    is_bare_command, restore_lead_command, split_lead_command,
};
use crate::providers::testing::{Canned, serve};
use crate::providers::{endpoint_url, token_limit_field};
use crate::rules::{applicable_rules, find_structure};
use crate::storage::Storage;
use crate::storage::history::{NewEntry, Query};
use regex::Regex;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

static FIXTURES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../docs/fork-reference/fixtures-eval.json"
    ))
    .expect("fixtures-eval.json válido")
});

fn deterministic(id: &str) -> &'static Value {
    FIXTURES["deterministicFixtures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id)
        .unwrap_or_else(|| panic!("fixture {id} não existe"))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// 1. Casos determinísticos
// ---------------------------------------------------------------------------

#[test]
fn fixture_detect_language_cases() {
    let cases = deterministic("prompts-commands-and-language")["detectLanguageCases"]
        .as_array()
        .unwrap();
    assert!(cases.len() >= 13);
    for c in cases {
        let input = c["input"].as_str().unwrap();
        assert_eq!(
            detect_language(input),
            c["expected"].as_str(),
            "input: {input}"
        );
    }
}

#[test]
fn fixture_lead_command_cases() {
    let cases = deterministic("prompts-commands-and-language")["leadCommandCases"]
        .as_array()
        .unwrap();
    assert!(cases.len() >= 9);
    for c in cases {
        let prompt = c["prompt"].as_str().unwrap();
        let got = split_lead_command(
            prompt,
            &strings(&c["known"]),
            c["listRead"].as_bool().unwrap(),
        );
        match c["expected"].as_object() {
            Some(exp) => {
                let got = got.unwrap_or_else(|| panic!("esperava comando em: {prompt}"));
                assert_eq!(got.command, exp["command"].as_str().unwrap(), "{prompt}");
                assert_eq!(got.rest, exp["rest"].as_str().unwrap(), "{prompt}");
            }
            None => assert_eq!(got, None, "{prompt}"),
        }
    }
}

#[test]
fn fixture_restore_and_clean_output_cases() {
    let f = deterministic("prompts-commands-and-language");
    for c in f["restoreCommandCases"].as_array().unwrap() {
        let got = restore_lead_command(
            c["command"].as_str().unwrap(),
            c["enhanced"].as_str().unwrap(),
        );
        assert_eq!(got, c["expected"].as_str().unwrap());
    }
    for c in f["cleanOutputCases"].as_array().unwrap() {
        assert_eq!(
            clean_output(c["input"].as_str().unwrap()),
            c["expected"].as_str().unwrap()
        );
    }
}

#[test]
fn fixture_cli_args_cases() {
    let cases = deterministic("providers-cli-and-llm")["cliArgsCases"]
        .as_array()
        .unwrap();
    assert_eq!(cases.len(), 5);
    for c in cases {
        // O fork usava o Gemini CLI (`-p <instrução>`) e filtrava `custom-cli` silenciosamente;
        // aqui o Gemini virou Agy CLI e `custom-cli` usa o parser com aspas coberto em
        // `cli_runner::tests` (o fixture do fork fica como referência).
        if matches!(c["kind"].as_str(), Some("gemini-cli" | "custom-cli")) {
            continue;
        }
        let kind = CliKind::from_preset(c["kind"].as_str().unwrap()).unwrap();
        let args = cli_args(
            kind,
            c["model"].as_str().unwrap_or(""),
            None,
            c["outFile"].as_str(),
            &strings(&c["images"]),
            c["customArgs"].as_str().unwrap_or(""),
        )
        .unwrap();
        if let Some(expected) = c.get("expected") {
            assert_eq!(args, strings(expected), "{}", c["kind"]);
        }
        if let Some(flag) = c["mustOmitFlag"].as_str() {
            assert!(
                !args.iter().any(|a| a == flag),
                "{flag} deveria ter sido omitido: {args:?}"
            );
        }
    }
}

#[test]
fn fixture_token_limit_and_endpoint_cases() {
    let f = deterministic("providers-cli-and-llm");
    for c in f["tokenLimitFieldCases"].as_array().unwrap() {
        assert_eq!(
            token_limit_field(c["baseUrl"].as_str().unwrap()),
            c["expected"].as_str().unwrap()
        );
    }
    for c in f["endpointUrlCases"].as_array().unwrap() {
        let got = endpoint_url(c["baseUrl"].as_str().unwrap(), c["path"].as_str().unwrap());
        match c["expectedErrorCode"].as_str() {
            Some(code) => assert_eq!(got.unwrap_err().code.as_str(), code, "{}", c["baseUrl"]),
            None => assert_eq!(got.unwrap(), c["expected"].as_str().unwrap()),
        }
    }
}

// ---------------------------------------------------------------------------
// 2/3. Os 8 casos de eval
// ---------------------------------------------------------------------------

fn shared_items() -> Vec<Item> {
    FIXTURES["evalFixtures"]["sharedContext"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let kind = it["kind"].as_str().unwrap();
            let item = Item::new(
                &format!("{kind}:{i}"),
                kind,
                it["label"].as_str().unwrap(),
                it["content"].as_str().unwrap().to_string(),
            );
            match it["note"].as_str() {
                Some(n) => item.with_note(n),
                None => item,
            }
        })
        .collect()
}

fn context_for(case: &Value) -> ContextBlock {
    let capabilities = strings(&case["listedTriggers"])
        .into_iter()
        .map(|trigger| Capability {
            kind: CapKind::Skill,
            name: trigger.trim_start_matches('/').to_string(),
            trigger,
            declared_name: None,
            argument_hint: None,
            scope: String::new(),
            description: String::new(),
            path: ".claude/skills/x/SKILL.md".into(),
            priority: 0,
            personal: false,
        })
        .collect();
    ContextBlock {
        items: shared_items(),
        capabilities,
        ..Default::default()
    }
}

fn eval_cases() -> &'static Vec<Value> {
    FIXTURES["evalFixtures"]["cases"].as_array().unwrap()
}

fn eval_case(id: &str) -> &'static Value {
    eval_cases()
        .iter()
        .find(|c| c["id"] == id)
        .unwrap_or_else(|| panic!("caso {id} não existe"))
}

fn style_of(case: &Value) -> Style {
    Style::parse(case["style"].as_str().unwrap()).unwrap()
}

fn input_for(case: &Value, ctx: &ContextBlock, rules: Vec<String>) -> EnhanceInput {
    let mut params = EnhanceParams::new(case["prompt"].as_str().unwrap(), ctx);
    params.style = style_of(case);
    params.agent = case["agent"].as_str();
    params.output_language = case["outputLanguage"].as_str().unwrap();
    params.list_read = !ctx.capabilities.is_empty();
    params.rules = rules;
    build_enhance_input(&params)
}

/// Modelo de mentira: devolve as respostas na ordem e guarda o que recebeu.
struct MockModel {
    replies: Mutex<VecDeque<Result<String, LlmError>>>,
    seen: Mutex<Vec<(String, String)>>,
}

impl MockModel {
    fn new(replies: Vec<Result<String, LlmError>>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            seen: Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

impl Completer for MockModel {
    fn complete<'a>(
        &'a self,
        profile: &'a Profile,
        _key: Option<&'a str>,
        req: &'a CompletionRequest,
        _limit: Duration,
        _cancel: &'a CancellationToken,
        _stream: Option<&'a crate::stream::StreamSender>,
    ) -> BoxFuture<'a, Result<crate::stream::CompletionOutput, LlmError>> {
        Box::pin(async move {
            self.seen
                .lock()
                .unwrap()
                .push((req.system.clone(), req.user.clone()));
            let _ = profile;
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err(LlmError::new(ErrorCode::ActionFailed, "error.unscripted")))
                .map(crate::stream::CompletionOutput::complete)
        })
    }
}

fn profile_chain() -> Vec<ChainProfile> {
    vec![ChainProfile {
        profile: Profile::from_preset("main", "openai"),
        key: Some("sk-test".into()),
    }]
}

fn run_pipeline(input: &EnhanceInput, model: &MockModel) -> crate::pipeline::EnhanceOutput {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(run_enhance(
        input,
        &profile_chain(),
        model,
        &Attachments::default(),
        &ChainOptions::default(),
        &CancellationToken::new(),
        None,
        None,
    ))
    .unwrap_or_else(|e| panic!("pipeline falhou: {}", e.error))
}

/// `globalChecks` do fork aplicados a uma saída final.
fn assert_global_checks(output: &str) {
    let g = &FIXTURES["evalFixtures"]["globalChecks"];
    let re = |pat: &str, flags: &str| {
        let prefix = if flags.is_empty() {
            String::new()
        } else {
            format!("(?{flags})")
        };
        Regex::new(&format!("{prefix}{pat}")).unwrap()
    };
    assert!(
        !re(g["noPreamblePattern"].as_str().unwrap(), "im").is_match(output),
        "preâmbulo: {output}"
    );
    assert!(
        !re(g["noCodeFencePattern"].as_str().unwrap(), "m").is_match(output),
        "cerca de código: {output}"
    );
    for p in g["noContextSelfReferencePatterns"].as_array().unwrap() {
        assert!(
            !re(p.as_str().unwrap(), "i").is_match(output),
            "fala do contexto: {output}"
        );
    }
    assert!(
        !re(g["noShoutingPattern"].as_str().unwrap(), "").is_match(output),
        "gritando: {output}"
    );
    assert!(
        !re(g["noMeddlingPattern"].as_str().unwrap(), "i").is_match(output),
        "mexe no jeito do agente: {output}"
    );
}

/// Aplica as checagens específicas do caso a uma saída final.
fn assert_case_checks(case: &Value, output: &str) {
    for keep in strings(&case["mustKeep"]) {
        assert!(
            output.contains(&keep),
            "{}: faltou manter {keep:?} em {output:?}",
            case["id"]
        );
    }
    if let Some(max) = case["maxChars"].as_u64() {
        assert!(
            output.chars().count() as u64 <= max,
            "{}: {} chars > {max}",
            case["id"],
            output.chars().count()
        );
    }
    if let Some(p) = case["expectPattern"].as_str() {
        assert!(
            Regex::new(&format!("(?m){p}")).unwrap().is_match(output),
            "{}: não casa {p}: {output}",
            case["id"]
        );
    }
    if let Some(p) = case["forbidHeadingsPattern"].as_str() {
        assert!(
            !Regex::new(&format!("(?m){p}")).unwrap().is_match(output),
            "{}: tem cabeçalho: {output}",
            case["id"]
        );
    }
    if let Some(p) = case["forbidImplPathsPattern"].as_str() {
        assert!(
            !Regex::new(p).unwrap().is_match(output),
            "{}: vazou caminho de implementação: {output}",
            case["id"]
        );
    }
    match case.get("expectedLeadCommand") {
        Some(Value::String(cmd)) => assert!(
            output.starts_with(&format!("{cmd} ")) || output == cmd,
            "{}: comando inicial: {output}",
            case["id"]
        ),
        Some(Value::Null) => assert!(
            !output.starts_with('/'),
            "{}: não é comando: {output}",
            case["id"]
        ),
        _ => {}
    }
}

/// Checagens do que o PromptLens monta (system + user), comuns a todos os casos.
fn assert_input_checks(case: &Value, ctx: &ContextBlock, input: &EnhanceInput) {
    let id = case["id"].as_str().unwrap();
    if case["expectBypassLlm"].as_bool() == Some(true) {
        assert_eq!(
            input.bypass.as_deref(),
            case["expectedExactOutput"].as_str(),
            "{id}"
        );
        return;
    }
    assert!(input.bypass.is_none(), "{id}");
    // sistema: BASE intacto, forma do estilo, regra de evidência e de não meter o dedo no agente
    assert!(input.system.starts_with(BASE), "{id}");
    assert!(
        input.system.contains(style_of(case).rule()),
        "{id}: forma do estilo"
    );
    if case["requireEvidence"].as_bool() == Some(true) {
        assert!(input.system.contains("Ask for evidence at the end"), "{id}");
    }
    // usuário: contexto real (stack/comandos, árvore, arquivos) + o pedido sem o comando
    for item in &ctx.items {
        assert!(
            input.user.contains(&item.content.replace('<', "&lt;")),
            "{id}: item {} ausente do user",
            item.label
        );
    }
    assert!(
        input.user.contains("Test: orca plugin test ."),
        "{id}: comando de teste real"
    );
    assert!(
        input.user.contains("src/panel/history-tab.tsx"),
        "{id}: arquivo real"
    );
    assert!(
        input
            .user
            .contains(&format!("<request>\n{}\n</request>", input.request)),
        "{id}"
    );
    // comando inicial
    match case.get("expectedLeadCommand") {
        Some(Value::String(cmd)) => {
            assert_eq!(input.active_command.as_deref(), Some(cmd.as_str()), "{id}");
            assert!(
                input.system.contains(&format!(
                    "The prompt invokes the agent command or skill `{cmd}`"
                )),
                "{id}"
            );
            assert!(
                !input.request.starts_with(cmd.as_str()),
                "{id}: o comando não vai no <request>"
            );
        }
        Some(Value::Null) => {
            assert_eq!(input.active_command, None, "{id}");
            assert_eq!(
                input.request,
                case["prompt"].as_str().unwrap().trim(),
                "{id}"
            );
        }
        _ => {}
    }
    // idioma esperado do pedido
    if let Some(expected) = case["expectedLanguage"].as_str() {
        let detected = detect_language(&input.request);
        assert!(
            detected == Some(expected) || (expected == "en" && detected.is_none()),
            "{id}: idioma {detected:?} vs {expected}"
        );
    }
    // tudo o que o usuário pediu para manter chega ao modelo
    for keep in strings(&case["mustKeep"]) {
        assert!(
            input.user.contains(&keep),
            "{id}: {keep:?} sumiu do pedido enviado"
        );
    }
}

/// Saída "suja" de um modelo (preâmbulo, cerca, `<think>`) que o pipeline precisa deixar limpa.
fn messy(text: &str, flavor: usize) -> String {
    match flavor % 3 {
        0 => format!("Here's the improved prompt:\n{text}"),
        1 => format!("```markdown\n{text}\n```"),
        _ => format!("<think>pensando…</think>\n{text}"),
    }
}

fn run_case(
    id: &str,
    model_output: &str,
    flavor: usize,
) -> (EnhanceInput, crate::pipeline::EnhanceOutput) {
    let case = eval_case(id);
    let ctx = context_for(case);
    let input = input_for(case, &ctx, vec!["Use pnpm, not npm".into()]);
    assert_input_checks(case, &ctx, &input);
    let model = MockModel::new(vec![Ok(messy(model_output, flavor))]);
    let out = run_pipeline(&input, &model);
    assert_eq!(model.calls(), 1, "{id}");
    // o modelo recebeu exatamente o system+user montados, com a regra do usuário
    let (system, user) = model.seen.lock().unwrap()[0].clone();
    assert_eq!(system, input.system);
    assert_eq!(user, input.user);
    assert!(system.contains("Rules from the user (always follow them; they win over the shape above):\n- Use pnpm, not npm"));
    assert_global_checks(&out.text);
    assert_case_checks(case, &out.text);
    (input, out)
}

#[test]
fn there_are_eight_eval_cases() {
    assert_eq!(eval_cases().len(), 8);
    let ids: Vec<&str> = eval_cases()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"eval-speckit-specify-what-why"));
    // bug fix, feature SDD, refactor-like, sem projeto: o conjunto cobre estilos distintos
    let styles: std::collections::HashSet<&str> = eval_cases()
        .iter()
        .map(|c| c["style"].as_str().unwrap())
        .collect();
    assert!(styles.len() >= 4, "{styles:?}");
}

#[test]
fn eval_concise_rename() {
    let out = "Rename the History tab to Log everywhere, including the vi and zh translations.\nFind the tab label with a search for \"History\" in src/panel/history-tab.tsx and the locale files.\nRun `orca plugin test .` and share its output.";
    let (input, result) = run_case("eval-concise-rename", out, 0);
    assert!(input.system.contains("Target is Claude Code"));
    assert!(input.system.contains("at most four lines"));
    assert_eq!(result.text, out);
}

#[test]
fn eval_follow_up_detailed() {
    let (input, result) = run_case("eval-follow-up-detailed", "Dùng cách 2.", 1);
    assert!(input.system.starts_with(BASE));
    assert!(
        input.system.contains(
            "The request can be the next message in a conversation the agent is already having"
        ),
        "regra de follow-up do BASE"
    );
    assert!(
        input
            .system
            .contains("Write the final prompt in Vietnamese."),
        "idioma detectado do pedido"
    );
    assert!(input.system.contains("Shape: a full spec with sections"));
    assert_eq!(result.text, "Dùng cách 2.");
}

#[test]
fn eval_slash_tdd_vietnamese() {
    let out = "Sửa lỗi session hết hạn sớm khi người dùng đổi tab.\n\n## Việc cần làm\n- Tìm chỗ đặt hạn session, bắt đầu từ src/panel/history-tab.tsx nếu liên quan.\n- Viết test tái hiện lỗi trước khi sửa.\n\n## Xong khi\n- `orca plugin test .` chạy qua; báo lại lệnh đã chạy và kết quả.";
    let (input, result) = run_case("eval-slash-tdd-vietnamese", out, 2);
    assert_eq!(input.active_command.as_deref(), Some("/tdd"));
    assert!(
        input
            .system
            .contains("Write the final prompt in Vietnamese. The section names")
    );
    assert!(result.text.starts_with("/tdd Sửa lỗi session"));
    assert!(!result.text.contains("/tdd /tdd"));
}

#[test]
fn eval_speckit_specify_stays_what_and_why() {
    let out = "Cho phép người dùng xuất lịch sử prompt ra file JSON để sao lưu.\n\n## Kịch bản người dùng\n- Người dùng chọn xuất và nhận một file JSON chứa toàn bộ lịch sử.\n\n## Tiêu chí thành công\n- File JSON mở lại được và đủ mọi mục đã lưu.";
    let (input, result) = run_case("eval-speckit-specify-what-why", out, 0);
    assert_eq!(input.active_command.as_deref(), Some("/speckit.specify"));
    assert!(
        input
            .system
            .contains("This prompt is for a specification phase (what and why)")
    );
    assert!(
        input
            .system
            .contains("Leave out internal implementation details")
    );
    assert!(result.text.starts_with("/speckit.specify "));
}

#[test]
fn eval_bare_command_never_reaches_a_model() {
    let case = eval_case("eval-bare-command-no-llm");
    let ctx = context_for(case);
    let input = input_for(case, &ctx, vec![]);
    assert_input_checks(case, &ctx, &input);
    let model = MockModel::new(vec![]);
    let out = run_pipeline(&input, &model);
    assert_eq!(model.calls(), 0);
    assert!(out.bypassed);
    assert_eq!(out.text, case["expectedExactOutput"].as_str().unwrap());
    assert_eq!(out.profile_id, None);
    assert!(is_bare_command("/speckit.implement", &[]));
}

#[test]
fn eval_not_command_dollar_home() {
    let (input, result) = run_case(
        "eval-not-command-dollar-home",
        "Find where the deploy script uses $HOME and fix the expansion.\nVerify with `orca plugin test .` and report the output.",
        1,
    );
    assert_eq!(input.active_command, None);
    assert!(
        input
            .user
            .contains("<request>\n$HOME is not expanded in the deploy script\n</request>")
    );
    assert!(result.text.contains("$HOME"));
    assert!(input.system.contains("Shape: a bug-fix brief"));
}

#[test]
fn eval_target_codex_bullets() {
    let out = "- Find why the History tab opens slowly, starting at src/panel/history-tab.tsx.\n- Fix it without changing the tab's behaviour.\n- Run `orca plugin test .` and share the output.";
    let (input, result) = run_case("eval-target-codex-bullets", out, 2);
    assert!(
        input
            .system
            .contains("Target is OpenAI Codex CLI: prefer short imperative bullet points")
    );
    assert!(!input.system.contains("Target is Claude Code"));
    assert!(result.text.starts_with("- "));
}

#[test]
fn eval_english_request_naming_vietnamese_labels() {
    let out = "Rename the tab Lịch sử to Nhật ký.\nFind where the tab labels are defined (likely src/panel/history-tab.tsx) and update them.\nRun `orca plugin test .` and share the output.";
    let (input, result) = run_case("eval-english-naming-vi-labels", out, 1);
    assert!(
        input
            .system
            .contains("Write the final prompt in English. Keep code"),
        "rótulos em vietnamita não mudam o idioma"
    );
    assert!(result.text.contains("Lịch sử") && result.text.contains("Nhật ký"));
}

#[test]
fn global_checks_reject_bad_outputs() {
    // controles negativos: as checagens do fork realmente pegam saídas ruins
    let bad = [
        "Here is the prompt: do it",
        "```\nDo it\n```",
        "No project context was provided, so locate the files.",
        "You MUST fix this IMPORTANT bug!!",
        "Think step by step and use subagents.",
    ];
    for b in bad {
        assert!(
            std::panic::catch_unwind(|| assert_global_checks(b)).is_err(),
            "deveria reprovar: {b}"
        );
    }
    assert_global_checks("Fix the login timeout in src/auth/session.ts and run `pnpm test`.");
}

#[test]
fn structure_and_rules_flow_into_the_eval_prompt() {
    let case = eval_case("eval-slash-tdd-vietnamese");
    let ctx = context_for(case);
    let mut params = EnhanceParams::new(case["prompt"].as_str().unwrap(), &ctx);
    params.structure = find_structure("spec", &[]);
    params.rules = applicable_rules(
        &[crate::rules::Rule {
            id: "1".into(),
            text: "Answer in short sentences".into(),
            scope: String::new(),
            enabled: true,
        }],
        "ws",
        None,
    );
    let input = build_enhance_input(&params);
    assert!(input.system.contains("1. Goal & user value"));
    assert!(!input.system.contains("Shape: a one-line goal"));
    assert!(input.system.contains("- Answer in short sentences"));
}

// ---------------------------------------------------------------------------
// 4. Fallback ponta a ponta, chaves e histórico
// ---------------------------------------------------------------------------

const OK_BODY: &str = r#"{"choices":[{"message":{"content":"Here's the improved prompt:\nFix the History tab in src/panel/history-tab.tsx and run `orca plugin test .`."},"finish_reason":"stop"}]}"#;

fn http_profile(id: &str, base: &str, model: &str) -> ChainProfile {
    let mut p = Profile::from_preset(id, "custom");
    p.base_url = format!("{base}/v1");
    p.model = model.into();
    ChainProfile {
        profile: p,
        key: Some("sk-eval-123".into()),
    }
}

fn run_http(
    case_id: &str,
    chain: Vec<ChainProfile>,
    opts: ChainOptions,
) -> Result<crate::pipeline::EnhanceOutput, crate::pipeline::EnhanceError> {
    let case = eval_case(case_id);
    let ctx = context_for(case);
    let input = input_for(case, &ctx, vec![]);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let completer = DefaultCompleter::new().unwrap();
    rt.block_on(run_enhance(
        &input,
        &chain,
        &completer,
        &Attachments::default(),
        &opts,
        &CancellationToken::new(),
        None,
        None,
    ))
}

#[test]
fn eval_fallback_when_the_first_provider_returns_500() {
    let bad = serve(vec![Canned::status(500, "boom")]);
    let good = serve(vec![Canned::ok(OK_BODY)]);
    let out = run_http(
        "eval-target-codex-bullets",
        vec![
            http_profile("one", &bad.base, "m1"),
            http_profile("two", &good.base, "m2"),
        ],
        ChainOptions {
            timeout: Duration::from_secs(5),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(out.profile_id.as_deref(), Some("two"));
    assert_eq!(out.attempts.len(), 2);
    assert_eq!(out.attempts[0].class, Some(ErrorClass::ServerError));
    assert!(
        out.text.starts_with("Fix the History tab"),
        "preâmbulo removido: {}",
        out.text
    );
    // o prompt montado do caso chegou ao segundo provedor
    let sent = good.requests.lock().unwrap()[0].clone();
    assert!(sent.contains("Target is OpenAI Codex CLI"));
    assert!(sent.contains("src/panel/history-tab.tsx"));
}

#[test]
fn eval_fallback_on_429_and_on_timeout() {
    let limited = serve(vec![Canned::status(
        429,
        r#"{"error":{"message":"rate limit"}}"#,
    )]);
    let slow = serve(vec![Canned::slow(Duration::from_secs(4))]);
    let good = serve(vec![Canned::ok(OK_BODY)]);
    let out = run_http(
        "eval-concise-rename",
        vec![
            http_profile("a", &limited.base, "m1"),
            http_profile("b", &slow.base, "m2"),
            http_profile("c", &good.base, "m3"),
        ],
        ChainOptions {
            timeout: Duration::from_millis(400),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(out.profile_id.as_deref(), Some("c"));
    let classes: Vec<_> = out.attempts.iter().map(|a| a.class).collect();
    assert_eq!(
        classes,
        [
            Some(ErrorClass::RateLimited),
            Some(ErrorClass::Timeout),
            None
        ]
    );
}

#[test]
fn eval_all_providers_failing_reports_the_last_error() {
    let a = serve(vec![Canned::status(500, "boom")]);
    let b = serve(vec![Canned::status(503, "down")]);
    let err = run_http(
        "eval-concise-rename",
        vec![
            http_profile("a", &a.base, "m1"),
            http_profile("b", &b.base, "m2"),
        ],
        ChainOptions {
            timeout: Duration::from_secs(5),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.error.status, Some(503));
    assert_eq!(err.attempts.len(), 2);
}

/// Todos os arquivos (recursivo) cujo conteúdo contém `needle`.
fn files_containing(dir: &std::path::Path, needle: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if std::fs::read(&p)
                .unwrap()
                .windows(needle.len())
                .any(|w| w == needle.as_bytes())
            {
                found.push(p);
            }
        }
    }
    found
}

#[test]
fn no_api_key_ever_lands_in_json_or_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Storage::open(dir.path().join("PromptLens")).unwrap();
    // "cofre" em memória: é o único lugar onde a chave existe
    let secret = "sk-live-0123456789abcdefghijklmnopqrstuv";
    let vault: std::collections::HashMap<String, String> = [(
        crate::presets::secret_key_name("openai-main"),
        secret.to_string(),
    )]
    .into();

    // 1) tudo o que o app grava
    storage
        .save_profiles(vec![
            Profile::from_preset("openai-main", "openai"),
            Profile::from_preset("cc", "claude-code"),
        ])
        .unwrap();
    storage
        .save_settings(&crate::storage::Settings {
            allow_env_keys: true,
            ..Default::default()
        })
        .unwrap();
    storage
        .save_rules(vec![crate::rules::Rule {
            id: crate::storage::new_id(),
            text: "Always answer in Portuguese".into(),
            scope: String::new(),
            enabled: true,
        }])
        .unwrap();
    storage.touch_project(dir.path()).unwrap();
    let mut telemetry = crate::fallback::Telemetry::default();
    telemetry.record("openai-main", 321, None);
    storage.save_telemetry(&telemetry).unwrap();

    // 2) uma execução real (mock HTTP) usando a chave do cofre; o pedido do usuário até cita a chave
    let server = serve(vec![Canned::ok(OK_BODY)]);
    let mut profile = Profile::from_preset("openai-main", "custom");
    profile.base_url = format!("{}/v1", server.base);
    let resolved =
        crate::presets::resolve_key(&profile, |k| vault.get(k).cloned(), |_| None, false);
    assert_eq!(resolved.key.as_deref(), Some(secret));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let ctx = ContextBlock::default();
    let prompt = format!("call the API with OPENAI_API_KEY={secret} and fix the login");
    let input = build_enhance_input(&EnhanceParams::new(&prompt, &ctx));
    let completer = DefaultCompleter::new().unwrap();
    let chain = vec![ChainProfile {
        profile,
        key: resolved.key.clone(),
    }];
    let out = rt
        .block_on(run_enhance(
            &input,
            &chain,
            &completer,
            &Attachments::default(),
            &ChainOptions::default(),
            &CancellationToken::new(),
            None,
            None,
        ))
        .unwrap();

    // 3) histórico e anexos
    let history = storage.history().unwrap();
    history
        .add(&NewEntry {
            original: prompt.clone(),
            enhanced: out.text.clone(),
            model: "gpt-4.1-mini".into(),
            profile_id: "openai-main".into(),
            ..Default::default()
        })
        .unwrap();
    crate::attachments::AttachmentStore::new(&storage)
        .save("notes.txt", b"plain notes")
        .unwrap();
    drop(history);

    // nenhum arquivo do diretório de dados contém a chave (JSON, SQLite, WAL, anexos...)
    let leaked = files_containing(storage.dir(), secret);
    assert!(leaked.is_empty(), "chave em texto puro em: {leaked:?}");
    assert!(files_containing(storage.dir(), "sk-live-0123").is_empty());
    // e a chave de fato foi usada na chamada de rede (cabeçalho), não perdida
    assert!(server.requests.lock().unwrap()[0].contains(&format!("Bearer {secret}")));
    // nada foi escrito fora do diretório de dados (ex.: na pasta "projeto")
    assert!(!dir.path().join("settings.json").exists());
}

#[test]
fn history_fts5_search_over_eval_prompts() {
    let history = crate::storage::history::History::open_in_memory().unwrap();
    for (i, case) in eval_cases().iter().enumerate() {
        history
            .add_at(
                &NewEntry {
                    original: case["prompt"].as_str().unwrap().to_string(),
                    enhanced: format!("Prompt melhorado do caso {}", case["id"].as_str().unwrap()),
                    model: if i % 2 == 0 {
                        "gpt-4.1-mini".into()
                    } else {
                        "haiku".into()
                    },
                    project: Some("c:/work/orca".into()),
                    ..Default::default()
                },
                i as i64,
            )
            .unwrap();
    }
    let find = |text: &str| {
        history
            .search_summaries(&Query {
                text: Some(text.into()),
                ..Default::default()
            })
            .unwrap()
    };
    assert_eq!(
        find("codex").len(),
        1,
        "casa no texto melhorado (id do caso)"
    );
    assert_eq!(find("History").len(), 2, "rename + codex");
    assert_eq!(
        find("lich su").len(),
        2,
        "sem acentos: 'lịch sử' no caso SDD e 'Lịch sử' no rename"
    );
    assert_eq!(find("speckit").len(), 2, "specify + implement");
    assert_eq!(find("HOME").len(), 1);
    let by_model = history
        .search_summaries(&Query {
            text: Some("History".into()),
            model: Some("gpt-4.1-mini".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_model.len(), 2);
    assert!(by_model.iter().all(|e| e.model == "gpt-4.1-mini"));
    let none = history
        .search_summaries(&Query {
            text: Some("History".into()),
            model: Some("haiku".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(none.is_empty());
    let id = find("HOME")[0].id;
    assert!(history.delete(id).unwrap());
    assert!(find("HOME").is_empty());
    assert_eq!(history.count().unwrap(), 7);
}

#[test]
fn i18n_dictionary_has_full_parity_and_covers_eval_errors() {
    use crate::i18n::{Lang, has_key, t};
    for key in crate::i18n::keys() {
        assert!(has_key(key), "{key}");
        assert_ne!(t(Lang::PtBr, key), key);
        assert_ne!(t(Lang::En, key), key);
    }
    for key in [
        "error.model_timeout",
        "error.cli_sign_in",
        "note.command_only",
    ] {
        assert!(has_key(key));
    }
}
