//! Exporta fixtures de comportamento do núcleo para o porte Kotlin (A2.1).
//!
//! Cada valor gravado em `docs/qa/android/fixtures/*.json` é calculado pelas funções
//! públicas reais de `promptlens-core`; nada é digitado à mão. A saída é determinística:
//! chaves em ordem alfabética, LF, UTF-8, sem caminhos absolutos nem datas.
//!
//! Segredos: os tokens de teste são montados por concatenação de fragmentos fictícios em
//! tempo de execução. Este arquivo e os JSON contêm só fragmentos, nunca um token inteiro.
//!
//! Executar: `cargo run --locked -p promptlens-core --example exportar_fixtures`.

use promptlens_core::context::format::{as_material, priority};
use promptlens_core::context::secrets::{
    RedactionEntry, contains_redaction_marker, contains_secret, is_config_file,
    redact_attachment_detailed, redact_code_with_entries, redact_file_with_entries,
    redact_secrets_detailed,
};
use promptlens_core::context::{
    CancellationToken, CapKind, Capability, ContextBlock, ContextEngine, Item, Level, Request,
    TokenEncoding, build_token_tree, count_tokens, escape_attr, fit_budget,
    fit_budget_with_options,
};
use promptlens_core::i18n::Lang;
use promptlens_core::prompts::command::{
    clean_output, is_bare_command, split_lead_command, stitch_continuation,
};
use promptlens_core::prompts::{
    BASE, EnhanceParams, OptimizationTarget, SYSTEM_BASE, Style, SystemPromptInput,
    build_enhance_input, build_system_prompt, detect_language, finish_continuation_output,
    finish_output, language_name, plainly_not_english,
};
use promptlens_core::quick::{
    DeliveryMode, MAX_QUICK_FOLDERS, MAX_QUICK_NAME_CHARS, MAX_QUICK_PROMPTS, MAX_QUICK_TEXT_CHARS,
    MAX_QUICK_TITLE_CHARS, MAX_QUICK_TRIGGER_CHARS, QuickFolder, QuickLibrary, QuickPrompt,
    QuickScope, SLOT_COUNT, append_to_draft, assign_slot, extract_trailing_trigger_token,
    match_inline_triggers, merge_starter_pack, replace_trigger_token, resolve_slots, run_quick,
    sanitize_library, sanitize_trigger, starter_pack,
};
use promptlens_core::rules::{
    MAX_RULE_CHARS, MAX_RULES, MAX_SECTIONS, MAX_STRUCTURES, PROJECT_SCOPE, Rule, SCOPE_CHARS,
    Structure, applicable_rules, built_in_structures, find_structure, project_scope, rule_applies,
    sanitize_rules, sanitize_structures,
};
use promptlens_core::variables::{
    Variables, expand, expand_all, expand_structure, extract_cursor, read_branch_fast,
};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const PROJETO_A: &str = "fixture/proj-a";
const PROJETO_B: &str = "fixture/proj-b";
const WORKSPACE: &str = "fixture-ws";

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/qa/android/fixtures");
    fs::create_dir_all(&dir).expect("criar pasta de fixtures");
    let projeto = projeto_sintetico();
    grava(&dir, "prompts.json", &prompts_json());
    grava(&dir, "niveis.json", &niveis_json(&projeto));
    grava(&dir, "segredos.json", &segredos_json());
    grava(&dir, "variaveis.json", &variaveis_json(&projeto));
    grava(&dir, "quick.json", &quick_json());
    grava(&dir, "regras.json", &regras_json());
    grava(&dir, "tokens.json", &tokens_json());
    let _ = fs::remove_dir_all(&projeto);
}

fn grava(dir: &Path, nome: &str, valor: &Value) {
    let mut texto = serde_json::to_string_pretty(valor).expect("serializar JSON");
    texto.push('\n');
    fs::write(dir.join(nome), texto).expect("gravar fixture");
    println!("gravado {nome}");
}

// ---------------------------------------------------------------------------
// Dados compartilhados
// ---------------------------------------------------------------------------

/// Projeto sintético em pasta temporária (sem git), usado por niveis e variáveis.
fn projeto_sintetico() -> PathBuf {
    let raiz = std::env::temp_dir().join(format!("promptlens-a2-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    let arquivos: [(&str, &str); 7] = [
        (
            "AGENTS.md",
            "# Regras do projeto\n\n- Use Rust 2024.\n- Nao use emojis.\n",
        ),
        (
            "README.md",
            "# Projeto sintetico\n\nDescricao usada em testes.\n",
        ),
        (
            "Cargo.toml",
            "[package]\nname = \"exemplo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        ),
        ("src/main.rs", "fn main() {\n    println!(\"ola\");\n}\n"),
        (
            "src/login.rs",
            "pub fn entrar(usuario: &str) -> bool {\n    !usuario.is_empty()\n}\n",
        ),
        (
            "tests/login.rs",
            "#[test]\nfn entra() {\n    assert!(super::entrar(\"a\"));\n}\n",
        ),
        (
            "config/app.yaml",
            "servico: exemplo\npassword: \"senhafalsa-0001\"\n",
        ),
    ];
    for (nome, conteudo) in arquivos {
        let caminho = raiz.join(nome);
        fs::create_dir_all(caminho.parent().expect("pai")).expect("criar pasta");
        fs::write(caminho, conteudo).expect("escrever arquivo sintético");
    }
    for (nome, head) in [
        ("git_ok", "ref: refs/heads/feat/x\n"),
        ("git_destacado", "0123abcd\n"),
    ] {
        let git = raiz.join(nome).join(".git");
        fs::create_dir_all(&git).expect("criar .git");
        fs::write(git.join("HEAD"), head).expect("escrever HEAD");
    }
    fs::create_dir_all(raiz.join("sem_git")).expect("criar sem_git");
    raiz
}

fn regras_exemplo() -> Vec<Rule> {
    let r = |id: &str, texto: &str, escopo: &str, ativa: bool| Rule {
        id: id.into(),
        text: texto.into(),
        scope: escopo.into(),
        enabled: ativa,
    };
    vec![
        r("r1", "Responda em portugues.", "", true),
        r(
            "r2",
            "Use cargo test --locked antes de concluir.",
            &format!("project:{PROJETO_A}"),
            true,
        ),
        r(
            "r3",
            "Nao toque em android/.",
            &format!("project:{PROJETO_B}"),
            true,
        ),
        r("r4", "Sem emojis.", WORKSPACE, true),
        r("r5", "Regra desativada.", "", false),
        r("r6", "   ", "", true),
        r("r7", "Regra global sem escopo.", "", true),
    ]
}

fn contexto_exemplo() -> ContextBlock {
    ContextBlock {
        items: vec![
            Item::new(
                "stack",
                "stack",
                "Stack & commands",
                "Rust 2024; teste: cargo test --locked".to_string(),
            ),
            Item::new(
                "rules:AGENTS.md",
                "rules",
                "AGENTS.md",
                "Nao use emojis.".to_string(),
            ),
            Item::new(
                "file:src/login.rs",
                "file",
                "src/login.rs",
                "pub fn entrar() {}".to_string(),
            )
            .with_note("keyword match"),
        ],
        capabilities: vec![Capability {
            kind: CapKind::Skill,
            name: "tdd".into(),
            trigger: "/tdd".into(),
            declared_name: None,
            argument_hint: None,
            scope: String::new(),
            description: "Desenvolvimento guiado por testes".into(),
            path: ".claude/skills/tdd/SKILL.md".into(),
            priority: 0,
            personal: false,
        }],
        ..Default::default()
    }
}

/// Sufixo do sistema: `system` = base(alvo) + "\n\n" + sufixo (conferido aqui, falha se mudar).
fn sufixo_sistema(sistema: &str, alvo: OptimizationTarget) -> &str {
    let base = match alvo {
        OptimizationTarget::UserPrompt => BASE,
        OptimizationTarget::SystemPrompt => SYSTEM_BASE,
    };
    let resto = sistema
        .strip_prefix(base)
        .expect("o sistema começa com a base do alvo");
    resto
        .strip_prefix("\n\n")
        .expect("a base é seguida de linha em branco")
}

// ---------------------------------------------------------------------------
// prompts.json
// ---------------------------------------------------------------------------

const MODOS: &[(&str, &str, Style, Option<&str>)] = &[
    ("Auto", "auto", Style::Balanced, None),
    ("Bug Fix", "bugfix", Style::Bugfix, None),
    ("Feature Spec (SDD)", "spec", Style::Balanced, Some("spec")),
    ("Refactor", "refactor", Style::Refactor, None),
    ("Review", "review", Style::Review, None),
    ("Concise", "concise", Style::Concise, None),
    ("Detailed spec", "detailed", Style::Detailed, None),
    ("New feature", "feature", Style::Feature, None),
    ("Plan first", "plan", Style::Plan, None),
    ("Custom only", "custom", Style::Custom, None),
    ("Estrutura brief", "brief", Style::Balanced, Some("brief")),
    ("Estrutura steps", "steps", Style::Balanced, Some("steps")),
    (
        "Estrutura plan",
        "plano-tecnico",
        Style::Balanced,
        Some("plan"),
    ),
];

/// (idioma de saída, chave do texto): `auto` detecta pelo pedido.
const COMBOS: &[(&str, &str)] = &[("auto", "pt"), ("auto", "en"), ("en", "pt"), ("auto", "ja")];

fn texto_de(chave: &str) -> &'static str {
    match chave {
        "pt" => "corrija o login que quebra quando o e-mail tem acento",
        "en" => "fix the login crash when the email contains accents",
        "ja" => "メールアドレスに記号が含まれるとログインが失敗する",
        _ => "/tdd corrigir o parser de datas",
    }
}

fn caso_prompt(id: &str, rotulo: &str, modo: &str, p: &EnhanceParams<'_>) -> Value {
    let entrada = build_enhance_input(p);
    let sufixo = (entrada.bypass.is_none()).then(|| sufixo_sistema(&entrada.system, p.target));
    json!({
        "id": id,
        "rotulo_ui": rotulo,
        "modo": modo,
        "alvo": p.target.as_str(),
        "texto": p.prompt,
        "estilo": p.style.as_str(),
        "estrutura": p.structure.as_ref().map(|s| s.id.clone()),
        "estrutura_secoes": p.structure.as_ref().filter(|s| find_structure(&s.id, &[]).is_none()).map(|s| s.sections.clone()),
        "idioma_saida": p.output_language,
        "agente": p.agent,
        "instrucoes_personalizadas": p.custom_instructions,
        "regras": p.rules,
        "lista_comandos_lida": p.list_read,
        "resposta_anterior": p.prior_result,
        "refinamento": p.refinement,
        "continuacao": p.continuation,
        "comando_ativo": entrada.active_command,
        "requisicao": entrada.request,
        "bypass": entrada.bypass,
        "prefixo_continuacao": entrada.continuation_prefix,
        "system_sufixo": sufixo,
        "user": entrada.user,
    })
}

fn prompts_json() -> Value {
    let regras = regras_exemplo();
    let aplicaveis = applicable_rules(&regras, WORKSPACE, Some(PROJETO_A));
    let ctx_vazio = ContextBlock::default();
    let ctx_rico = contexto_exemplo();
    let instrucao = "Responda sempre em tópicos curtos.";
    let mut casos = Vec::new();

    for (rotulo, modo, estilo, estrutura) in MODOS {
        for (saida, chave) in COMBOS {
            let ctx = if *saida == "en" {
                &ctx_rico
            } else {
                &ctx_vazio
            };
            let mut p = EnhanceParams::new(texto_de(chave), ctx);
            p.style = *estilo;
            p.structure = estrutura.and_then(|id| find_structure(id, &[]));
            p.output_language = *saida;
            if *modo == "custom" {
                p.custom_instructions = instrucao;
            }
            if *saida == "en" {
                p.rules = aplicaveis.clone();
                p.agent = Some("codex");
            }
            casos.push(caso_prompt(
                &format!("{modo}-{saida}-{chave}"),
                rotulo,
                modo,
                &p,
            ));
        }
    }

    // Casos de borda: comando conhecido, bypass, refinamento, continuação, catálogo.
    let mut p = EnhanceParams::new("/tdd corrigir o parser de datas", &ctx_rico);
    casos.push(caso_prompt("comando-conhecido", "Skill", "tdd", &p));
    p = EnhanceParams::new("/tdd", &ctx_rico);
    casos.push(caso_prompt("bypass-so-comando", "Skill", "tdd", &p));

    let ctx_skills = ContextBlock {
        items: vec![Item::new(
            "skills",
            "skills",
            "Skills",
            "- tdd\n- review".to_string(),
        )],
        ..Default::default()
    };
    p = EnhanceParams::new("ajuste o README", &ctx_skills);
    casos.push(caso_prompt(
        "catalogo-skills-sem-comando",
        "Auto",
        "auto",
        &p,
    ));

    let anterior = "Objetivo: corrigir o login.";
    p = EnhanceParams::new("ajuste o README", &ctx_vazio);
    p.prior_result = Some(anterior);
    p.refinement = Some("Torne mais curto.");
    casos.push(caso_prompt("refinamento", "Auto", "auto", &p));

    let parcial = "Objetivo: corrigir o login.\n\nRequisitos:";
    p = EnhanceParams::new("continuar", &ctx_vazio);
    p.prior_result = Some(parcial);
    p.continuation = true;
    casos.push(caso_prompt("continuacao", "Auto", "auto", &p));

    let outros = ["docs/print.txt".to_string()];
    p = EnhanceParams::new("analise o anexo", &ctx_vazio);
    p.other_files = &outros[..];
    casos.push(caso_prompt("arquivo-anexado", "Auto", "auto", &p));

    // Casos de modo System prompt: padrão, Concise, estrutura personalizada, refinamento, continuação.
    p = EnhanceParams::new(
        "Act as a Rust reviewer who flags panics and unsafe blocks.",
        &ctx_rico,
    );
    p.target = OptimizationTarget::SystemPrompt;
    p.agent = Some("codex");
    p.output_language = "en";
    p.rules = aplicaveis.clone();
    casos.push(caso_prompt(
        "system-padrao",
        "System",
        "system-balanced",
        &p,
    ));

    p = EnhanceParams::new("Short support bot persona.", &ctx_vazio);
    p.target = OptimizationTarget::SystemPrompt;
    p.style = Style::Concise;
    p.output_language = "en";
    casos.push(caso_prompt(
        "system-conciso",
        "System",
        "system-concise",
        &p,
    ));

    p = EnhanceParams::new("Support bot for billing inquiries.", &ctx_vazio);
    p.target = OptimizationTarget::SystemPrompt;
    p.style = Style::Concise;
    p.structure = Some(Structure {
        id: "skill-doc".into(),
        label: "Skill Doc".into(),
        sections: vec![
            "Persona".into(),
            "Hard boundaries".into(),
            "Response schema".into(),
        ],
    });
    p.output_language = "en";
    casos.push(caso_prompt(
        "system-estrutura-custom",
        "System",
        "system-structure",
        &p,
    ));

    let anterior_sys = "## Role\nYou are a billing support assistant.";
    p = EnhanceParams::new("Support bot for billing inquiries.", &ctx_vazio);
    p.target = OptimizationTarget::SystemPrompt;
    p.prior_result = Some(anterior_sys);
    p.refinement = Some("Add a stricter refusal boundary for refunds over $500.");
    p.output_language = "en";
    casos.push(caso_prompt(
        "system-refinamento",
        "System",
        "system-refine",
        &p,
    ));

    let parcial_sys = "## Role\nYou are a billing support assistant.\n\n## Boundaries";
    p = EnhanceParams::new("Support bot for billing inquiries.", &ctx_vazio);
    p.target = OptimizationTarget::SystemPrompt;
    p.prior_result = Some(parcial_sys);
    p.continuation = true;
    p.output_language = "en";
    casos.push(caso_prompt(
        "system-continuacao",
        "System",
        "system-continue",
        &p,
    ));

    // Montagem direta do sistema com regras e instrução personalizada.
    let sistema = build_system_prompt(&SystemPromptInput {
        style: Style::Bugfix,
        agent: Some("codex"),
        active_command: Some("/tdd"),
        request_for_lang: "fix the login",
        custom: "Seja breve.",
        rules: &aplicaveis,
        ..Default::default()
    });
    let trecho_regras = sistema
        .find("Custom instructions")
        .map_or("", |i| &sistema[i..]);

    let idiomas: Vec<Value> = [
        "fix the login crash when the email contains accents",
        "corrija o login que quebra quando o e-mail tem acento",
        "ok, dùng cách 2 đi hả",
        "メールアドレスに記号が含まれる",
        "café résumé naïve façade",
        "add a dark mode toggle",
        "panel mở chậm quá, sửa đi",
    ]
    .iter()
    .map(|t| {
        json!({
            "texto": t,
            "idioma": detect_language(t),
            "claramente_nao_ingles": plainly_not_english(t),
        })
    })
    .collect();
    let nomes: Vec<Value> = [
        "en", "vi", "zh", "ja", "ko", "es", "fr", "de", "pt", "ru", "xx",
    ]
    .iter()
    .map(|c| json!({"codigo": c, "nome": language_name(c)}))
    .collect();

    let comandos_casos: [(&str, &[&str], bool); 9] = [
        ("/tdd corrigir", &["/tdd"], true),
        ("/tdd", &["/tdd"], true),
        ("/speckit.plan x", &[] as &[&str], false),
        ("/speckit.plan x", &[] as &[&str], true),
        ("/arquivo.rs", &[] as &[&str], false),
        ("$skill-x algo", &["$skill-x"], true),
        ("  /TDD   espacos  ", &["/tdd"], true),
        ("corrigir /tdd", &["/tdd"], true),
        ("@claude faca", &["@claude"], true),
    ];
    let comandos: Vec<Value> = comandos_casos
        .iter()
        .map(|(texto, conhecidos, lista)| {
            let known: Vec<String> = conhecidos.iter().map(|s| s.to_string()).collect();
            let lead = split_lead_command(texto, &known, *lista);
            json!({
                "texto": texto,
                "conhecidos": known,
                "lista_lida": lista,
                "comando": lead.as_ref().map(|l| l.command.clone()),
                "resto": lead.as_ref().map(|l| l.rest.clone()),
                "so_comando": is_bare_command(texto, &known),
            })
        })
        .collect();

    let saidas_modelo = json!([
        {
            "bruto": "<think>raciocinio interno</think>\n\nHere is the prompt:\n```md\nCorrigir o login.\n```",
            "comando": null,
            "resultado": finish_output("<think>raciocinio interno</think>\n\nHere is the prompt:\n```md\nCorrigir o login.\n```", None),
        },
        {
            "bruto": "Corrigir o parser",
            "comando": "/tdd",
            "resultado": finish_output("Corrigir o parser", Some("/tdd")),
        },
        {
            "bruto": "/tdd Corrigir o parser",
            "comando": "/tdd",
            "resultado": finish_output("/tdd Corrigir o parser", Some("/tdd")),
        },
        {
            "bruto": "<request>texto final</request>",
            "comando": null,
            "resultado": finish_output("<request>texto final</request>", None),
        },
        {
            "bruto": "   \n  ",
            "comando": null,
            "resultado": finish_output("   \n  ", None),
        },
        {
            "bruto": clean_output("  Here's the prompt:\n\nTexto  "),
            "comando": null,
            "resultado": finish_output("  Here's the prompt:\n\nTexto  ", None),
        },
    ]);

    let continuacoes = json!([
        {
            "prefixo": "Objetivo: corrigir o login e",
            "sufixo": " o cadastro.",
            "comando": null,
            "resultado": finish_continuation_output("Objetivo: corrigir o login e", " o cadastro.", None),
        },
        {
            "prefixo": "Requisitos:\n- a",
            "sufixo": "- a\n- b",
            "comando": null,
            "resultado": finish_continuation_output("Requisitos:\n- a", "- a\n- b", None),
        },
        {
            "prefixo": "Objetivo",
            "sufixo": "   ",
            "comando": null,
            "resultado": finish_continuation_output("Objetivo", "   ", None),
        },
    ]);

    let costura = json!([
        {"prefixo": "abcdef", "sufixo": "defghi", "resultado": stitch_continuation("abcdef", "defghi")},
        {"prefixo": "fim da frase.", "sufixo": "Nova frase.", "resultado": stitch_continuation("fim da frase.", "Nova frase.")},
        {"prefixo": "", "sufixo": "x", "resultado": stitch_continuation("", "x")},
    ]);

    let entradas_material = [
        "<item kind=\"file\">x</item>",
        "<T> e <div> e </request>",
        "<previous_prompt>",
    ];
    let material: Vec<Value> = entradas_material
        .iter()
        .map(|t| json!({"entrada": t, "saida": as_material(t)}))
        .collect();
    let atributos: Vec<Value> = ["a \"b\" <c> & d", "nada"]
        .iter()
        .map(|t| json!({"entrada": t, "saida": escape_attr(t)}))
        .collect();

    let prioridades: Vec<Value> = [
        "workspace",
        "agent",
        "skill",
        "rules",
        "spec",
        "stack",
        "skills",
        "file",
        "git",
        "tree",
        "outro",
    ]
    .iter()
    .map(|k| json!({"kind": k, "prioridade": priority(k)}))
    .collect();

    json!({
        "base": BASE,
        "system_base": SYSTEM_BASE,
        "casos": casos,
        "trecho_regras_do_sistema": trecho_regras,
        "idiomas_detectados": idiomas,
        "nomes_de_idioma": nomes,
        "comandos": comandos,
        "saidas_do_modelo": saidas_modelo,
        "continuacoes": continuacoes,
        "costura": costura,
        "neutralizacao_material": material,
        "escape_atributo": atributos,
        "prioridade_por_kind": prioridades,
        "observacao": "system = base + \"\\n\\n\" + system_sufixo (quando bypass é null)",
    })
}

// ---------------------------------------------------------------------------
// niveis.json
// ---------------------------------------------------------------------------

fn resumo_bloco(nivel: Level, bloco: &ContextBlock) -> Value {
    let itens: Vec<Value> = bloco
        .items
        .iter()
        .map(|i| {
            json!({
                "id": i.id,
                "kind": i.kind,
                "label": i.label,
                "note": i.note,
                "chars": i.chars,
                "secrets_masked": i.secrets_masked,
                "content": i.content,
            })
        })
        .collect();
    json!({
        "nivel": nivel.as_str(),
        "rank": nivel.rank(),
        "orcamento_chars": nivel.budget(),
        "arquivos_relevantes": nivel.relevant_files(),
        "nivel_efetivo": bloco.level.map(|l| l.as_str()),
        "notas": bloco.notes,
        "segredos_mascarados": bloco.secrets_masked,
        "total_chars": bloco.items.iter().map(|i| i.chars).sum::<usize>(),
        "itens": itens,
    })
}

fn orcamento_caso(nome: &str, orcamento: usize, itens: Vec<Item>) -> Value {
    let saida = fit_budget(itens, orcamento);
    let itens_saida: Vec<Value> = saida
        .iter()
        .map(|i| {
            json!({
                "id": i.id,
                "kind": i.kind,
                "chars": i.chars,
                "tokens": i.tokens,
                "note": i.note,
                "content": i.content,
            })
        })
        .collect();
    json!({"caso": nome, "orcamento": orcamento, "saida": itens_saida})
}

fn words_for_fixture(prefix: &str, count: usize) -> String {
    (0..count)
        .map(|i| format!("{prefix}{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn niveis_json(projeto: &Path) -> Value {
    let motor = ContextEngine::new();
    let mut niveis = Vec::new();
    for nivel in [
        Level::Off,
        Level::Basic,
        Level::Standard,
        Level::Deep,
        Level::Max,
    ] {
        let mut req = Request::new("corrigir o login em src/login.rs", nivel);
        req.root = Some(projeto.to_path_buf());
        req.workspace_name = WORKSPACE.to_string();
        let bloco = motor
            .gather(&req, &CancellationToken::new())
            .expect("coleta sem cancelamento");
        niveis.push(resumo_bloco(nivel, &bloco));
    }

    let mut sem_projeto = Request::new("corrigir o login", Level::Standard);
    sem_projeto.workspace_name = WORKSPACE.to_string();
    let bloco_sem = motor
        .gather(&sem_projeto, &CancellationToken::new())
        .expect("coleta sem projeto");

    let mut sem_arquivos = Request::new("corrigir o login em src/login.rs", Level::Standard);
    sem_arquivos.root = Some(projeto.to_path_buf());
    sem_arquivos.workspace_name = WORKSPACE.to_string();
    sem_arquivos.options.allow_project_files = false;
    let bloco_sem_arquivos = motor
        .gather(&sem_arquivos, &CancellationToken::new())
        .expect("coleta sem arquivos do projeto");

    let mut com_config = Request::new("ajustar o servico do config/app.yaml", Level::Deep);
    com_config.root = Some(projeto.to_path_buf());
    com_config.workspace_name = WORKSPACE.to_string();
    let bloco_config = motor
        .gather(&com_config, &CancellationToken::new())
        .expect("coleta com arquivo de configuração");

    let orcamento = vec![
        orcamento_caso(
            "ordem-por-prioridade",
            500,
            vec![
                Item::new("tree", "tree", "Arvore", words_for_fixture("tree", 20)),
                Item::new(
                    "rules:AGENTS.md",
                    "rules",
                    "AGENTS.md",
                    words_for_fixture("rule", 30),
                ),
                Item::new("stack", "stack", "Stack", words_for_fixture("stack", 15)),
            ],
        ),
        orcamento_caso(
            "corta-com-trimmed",
            250,
            vec![
                Item::new("stack", "stack", "Stack", words_for_fixture("stack", 40)),
                Item::new("file:a.rs", "file", "a.rs", words_for_fixture("file", 180)),
            ],
        ),
        orcamento_caso(
            "pula-item-sem-espaco-e-segue",
            160,
            vec![
                Item::new("stack", "stack", "Stack", words_for_fixture("stack", 60)),
                Item::new("file:b.rs", "file", "b.rs", words_for_fixture("big", 80)),
                Item::new("tree", "tree", "Arvore", "src/ (1)".to_string()),
            ],
        ),
        orcamento_caso(
            "fronteira-exata",
            count_tokens("hello world", TokenEncoding::O200kBase),
            vec![Item::new(
                "stack",
                "stack",
                "Stack",
                "hello world".to_string(),
            )],
        ),
        orcamento_caso(
            "orcamento-zero",
            0,
            vec![Item::new("stack", "stack", "Stack", "abc".to_string())],
        ),
    ];

    let mut por_nivel = Vec::new();
    for l in [
        Level::Off,
        Level::Basic,
        Level::Standard,
        Level::Deep,
        Level::Max,
    ] {
        let max = l == Level::Max;
        por_nivel.push(json!({
            "nivel": l.as_str(),
            "chars": l.budget(),
            "arquivos_relevantes": l.relevant_files(),
            "trecho_chars": if max { 1800 } else { 1400 },
            "diff_chars": if max { 9000 } else { 5000 },
        }));
    }

    json!({
        "niveis": niveis,
        "sem_projeto": resumo_bloco(Level::Standard, &bloco_sem),
        "sem_arquivos_do_projeto": resumo_bloco(Level::Standard, &bloco_sem_arquivos),
        "deep_com_config_mascarado": resumo_bloco(Level::Deep, &bloco_config),
        "orcamento_por_nivel": por_nivel,
        "fit_budget": orcamento,
        "observacao": "trecho_chars e diff_chars são espelhos de snippet_chars/diff_chars (privados); conferidos contra o código em context/mod.rs",
    })
}

// ---------------------------------------------------------------------------
// segredos.json
// ---------------------------------------------------------------------------

fn s(x: &str) -> String {
    x.to_string()
}

fn z(n: usize) -> String {
    "0".repeat(n)
}

/// (id, categoria, arquivo, partes). Os partes concatenados formam a entrada; só os
/// fragmentos vão para o JSON. Todos os valores são fictícios.
fn casos_segredos() -> Vec<(&'static str, &'static str, &'static str, Vec<String>)> {
    vec![
        (
            "stripe-live",
            "formato",
            "entrada.txt",
            vec![
                s("Chave "),
                s("sk"),
                s("_live_"),
                s("FAKE"),
                z(18),
                s("AB"),
                s(" fim"),
            ],
        ),
        (
            "stripe-test-pk",
            "formato",
            "entrada.txt",
            vec![s("pk"), s("_test_"), s("FAKE"), z(12)],
        ),
        (
            "stripe-curta-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s("sk"), s("_live_"), s("CURTO"), s("123")],
        ),
        (
            "github-gho",
            "formato",
            "entrada.txt",
            vec![s("Use "), s("gh"), s("o_"), s("FAKE"), z(20), s(" no CI")],
        ),
        (
            "github-pat",
            "formato",
            "entrada.txt",
            vec![s("github"), s("_pat_"), s("FAKE"), z(22)],
        ),
        (
            "gitlab-glpat",
            "formato",
            "entrada.txt",
            vec![s("glpat"), s("-"), s("FAKE"), z(16)],
        ),
        (
            "npm-36",
            "formato",
            "entrada.txt",
            vec![s("npm"), s("_"), s("FAKE"), z(32)],
        ),
        (
            "google-35",
            "formato",
            "entrada.txt",
            vec![s("AIza"), s("FAKE"), z(31), s(" fim")],
        ),
        (
            "google-36-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s("AIza"), s("FAKE"), z(32), s("x")],
        ),
        (
            "aws-akia",
            "formato",
            "entrada.txt",
            vec![s("AKIA"), s("EXAMPLEFAKE00000"), s("\n")],
        ),
        (
            "aws-apos-acento-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s("Valorç"), s("AKIA"), s("EXAMPLEFAKE00000")],
        ),
        (
            "slack-xoxb",
            "formato",
            "entrada.txt",
            vec![s("xoxb"), s("-"), s("FAKE-0000-0000")],
        ),
        (
            "slack-xapp",
            "formato",
            "entrada.txt",
            vec![s("xapp"), s("-"), s("FAKE-1111-2222-3333")],
        ),
        (
            "jwt",
            "formato",
            "entrada.txt",
            vec![
                s("eyJ"),
                s("FAKEhdr00000"),
                s("."),
                s("FAKEpay00000"),
                s("."),
                s("FAKEsig00000"),
            ],
        ),
        (
            "hf-token",
            "formato",
            "entrada.txt",
            vec![s("hf"), s("_"), s("FAKE"), z(30)],
        ),
        (
            "xai-key",
            "formato",
            "entrada.txt",
            vec![s("xai"), s("-"), s("FAKE"), z(28)],
        ),
        (
            "groq-key",
            "formato",
            "entrada.txt",
            vec![s("gsk"), s("_"), s("FAKE"), z(28)],
        ),
        (
            "sendgrid",
            "formato",
            "entrada.txt",
            vec![s("SG"), s("."), s("FAKE"), z(18), s("."), s("FAKE"), z(39)],
        ),
        (
            "webhook-whsec",
            "formato",
            "entrada.txt",
            vec![s("whsec"), s("_"), s("FAKE"), z(20)],
        ),
        (
            "digitalocean-dop",
            "formato",
            "entrada.txt",
            vec![s("dop"), s("_v1_"), s("abcd"), z(60)],
        ),
        (
            "telegram-bot",
            "formato",
            "entrada.txt",
            vec![
                s("Bot "),
                s("123456789"),
                s(":AA"),
                s("FAKE"),
                z(29),
                s(" ok"),
            ],
        ),
        (
            "telegram-curto-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s("123456789"), s(":AA"), s("FAKE"), z(28)],
        ),
        (
            "slack-webhook",
            "formato",
            "entrada.txt",
            vec![
                s("https://hooks.slack.com/services/"),
                s("T000FAKE/B000FAKE/"),
                s("FAKE"),
                z(16),
            ],
        ),
        (
            "sk-dashed-com-digito",
            "formato",
            "entrada.txt",
            vec![s("Use sk-"), s("FAKE"), z(12), s(" agora")],
        ),
        (
            "sk-identificador-texto",
            "identificador",
            "entrada.txt",
            vec![s("meu-sk-"), s("cardapio"), z(8)],
        ),
        (
            "sk-sem-digito-codigo",
            "identificador",
            "src/main.rs",
            vec![s("let k = sk-"), s("abcdefghijklmnop"), s(";")],
        ),
        (
            "pem-bloco",
            "formato",
            "entrada.txt",
            vec![
                s("-----BEGIN RSA "),
                s("PRIVATE KEY-----\n"),
                s("MIIFAKE0000\n"),
                s("AAAA0000BBBB\n"),
                s("-----END RSA PRIVATE KEY-----"),
                s("\nfim"),
            ],
        ),
        (
            "pem-cauda-em-diff",
            "formato",
            "entrada.txt",
            vec![
                s("contexto\n+"),
                s("MIIFAKE0000\n+"),
                s("AAAA0000BBBB\n+"),
                s("-----END PRIVATE KEY-----\nfim"),
            ],
        ),
        (
            "url-senha",
            "contextual",
            "entrada.txt",
            vec![
                s("https://usuario:"),
                s("senhaFAKE0001"),
                s("@servidor.exemplo.test/repo"),
            ],
        ),
        (
            "bearer",
            "contextual",
            "entrada.txt",
            vec![s("Header Bearer "), s("FAKE00000000000000"), s(" ok")],
        ),
        (
            "authorization-basic",
            "contextual",
            "entrada.txt",
            vec![s("Authorization: Basic "), s("FAKEbase64XYZ0"), s(" fim")],
        ),
        (
            "account-key-azure",
            "contextual",
            "entrada.txt",
            vec![
                s("DefaultEndpointsProtocol=https;AccountName=fakeacct;AccountKey="),
                s("FAKE0000000000000000=="),
                s(";EndpointSuffix=exemplo.test"),
            ],
        ),
        (
            "curl-u-senha",
            "contextual",
            "entrada.txt",
            vec![
                s("curl -u fakeuser:"),
                s("FAKEpass123"),
                s(" https://exemplo.test"),
            ],
        ),
        (
            "curl-u-numerico-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s("curl -u "), s("12345:678901"), s(" https://exemplo.test")],
        ),
        (
            "flag-token",
            "contextual",
            "entrada.txt",
            vec![s("tool --token "), s("FAKEtoken123456"), s(" --verbose")],
        ),
        (
            "atribuicao-api-key",
            "contextual",
            "entrada.txt",
            vec![s("API_KEY="), s("FAKEvalor123456"), s("\n")],
        ),
        (
            "json-password",
            "contextual",
            "entrada.txt",
            vec![s("{\"password\": \""), s("FAKEpassw0rd!"), s("\"}")],
        ),
        (
            "max-tokens-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s("max_tokens: "), s("200000"), s("\n")],
        ),
        (
            "funcao-nao-mascara",
            "negativo",
            "src/main.rs",
            vec![s("const password = "), s("readPassword();")],
        ),
        (
            "codigo-literal-apikey",
            "codigo",
            "src/main.rs",
            vec![s("const apiKey = \""), s("a1b2c3d4e5f6g7h8"), s("\";")],
        ),
        (
            "codigo-url-nao-mascara",
            "negativo",
            "src/main.rs",
            vec![
                s("const token = \""),
                s("https://exemplo.test/abc123def"),
                s("\";"),
            ],
        ),
        (
            "marcador-existente-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s("password="), s("[redacted]"), s("\n")],
        ),
        (
            "prosa-nao-mascara",
            "negativo",
            "entrada.txt",
            vec![s(
                "Rotacione a secret key todo mês. Um token sem valor aparece aqui.",
            )],
        ),
        (
            "multiplos-por-linha",
            "multiplos",
            "entrada.txt",
            vec![
                s("AKIA"),
                s("EXAMPLEFAKE00000"),
                s(" e gh"),
                s("p_"),
                s("FAKE"),
                z(20),
                s(" e xoxb"),
                s("-"),
                s("FAKE-0000-0000"),
            ],
        ),
        (
            "multiplos-mesma-categoria",
            "multiplos",
            "entrada.txt",
            vec![
                s("ghp_"),
                s("FAKE"),
                z(20),
                s("A\nghp_"),
                s("FAKE"),
                z(20),
                s("B"),
            ],
        ),
        (
            "multilinha-crlf",
            "multilinha",
            "entrada.txt",
            vec![
                s("linha 1\r\ntoken: "),
                s("FAKE0000000000000"),
                s("\r\nlinha 3"),
            ],
        ),
        (
            "unicode-acentos",
            "unicode",
            "entrada.txt",
            vec![s("Ação: token="), s("FAKEunicode123"), s(" ok")],
        ),
        (
            "unicode-cjk",
            "unicode",
            "entrada.txt",
            vec![s("密码 password="), s("FAKEcjk-9999"), s(" 完成")],
        ),
        (
            "nome-antes-do-valor",
            "nomeacao",
            "entrada.txt",
            vec![s("OPENAI_API_KEY="), s("sk"), s("_live_"), s("FAKE"), z(18)],
        ),
        (
            "arquivo-config-yaml",
            "arquivo",
            "config/app.yaml",
            vec![s("servico: x\npassword: \""), s("FAKEsenha-01"), s("\"\n")],
        ),
        (
            "arquivo-codigo-rs",
            "arquivo",
            "src/main.rs",
            vec![s("servico: x\npassword: \""), s("FAKEsenha-01"), s("\"\n")],
        ),
        (
            "arquivo-txt-atribuicao-sem-aspas",
            "arquivo",
            "notas.txt",
            vec![s("token="), s("FAKEabc123")],
        ),
    ]
}

fn entradas_json(entradas: &[RedactionEntry]) -> Vec<Value> {
    entradas
        .iter()
        .map(|e| json!({"rotulo": e.label, "marcador": e.placeholder, "contagem": e.count}))
        .collect()
}

fn segredos_json() -> Value {
    let mut casos = Vec::new();
    for (id, categoria, arquivo, partes) in casos_segredos() {
        let entrada: String = partes.concat();
        let tipada = redact_secrets_detailed(&entrada);
        let codigo = redact_code_with_entries(&entrada);
        let anexo = redact_attachment_detailed(arquivo, &entrada);
        let arq = redact_file_with_entries(arquivo, &entrada);
        casos.push(json!({
            "id": id,
            "categoria": categoria,
            "arquivo": arquivo,
            "entrada_partes": partes,
            "contem_segredo": contains_secret(&entrada),
            "tipada": {
                "saida": tipada.text,
                "contagem": tipada.count,
                "entradas": entradas_json(&tipada.entries),
            },
            "codigo": {
                "saida": codigo.text,
                "contagem": codigo.count,
                "entradas": entradas_json(&codigo.entries),
            },
            "anexo_saida": {
                "saida": anexo.text,
                "contagem": anexo.count,
                "entradas": entradas_json(&anexo.entries),
            },
            "arquivo_saida": {
                "saida": arq.text,
                "contagem": arq.count,
                "entradas": entradas_json(&arq.entries),
            },
        }));
    }
    let arquivos: Vec<Value> = [
        ".env",
        "config.yaml",
        "Dockerfile",
        "src/main.rs",
        "notas.txt",
        ".npmrc",
        "Cargo.toml",
    ]
    .iter()
    .map(|n| json!({"nome": n, "config": is_config_file(n)}))
    .collect();
    let marcadores: Vec<Value> = ["texto [redacted] aqui", "[REDACTED_API_KEY]", "sem marca"]
        .iter()
        .map(|t| json!({"texto": t, "tem_marca": contains_redaction_marker(t)}))
        .collect();
    json!({
        "casos": casos,
        "arquivos_config": arquivos,
        "marcas_existentes": marcadores,
        "observacao": "entrada = concatenação de entrada_partes; nenhum token inteiro é gravado",
    })
}

// ---------------------------------------------------------------------------
// variaveis.json
// ---------------------------------------------------------------------------

fn variaveis_base() -> Variables {
    Variables {
        branch: Some("feat/x".into()),
        workspace: Some("prompt-lens".into()),
        clipboard: Some("CLIP".into()),
        date: Some("2026-12-13".into()),
        time: Some("14:35".into()),
        datetime: Some("2026-12-13 14:35".into()),
        selection: Some("let x = 1;\nlet y = 2;".into()),
        captures: Default::default(),
    }
}

/// Marcadores `{{...}}` que sobraram na saída (derivado no exemplo, não é função do núcleo).
fn restantes(texto: &str) -> Vec<String> {
    let mut achados = Vec::new();
    let mut resto = texto;
    while let Some(ini) = resto.find("{{") {
        let depois = &resto[ini..];
        match depois.find("}}") {
            Some(fim) => {
                achados.push(depois[..fim + 2].to_string());
                resto = &depois[fim + 2..];
            }
            None => break,
        }
    }
    achados
}

fn variaveis_json(projeto: &Path) -> Value {
    let base = variaveis_base();
    let sem_valores = Variables::default();
    let clip_recursivo = Variables {
        clipboard: Some("{{branch}}".into()),
        ..variaveis_base()
    };
    let expansao_casos: Vec<(&str, &str, &Variables)> = vec![
        ("marcador-simples", "Olá {{branch}}", &base),
        (
            "caixa-e-espacos",
            "{{ Branch }} e {{BRANCH}} em {{  workspace  }}",
            &base,
        ),
        ("data-hora", "{{date}}T{{ time }} ({{datetime}})", &base),
        ("selecao-multilinha", "linha\n{{selection}}\nfim", &base),
        ("desconhecida-preservada", "{{nao_existe}} e {{ }}", &base),
        ("sem-fechamento", "{{branch", &base),
        ("chaves-aninhadas", "{{{{branch}}", &base),
        ("fechamento-solto", "a}} b {{date}}", &base),
        ("valor-nao-reexpandido", "{{clipboard}}", &clip_recursivo),
        ("cursor-nao-expande", "antes {{cursor}} depois", &base),
        (
            "sem-valores-preserva",
            "{{branch}} {{clipboard}} {{selection}}",
            &sem_valores,
        ),
        ("vazio", "", &base),
    ];
    let expansoes: Vec<Value> = expansao_casos
        .iter()
        .map(|(id, entrada, vars)| {
            let saida = expand(entrada, vars);
            json!({"id": id, "entrada": entrada, "saida": saida, "restantes_no_exemplo": restantes(&saida)})
        })
        .collect();

    let cursor_casos = [
        "antes {{cursor}} depois",
        "a {{ CURSOR }} b",
        "x{{cursor}}y{{cursor}}z",
        "ção {{cursor}}!",
        "sem marcador {{branch}}",
        "abc {{cursor",
        "{{branch}}{{cursor}}",
    ];
    let cursores: Vec<Value> = cursor_casos
        .iter()
        .map(|t| {
            let (limpo, offset) = extract_cursor(t);
            json!({"entrada": t, "limpo": limpo, "offset_bytes": offset})
        })
        .collect();

    let todos = expand_all(
        &["a {{branch}}".to_string(), "b {{date}}".to_string()],
        &base,
    );
    let estrutura = Structure {
        id: "spec".into(),
        label: "Spec {{workspace}}".into(),
        sections: vec!["{{branch}} objetivo".into(), "{{nao_existe}}".into()],
    };
    let estrutura_expandida = expand_structure(&estrutura, &base);

    let ramos: Vec<Value> = [
        ("git_ok", projeto.join("git_ok")),
        ("git_destacado", projeto.join("git_destacado")),
        ("sem_git", projeto.join("sem_git")),
    ]
    .iter()
    .map(|(nome, caminho)| json!({"caso": nome, "branch": read_branch_fast(caminho)}))
    .collect();

    json!({
        "expansao": expansoes,
        "cursor": cursores,
        "expand_all": todos,
        "expand_structure": {
            "entrada": estrutura,
            "saida": estrutura_expandida,
        },
        "read_branch_fast": ramos,
        "observacao": "o núcleo não tem validador de variáveis obrigatórias; restantes_no_exemplo é derivado no exemplo e não é função do núcleo",
    })
}

// ---------------------------------------------------------------------------
// quick.json
// ---------------------------------------------------------------------------

fn snippet(id: &str, titulo: &str, texto: &str, now: i64) -> QuickPrompt {
    QuickPrompt::new(id, titulo, texto, now)
}

fn ids_slots(slots: &[Option<&QuickPrompt>; SLOT_COUNT]) -> Vec<Option<String>> {
    slots.iter().map(|s| s.map(|p| p.id.clone())).collect()
}

fn quick_json() -> Value {
    const AGORA: i64 = 1_700_000_000;
    let gatilhos: Vec<Value> = ["/fix", "  /fix  ", "/fix bug", "", "   ", "/x", "çççççç"]
        .iter()
        .map(|t| json!({"entrada": t, "saida": sanitize_trigger(t)}))
        .collect();
    let longo = "a".repeat(MAX_QUICK_TRIGGER_CHARS + 10);
    let gatilho_longo = sanitize_trigger(&longo);

    let mut lib_entrada = QuickLibrary::default();
    let mut pasta_a = QuickFolder::new("f1", "Pasta A", AGORA);
    pasta_a.scope = QuickScope::Global;
    lib_entrada.folders.push(pasta_a);
    lib_entrada
        .folders
        .push(QuickFolder::new("f1", "Duplicada", AGORA));
    lib_entrada
        .folders
        .push(QuickFolder::new("", "Sem id", AGORA));
    lib_entrada
        .folders
        .push(QuickFolder::new("f2", "   ", AGORA));
    let mut pasta_proj = QuickFolder::new("f3", "Projeto", AGORA);
    pasta_proj.scope = QuickScope::Project("  fixture/proj-a  ".into());
    lib_entrada.folders.push(pasta_proj);

    let mut p1 = snippet("a", "", "Primeira linha\nsegunda linha", AGORA);
    p1.pin_slot = Some(1);
    let mut p2 = snippet("b", "Segundo", "texto b", AGORA);
    p2.pin_slot = Some(1);
    let mut p3 = snippet("c", "Do projeto", "texto c", AGORA);
    p3.pin_slot = Some(1);
    p3.scope = QuickScope::project(PROJETO_A);
    let mut p4 = snippet("d", "Slot zero", "texto d", AGORA);
    p4.pin_slot = Some(0);
    let mut p5 = snippet("e", "Slot 8", "texto e", AGORA);
    p5.pin_slot = Some(8);
    p5.folder_id = Some("f9".into());
    let mut p6 = snippet("f", "Fix", "texto f", AGORA);
    p6.trigger = Some("/tdd".into());
    let mut p7 = snippet("g", "Fix maiusculo", "texto g", AGORA);
    p7.trigger = Some("/TDD".into());
    let mut p8 = snippet("h", "Gatilho com espaco", "texto h", AGORA);
    p8.trigger = Some("/a b".into());
    let mut p9 = snippet("i", "Vazio", "   ", AGORA);
    p9.pin_slot = Some(2);
    let p10 = snippet("a", "Id repetido", "texto repetido", AGORA);
    let mut p11 = snippet("j", "", "", AGORA);
    p11.pin_slot = Some(3);
    lib_entrada.prompts = vec![p1, p2, p3, p4, p5, p6, p7, p8, p9, p10, p11];
    let lib_saida = sanitize_library(lib_entrada.clone());

    let ativos = |proj: Option<&str>| ids_slots(&resolve_slots(&lib_saida.prompts, proj));
    let slots_global = ativos(None);
    let slots_projeto = ativos(Some(PROJETO_A));

    let mut lib_atribuicao = QuickLibrary {
        folders: Vec::new(),
        prompts: vec![
            snippet("x", "X", "texto x", AGORA),
            snippet("y", "Y", "texto y", AGORA),
            snippet("z", "Z", "texto z", AGORA),
        ],
    };
    lib_atribuicao.prompts[0].pin_slot = Some(2);
    lib_atribuicao.prompts[2].scope = QuickScope::project(PROJETO_A);
    lib_atribuicao.prompts[2].pin_slot = Some(2);
    let mut passos = Vec::new();
    let mut registra = |acao: &str, ok: bool, lib: &QuickLibrary| {
        passos.push(json!({
            "acao": acao,
            "ok": ok,
            "pins": lib.prompts.iter().map(|p| json!({"id": p.id, "slot": p.pin_slot})).collect::<Vec<_>>(),
        }));
    };
    let ok = assign_slot(&mut lib_atribuicao.prompts, "y", Some(2), AGORA + 1);
    registra("fixar y no slot 2 (global)", ok, &lib_atribuicao);
    let ok = assign_slot(&mut lib_atribuicao.prompts, "y", Some(9), AGORA + 2);
    registra("slot 9 invalido", ok, &lib_atribuicao);
    let ok = assign_slot(
        &mut lib_atribuicao.prompts,
        "nao-existe",
        Some(4),
        AGORA + 3,
    );
    registra("id inexistente", ok, &lib_atribuicao);
    let ok = assign_slot(&mut lib_atribuicao.prompts, "y", None, AGORA + 4);
    registra("desafixar y", ok, &lib_atribuicao);

    let corrido_insert = run_quick(
        &QuickPrompt {
            text: "Branch {{branch}} em {{workspace}}: {{clipboard}} {{nao_existe}}".into(),
            ..snippet("r1", "Run", "", AGORA)
        },
        &variaveis_base(),
    );
    let corrido_send = run_quick(
        &QuickPrompt {
            text: "Enviar {{date}} {{ Time }}".into(),
            delivery_mode: DeliveryMode::Send,
            ..snippet("r2", "Run send", "", AGORA)
        },
        &variaveis_base(),
    );

    let inicial_pt = starter_pack(Lang::PtBr, AGORA);
    let inicial_en = starter_pack(Lang::En, AGORA);
    let mesclada = merge_starter_pack(lib_saida.clone(), Lang::En, AGORA);

    let rascunho = "preciso do /tdd";
    let faixa = extract_trailing_trigger_token(rascunho).map(|(_, r)| r);
    let token = extract_trailing_trigger_token(rascunho)
        .map(|(t, r)| json!({"token": t, "inicio": r.start, "fim": r.end}));
    let lookup = match_inline_triggers(&lib_saida.prompts, Some(PROJETO_A), rascunho).map(|l| {
        json!({
            "token": l.token,
            "faixa": [l.range.start, l.range.end],
            "casos": l.matches.iter().map(|m| json!({"id": m.prompt.id, "gatilho": m.trigger, "exato": m.exact})).collect::<Vec<_>>(),
        })
    });
    let substituido = replace_trigger_token(
        rascunho,
        faixa.clone().unwrap_or(0..0),
        "texto {{cursor}} fim",
    );
    let anexado = append_to_draft("rascunho atual", "trecho");
    let anexado_vazio = append_to_draft("   ", "trecho");

    json!({
        "constantes": {
            "SLOT_COUNT": SLOT_COUNT,
            "MAX_QUICK_PROMPTS": MAX_QUICK_PROMPTS,
            "MAX_QUICK_FOLDERS": MAX_QUICK_FOLDERS,
            "MAX_QUICK_TITLE_CHARS": MAX_QUICK_TITLE_CHARS,
            "MAX_QUICK_NAME_CHARS": MAX_QUICK_NAME_CHARS,
            "MAX_QUICK_TEXT_CHARS": MAX_QUICK_TEXT_CHARS,
            "MAX_QUICK_TRIGGER_CHARS": MAX_QUICK_TRIGGER_CHARS,
        },
        "gatilhos": gatilhos,
        "gatilho_longo_tamanho": gatilho_longo.as_ref().map(|g| g.chars().count()),
        "biblioteca_entrada": lib_entrada,
        "biblioteca_saida": lib_saida,
        "slots_global": slots_global,
        "slots_projeto_a": slots_projeto,
        "atribuicao": passos,
        "executar": {
            "insert_texto": corrido_insert.text,
            "insert_modo": corrido_insert.mode,
            "send_texto": corrido_send.text,
            "send_modo": corrido_send.mode,
        },
        "pacote_inicial_pt": inicial_pt,
        "pacote_inicial_en": inicial_en,
        "mesclar_pacote_en": mesclada,
        "gatilho_inline": {
            "rascunho": rascunho,
            "token": token,
            "busca": lookup,
            "substituir_faixa_do_token": substituido,
            "anexar": anexado,
            "anexar_rascunho_vazio": anexado_vazio,
        },
    })
}

// ---------------------------------------------------------------------------
// regras.json
// ---------------------------------------------------------------------------

fn regras_json() -> Value {
    let regras = regras_exemplo();
    let aplicaveis: Vec<Value> = [
        (WORKSPACE, Some(PROJETO_A)),
        ("legado-ws", None),
        (WORKSPACE, None),
        ("outro", Some(PROJETO_B)),
    ]
    .iter()
    .map(|(ws, proj)| {
        json!({
            "workspace": ws,
            "projeto": proj,
            "regras": applicable_rules(&regras, ws, *proj),
        })
    })
    .collect();

    let aplica: Vec<Value> = regras
        .iter()
        .map(|r| json!({"id": r.id, "escopo": r.scope, "aplica_projeto_a": rule_applies(r, WORKSPACE, Some(PROJETO_A))}))
        .collect();

    let longo = Rule {
        id: "longa".into(),
        text: format!("  {}  ", "a".repeat(MAX_RULE_CHARS + 100)),
        scope: "e".repeat(SCOPE_CHARS + 50),
        enabled: true,
    };
    let vazio_id = Rule {
        id: String::new(),
        text: "sem id".into(),
        scope: String::new(),
        enabled: true,
    };
    let mut entrada_sanit = regras.clone();
    entrada_sanit.push(longo);
    entrada_sanit.push(vazio_id);
    let sanitizadas = sanitize_rules(entrada_sanit.clone());

    let estruturas_entrada = vec![
        Structure {
            id: "brief".into(),
            label: "Conflita com embutida".into(),
            sections: vec!["A".into()],
        },
        Structure {
            id: "minha".into(),
            label: "  Minha  ".into(),
            sections: vec!["Objetivo".into(), " ".into(), "Riscos".into()],
        },
        Structure {
            id: "vazia".into(),
            label: "Sem secoes".into(),
            sections: Vec::new(),
        },
        Structure {
            id: "muitas".into(),
            label: "Muitas".into(),
            sections: (1..=MAX_SECTIONS + 3)
                .map(|i| format!("Secao {i}"))
                .collect(),
        },
    ];
    let estruturas_sanit = sanitize_structures(estruturas_entrada.clone());
    let custom = estruturas_sanit.clone();

    let buscas: Vec<Value> = ["brief", "minha", "inexistente"]
        .iter()
        .map(|id| json!({"id": id, "resultado": find_structure(id, &custom)}))
        .collect();

    let trecho = {
        let rotulos = applicable_rules(&regras, WORKSPACE, Some(PROJETO_A));
        let sistema = build_system_prompt(&SystemPromptInput {
            style: Style::Balanced,
            rules: &rotulos,
            request_for_lang: "corrigir o login",
            ..Default::default()
        });
        sistema
            .find("Rules from the user")
            .map_or_else(String::new, |i| sistema[i..].to_string())
    };

    json!({
        "constantes": {
            "MAX_RULES": MAX_RULES,
            "MAX_RULE_CHARS": MAX_RULE_CHARS,
            "MAX_STRUCTURES": MAX_STRUCTURES,
            "MAX_SECTIONS": MAX_SECTIONS,
            "SCOPE_CHARS": SCOPE_CHARS,
            "PROJECT_SCOPE": PROJECT_SCOPE,
        },
        "cadastradas": regras,
        "aplicaveis": aplicaveis,
        "regra_aplica": aplica,
        "escopo_projeto": {
            "curto": project_scope(PROJETO_A),
            "longo_tamanho": project_scope(&"c".repeat(300)).chars().count(),
        },
        "sanitizar_regras": {
            "entrada_tamanhos": entrada_sanit.iter().map(|r| json!({"id": r.id, "texto_chars": r.text.chars().count(), "escopo_chars": r.scope.chars().count()})).collect::<Vec<_>>(),
            "saida": sanitizadas,
        },
        "estruturas_embutidas": built_in_structures(),
        "estruturas_entrada": estruturas_entrada,
        "estruturas_sanitizadas": estruturas_sanit,
        "buscar_estrutura": buscas,
        "trecho_regras_no_sistema": trecho,
    })
}

fn tokens_json() -> Value {
    let amostras: [(&str, &str); 7] = [
        ("vazio", ""),
        (
            "rust",
            "pub fn autenticar(usuario: &str, senha: &str) -> Result<bool, String> {\n    if usuario.trim().is_empty() {\n        return Err(\"usuário vazio\".to_string());\n    }\n    Ok(senha.len() >= 8)\n}\n",
        ),
        (
            "typescript",
            "export interface BudgetConfig {\n  encoding: 'o200k_base' | 'cl100k_base';\n  maxTokens: number;\n  customOverride?: number;\n}\n\nexport const formatBudget = (used: number, total: number): string => `${used}/${total} tok`;\n",
        ),
        (
            "json",
            r#"{"bpeEncoding":"o200k_base","level":"standard","budgetTokens":3000,"items":[{"id":"src/main.rs","tokens":142},{"id":"docs/README.md","tokens":58}]}"#,
        ),
        (
            "portugues",
            "Configuração de contexto com acentuação, cedilha e pontuação: não deve haver aproximação por divisão por quatro em produção!",
        ),
        (
            "utf8_emoji",
            "Olá 🚀 coração ção — ação rápida com emojis 🔥🎉 e símbolos € £ ¥.",
        ),
        (
            "token_especial_literal",
            "const marker = \"<|endoftext|>\" + \"<|fim_prefix|>\";",
        ),
    ];

    let contagens: Vec<Value> = amostras
        .iter()
        .map(|(nome, texto)| {
            json!({
                "nome": nome,
                "texto": texto,
                "o200k_base": count_tokens(texto, TokenEncoding::O200kBase),
                "cl100k_base": count_tokens(texto, TokenEncoding::Cl100kBase),
            })
        })
        .collect();

    let texto_longo = (0..180)
        .map(|i| format!("token_{i}_funcao_exemplo"))
        .collect::<Vec<_>>()
        .join(" ");
    let texto_medio = (0..90)
        .map(|i| format!("campo_{i}_valor"))
        .collect::<Vec<_>>()
        .join(" ");
    let texto_curto = "fn main() { println!(\"olá mundo\"); }";

    type FitCase<'a> = (&'a str, usize, Vec<(&'a str, &'a str, &'a str)>);
    let mut fit_casos = Vec::new();
    for enc in TokenEncoding::ALL {
        let casos: [FitCase<'_>; 4] = [
            (
                "corte_com_marcador",
                140,
                vec![
                    ("a", "git", texto_curto),
                    ("b", "file", texto_longo.as_str()),
                ],
            ),
            (
                "sem_espaco_para_corte",
                110,
                vec![
                    ("a", "file", texto_medio.as_str()),
                    ("b", "file", texto_longo.as_str()),
                ],
            ),
            ("orcamento_zero", 0, vec![("a", "file", texto_curto)]),
            (
                "orcamento_personalizado_amplo",
                5000,
                vec![
                    ("a", "file", texto_curto),
                    ("b", "file", texto_medio.as_str()),
                ],
            ),
        ];

        for (nome, budget, entrada) in casos {
            let itens: Vec<Item> = entrada
                .iter()
                .map(|(id, kind, text)| Item::new(id, kind, id, (*text).to_string()))
                .collect();
            let (mantidos, omitidos) = fit_budget_with_options(itens, budget, enc);
            fit_casos.push(json!({
                "nome": format!("{nome}_{}", enc.as_str()),
                "encoding": enc.as_str(),
                "budget_tokens": budget,
                "entrada": entrada.iter().map(|(id, kind, text)| json!({
                    "id": id,
                    "kind": kind,
                    "text": text,
                })).collect::<Vec<_>>(),
                "mantidos": mantidos.iter().map(|i| json!({
                    "id": i.id,
                    "content": i.content,
                    "tokens": i.tokens,
                    "trimmed": i.content.ends_with("\n…(trimmed to fit)"),
                })).collect::<Vec<_>>(),
                "omitidos": omitidos.iter().map(|o| json!({
                    "id": o.id,
                    "tokens": o.tokens,
                })).collect::<Vec<_>>(),
            }));
        }
    }

    let arquivos_arvore: [(&str, &str, &str); 5] = [
        (
            "src/main.rs",
            "src/main.rs",
            "fn main() {\n    println!(\"PromptLens\");\n}\n",
        ),
        (
            "src/auth/login.rs",
            "src/auth/login.rs",
            "pub fn login(user: &str, pass: &str) -> bool {\n    !user.is_empty() && pass.len() >= 12\n}\n",
        ),
        ("src/auth/mod.rs", "src/auth/mod.rs", "pub mod login;\n"),
        (
            "docs/README.md",
            "docs/README.md",
            "# PromptLens\n\nDocumentação em português com contagem BPE offline.\n",
        ),
        (
            "Cargo.toml",
            "Cargo.toml",
            "[package]\nname = \"promptlens\"\nversion = \"1.0.0\"\n",
        ),
    ];

    let mut arvores = Vec::new();
    for enc in TokenEncoding::ALL {
        let itens: Vec<Item> = arquivos_arvore
            .iter()
            .map(|(id, label, text)| Item::new(id, "file", label, (*text).to_string()))
            .collect();
        for min_tokens in [0usize, 10, 25, 1000] {
            let tree = build_token_tree(&itens, enc, min_tokens);
            arvores.push(json!({
                "encoding": enc.as_str(),
                "min_tokens": min_tokens,
                "tree": tree,
            }));
        }
    }

    json!({
        "encodings": TokenEncoding::ALL.iter().map(|e| e.as_str()).collect::<Vec<_>>(),
        "default_encoding": TokenEncoding::default().as_str(),
        "token_counts": contagens,
        "fit_budget_tokens": fit_casos,
        "token_tree_entrada": arquivos_arvore.iter().map(|(id, label, text)| json!({
            "id": id,
            "label": label,
            "text": text,
        })).collect::<Vec<_>>(),
        "token_tree": arvores,
    })
}
