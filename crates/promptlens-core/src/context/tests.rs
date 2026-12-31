//! Testes determinísticos do motor de contexto.
//!
//! As suítes de paridade leem `docs/fork-reference/fixtures-eval.json`
//! (extraído do plugin original) em vez de duplicar os casos aqui.

use super::*;
use serde_json::Value;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

fn fixtures() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/fork-reference/fixtures-eval.json"
    ))
    .expect("fixtures-eval.json válido")
}

fn fixture(id: &str) -> Value {
    fixtures()["deterministicFixtures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("fixture {id} ausente"))
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Repositório temporário (fora do repositório alvo); removido ao sair de escopo.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("promptlens-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn write(&self, rel: &str, content: &str) {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const FAKE_OPENAI: &str = concat!("sk", "-proj-", "abcdefghijklmnopqrstuvwxyz0123456789ABCD");
const SESSION_TS: &str = "import { db } from '../db';\n\n// Valida a sessão do usuário\nexport function validateSession(token: string) {\n  const apiKey = \"a1b2c3d4e5f6g7h8i9j0\";\n  if (!token) {\n    throw new Error('empty token');\n  }\n  return db.sessions.find(token, apiKey);\n}\n";

fn sample_project() -> TempDir {
    let d = TempDir::new("sample");
    d.write(
        "AGENTS.md",
        "# Rules\nAlways run cargo test before finishing.\n",
    );
    d.write(
        "README.md",
        "# Demo\n\nA demo project.\n\n## Usage\nrun the thing\n\n## License\nMIT\n",
    );
    d.write(
        "package.json",
        r#"{"name":"demo","scripts":{"test":"vitest"},"dependencies":{"react":"1.0.0"}}"#,
    );
    d.write("src/auth/session.ts", SESSION_TS);
    d.write("src/ui/button.tsx", "export const Button = () => null;\n");
    d.write(".env", &format!("OPENAI_API_KEY={FAKE_OPENAI}\n"));
    d.write(".claude/skills/tdd/SKILL.md", "---\nname: tdd\ndescription: Test-driven development loop\n---\nWrite the failing test first.\n");
    d.write(
        ".mcp.json",
        r#"{"mcpServers":{"github":{"command":"x","env":{"TOKEN":"supersecret123"}}}}"#,
    );
    d.write(
        "CLAUDE.local.md",
        "private notes sk-zzzzzzzzzzzzzzzzzzzzzz1\n",
    );
    d.write("dist/bundle.js", "var validateSession = 1;\n");
    d.write(".gitignore", "node_modules/\n*.log\n");
    d.write("debug.log", "validateSession noise\n");
    d
}

fn request(root: &Path, prompt: &str, level: Level) -> Request {
    let mut r = Request::new(prompt, level);
    r.root = Some(root.to_path_buf());
    r.agent = Some("claude".into());
    r
}

fn block_on<F: Future>(f: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl std::task::Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut f = Box::pin(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park();
    }
}

fn git_available() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// ---------------------------------------------------------------------------
// Níveis, orçamentos e prioridades
// ---------------------------------------------------------------------------

#[test]
fn levels_match_the_spec_table() {
    let table = [
        (Level::Off, 0, 0, 0),
        (Level::Basic, 1, 250, 0),
        (Level::Standard, 2, 3_000, 0),
        (Level::Deep, 3, 7_000, 6),
        (Level::Max, 4, 11_250, 10),
    ];
    for (level, rank, budget, files) in table {
        assert_eq!(level.rank(), rank);
        assert_eq!(level.budget(), budget);
        assert_eq!(level.relevant_files(), files);
    }
    assert!(Level::Deep.at_least(Level::Standard));
    assert!(!Level::Basic.at_least(Level::Standard));
}

fn words_of_tokens(prefix: &str, count: usize) -> String {
    (0..count)
        .map(|i| format!("{prefix}{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn fit_budget_fixture_priority_order_and_tree_trim() {
    let items = vec![
        Item::new("tree", "tree", "tree", words_of_tokens("tree", 180)),
        Item::new("rules", "rules", "rules", words_of_tokens("rule", 40)),
        Item::new("stack", "stack", "stack", words_of_tokens("stack", 40)),
        Item::new("file:a", "file", "file:a", words_of_tokens("file", 40)),
        Item::new("git:diff", "git", "git:diff", words_of_tokens("diff", 40)),
    ];
    let sum_before_tree: usize = items
        .iter()
        .filter(|i| i.id != "tree")
        .map(|i| i.tokens)
        .sum();
    let budget = sum_before_tree + 140;
    let fitted = fit_budget(items, budget);
    let order: Vec<&str> = fitted.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(order, vec!["rules", "stack", "file:a", "git:diff", "tree"]);
    let trimmed: Vec<&str> = fitted
        .iter()
        .filter(|i| i.note.as_deref() == Some("trimmed"))
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(trimmed, vec!["tree"]);
    assert!(
        fitted
            .last()
            .unwrap()
            .content
            .ends_with("\n…(trimmed to fit)")
    );
    assert!(fitted.iter().map(|i| i.tokens).sum::<usize>() <= budget);
}

#[test]
fn fit_budget_drops_items_when_little_room_is_left() {
    let rules = Item::new("rules", "rules", "rules", words_of_tokens("rule", 90));
    let tree = Item::new("tree", "tree", "tree", words_of_tokens("tree", 120));
    let budget = rules.tokens + 50;
    // Sobram 50 tokens (<= MIN_TRIM_ROOM_TOKENS = 100): o item é descartado, não aparado.
    let fitted = fit_budget(vec![rules, tree], budget);
    assert_eq!(fitted.len(), 1);
    assert_eq!(fitted[0].id, "rules");
}

#[test]
fn fit_budget_with_report_captures_both_omission_reasons() {
    let rules = Item::new("rules", "rules", "AGENTS.md", words_of_tokens("r", 80));
    let file_big = Item::new(
        "file:big",
        "file",
        "src/big.rs",
        words_of_tokens("big", 120),
    );
    let file_tiny = Item::new("file:tiny", "file", "src/tiny.rs", "fn tiny() {}".into());
    let git_diff = Item::new("git:diff", "git", "git diff", words_of_tokens("g", 40));
    let tree = Item::new("tree", "tree", "Project tree", words_of_tokens("p", 40));

    let budget = rules.tokens + file_tiny.tokens;
    let big_chars = file_big.chars;
    let big_tokens = file_big.tokens;
    let diff_chars = git_diff.chars;
    let diff_tokens = git_diff.tokens;
    let tree_chars = tree.chars;
    let tree_tokens = tree.tokens;

    let (fitted, omitted) =
        fit_budget_with_report(vec![rules, file_big, file_tiny, git_diff, tree], budget);
    assert_eq!(
        fitted.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        vec!["rules", "file:tiny"]
    );
    assert_eq!(
        omitted,
        vec![
            OmittedItem {
                id: "file:big".into(),
                kind: "file".into(),
                label: "src/big.rs".into(),
                chars: big_chars,
                tokens: big_tokens,
                reason: OmissionReason::InsufficientRemainingRoom,
            },
            OmittedItem {
                id: "git:diff".into(),
                kind: "git".into(),
                label: "git diff".into(),
                chars: diff_chars,
                tokens: diff_tokens,
                reason: OmissionReason::BudgetExhausted,
            },
            OmittedItem {
                id: "tree".into(),
                kind: "tree".into(),
                label: "Project tree".into(),
                chars: tree_chars,
                tokens: tree_tokens,
                reason: OmissionReason::BudgetExhausted,
            },
        ]
    );
}

#[test]
fn fit_budget_with_report_after_trim_marks_remaining_as_budget_exhausted() {
    let rules = Item::new("rules", "rules", "AGENTS.md", words_of_tokens("r", 60));
    let file_a = Item::new("file:a", "file", "src/a.rs", words_of_tokens("a", 200));
    let tree = Item::new("tree", "tree", "Project tree", words_of_tokens("t", 40));
    let tree_chars = tree.chars;
    let tree_tokens = tree.tokens;
    let budget = rules.tokens + 150;
    let (fitted, omitted) = fit_budget_with_report(vec![rules, file_a, tree], budget);
    assert_eq!(fitted.len(), 2);
    assert_eq!(fitted[1].id, "file:a");
    assert_eq!(fitted[1].note.as_deref(), Some("trimmed"));
    assert!(fitted.iter().map(|i| i.tokens).sum::<usize>() <= budget);
    assert_eq!(
        omitted,
        vec![OmittedItem {
            id: "tree".into(),
            kind: "tree".into(),
            label: "Project tree".into(),
            chars: tree_chars,
            tokens: tree_tokens,
            reason: OmissionReason::BudgetExhausted,
        }]
    );
}

#[test]
fn fit_budget_with_report_zero_budget_omits_all_as_budget_exhausted() {
    let items = vec![
        Item::new("rules", "rules", "AGENTS.md", "abc".into()),
        Item::new("tree", "tree", "Project tree", "defg".into()),
    ];
    let (fitted, omitted) = fit_budget_with_report(items, 0);
    assert!(fitted.is_empty());
    assert_eq!(omitted.len(), 2);
    assert!(
        omitted
            .iter()
            .all(|o| o.reason == OmissionReason::BudgetExhausted)
    );
    assert_eq!(omitted[0].chars, 3);
    assert_eq!(omitted[1].chars, 4);
    assert!(omitted[0].tokens > 0);
    assert!(omitted[1].tokens > 0);
}

#[test]
fn gather_populates_omitted_and_updates_when_heavy_item_excluded() {
    let d = sample_project();
    // Large rules + README (~9k via RULES_BUDGET) + invoked skill (~4k) exceed
    // Level::Standard's 12_000 budget, causing lower-priority items such as `tree` to be omitted.
    std::fs::write(d.0.join("AGENTS.md"), "r".repeat(4_500)).unwrap();
    std::fs::write(d.0.join("CLAUDE.md"), "c".repeat(4_500)).unwrap();
    std::fs::write(d.0.join("README.md"), "m".repeat(4_500)).unwrap();
    std::fs::write(d.0.join("extra_guide.md"), "e".repeat(2_000)).unwrap();
    for i in 0..10 {
        std::fs::write(
            d.0.join(format!("src/extra_module_file_{i:02}.ts")),
            "export const x = 1;\n",
        )
        .unwrap();
    }
    let skill_dir = d.0.join(".claude/skills/heavy");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        format!(
            "---\nname: heavy\ndescription: heavy skill\n---\n{}",
            "s".repeat(5_000)
        ),
    )
    .unwrap();
    let engine = ContextEngine::new();
    let mut req = request(&d.0, "/heavy inspect project", Level::Standard);
    req.options.always_include = vec!["extra_guide.md".into()];
    let block = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(
        !block.omitted.is_empty(),
        "expected lower-priority items to be omitted when budget is exhausted; items={:?}",
        block
            .items
            .iter()
            .map(|i| (&i.id, i.chars))
            .collect::<Vec<_>>()
    );
    assert!(
        block.omitted.iter().any(|o| o.id == "tree"),
        "expected project tree to be omitted: {:?}",
        block.omitted
    );

    // Excluding heavy items frees budget so the tree is no longer omitted.
    req.options.exclude_ids.insert("rules:AGENTS.md".into());
    req.options.exclude_ids.insert("rules:CLAUDE.md".into());
    let refreshed = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(
        refreshed.items.iter().any(|i| i.id == "tree"),
        "expected project tree to fit after excluding AGENTS.md"
    );
    assert!(
        !refreshed.omitted.iter().any(|o| o.id == "tree"),
        "expected project tree to disappear from omitted list: {:?}",
        refreshed.omitted
    );
}

#[test]
fn selectable_items_can_be_toggled_off() {
    let d = sample_project();
    let engine = ContextEngine::new();
    let mut req = request(&d.0, "fix validateSession in session.ts", Level::Deep);
    let before = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(
        before.items.iter().any(|i| i.id == "tree")
            && before
                .items
                .iter()
                .any(|i| i.id == "file:src/auth/session.ts")
    );
    req.options.exclude_ids.insert("tree".into());
    req.options
        .exclude_ids
        .insert("file:src/auth/session.ts".into());
    let after = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(
        !after
            .items
            .iter()
            .any(|i| i.id == "tree" || i.id == "file:src/auth/session.ts")
    );
    assert!(after.items.iter().any(|i| i.id == "workspace"));
}

#[test]
fn xml_fixture_blocks_prompt_injection_in_content() {
    let fx = fixture("ctx-budget-and-xml-injection");
    let case = &fx["xmlInjectionCase"];
    let item = &case["item"];
    let items = vec![Item::new(
        "terminal",
        item["kind"].as_str().unwrap(),
        item["label"].as_str().unwrap(),
        item["content"].as_str().unwrap().to_string(),
    )];
    let msg = build_user_message(&items, case["prompt"].as_str().unwrap(), &[], &[]);
    for (tag, n) in case["expectedTagCounts"].as_object().unwrap() {
        assert_eq!(
            msg.matches(tag.as_str()).count() as u64,
            n.as_u64().unwrap(),
            "tag {tag}"
        );
    }
    assert!(msg.contains(case["mustContain"].as_str().unwrap()));
}

#[test]
fn xml_wire_format_is_exact() {
    let items = vec![
        Item::new("a", "rules", "AGENTS.md", "Do <T> things".into()).with_note("why \"x\""),
        Item::new("b", "file", "a&b<c>.rs", "body".into()),
    ];
    let msg = build_user_message(
        &items,
        "  fix it  ",
        &[AttachedImage {
            path: "/tmp/a.png".into(),
            name: "a.png".into(),
            bytes: 1_048_576,
        }],
        &["/tmp/notes.txt".to_string()],
    );
    let expected = "<project_context>\n<item kind=\"rules\" label=\"AGENTS.md\" note=\"why &quot;x&quot;\">\nDo <T> things\n</item>\n\n<item kind=\"file\" label=\"a&amp;b&lt;c&gt;.rs\">\nbody\n</item>\n</project_context>\n\n<request>\nfix it\n</request>\n\nRewrite the request above into the final prompt.\n\n<attached_images>\n1. /tmp/a.png (a.png, 1.0 MB)\n</attached_images>\n\n<attached_files>\n1. /tmp/notes.txt\n</attached_files>";
    assert_eq!(msg, expected);
    // Sem contexto, sem imagens e sem arquivos: só o pedido.
    assert_eq!(
        build_user_message(&[], "hi", &[], &[]),
        "<request>\nhi\n</request>\n\nRewrite the request above into the final prompt."
    );
}

// ---------------------------------------------------------------------------
// Relevância
// ---------------------------------------------------------------------------

#[test]
fn keywords_fixture_en_vi_zh() {
    let fx = fixture("ctx-keywords-en-vi-zh");
    for case in fx["cases"].as_array().unwrap() {
        let input = case["input"].as_str().unwrap();
        let words: Vec<String> = relevance::weighted_keywords(input, 12)
            .into_iter()
            .map(|w| w.word)
            .collect();
        for w in case.get("mustInclude").map(strs).unwrap_or_default() {
            assert!(words.contains(&w), "`{input}`: falta `{w}` em {words:?}");
        }
        for w in case.get("mustExclude").map(strs).unwrap_or_default() {
            assert!(
                !words.contains(&w),
                "`{input}`: `{w}` não deveria estar em {words:?}"
            );
        }
        for key in ["expectedExact", "expectedSorted"] {
            if let Some(expected) = case.get(key) {
                let mut got = words.clone();
                got.sort();
                let mut want = strs(expected);
                want.sort();
                assert_eq!(got, want, "`{input}`");
            }
        }
    }
}

#[test]
fn score_files_fixture_ranking() {
    let fx = fixture("ctx-score-files-ranking");
    let input = &fx["input"];
    let files = strs(&input["files"]);
    let keywords: Vec<relevance::Weighted> = strs(&input["keywords"])
        .iter()
        .map(|w| relevance::Weighted::new(w, 5))
        .collect();
    let content: HashMap<String, f64> = input["contentScores"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
        .collect();
    let changed: HashSet<String> = strs(&input["changed"]).into_iter().collect();
    let scored = relevance::score_files(
        &files,
        &keywords,
        &content,
        &changed,
        input["promptMentionsTests"].as_bool().unwrap(),
    );
    let order: Vec<&str> = scored.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(
        order[0],
        fx["expectedFirst"].as_str().unwrap(),
        "{scored:?}"
    );
    for c in fx["expectedOrderConstraints"].as_array().unwrap() {
        if let (Some(before), Some(after)) = (c["before"].as_str(), c["after"].as_str()) {
            let b = order
                .iter()
                .position(|p| *p == before)
                .expect("before presente");
            let a = order
                .iter()
                .position(|p| *p == after)
                .expect("after presente");
            assert!(b < a, "{before} deve vir antes de {after}: {order:?}");
        }
        if let Some(path) = c["mustContain"].as_str() {
            assert!(order.contains(&path), "{path} deve pontuar: {order:?}");
        }
    }
    // Multiplicadores: fixture 0,4x e teste 0,6x.
    let by = |p: &str| scored.iter().find(|s| s.path == p).unwrap().score;
    assert!((by("test-fixtures/session.ts") - 8.0 * 0.4).abs() < 1e-9);
    assert!((by("src/auth/session.test.ts") - 4.0 * 0.6).abs() < 1e-9);
    assert!(
        (by("docs/session-notes.md") - 8.0).abs() < 1e-9,
        "stem 4 + changed 4"
    );
}

#[test]
fn score_files_equivalence_mixed_case_unicode_and_directory_rules() {
    fn ref_path_score(path: &str, kw: &relevance::Weighted) -> f64 {
        let lower = path.to_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower).to_string();
        let stem = match name.rfind('.') {
            Some(i) if i > 0 => name[..i].to_string(),
            _ => name.clone(),
        };
        let k = relevance::keyword_factor(kw.weight);
        let word = kw.word.as_str();
        if word.contains('/') && lower.ends_with(word) {
            12.0
        } else if name == word {
            10.0 * k
        } else if stem == word {
            8.0 * k
        } else if stem.contains(word) {
            4.0 * k
        } else if lower.contains(&format!("/{word}/")) || lower.starts_with(&format!("{word}/")) {
            3.0 * k
        } else if lower.contains(word) {
            k
        } else {
            0.0
        }
    }

    let files: Vec<String> = [
        "src/Auth/Session.rs",
        "auth/middleware/handler.ts",
        "pkg/auth/guard.rs",
        "src/my_session_helper.rs",
        "src/café/Módulo_Übersicht.rs",
        "src/café/resumo.rs",
        ".env",
        "src/sub/.session",
        "src/a/z_token.rs",
        "src/b/z_token.rs",
        "crates/api/src/auth/token.rs",
        "src/unrelated.rs",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    let keywords = vec![
        relevance::Weighted::new("auth/token.rs", 5),
        relevance::Weighted::new("session", 5),
        relevance::Weighted::new("auth", 4),
        relevance::Weighted::new("café", 3),
        relevance::Weighted::new("módulo_übersicht", 2),
        relevance::Weighted::new(".env", 1),
        relevance::Weighted::new("z_token", 4),
    ];
    let mut content = HashMap::new();
    content.insert("src/unrelated.rs".to_string(), 3.25);
    content.insert("src/Auth/Session.rs".to_string(), 30.0); // capped at 24.0
    let changed: HashSet<String> = ["src/café/resumo.rs".to_string()].into_iter().collect();

    let got = relevance::score_files(&files, &keywords, &content, &changed, false);

    let mut expected: Vec<relevance::Scored> = files
        .iter()
        .filter_map(|path| {
            let mut score: f64 = keywords.iter().map(|kw| ref_path_score(path, kw)).sum();
            score += content.get(path).copied().unwrap_or(0.0).min(24.0);
            if changed.contains(path) {
                score += if score > 0.0 { 4.0 } else { 1.5 };
            }
            (score > 0.0).then(|| relevance::Scored {
                path: path.clone(),
                score,
            })
        })
        .collect();
    expected.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.path.len().cmp(&b.path.len()))
            .then(a.path.cmp(&b.path))
    });

    assert_eq!(got.len(), expected.len());
    for (g, e) in got.iter().zip(&expected) {
        assert_eq!(g.path, e.path);
        assert!(
            (g.score - e.score).abs() < 1e-12,
            "path={}: got={}, expected={}",
            g.path,
            g.score,
            e.score
        );
    }
}

#[test]
fn count_matching_lines_matches_line_by_line_scan() {
    let texts = [
        "",
        "single line without newline",
        "Token token TOKEN on one line",
        "first line\nsecond Token line\nthird TOKEN and token line\nfourth line\n",
        "crlf one\r\nToken in crlf\r\nTOKEN twice token\r\nlast line no eol",
        "prefix _private_id and _PRIVATE_ID\n0x42_val\nother\n0X42_VAL\n",
        "unicode café line\nCAFÉ and Café on same line\nno match\nMódulo ÜBERSICHT\n",
        "\n\nfoo\n\nfoo\r\n\r\n",
    ];
    let needles = [
        "token",
        "Token",
        "_private_id",
        "0x42_val",
        "café",
        "übersicht",
        "foo",
        "missing_needle",
        "",
    ];

    for text in texts {
        for word in needles {
            let matcher = LineMatcher::new(word);
            let expected = text.lines().filter(|l| matcher.matches(l)).count();
            let got = matcher.count_matching_lines(text);
            assert_eq!(
                got, expected,
                "word={word:?} text={text:?}: got={got}, expected={expected}"
            );
        }
    }

    // Needles containing line breaks must return 0 to match str::lines() semantics.
    let multiline_text = "alpha\nbeta\r\ngamma\n";
    assert_eq!(
        LineMatcher::new("alpha\nbeta").count_matching_lines(multiline_text),
        0
    );
    assert_eq!(
        LineMatcher::new("beta\r\ngamma").count_matching_lines(multiline_text),
        0
    );
    assert_eq!(
        LineMatcher::new("café\nbeta").count_matching_lines("café\nbeta\n"),
        0
    );
    assert_eq!(
        LineMatcher::new("beta\r").count_matching_lines(multiline_text),
        0
    );
}

#[test]
fn snippet_from_text_matches_reference_regex_across_cases() {
    let reference_snippet =
        |text: &str, keywords: &[relevance::Weighted], max_chars: usize| -> String {
            let patterns: Vec<String> = keywords
                .iter()
                .filter(|k| !k.word.contains('/'))
                .map(|k| regex::escape(&k.word))
                .collect();
            let hit_regex = if patterns.is_empty() {
                None
            } else {
                RegexBuilder::new(&patterns.join("|"))
                    .case_insensitive(true)
                    .build()
                    .ok()
            };
            let hits: Vec<usize> = hit_regex.map_or_else(Vec::new, |re| {
                text.lines()
                    .enumerate()
                    .filter(|(_, l)| re.is_match(l))
                    .map(|(i, _)| i + 1)
                    .take(6)
                    .collect()
            });
            files::snippet(text, &hits, max_chars)
        };

    let text_lf = [
        "line 1: intro",
        "line 2: AuthToken and authtoken",
        "line 3: spacer",
        "line 4: CAFÉ handler",
        "line 5: _internal_flag set",
        "line 6: spacer",
        "line 7: authToken again",
        "line 8: spacer",
        "line 9: café second hit",
        "line 10: _INTERNAL_FLAG third",
        "line 11: authToken seventh overall line",
        "line 12: tail",
    ]
    .join("\n");
    let text_crlf = text_lf.replace('\n', "\r\n");

    let cases: Vec<(&str, Vec<relevance::Weighted>)> = vec![
        (
            "ascii_and_unicode_with_path_filter",
            vec![
                relevance::Weighted::new("src/auth/token.rs", 5),
                relevance::Weighted::new("authtoken", 5),
                relevance::Weighted::new("café", 4),
                relevance::Weighted::new("_internal_flag", 3),
            ],
        ),
        (
            "only_path_keywords_yields_empty_matcher",
            vec![relevance::Weighted::new("src/auth/token.rs", 5)],
        ),
        ("no_keywords", vec![]),
    ];

    for (label, keywords) in cases {
        let targets = relevance::grep_targets(&keywords);
        let reused_matchers: Vec<LineMatcher> =
            targets.iter().map(|t| LineMatcher::new(&t.word)).collect();
        let matcher_reused = SnippetMatcher::new(&keywords, &targets, reused_matchers);
        let matcher_fresh = SnippetMatcher::new(&keywords, &targets, Vec::new());

        for (eol, text) in [("lf", text_lf.as_str()), ("crlf", text_crlf.as_str())] {
            let expected = reference_snippet(text, &keywords, 800);
            let got_reused = snippet_from_text(text, &matcher_reused, 800);
            let got_fresh = snippet_from_text(text, &matcher_fresh, 800);
            assert_eq!(got_reused, expected, "case={label} eol={eol} (reused)");
            assert_eq!(got_fresh, expected, "case={label} eol={eol} (fresh)");
        }
    }
}

#[test]
fn content_scores_ignore_common_words_and_use_idf() {
    let weighted = relevance::Weighted::new("session", 5);
    let mut rare = HashMap::new();
    rare.insert("a.rs".to_string(), 1usize);
    let mut common = HashMap::new();
    for i in 0..30 {
        common.insert(format!("f{i}.rs"), 1usize);
    }
    // 30 arquivos de 100 (> max(20, 5%)): palavra descartada.
    let scores = relevance::content_scores(&[(weighted.clone(), common)], 100);
    assert!(scores.is_empty());
    let scores = relevance::content_scores(&[(weighted, rare)], 100);
    let expected = (101f64 / 2.0).ln();
    assert!((scores["a.rs"] - expected).abs() < 1e-9);
}

// ---------------------------------------------------------------------------
// Segredos
// ---------------------------------------------------------------------------

fn apply(func: &str, text: &str) -> String {
    match func {
        "redactSecrets" => secrets::redact_secrets(text),
        "redactCode" => secrets::redact_code_with_entries(text).text,
        other => panic!("função desconhecida {other}"),
    }
}

#[test]
fn secrets_fixture_parity() {
    let fx = fixture("ctx-secrets-redaction");
    for case in fx["cases"].as_array().unwrap() {
        let func = case["fn"].as_str().unwrap();
        if func == "redactFile" {
            let input = case["input"].as_str().unwrap();
            assert_eq!(
                secrets::redact_file_counted(case["configPath"].as_str().unwrap(), input).0,
                case["configExpected"].as_str().unwrap()
            );
            assert_eq!(
                secrets::redact_file_counted(case["codePath"].as_str().unwrap(), input).0,
                case["codeExpected"].as_str().unwrap()
            );
            continue;
        }
        if let Some(input) = case.get("input").and_then(Value::as_str) {
            let out = apply(func, input);
            for s in case.get("mustNotContain").map(strs).unwrap_or_default() {
                assert!(!out.contains(&s), "{func}: vazou `{s}` em {out:?}");
            }
            for s in case.get("mustContain").map(strs).unwrap_or_default() {
                assert!(out.contains(&s), "{func}: faltou `{s}` em {out:?}");
            }
        }
        for s in case.get("preserveExact").map(strs).unwrap_or_default() {
            assert_eq!(apply(func, &s), s, "{func} não pode alterar `{s}`");
        }
        for rc in case
            .get("redactCases")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let input = rc["input"].as_str().unwrap();
            let out = apply(func, input);
            if let Some(expected) = rc.get("expected").and_then(Value::as_str) {
                assert_eq!(out, expected);
            }
            for s in rc.get("mustNotContain").map(strs).unwrap_or_default() {
                assert!(!out.contains(&s), "vazou `{s}` em {out:?}");
            }
            if let Some(n) = rc.get("expectedLineCount").and_then(Value::as_u64) {
                assert_eq!(out.split('\n').count() as u64, n, "{out:?}");
            }
            if let Some(last) = rc.get("expectedLastLine").and_then(Value::as_str) {
                assert_eq!(out.split('\n').next_back().unwrap(), last);
            }
        }
    }
}

#[test]
fn secrets_zero_leaks_for_common_credentials() {
    let samples = [
        (
            "openai",
            format!("OPENAI_API_KEY={FAKE_OPENAI}"),
            FAKE_OPENAI.to_string(),
        ),
        (
            "anthropic",
            "export ANTHROPIC_API_KEY=sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789-ABCDEFGH"
                .to_string(),
            "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789-ABCDEFGH".to_string(),
        ),
        (
            "aws",
            "aws_access_key_id = AKIAIOSFODNN7EXAMPLE".to_string(),
            "AKIAIOSFODNN7EXAMPLE".to_string(),
        ),
        (
            "bearer-header",
            "Authorization: Bearer abcdefghijklmnopqrstuvwxyz0123456789".to_string(),
            "abcdefghijklmnopqrstuvwxyz0123456789".to_string(),
        ),
        (
            "bearer-curl",
            "curl -H 'Bearer abcdefghijklmnopqrstuvwxyz0123456789' https://x".to_string(),
            "abcdefghijklmnopqrstuvwxyz0123456789".to_string(),
        ),
        (
            "github",
            "token: ghp_abcdefghijklmnopqrstuvwxyz0123".to_string(),
            "ghp_abcdefghijklmnopqrstuvwxyz0123".to_string(),
        ),
        (
            "jwt",
            "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop".to_string(),
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop".to_string(),
        ),
        (
            "url-password",
            "DATABASE_URL=postgres://admin:hunter2hunter2@db.internal/app".to_string(),
            "hunter2hunter2".to_string(),
        ),
    ];
    for (name, text, secret) in &samples {
        let out = secrets::redact_secrets(text);
        assert!(!out.contains(secret.as_str()), "{name}: vazou em {out:?}");
        assert!(
            out.contains("[redacted]"),
            "{name}: nada mascarado em {out:?}"
        );
        // Como arquivo `.env` (sensível, mas mascarado mesmo assim por defesa em profundidade).
        let (env, _) = secrets::redact_file_counted(".env", text);
        assert!(
            !env.contains(secret.as_str()),
            "{name} (.env): vazou em {env:?}"
        );
    }
    let dotenv = "OPENAI_API_KEY=sk-abc123def456ghi789jkl012\nDB_PASSWORD=hunter2hunter2\nSECRET_TOKEN=abc123xyz789\nPORT=8080\n";
    let (out, _) = secrets::redact_file_counted(".env", dotenv);
    for leak in ["sk-abc123", "hunter2hunter2", "abc123xyz789"] {
        assert!(!out.contains(leak), "vazou {leak}: {out}");
    }
    assert!(out.contains("PORT=8080"));
}

#[test]
fn secrets_are_counted_exactly() {
    let (out, n) = secrets::redact_secrets_counted(
        "export OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz123456\nAKIAABCDEFGHIJKLMNOP in the log\nran 12 tests",
    );
    assert_eq!(n, 2, "{out}");
    let (_, n) = secrets::redact_secrets_counted("npx tool --max-tokens 4096 --verbose");
    assert_eq!(n, 0);
    let report = secrets::redact_code_with_entries("const apiKey = \"a1b2c3d4e5f6g7h8\";");
    assert_eq!(
        (report.text.as_str(), report.count),
        ("const apiKey = \"[redacted]\";", 1)
    );
    let (_, n) = secrets::redact_file_counted(
        "src/key.pem.rs",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----",
    );
    assert_eq!(n, 1);
}

#[test]
fn secrets_preserve_line_numbers() {
    let text = "a\n-----BEGIN PRIVATE KEY-----\nAAAA\nBBBB\n-----END PRIVATE KEY-----\nz";
    let out = secrets::redact_secrets(text);
    assert_eq!(out.matches('\n').count(), text.matches('\n').count());
    assert!(!out.contains("AAAA"));
    assert!(out.ends_with("\nz"));
}

// ---------------------------------------------------------------------------
// Arquivos sensíveis e .gitignore
// ---------------------------------------------------------------------------

#[test]
fn sensitive_agent_config_and_personal_notes_fixture() {
    let fx = fixture("ctx-sensitive-and-gitignore");
    for p in strs(&fx["sensitivePaths"]) {
        assert!(files::is_sensitive(&p), "{p} deveria ser sensível");
    }
    for p in strs(&fx["nonSensitivePaths"]) {
        assert!(!files::is_sensitive(&p), "{p} não deveria ser sensível");
    }
    for p in strs(&fx["agentConfigPaths"]) {
        assert!(
            files::is_agent_config(&p),
            "{p} deveria ser config de agente"
        );
    }
    for p in strs(&fx["personalNotesPaths"]) {
        assert!(files::is_personal_notes(&p), "{p} deveria ser nota pessoal");
    }
    assert!(files::is_binary_path("assets/logo.PNG"));
    assert!(!files::is_binary_path("src/main.rs"));
}

/// Resolve como o git: `.gitignore` mais profundo vence; nada dentro de pasta
/// ignorada pode ser reincluído.
fn layered_ignored(
    layers: &[(String, ignore::gitignore::Gitignore)],
    path: &str,
    is_dir: bool,
) -> bool {
    let comps: Vec<&str> = path.split('/').collect();
    // Pasta-pai ignorada em qualquer camada: nada dentro dela volta com `!`.
    for i in 1..comps.len() {
        let parent = comps[..i].join("/");
        for (base, g) in layers {
            let under =
                base.is_empty() || (parent.starts_with(base.as_str()) && parent.len() > base.len());
            if under && g.matched(&parent, true).is_ignore() {
                return true;
            }
        }
    }
    for (base, g) in layers {
        if !base.is_empty() && !path.starts_with(base.as_str()) {
            continue;
        }
        let m = g.matched(path, is_dir);
        if m.is_ignore() {
            return true;
        }
        if m.is_whitelist() {
            return false;
        }
    }
    false
}

#[test]
fn gitignore_fixture_semantics() {
    use ignore::gitignore::GitignoreBuilder;
    let fx = fixture("ctx-sensitive-and-gitignore");
    let g = &fx["gitignoreTest"];
    let mut root = GitignoreBuilder::new(".");
    for line in g["rootIgnore"].as_str().unwrap().lines() {
        root.add_line(None, line).unwrap();
    }
    let base = g["nested"]["base"]
        .as_str()
        .unwrap()
        .trim_end_matches('/')
        .to_string();
    let mut nested = GitignoreBuilder::new(&base);
    for line in g["nested"]["content"].as_str().unwrap().lines() {
        nested.add_line(None, line).unwrap();
    }
    let layers = vec![
        (base, nested.build().unwrap()),
        (String::new(), root.build().unwrap()),
    ];
    for a in g["assertions"].as_array().unwrap() {
        let path = a["path"].as_str().unwrap();
        let folder = a["folder"].as_bool().unwrap();
        assert_eq!(
            layered_ignored(&layers, path, folder),
            a["ignored"].as_bool().unwrap(),
            "{path} (folder={folder})"
        );
    }
}

#[test]
fn walk_honours_nested_gitignore_and_skip_lists() {
    let d = TempDir::new("walk");
    d.write(
        ".gitignore",
        "*.log\n!keep.log\nexports/\n/TODO\nprivate/\n!private/open.txt\n",
    );
    d.write("debug.log", "x");
    d.write("keep.log", "x");
    d.write("exports/billing.ts", "x");
    d.write("TODO", "x");
    d.write("docs/TODO", "x");
    d.write("private/open.txt", "x");
    d.write(
        "packages/app/.gitignore",
        "*.tmp\n/local.json\n!debug.log\n",
    );
    d.write("packages/app/debug.log", "x");
    d.write("packages/app/local.json", "x");
    d.write("packages/app/src/local.json", "x");
    d.write("packages/app/a.tmp", "x");
    d.write("node_modules/dep/index.js", "x");
    d.write(".hidden/secret.txt", "x");
    d.write(".claude/worktrees/w1/file.md", "x");
    d.write(".claude/skills/a/SKILL.md", "x");
    let listed = files::walk_files(
        &d.0,
        files::MAX_WALK_FILES,
        files::MAX_WALK_DEPTH,
        &CancellationToken::new(),
    )
    .unwrap();
    let has = |p: &str| listed.iter().any(|f| f == p);
    assert!(!has("debug.log") && has("keep.log") && !has("exports/billing.ts"));
    assert!(!has("TODO") && has("docs/TODO"));
    assert!(
        !has("private/open.txt"),
        "nada dentro de pasta ignorada volta com `!`"
    );
    assert!(
        has("packages/app/debug.log"),
        "o !debug.log do filho vence: {listed:?}"
    );
    assert!(!has("packages/app/local.json") && has("packages/app/src/local.json"));
    assert!(!has("packages/app/a.tmp"));
    assert!(
        !listed
            .iter()
            .any(|f| f.starts_with("node_modules/") || f.starts_with(".hidden/"))
    );
    assert!(
        !listed.iter().any(|f| f.contains("worktrees")),
        "{listed:?}"
    );
    assert!(has(".claude/skills/a/SKILL.md"));
}

#[test]
fn exclude_patterns_keep_agent_dirs_even_for_output_folders() {
    let ex = files::Excludes::compile(&DEFAULT_EXCLUDES.lines().collect::<Vec<_>>());
    assert!(ex.is_excluded("dist/app.js") && ex.is_excluded("packages/a/build/x.js"));
    assert!(
        ex.is_excluded("Cargo.lock")
            && ex.is_excluded("web/app.min.js")
            && ex.is_excluded("a/b.map")
    );
    assert!(!ex.is_excluded(".claude/skills/build/SKILL.md"));
    assert!(!ex.is_excluded("src/main.rs"));
}

#[test]
fn read_text_is_confined_and_refuses_sensitive_targets() {
    let d = TempDir::new("read");
    d.write("ok.txt", "hello");
    d.write(".env", "A=1");
    d.write("bin.dat", "x");
    d.write("nul.txt", "a\0b");
    d.write("CLAUDE.local.md", "private");
    let (r, c) = (d.0.as_path(), 1000);
    assert_eq!(files::read_text(r, "ok.txt", c).as_deref(), Some("hello"));
    assert!(files::read_text(r, ".env", c).is_none());
    assert!(files::read_text(r, "bin.dat", c).is_none());
    assert!(files::read_text(r, "nul.txt", c).is_none());
    assert!(files::read_text(r, "CLAUDE.local.md", c).is_none());
    assert!(files::read_text(r, "../x", c).is_none());
    assert_eq!(files::read_text(r, "ok.txt", 2).as_deref(), Some("he"));
    // Link README -> .env (quando o sistema permite criar symlinks).
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(d.0.join(".env"), d.0.join("README.md")).unwrap();
        assert!(files::read_text(r, "README.md", c).is_none());
    }
}

#[test]
fn tree_summary_and_snippet_follow_the_spec() {
    let mut list: Vec<String> = (0..8).map(|i| format!("src/panel/p{i}.ts")).collect();
    list.extend((0..7).map(|i| format!("src/context/c{i}.ts")));
    list.push("src/worker.ts".into());
    list.extend((0..9).map(|i| format!("scripts/s{i}.mjs")));
    list.push("README.md".into());
    list.push("AGENTS.md".into());
    let tree = files::tree_summary(&list, 70);
    assert_eq!(
        tree,
        "scripts/ (9)\nsrc/\n  src/context/ (7)\n  src/panel/ (8)\nsrc/worker.ts\nAGENTS.md\nREADME.md"
    );
    let many: Vec<String> = (0..100).map(|i| format!("f{i:03}.txt")).collect();
    let t = files::tree_summary(&many, 70);
    assert!(t.ends_with("\n…(30 more)"), "{}", &t[t.len() - 20..]);

    let text: String = (1..=100).map(|i| format!("line {i}\n")).collect();
    let s = files::snippet(&text, &[], 10_000);
    assert_eq!(s.lines().count(), 40);
    assert!(s.starts_with("1: line 1"));
    let s = files::snippet(&text, &[10, 50], 10_000);
    // Cada acerto (1-based) mantém 4 linhas acima, a própria linha e 2 abaixo.
    assert_eq!(
        s,
        "6: line 6\n7: line 7\n8: line 8\n9: line 9\n10: line 10\n11: line 11\n12: line 12\n…\n46: line 46\n47: line 47\n48: line 48\n49: line 49\n50: line 50\n51: line 51\n52: line 52"
    );
    let s = files::snippet(&text, &[], 30);
    assert!(s.ends_with('…'));
}

// ---------------------------------------------------------------------------
// Coleta ponta a ponta
// ---------------------------------------------------------------------------

#[test]
fn off_gathers_nothing() {
    let d = sample_project();
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "validateSession", Level::Off),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(
        b.items.is_empty() && b.notes.is_empty() && b.root.is_none() && b.capabilities.is_empty()
    );
    assert!(b.invoked_capability.is_none());
    assert_eq!(b.to_xml(), "");
}

#[test]
fn basic_only_has_workspace_and_agent() {
    let d = sample_project();
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "fix validateSession", Level::Basic),
            &CancellationToken::new(),
        )
        .unwrap();
    let kinds: Vec<&str> = b.items.iter().map(|i| i.kind.as_str()).collect();
    assert_eq!(kinds, vec!["workspace", "agent"]);
    assert!(b.items.iter().map(|i| i.tokens).sum::<usize>() <= Level::Basic.budget());
}

#[test]
fn standard_adds_rules_stack_tree_and_catalog_without_files() {
    let d = sample_project();
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "fix validateSession", Level::Standard),
            &CancellationToken::new(),
        )
        .unwrap();
    let ids: Vec<&str> = b.items.iter().map(|i| i.id.as_str()).collect();
    for want in [
        "workspace",
        "agent",
        "rules:AGENTS.md",
        "stack",
        "tree",
        "skills",
        "readme",
    ] {
        assert!(ids.contains(&want), "falta {want} em {ids:?}");
    }
    assert!(
        !ids.iter()
            .any(|i| i.starts_with("file:") || i.starts_with("git:")),
        "{ids:?}"
    );
    let stack = b.items.iter().find(|i| i.id == "stack").unwrap();
    assert!(
        stack.content.contains("Node.js project demo"),
        "{}",
        stack.content
    );
    assert!(
        stack.content.contains("MCP servers configured: github"),
        "{}",
        stack.content
    );
    let tree = b.items.iter().find(|i| i.id == "tree").unwrap();
    assert!(tree.content.contains("src/"), "{}", tree.content);
    assert!(
        !tree.content.contains("dist") && !tree.content.contains(".env"),
        "{}",
        tree.content
    );
    assert!(!tree.content.contains("debug.log") && !tree.content.contains("CLAUDE.local.md"));
    assert!(
        b.capabilities
            .iter()
            .any(|c| c.trigger == "/tdd" && c.description.contains("Test-driven"))
    );
    assert!(b.items.iter().map(|i| i.tokens).sum::<usize>() <= Level::Standard.budget());
}

#[test]
fn deep_selects_relevant_files_and_never_leaks_secrets() {
    let d = sample_project();
    let prompt = "fix validateSession in `src/auth/session.ts` when the token is empty";
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, prompt, Level::Deep),
            &CancellationToken::new(),
        )
        .unwrap();
    let file = b
        .items
        .iter()
        .find(|i| i.id == "file:src/auth/session.ts")
        .unwrap_or_else(|| {
            let ids: Vec<&str> = b.items.iter().map(|i| i.id.as_str()).collect();
            panic!("session.ts deveria ser selecionado: {ids:?}");
        });
    assert_eq!(file.kind, "file");
    assert!(file.content.contains("validateSession"));
    assert!(file.content.contains("[redacted]"), "{}", file.content);
    assert!(b.secrets_masked >= 1);
    let xml = b.to_xml();
    for leak in [
        "a1b2c3d4e5f6g7h8i9j0",
        "sk-proj-abcdef",
        "supersecret123",
        "private notes",
        "sk-zzzz",
    ] {
        assert!(!xml.contains(leak), "vazou {leak}");
    }
    assert!(
        !b.items
            .iter()
            .any(|i| i.label.contains(".env") || i.label.contains("dist/"))
    );
    assert!(
        !b.items
            .iter()
            .any(|i| i.id == "file:debug.log" || i.id == "file:dist/bundle.js")
    );
    assert!(b.items.iter().map(|i| i.tokens).sum::<usize>() <= Level::Deep.budget());
    let n_files = b.items.iter().filter(|i| i.id.starts_with("file:")).count();
    assert!(n_files <= Level::Deep.relevant_files());
}

#[test]
fn invoked_capability_is_expanded_with_progressive_disclosure() {
    let d = sample_project();
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "/tdd fix the login", Level::Standard),
            &CancellationToken::new(),
        )
        .unwrap();
    let item = b
        .items
        .iter()
        .find(|i| i.kind == "skill")
        .expect("skill invocada");
    assert_eq!(item.note.as_deref(), Some("active command/skill"));
    assert!(item.content.contains("Write the failing test first."));
    assert_eq!(
        b.invoked_capability.as_deref(),
        Some(".claude/skills/tdd/SKILL.md")
    );
    let other = ContextEngine::new()
        .gather(
            &request(&d.0, "fix the login", Level::Standard),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(other.items.iter().all(|i| i.kind != "skill") && other.invoked_capability.is_none());
}

#[test]
fn c2_gather_and_assemble_agree_on_unique_alias_and_report_collision() {
    let d = TempDir::new("c2-alias");
    d.write(
        ".claude/commands/frontend/polish.md",
        "---\ndescription: Polish frontend\n---\nPolish the frontend layout carefully.",
    );
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "/frontend-polish header", Level::Standard),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(
        b.invoked_capability.as_deref(),
        Some(".claude/commands/frontend/polish.md")
    );
    assert!(b.invoked_collision.is_none());
    let skill_item = b.items.iter().find(|i| i.kind == "skill").expect("body");
    assert!(skill_item.content.contains("Polish the frontend layout"));

    // Add competing alias -> gather must NOT silently choose one.
    d.write(
        ".claude/commands/frontend_polish.md",
        "---\ndescription: Competing polish\n---\nCompeting body.",
    );
    let b_col = ContextEngine::new()
        .gather(
            &request(&d.0, "/frontend-polish header", Level::Standard),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(b_col.invoked_capability.is_none());
    assert!(
        b_col
            .notes
            .contains(&"note.capability_collision".to_string())
    );
    let col = b_col.invoked_collision.expect("invoked_collision");
    assert_eq!(col.trigger, "/frontend-polish");
    assert_eq!(col.paths.len(), 2);
}

#[test]
fn no_project_mode_gathers_only_workspace_and_agent() {
    let mut req = Request::new("explain closures in rust", Level::Max);
    req.agent = Some("codex".into());
    let b = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();
    assert!(b.root.is_none());
    assert!(b.notes.contains(&"note.no_project".to_string()));
    let ids: Vec<&str> = b.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, vec!["workspace", "agent"]);
    assert!(b.items.iter().map(|i| i.chars).sum::<usize>() <= Level::Max.budget());
}

#[test]
fn project_files_off_downgrades_to_basic_with_a_note() {
    let d = sample_project();
    let mut req = request(&d.0, "fix validateSession", Level::Deep);
    req.options.allow_project_files = false;
    let b = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();
    assert_eq!(b.level, Some(Level::Basic));
    assert!(b.notes.contains(&"note.project_files_off".to_string()));
    assert!(
        b.items
            .iter()
            .all(|i| i.kind == "workspace" || i.kind == "agent")
    );
}

#[test]
fn max_level_gathers_desktop_context_with_expanded_limits() {
    let d = TempDir::new("max_desktop_limits");
    let block = (0..8)
        .map(|l| {
            format!(
                "    let line_{l:02} = \"desktop context payload line with extra padding to exceed deep snippet limit\";\n"
            )
        })
        .collect::<String>();
    for i in 0..12 {
        d.write(
            &format!("src/mod_{i:02}.rs"),
            &format!(
                "pub fn fn_{i}() {{\n\
                 {block}    let _ = \"validate_max_target\";\n\
                 {block}    let _ = \"validate_max_target\";\n\
                 {block}    let _ = \"validate_max_target\";\n\
                 {block}}}\n"
            ),
        );
    }
    for i in 0..30 {
        d.write(
            &format!("src/other_{i:02}.rs"),
            &format!("pub fn other_{i}() {{\n    let _ = \"unrelated_worker\";\n}}\n"),
        );
    }

    let engine = ContextEngine::new();
    let req = request(&d.0, "fix validate_max_target across modules", Level::Max);
    let b = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert_eq!(b.level, Some(Level::Max));
    let files: Vec<&Item> = b.items.iter().filter(|i| i.kind == "file").collect();
    assert!(
        files.len() > Level::Deep.relevant_files() && files.len() <= Level::Max.relevant_files(),
        "expected between 7 and 10 relevant files at Level::Max, got {}",
        files.len()
    );
    assert!(
        files.iter().any(|f| f.chars > Level::Deep.snippet_chars()),
        "Level::Max snippets should exceed Level::Deep's 1400-char limit"
    );
    assert!(b.items.iter().map(|i| i.tokens).sum::<usize>() <= Level::Max.budget());
}

#[test]
fn xml_output_of_a_real_gather_is_wellformed() {
    let d = sample_project();
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "fix validateSession", Level::Deep),
            &CancellationToken::new(),
        )
        .unwrap();
    let xml = b.to_xml();
    assert!(xml.starts_with("<project_context>\n<item kind=\"workspace\" label=\"Workspace\">"));
    assert!(xml.ends_with("</item>\n</project_context>"));
    assert_eq!(
        xml.matches("<item ").count(),
        xml.matches("</item>").count()
    );
}

#[test]
fn engine_never_writes_inside_the_target_repo() {
    fn snapshot(root: &Path) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for e in fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let meta = e.metadata().unwrap();
                    out.push((p.display().to_string(), meta.len()));
                }
            }
        }
        out.sort();
        out
    }
    let d = sample_project();
    let before = snapshot(&d.0);
    ContextEngine::new()
        .gather(
            &request(&d.0, "fix validateSession", Level::Max),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(before, snapshot(&d.0));
}

#[test]
fn static_parts_are_cached_between_gathers() {
    let d = sample_project();
    let engine = ContextEngine::new();
    let req = request(&d.0, "x", Level::Standard);
    let a = engine.gather(&req, &CancellationToken::new()).unwrap();
    d.write("AGENTS.md", "# changed\n");
    let b = engine.gather(&req, &CancellationToken::new()).unwrap();
    let rules = |blk: &ContextBlock| {
        blk.items
            .iter()
            .find(|i| i.id == "rules:AGENTS.md")
            .unwrap()
            .content
            .clone()
    };
    assert_eq!(
        rules(&a),
        rules(&b),
        "dentro do TTL o resultado vem do cache"
    );
    engine.clear_cache();
    let c = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(rules(&c).contains("changed"));
}

#[test]
fn prune_expired_keeps_fresh_and_prune_older_than_evicts_stale() {
    let d = sample_project();
    let engine = ContextEngine::new();
    let req = request(&d.0, "fix validateSession in session.ts", Level::Deep);

    let _ = engine.gather(&req, &CancellationToken::new()).unwrap();

    // Fresh entries survive prune_expired (within STATIC_KEEP).
    assert_eq!(engine.prune_expired(), 0);
    assert_eq!(engine.cache.lock().unwrap().len(), 1);
    assert_eq!(engine.trigrams.lock().unwrap().len(), 1);
    assert_eq!(engine.contents.lock().unwrap().len(), 1);
    assert_eq!(engine.readers.lock().unwrap().len(), 1);

    // Pruning with zero max_age evicts entries from all four context caches.
    let removed = engine.prune_older_than(Duration::ZERO);
    assert_eq!(removed, 4);
    assert!(engine.cache.lock().unwrap().is_empty());
    assert!(engine.trigrams.lock().unwrap().is_empty());
    assert!(engine.contents.lock().unwrap().is_empty());
    assert!(engine.readers.lock().unwrap().is_empty());
}

// ---------------------------------------------------------------------------
// Cancelamento e async
// ---------------------------------------------------------------------------

#[test]
fn cancellation_is_respected_everywhere() {
    let d = sample_project();
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let clone = cancelled.clone();
    assert!(clone.is_cancelled(), "clones compartilham o estado");

    for level in [Level::Basic, Level::Standard, Level::Deep, Level::Max] {
        let r = ContextEngine::new().gather(&request(&d.0, "validateSession", level), &cancelled);
        assert_eq!(r.unwrap_err(), Cancelled, "{level:?}");
    }
    assert!(files::walk_files(&d.0, 8000, 6, &cancelled).is_err());
    assert!(files::walk_agent_dirs(&d.0, &cancelled).is_err());
    assert!(git::is_git_repo(&d.0, &cancelled).is_err());
    assert!(git::git_files(&d.0, &cancelled).is_err());
    assert!(git::git_log(&d.0, &cancelled).is_err());
    assert!(
        ecosystem::discover_capabilities_with_mask(
            &d.0,
            &[".claude/skills/tdd/SKILL.md".into()],
            false,
            true,
            &cancelled
        )
        .is_err()
    );
}

#[test]
fn cancelling_midway_from_another_thread_stops_the_gather() {
    let d = TempDir::new("midway");
    for i in 0..3000 {
        d.write(
            &format!("src/m{}/f{i}.ts", i % 50),
            &format!("export const v{i} = {i};\n"),
        );
    }
    let token = CancellationToken::new();
    let t = token.clone();
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(5));
        t.cancel();
    });
    let started = Instant::now();
    let r = ContextEngine::new().gather(
        &request(&d.0, "refactor v1 v2 v3 constants", Level::Deep),
        &token,
    );
    handle.join().unwrap();
    // Ou terminou antes do cancelamento (máquina rápida) ou foi interrompido; nunca trava.
    assert!(r.is_ok() || r.unwrap_err() == Cancelled);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn gather_async_resolves_without_a_runtime() {
    let d = sample_project();
    let engine = Arc::new(ContextEngine::new());
    let fut = engine.gather_async(
        request(&d.0, "fix validateSession", Level::Deep),
        CancellationToken::new(),
    );
    let block = block_on(fut).unwrap();
    assert!(
        block
            .items
            .iter()
            .any(|i| i.id == "file:src/auth/session.ts")
    );

    let token = CancellationToken::new();
    token.cancel();
    let fut = engine.gather_async(request(&d.0, "x", Level::Deep), token);
    assert_eq!(block_on(fut).unwrap_err(), Cancelled);
}

// ---------------------------------------------------------------------------
// Git
// ---------------------------------------------------------------------------

#[test]
fn git_status_log_and_diff_are_collected_and_masked() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "feature/login"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);
    // Mudança rastreada com segredo + sensível que nunca pode aparecer.
    d.write(
        "src/auth/session.ts",
        &format!("{SESSION_TS}\nconst backup = \"zz9Yx8Wv7Ut6Sr5Qp4On\"; // apiKey fallback\nconst key = '{FAKE_OPENAI}';\n"),
    );
    d.write(".env", "OPENAI_API_KEY=changed-secret-value-123\n");
    d.write("src/new_file.ts", "export const fresh = 1;\n");

    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "fix validateSession", Level::Deep),
            &CancellationToken::new(),
        )
        .unwrap();
    let get = |id: &str| {
        b.items
            .iter()
            .find(|i| i.id == id)
            .map(|i| i.content.clone())
    };
    let status = get("git:status").expect("git:status");
    assert!(status.starts_with("## feature/login"), "{status}");
    assert!(status.contains("src/auth/session.ts") && status.contains("src/new_file.ts"));
    assert!(!status.contains(".env") && !status.contains("CLAUDE.local.md"));
    assert!(get("git:log").expect("git:log").contains("initial"));
    let diff = get("git:diff").expect("git:diff");
    assert!(diff.contains("session.ts"));
    assert!(
        !diff.contains("sk-proj-abcdef") && !diff.contains("changed-secret-value"),
        "{diff}"
    );
    assert!(
        b.items
            .iter()
            .any(|i| i.id == "workspace" && i.content.contains("branch feature/login"))
    );
    // Arquivo alterado ganha o boost de `changed` e entra nos relevantes.
    assert!(
        b.items
            .iter()
            .any(|i| i.id == "file:src/new_file.ts" || i.id == "file:src/auth/session.ts")
    );
    // git ls-files respeita o .gitignore.
    assert!(!b.items.iter().any(|i| i.id == "file:debug.log"));
}

#[test]
fn git_diff_short_circuits_clean_and_refused_repos_and_preserves_item_order() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "feature/perf"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);

    let excludes = files::Excludes::compile(&DEFAULT_EXCLUDES.lines().collect::<Vec<_>>());
    let cancel = CancellationToken::new();

    // 1. Repositório limpo: has_tracked_changes == false e git_diff_with_mask retorna Ok(None).
    let status = git::git_status(&d.0, &excludes, &cancel)
        .unwrap()
        .expect("git_status");
    assert!(!status.has_tracked_changes);
    assert!(
        git::git_diff_with_mask(&d.0, 7_000, &excludes, true, &cancel)
            .unwrap()
            .is_none()
    );

    let clean_block = ContextEngine::new()
        .gather(&request(&d.0, "fix validateSession", Level::Deep), &cancel)
        .unwrap();
    let clean_git_ids: Vec<&str> = clean_block
        .items
        .iter()
        .filter(|i| i.kind == "git")
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(clean_git_ids, vec!["git:status", "git:log"]);

    // 2. Apenas arquivo não rastreado: continua sem alterações rastreadas.
    d.write("src/untracked.ts", "export const u = 1;\n");
    let untracked_status = git::git_status(&d.0, &excludes, &cancel)
        .unwrap()
        .expect("git_status");
    assert!(!untracked_status.has_tracked_changes);
    assert!(
        git::git_diff_with_mask(&d.0, 7_000, &excludes, true, &cancel)
            .unwrap()
            .is_none()
    );

    // 3. Apenas arquivo sensível rastreado modificado: has_tracked_changes == true
    //    (definido antes dos filtros), mas git_diff_with_mask recusa tudo e retorna Ok(None).
    d.write(".env", "OPENAI_API_KEY=only-sensitive-change-123\n");
    let sensitive_status = git::git_status(&d.0, &excludes, &cancel)
        .unwrap()
        .expect("git_status");
    assert!(sensitive_status.has_tracked_changes);
    assert!(
        git::git_diff_with_mask(&d.0, 7_000, &excludes, true, &cancel)
            .unwrap()
            .is_none()
    );

    // 4. Alteração rastreada não sensível com segredo: emite git:status, git:log e git:diff na ordem exata.
    d.write(
        "src/auth/session.ts",
        &format!("{SESSION_TS}\nconst leaked = '{FAKE_OPENAI}';\n"),
    );
    let dirty_block = ContextEngine::new()
        .gather(&request(&d.0, "fix validateSession", Level::Deep), &cancel)
        .unwrap();
    let dirty_git_ids: Vec<&str> = dirty_block
        .items
        .iter()
        .filter(|i| i.kind == "git")
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(dirty_git_ids, vec!["git:status", "git:log", "git:diff"]);
    let diff = dirty_block
        .items
        .iter()
        .find(|i| i.id == "git:diff")
        .unwrap();
    assert!(diff.content.contains("session.ts"));
    assert!(diff.content.contains("[redacted]"));
    assert!(!diff.content.contains("sk-proj-abcdef"));
    assert!(!diff.content.contains("only-sensitive-change-123"));
}

#[test]
fn current_branch_matches_git_for_nested_worktree_and_detached_head() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "feature/head-parity"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert_eq!(
        git::current_branch(&d.0, &cancelled).unwrap_err(),
        Cancelled
    );

    let cancel = CancellationToken::new();
    assert_eq!(
        git::current_branch(&d.0, &cancel).unwrap().as_deref(),
        Some("feature/head-parity")
    );
    assert_eq!(
        git::current_branch(&d.0.join("src/auth"), &cancel)
            .unwrap()
            .as_deref(),
        Some("feature/head-parity")
    );

    // Linked worktree
    let wt = TempDir::new("worktree");
    let wt_path = wt.0.join("linked");
    git(
        &d.0,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "wt/branch",
            wt_path.to_str().unwrap(),
        ],
    );
    assert_eq!(
        git::current_branch(&wt_path, &cancel).unwrap().as_deref(),
        Some("wt/branch")
    );
    assert_eq!(
        git::current_branch(&wt_path.join("src"), &cancel)
            .unwrap()
            .as_deref(),
        Some("wt/branch")
    );

    // Detached HEAD
    git(&wt_path, &["checkout", "-q", "--detach"]);
    assert_eq!(git::current_branch(&wt_path, &cancel).unwrap(), None);
}

// ---------------------------------------------------------------------------
// Desempenho (CP1): Deep em ~500 arquivos < 500 ms
// ---------------------------------------------------------------------------

#[test]
fn deep_level_on_500_files_takes_under_500ms() {
    let d = TempDir::new("perf");
    d.write("AGENTS.md", "# Rules\nBe nice.\n");
    d.write("README.md", "# Perf\n\n## Usage\nrun\n");
    d.write(
        "package.json",
        r#"{"name":"perf","scripts":{"test":"vitest"}}"#,
    );
    for i in 0..500 {
        let body: String = (0..40)
            .map(|l| {
                format!("export const value_{i}_{l} = compute({i}, {l}); // session handling {l}\n")
            })
            .collect();
        d.write(&format!("src/mod{}/file{i}.ts", i % 25), &body);
    }
    d.write("src/auth/session.ts", SESSION_TS);
    let req = request(
        &d.0,
        "fix validateSession in `src/auth/session.ts` when token is empty",
        Level::Deep,
    );
    let engine = ContextEngine::new();
    let started = Instant::now();
    let block = engine.gather(&req, &CancellationToken::new()).unwrap();
    let elapsed = started.elapsed();
    eprintln!("PERF deep/500 arquivos: {} ms", elapsed.as_millis());
    assert!(
        block
            .items
            .iter()
            .any(|i| i.id == "file:src/auth/session.ts")
    );
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(2_500)
    } else {
        Duration::from_millis(500)
    };
    assert!(
        elapsed < budget,
        "Deep levou {elapsed:?} (limite {budget:?})"
    );
}

#[test]
fn sensitive_name_matcher_edge_cases() {
    for p in [
        "a/.env.production",
        "x/prod.env",
        "k/server.KEY",
        "terraform.tfstate.backup",
        "tf/a.tfstate",
        "my-secrets.txt",
        "secret",
        "credentials",
        "aws_credentials",
        "src/credentials.json",
        "id_ed25519.pub",
        "Password-list.TXT",
        "src/passwordless.txt", /* `password*.txt` da spec */
        "gcp-service-account-prod.json",
        "a/b/.pgpass",
    ] {
        assert!(files::is_sensitive(p), "{p} deveria ser sensível");
    }
    for p in [
        "src/secretary.ts",
        "docs/notsecret.md",
        "src/credentialed.rs",
        "src/environment.ts",
        "keys.md",
        "password.rs",
        "src/service-account.ts",
        "src/monkey.ts",
    ] {
        assert!(!files::is_sensitive(p), "{p} não deveria ser sensível");
    }
    // Pastas sensíveis valem só como pasta-pai, e sem diferenciar maiúsculas.
    assert!(
        files::is_sensitive("deploy/Secrets/prod.yaml")
            && files::is_sensitive("home/.SSH/known_hosts")
    );

    assert!(files::is_agent_config("mcp-servers.json") && files::is_agent_config("a/.mcp.json"));
    assert!(
        files::is_agent_config(".CLAUDE/settings.json")
            && files::is_agent_config("x/.cursor/config.toml")
    );
    assert!(!files::is_agent_config("src/mcp.ts") && !files::is_agent_config("settings.json"));
}

#[test]
fn exclude_rules_cover_globs_anchors_and_folders() {
    let ex = files::Excludes::compile(&[
        "# c",
        "",
        "/rootonly.txt",
        "docs/**/*.tmp",
        "gen/",
        "*.snap",
        "a?.txt",
    ]);
    assert!(ex.is_excluded("rootonly.txt") && !ex.is_excluded("sub/rootonly.txt"));
    assert!(ex.is_excluded("docs/a/b/x.tmp") && !ex.is_excluded("other/x.tmp"));
    assert!(
        ex.is_excluded("gen/a.rs")
            && ex.is_excluded("pkg/gen/a.rs")
            && !ex.is_excluded("generator.rs")
    );
    assert!(
        ex.is_excluded("t/__X__.SNAP") && ex.is_excluded("ab.txt") && !ex.is_excluded("abc.txt")
    );
}

#[test]
fn trimmed_markers_fit_inside_budget() {
    for kind in ["tree", "file"] {
        let items = fit_budget(
            vec![Item::new(
                "example",
                kind,
                "label",
                words_of_tokens("ação", 260),
            )],
            200,
        );
        assert!(items[0].tokens <= 200);
        assert_eq!(items[0].note.as_deref(), Some("trimmed"));
        assert!(items[0].content.ends_with("\n…(trimmed to fit)"));
    }
}

#[test]
fn git_diff_clean_and_excluded_return_none_and_truncated_diff_counts_secrets_once() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);

    let excludes = Excludes::compile(&DEFAULT_EXCLUDES.lines().collect::<Vec<_>>());
    let cancel = CancellationToken::new();

    // Clean tree -> Ok(None) directly after --name-status.
    assert!(
        git::git_diff_with_mask(&d.0, 5000, &excludes, true, &cancel)
            .unwrap()
            .is_none()
    );

    // Only sensitive/excluded changes -> Ok(None) directly after --name-status.
    d.write(".env", "OPENAI_API_KEY=changed-secret-value-123\n");
    d.write("dist/bundle.js", "var validateSession = 2;\n");
    assert!(
        git::git_diff_with_mask(&d.0, 5000, &excludes, true, &cancel)
            .unwrap()
            .is_none()
    );

    // Large diff with 1 secret -> truncated cleanly and masked count is 1 (not double-counted).
    let mut big = String::from("const key = '");
    big.push_str(FAKE_OPENAI);
    big.push_str("';\n");
    for i in 0..80 {
        big.push_str(&format!("export const line_{i} = {i}; // padding text\n"));
    }
    d.write("src/ui/button.tsx", &big);
    let diff = git::git_diff_with_mask(&d.0, 400, &excludes, true, &cancel)
        .unwrap()
        .expect("diff expected");
    assert_eq!(diff.masked, 1, "secret must be counted once: {}", diff.text);
    assert!(!diff.text.contains("sk-proj-abcdef"));
    assert!(diff.text.ends_with("\n…(diff truncated)"));
}

#[test]
fn relevant_files_matches_mixed_case_and_unicode_without_lowercasing_files() {
    let d = TempDir::new("relevance-case");
    d.write(
        "src/alpha.ts",
        "export function ParseToken() {\n  return 'OK';\n}\n",
    );
    d.write(
        "src/beta.ts",
        "export function otherHelper() {\n  return 'NO';\n}\n",
    );
    let b = ContextEngine::new()
        .gather(
            &request(&d.0, "fix parsetoken behavior", Level::Deep),
            &CancellationToken::new(),
        )
        .unwrap();
    let file = b
        .items
        .iter()
        .find(|i| i.id == "file:src/alpha.ts")
        .expect("alpha.ts should match case-insensitively");
    assert!(file.content.contains("ParseToken"));
}

// ---------------------------------------------------------------------------
// Regressões de redação linear-time, typed placeholders e stress (191 KB / 478 KB)
// ---------------------------------------------------------------------------

#[test]
fn rewritten_regex_edge_cases_match_and_respect_boundaries() {
    // 1. Google AIza: 35 chars after AIza, must NOT match if 36+ contiguous key chars
    let valid_aiza = format!("key=AIza{}!", "A".repeat(35));
    let (red, n) = secrets::redact_secrets_counted(&valid_aiza);
    assert_eq!(n, 1);
    assert!(red.contains("[redacted]"));
    let too_long_aiza = format!("key=AIza{}X", "A".repeat(35));
    let (_, n_long) = secrets::redact_secrets_counted(&too_long_aiza);
    assert_eq!(n_long, 0, "AIza followed by extra key char must not match");

    // 2. Telegram bot token: 8-10 digits : AA + 33 chars, must NOT match if trailing key char
    let valid_tg = format!("bot=123456789:AA{} ", "B".repeat(33));
    let (red_tg, n_tg) = secrets::redact_secrets_counted(&valid_tg);
    assert_eq!(n_tg, 1);
    assert!(red_tg.contains("[redacted]"));
    let too_long_tg = format!("bot=123456789:AA{}Z", "B".repeat(33));
    let (_, n_tg_long) = secrets::redact_secrets_counted(&too_long_tg);
    assert_eq!(
        n_tg_long, 0,
        "Telegram token followed by extra key char must not match"
    );

    // 3. URL_PASSWORD boundaries
    let url = "postgres://admin:supersecretpass@db.internal:5432/app";
    let (red_url, n_url) = secrets::redact_secrets_counted(url);
    assert_eq!(n_url, 1);
    assert!(!red_url.contains("supersecretpass"));
    assert!(red_url.contains("postgres://admin:[redacted]@db.internal:5432/app"));
    // Already redacted URL must not double-count
    let (_, n_url_again) = secrets::redact_secrets_counted(&red_url);
    assert_eq!(n_url_again, 0);

    // 4. SECRET_FLAG with '-' prefixed flags
    let flag_cmd = "cli --api-key=mySuperSecretToken123 --verbose";
    let (red_flag, n_flag) = secrets::redact_secrets_counted(flag_cmd);
    assert_eq!(n_flag, 1);
    assert!(!red_flag.contains("mySuperSecretToken123"));
    assert!(red_flag.contains("--verbose"));

    // 5. SECRET_LITERAL: matching quotes redact, mismatched quotes do NOT
    let matched_lit = "const api_key = \"super_secret_value_12345\";";
    let report_lit = secrets::redact_code_with_entries(matched_lit);
    assert_eq!(report_lit.count, 1);
    assert!(!report_lit.text.contains("super_secret_value_12345"));

    let mismatched_lit = "const api_key = \"super_secret_value_12345';";
    let report_mis = secrets::redact_code_with_entries(mismatched_lit);
    assert_eq!(
        report_mis.count, 0,
        "mismatched quotes should not match SECRET_LITERAL"
    );
}

#[test]
fn large_inputs_191kb_and_478kb_never_panic_and_preserve_newlines() {
    let base = include_str!("mod.rs");
    for target_bytes in [191_400usize, 478_500usize] {
        let mut buf = String::with_capacity(target_bytes + base.len());
        while buf.len() < target_bytes {
            buf.push_str(base);
            buf.push('\n');
        }
        let expected_newlines = buf.bytes().filter(|&b| b == b'\n').count();
        let red_code = secrets::redact_code_with_entries(&buf).text;
        assert_eq!(
            red_code.bytes().filter(|&b| b == b'\n').count(),
            expected_newlines,
            "redact_code_with_entries must preserve exact newline count at {target_bytes} bytes"
        );
        let (red_sec, _) = secrets::redact_secrets_counted(&buf);
        assert_eq!(
            red_sec.bytes().filter(|&b| b == b'\n').count(),
            expected_newlines,
            "redact_secrets_counted must preserve exact newline count at {target_bytes} bytes"
        );
    }
}

#[test]
fn redact_secrets_detailed_emits_typed_placeholders_and_preserves_newlines() {
    let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA1234567890\nabcdefghijklmnopqrstuvwxyz\n-----END RSA PRIVATE KEY-----";
    let input = format!(
        "OPENAI_API_KEY={FAKE_OPENAI}\nghp_a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8\nauth: Bearer a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6\n{pem}\n"
    );
    let expected_lines = input.bytes().filter(|&b| b == b'\n').count();
    let report = secrets::redact_secrets_detailed(&input);
    assert_eq!(report.count, 4);
    assert!(
        report.text.contains("[REDACTED_OPENAI_API_KEY]"),
        "{}",
        report.text
    );
    assert!(
        report.text.contains("[REDACTED_GITHUB_TOKEN_1]"),
        "{}",
        report.text
    );
    assert!(
        report.text.contains("[REDACTED_BEARER_TOKEN_1]"),
        "{}",
        report.text
    );
    assert!(
        report.text.contains("[REDACTED_PRIVATE_KEY_1]"),
        "{}",
        report.text
    );
    assert!(!report.text.contains("sk-proj-abcdef"));
    assert!(!report.text.contains("MIIEpAIBAAKCAQEA"));
    assert_eq!(
        report.text.bytes().filter(|&b| b == b'\n').count(),
        expected_lines
    );
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.placeholder == "[REDACTED_OPENAI_API_KEY]" && e.count == 1)
    );
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.placeholder == "[REDACTED_GITHUB_TOKEN_1]" && e.count == 1)
    );
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.placeholder == "[REDACTED_BEARER_TOKEN_1]" && e.count == 1)
    );
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.placeholder == "[REDACTED_PRIVATE_KEY_1]" && e.count == 1)
    );
}

#[test]
fn git_safe_pathspecs_matches_shared_sensitive_rules() {
    let specs = git::safe_pathspecs();
    // No duplicates
    let unique: std::collections::HashSet<&String> = specs.iter().collect();
    assert_eq!(
        unique.len(),
        specs.len(),
        "safe_pathspecs must not contain duplicates"
    );

    // 28 filename globs (5 prefixes + 12 suffixes + 7 exact + 4 compound), 16 word globs, 2 folder globs, lockfiles & minified/maps
    for expected in [
        ":(exclude,glob,icase)**/.env*",
        ":(exclude,glob,icase)**/id_rsa*",
        ":(exclude,glob,icase)**/id_ed25519*",
        ":(exclude,glob,icase)**/id_dsa*",
        ":(exclude,glob,icase)**/id_ecdsa*",
        ":(exclude,glob,icase)**/*.env",
        ":(exclude,glob,icase)**/*.pem",
        ":(exclude,glob,icase)**/*.key",
        ":(exclude,glob,icase)**/*.p12",
        ":(exclude,glob,icase)**/*.pfx",
        ":(exclude,glob,icase)**/*.p8",
        ":(exclude,glob,icase)**/*.ppk",
        ":(exclude,glob,icase)**/*.jks",
        ":(exclude,glob,icase)**/*.keystore",
        ":(exclude,glob,icase)**/*.tfvars",
        ":(exclude,glob,icase)**/*.tfvars.json",
        ":(exclude,glob,icase)**/*.tfstate",
        ":(exclude,glob,icase)**/keystore.properties",
        ":(exclude,glob,icase)**/.npmrc",
        ":(exclude,glob,icase)**/.pypirc",
        ":(exclude,glob,icase)**/.netrc",
        ":(exclude,glob,icase)**/.pgpass",
        ":(exclude,glob,icase)**/.htpasswd",
        ":(exclude,glob,icase)**/kubeconfig",
        ":(exclude,glob,icase)**/*.tfstate.*",
        ":(exclude,glob,icase)**/*service*account*.json",
        ":(exclude,glob,icase)**/password*.txt",
        ":(exclude,glob,icase)**/password*.csv",
        // Word globs (4 words * 4 patterns = 16)
        ":(exclude,glob,icase)**/secret",
        ":(exclude,glob,icase)**/secret[._-]*",
        ":(exclude,glob,icase)**/*[._-]secret",
        ":(exclude,glob,icase)**/*[._-]secret[._-]*",
        ":(exclude,glob,icase)**/secrets",
        ":(exclude,glob,icase)**/credential",
        ":(exclude,glob,icase)**/credentials",
        // 2 folder globs
        ":(exclude,glob,icase)**/secrets/**",
        ":(exclude,glob,icase)**/.ssh/**",
        // Lockfiles & minified/maps
        ":(exclude,glob)**/*.lock",
        ":(exclude,glob)**/*-lock.json",
        ":(exclude,glob)**/*.min.*",
        ":(exclude,glob)**/*.map",
    ] {
        assert!(
            specs.iter().any(|s| s == expected),
            "missing pathspec {expected}"
        );
    }
}

#[test]
fn git_diff_short_circuits_clean_repo_and_redacts_dirty_boundary_secrets() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "init"]);

    let cancel = CancellationToken::new();
    let excludes = files::Excludes::default();
    let clean_status = git::git_status(&d.0, &excludes, &cancel)
        .unwrap()
        .expect("clean status");
    assert!(!clean_status.has_tracked_changes);
    assert!(
        git::git_diff_with_mask(&d.0, 5000, &excludes, true, &cancel)
            .unwrap()
            .is_none(),
        "clean repo must return None"
    );

    // Dirty repo with a secret right near the 5000-char boundary
    let mut big = String::new();
    for i in 0..120 {
        big.push_str(&format!(
            "export const filler_{i} = \"{}\";\n",
            "x".repeat(38)
        ));
    }
    big.push_str(&format!(
        "export const boundary_secret = \"{FAKE_OPENAI}\";\n"
    ));
    d.write("src/auth/session.ts", &big);

    let dirty_status = git::git_status(&d.0, &excludes, &cancel)
        .unwrap()
        .expect("dirty status");
    assert!(dirty_status.has_tracked_changes);
    let diff = git::git_diff_with_mask(&d.0, 5000, &excludes, true, &cancel)
        .unwrap()
        .expect("dirty diff");
    assert!(diff.text.contains("session.ts"));
    assert!(
        !diff.text.contains("sk-proj-abcdef"),
        "secret near boundary must not leak"
    );
}

#[test]
fn mask_secrets_false_skips_redaction_and_distinguishes_cache_key() {
    let d = sample_project();
    let engine = ContextEngine::new();
    let mut req = request(
        &d.0,
        "fix validateSession in `src/auth/session.ts`",
        Level::Deep,
    );

    // Default: mask_secrets = true
    let masked = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(masked.secrets_masked >= 1);
    assert!(!masked.to_xml().contains("a1b2c3d4e5f6g7h8i9j0"));

    // Toggle mask_secrets = false on the SAME engine instance
    req.options.mask_secrets = false;
    let unmasked = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert_eq!(unmasked.secrets_masked, 0);
    let file = unmasked
        .items
        .iter()
        .find(|i| i.id == "file:src/auth/session.ts")
        .unwrap();
    assert!(
        file.content.contains("a1b2c3d4e5f6g7h8i9j0"),
        "unmasked gather should preserve raw value"
    );
}

#[test]
fn trigram_index_handles_edits_deletes_symlinks_and_clear_cache() {
    let d = TempDir::new("trigram_lifecycle");
    d.write("src/alpha.rs", "pub fn alpha_unique_symbol() {}\n");
    d.write("src/beta.rs", "pub fn beta_other_symbol() {}\n");
    d.write(".env", &format!("API_KEY={FAKE_OPENAI}\n"));

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();

    // 1. Cold gather finds alpha.rs
    let b1 = engine
        .gather(
            &request(&d.0, "fix alpha_unique_symbol", Level::Deep),
            &cancel,
        )
        .unwrap();
    assert!(b1.items.iter().any(|i| i.id == "file:src/alpha.rs"));

    // 2. Edit beta.rs to contain gamma_fresh_token (sleep briefly so mtime changes on coarse FS)
    std::thread::sleep(Duration::from_millis(20));
    d.write("src/beta.rs", "pub fn gamma_fresh_token() {}\n");
    let b2 = engine
        .gather(
            &request(&d.0, "fix gamma_fresh_token", Level::Deep),
            &cancel,
        )
        .unwrap();
    assert!(b2.items.iter().any(|i| i.id == "file:src/beta.rs"));

    // 3. Delete alpha.rs and verify it is no longer returned
    let _ = fs::remove_file(d.0.join("src/alpha.rs"));
    engine.clear_cache();
    let b3 = engine
        .gather(
            &request(&d.0, "fix alpha_unique_symbol", Level::Deep),
            &cancel,
        )
        .unwrap();
    assert!(!b3.items.iter().any(|i| i.id == "file:src/alpha.rs"));

    // 4. Replace beta.rs with a symlink to .env -> must never leak .env content
    #[cfg(unix)]
    {
        let _ = fs::remove_file(d.0.join("src/beta.rs"));
        std::os::unix::fs::symlink(d.0.join(".env"), d.0.join("src/beta.rs")).unwrap();
        engine.clear_cache();
        let b4 = engine
            .gather(
                &request(&d.0, "check beta.rs API_KEY", Level::Deep),
                &cancel,
            )
            .unwrap();
        assert!(
            !b4.to_xml().contains("sk-proj-abcdef"),
            "symlink to .env must not leak"
        );
    }
}

#[test]
fn windowed_redaction_covers_line_clip_snippet_boundary_and_pem_blocks() {
    // Secret crossing 240-char line clip
    let long_line = format!("{} token={FAKE_OPENAI} end\n", "a".repeat(230));
    let d = TempDir::new("windowed_redact");
    d.write("src/long_line.rs", &long_line);

    // Multiline PEM block overlapping snippet window
    let pem_file = format!(
        "fn target_pem_marker() {{}}\n{}\n-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSj\nsecond_line_of_private_key_material_here\n-----END PRIVATE KEY-----\n",
        "let x = 1;\n".repeat(4)
    );
    d.write("src/pem_holder.rs", &pem_file);

    // Secret crossing 1400-char snippet boundary
    let mut big_snippet = String::from("fn boundary_marker() {}\n");
    for i in 0..40 {
        big_snippet.push_str(&format!("let line_{i} = \"{}\";\n", "z".repeat(30)));
    }
    big_snippet.push_str(&format!("let secret_at_edge = \"{FAKE_OPENAI}\";\n"));
    d.write("src/edge.rs", &big_snippet);

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();

    for (prompt, file_id) in [
        ("inspect `src/long_line.rs`", "file:src/long_line.rs"),
        (
            "inspect target_pem_marker in `src/pem_holder.rs`",
            "file:src/pem_holder.rs",
        ),
        (
            "inspect boundary_marker in `src/edge.rs`",
            "file:src/edge.rs",
        ),
    ] {
        let b = engine
            .gather(&request(&d.0, prompt, Level::Deep), &cancel)
            .unwrap();
        let xml = b.to_xml();
        assert!(
            b.items.iter().any(|i| i.id == file_id),
            "expected {file_id}"
        );
        assert!(
            !xml.contains("sk-proj-abcdef"),
            "leaked OpenAI key in {file_id}"
        );
        assert!(
            !xml.contains("MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSj"),
            "leaked PEM in {file_id}"
        );
    }
}

// ---------------------------------------------------------------------------
// Benchmarks (rodar com `cargo test --release -- --ignored --nocapture`)
// ---------------------------------------------------------------------------

#[test]
#[ignore]
fn bench_secret_redaction_corpus() {
    let src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut rs_files = Vec::new();
    let mut stack = vec![src_dir];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                rs_files.push(fs::read_to_string(&p).unwrap());
            }
        }
    }
    let total_bytes: usize = rs_files.iter().map(String::len).sum();
    let start = Instant::now();
    let mut masked_total = 0usize;
    for content in &rs_files {
        masked_total += secrets::redact_code_with_entries(content).count;
    }
    let rs_elapsed = start.elapsed();

    // 32.7 KB synthetic config file
    let mut cfg = String::with_capacity(33_000);
    for i in 0..800 {
        if i % 50 == 0 {
            cfg.push_str(&format!("API_KEY_{i}={FAKE_OPENAI}\n"));
        } else {
            cfg.push_str(&format!("SETTING_NAME_{i}=normal_config_value_{i}\n"));
        }
    }
    let cfg_start = Instant::now();
    let (_, cfg_masked) = secrets::redact_file_counted("app.conf", &cfg);
    let cfg_elapsed = cfg_start.elapsed();

    eprintln!(
        "BENCH redaction: {} .rs files ({total_bytes} B) in {:.2} ms (masked={masked_total}); config ({} B) in {:.2} ms (masked={cfg_masked})",
        rs_files.len(),
        rs_elapsed.as_secs_f64() * 1000.0,
        cfg.len(),
        cfg_elapsed.as_secs_f64() * 1000.0,
    );
}

#[test]
#[ignore]
fn bench_context_gather_repo_and_2000_files() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let req = request(
        &repo_root,
        "optimize ContextEngine gather and git_diff secret redaction",
        Level::Deep,
    );
    let t0 = Instant::now();
    let b_cold = engine.gather(&req, &cancel).unwrap();
    let cold_repo = t0.elapsed();
    let t1 = Instant::now();
    let b_warm = engine.gather(&req, &cancel).unwrap();
    let warm_repo = t1.elapsed();
    eprintln!(
        "BENCH repo Deep: cold={:.2} ms ({} items), warm={:.2} ms ({} items)",
        cold_repo.as_secs_f64() * 1000.0,
        b_cold.items.len(),
        warm_repo.as_secs_f64() * 1000.0,
        b_warm.items.len(),
    );

    let d = TempDir::new("bench_2000");
    d.write("AGENTS.md", "# Rules\nBe concise.\n");
    d.write("README.md", "# Bench\n");
    d.write(
        "package.json",
        r#"{"name":"bench","scripts":{"test":"vitest"}}"#,
    );
    for i in 0..2000 {
        let body: String = (0..30)
            .map(|l| format!("export const item_{i}_{l} = compute({i}, {l}); // worker module\n"))
            .collect();
        d.write(&format!("src/pkg{}/mod{i}.ts", i % 40), &body);
    }
    d.write("src/auth/session.ts", SESSION_TS);
    let syn_engine = ContextEngine::new();
    let syn_req = request(
        &d.0,
        "fix validateSession in `src/auth/session.ts`",
        Level::Deep,
    );
    let s0 = Instant::now();
    let sb_cold = syn_engine.gather(&syn_req, &cancel).unwrap();
    let syn_cold = s0.elapsed();
    let s1 = Instant::now();
    let sb_warm = syn_engine.gather(&syn_req, &cancel).unwrap();
    let syn_warm = s1.elapsed();
    eprintln!(
        "BENCH 2000-file Deep: cold={:.2} ms ({} items), warm={:.2} ms ({} items)",
        syn_cold.as_secs_f64() * 1000.0,
        sb_cold.items.len(),
        syn_warm.as_secs_f64() * 1000.0,
        sb_warm.items.len(),
    );
}

#[test]
#[ignore]
fn bench_high_df_pruning_2000_files() {
    let d = TempDir::new("bench_high_df_2000");
    d.write("AGENTS.md", "# Rules\nBe concise.\n");
    d.write("README.md", "# Bench\n");
    d.write(
        "package.json",
        r#"{"name":"bench","scripts":{"test":"vitest"}}"#,
    );
    for i in 0..2000 {
        let body: String = (0..30)
            .map(|l| {
                format!("export const state_{i}_{l} = compute({i}, {l}); // error config token\n")
            })
            .collect();
        d.write(&format!("src/pkg{}/mod{i}.ts", i % 40), &body);
    }
    d.write("src/auth/session.ts", SESSION_TS);

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(
        &d.0,
        "fix validateSession error state config token compute",
        Level::Deep,
    );
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    // Cold run builds TrigramIndex and ContentCache.
    let c0 = Instant::now();
    let b_cold = engine.gather(&req, &cancel).unwrap();
    let cold_elapsed = c0.elapsed();
    let cold_reads = engine.stats.disk_reads.swap(0, Ordering::Relaxed);

    // Warm run with hot ContentCache.
    let w0 = Instant::now();
    let b_warm = engine.gather(&req, &cancel).unwrap();
    let warm_elapsed = w0.elapsed();
    let warm_reads = engine.stats.disk_reads.swap(0, Ordering::Relaxed);

    // Warm TrigramIndex with evicted ContentCache (simulating >32 MB repos).
    engine.contents.lock().unwrap().clear();
    let e0 = Instant::now();
    let b_evicted = engine.gather(&req, &cancel).unwrap();
    let evicted_elapsed = e0.elapsed();
    let evicted_reads = engine.stats.disk_reads.swap(0, Ordering::Relaxed);

    assert!(
        b_evicted
            .items
            .iter()
            .any(|i| i.id == "file:src/auth/session.ts")
    );
    eprintln!(
        "BENCH 2000-file high-DF Deep: cold={:.2} ms (reads={}, items={}), warm={:.2} ms (reads={}, items={}), evicted_cache={:.2} ms (reads={}, items={})",
        cold_elapsed.as_secs_f64() * 1000.0,
        cold_reads,
        b_cold.items.len(),
        warm_elapsed.as_secs_f64() * 1000.0,
        warm_reads,
        b_warm.items.len(),
        evicted_elapsed.as_secs_f64() * 1000.0,
        evicted_reads,
        b_evicted.items.len(),
    );
}

// ---------------------------------------------------------------------------
// Regressões da integração da PR #13: nada que a main mascarava pode voltar a vazar
// ---------------------------------------------------------------------------

#[test]
fn partially_masked_values_are_masked_to_the_end() {
    // `DASHED_KEY` mascara só o começo; as regras contextuais precisam cobrir o resto.
    for text in [
        "password=\"sk-abcdefghijklmnop1234!TailOfSecret99\"",
        "postgres://admin:sk-abcdefghijklmnop1234.TailOfSecret99@db.internal/app",
    ] {
        for out in [
            secrets::redact_secrets(text),
            secrets::redact_secrets_detailed(text).text,
            secrets::redact_file_counted(".env", text).0,
        ] {
            assert!(!out.contains("TailOfSecret99"), "vazou: {out}");
        }
    }
}

#[test]
fn rejected_google_key_match_does_not_hide_the_next_one() {
    let key = format!(
        "AIza{}",
        "Ab1".repeat(12).chars().take(35).collect::<String>()
    );
    let out = secrets::redact_secrets(&format!("AIza-{key} end"));
    assert!(!out.contains(&key), "vazou: {out}");
}

#[test]
fn typed_labels_never_carry_another_secret() {
    let token = "ghp_a1b2c3d4e5f6g7h8i9j0k1l2m3n4";
    let report = secrets::redact_secrets_detailed(&format!("{token}=sk-abcdefghijklmnop1234"));
    let seen = format!("{} {:?}", report.text, report.entries);
    assert!(
        !seen.to_lowercase().contains("a1b2c3d4e5f6g7h8"),
        "vazou: {seen}"
    );
}

#[test]
fn snippet_masks_with_the_whole_file_as_context() {
    let d = TempDir::new("snippet_context");
    // Atribuição quebrada em várias linhas, com o nome fora do trecho recortado.
    d.write(
        "src/gap.rs",
        &format!(
            "const API_TOKEN =\n\n\n{}\"Zq8rT2vW5yB7nM4k\";\nfn gap_marker() {{}}\n",
            "\n".repeat(3)
        ),
    );
    // Cauda de chave privada sem cabeçalho, com o `END` muito depois do trecho.
    let body = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n".repeat(30);
    d.write(
        "src/tail.rs",
        &format!("// tail_marker\n{body}-----END PRIVATE KEY-----\n"),
    );
    let engine = ContextEngine::new();
    for (prompt, file_id, secret) in [
        (
            "inspect gap_marker in `src/gap.rs`",
            "file:src/gap.rs",
            "Zq8rT2vW5yB7nM4k",
        ),
        (
            "inspect tail_marker in `src/tail.rs`",
            "file:src/tail.rs",
            "MIIEvQIBADAN",
        ),
    ] {
        let b = engine
            .gather(
                &request(&d.0, prompt, Level::Deep),
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(b.items.iter().any(|i| i.id == file_id), "{file_id}");
        assert!(!b.to_xml().contains(secret), "vazou em {file_id}");
    }
}

#[cfg(windows)]
#[test]
fn windows_name_aliases_of_sensitive_files_are_refused() {
    let d = TempDir::new("name_alias");
    d.write("key.pem", "not-for-reading");
    for alias in ["key.pem", "key.pem.", "key.pem ", "key.pem::$DATA"] {
        assert_eq!(files::read_text(&d.0, alias, 1000), None, "{alias:?}");
    }
}

#[test]
fn truncated_diff_still_masks_a_headerless_key_tail() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "init"]);
    let body = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n".repeat(200);
    d.write("src/tail.rs", &format!("{body}-----END PRIVATE KEY-----\n"));
    git(&d.0, &["add", "-A"]);
    let diff = git::git_diff_with_mask(
        &d.0,
        1000,
        &files::Excludes::default(),
        true,
        &CancellationToken::new(),
    )
    .unwrap()
    .expect("diff");
    assert!(!diff.text.contains("MIIEvQIBADAN"), "{}", diff.text);
}

#[test]
fn preceding_var_name_handles_multibyte_utf8_without_panicking() {
    let ghp = "ghp_a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8";
    let cases = [
        (
            "portuguese_cedilla_tilde",
            format!("chave_produção: {FAKE_OPENAI}"),
            FAKE_OPENAI,
            "[REDACTED_API_KEY_1]",
        ),
        (
            "portuguese_acute",
            format!("código={FAKE_OPENAI}"),
            FAKE_OPENAI,
            "[REDACTED_DIGO]",
        ),
        (
            "curly_quotes_around_label",
            format!("“chave”: {ghp}"),
            ghp,
            "[REDACTED_GITHUB_TOKEN_1]",
        ),
        (
            "curly_quote_before_ascii_label",
            format!("“API_KEY={FAKE_OPENAI}"),
            FAKE_OPENAI,
            "[REDACTED_API_KEY]",
        ),
        (
            "em_dash_before_colon",
            format!("segredo—: {ghp}"),
            ghp,
            "[REDACTED_GITHUB_TOKEN_1]",
        ),
        (
            "em_dash_before_ascii_label",
            format!("nota—TOKEN_PROD={ghp}"),
            ghp,
            "[REDACTED_TOKEN_PROD]",
        ),
        (
            "emoji_before_ascii_label",
            format!("🔑API_KEY={FAKE_OPENAI}"),
            FAKE_OPENAI,
            "[REDACTED_API_KEY]",
        ),
        (
            "emoji_before_colon",
            format!("🔑: {FAKE_OPENAI}"),
            FAKE_OPENAI,
            "[REDACTED_API_KEY_1]",
        ),
    ];

    for (name, input, secret, expected_placeholder) in &cases {
        let redacted = secrets::redact_secrets(input);
        assert!(
            !redacted.contains(secret),
            "{name}: redact_secrets vazou em {redacted:?}"
        );
        assert!(
            redacted.contains(secrets::REDACTED),
            "{name}: redact_secrets não mascarou em {redacted:?}"
        );

        let detailed = secrets::redact_secrets_detailed(input);
        assert_eq!(detailed.count, 1, "{name}: {detailed:?}");
        assert!(
            !detailed.text.contains(secret),
            "{name}: redact_secrets_detailed vazou em {:?}",
            detailed.text
        );
        assert!(
            detailed.text.contains(expected_placeholder),
            "{name}: esperado {expected_placeholder} em {:?}",
            detailed.text
        );

        let code = secrets::redact_code_with_entries(input).text;
        assert!(
            !code.contains(secret),
            "{name}: redact_code_with_entries vazou em {code:?}"
        );
        assert!(
            code.contains(secrets::REDACTED),
            "{name}: redact_code_with_entries não mascarou em {code:?}"
        );

        for attachment_name in ["notas.txt", "config.env", "snippet.rs"] {
            let att = secrets::redact_attachment_detailed(attachment_name, input);
            assert_eq!(att.count, 1, "{name} ({attachment_name}): {att:?}");
            assert!(
                !att.text.contains(secret),
                "{name} ({attachment_name}): redact_attachment_detailed vazou em {:?}",
                att.text
            );
            assert!(
                att.text.contains(expected_placeholder),
                "{name} ({attachment_name}): esperado {expected_placeholder} em {:?}",
                att.text
            );
        }
    }
}

#[test]
fn anchored_contextual_scanner_handles_repeated_keywords_multiline_and_utf8() {
    let val = concat!("Zq8rT2vW", "5yB7nM4k");

    // 1. Repeated keywords in one identifier must match once and never double-count.
    let repeated_code = format!("const SECRET_API_KEY_TOKEN = \"{val}\";");
    let code_rep = secrets::redact_code_with_entries(&repeated_code);
    assert_eq!(code_rep.count, 1, "{code_rep:?}");
    assert_eq!(code_rep.entries.len(), 1, "{code_rep:?}");
    assert_eq!(code_rep.entries[0].count, 1);
    assert_eq!(
        code_rep.text,
        "const SECRET_API_KEY_TOKEN = \"[redacted]\";"
    );

    let repeated_flag = format!("curl --my-token-secret-password {val}");
    let flag_rep = secrets::redact_secrets_detailed(&repeated_flag);
    assert_eq!(flag_rep.count, 1, "{flag_rep:?}");
    assert_eq!(flag_rep.entries.len(), 1, "{flag_rep:?}");
    assert_eq!(
        flag_rep.text,
        "curl --my-token-secret-password [REDACTED_MY_TOKEN_SECRET_PASSWORD]"
    );

    let repeated_assign = format!("SECRET_API_KEY_TOKEN={val}");
    let assign_rep = secrets::redact_secrets_detailed(&repeated_assign);
    assert_eq!(assign_rep.count, 1, "{assign_rep:?}");
    assert_eq!(
        assign_rep.text,
        "SECRET_API_KEY_TOKEN=[REDACTED_SECRET_API_KEY_TOKEN]"
    );

    // 2. Multiline SECRET_LITERAL assignments (including uppercase `OR` in GIVEN) preserve newlines.
    let multiline = format!(
        "const API_TOKEN =\n\n\n\"{val}\";\nlet fallback = get(secret_key) OR\n\"{val}\";\n"
    );
    let ml_rep = secrets::redact_code_with_entries(&multiline);
    assert_eq!(ml_rep.count, 2, "{ml_rep:?}");
    assert!(!ml_rep.text.contains(val), "vazou: {}", ml_rep.text);
    assert_eq!(
        ml_rep.text.matches('\n').count(),
        multiline.matches('\n').count()
    );

    // 3. Non-ASCII bytes before a keyword: non-word punctuation/emoji matches; Unicode word char does not.
    for prefix in ["🔑", "“", "—"] {
        let input = format!("{prefix}API_TOKEN = \"{val}\"");
        let rep = secrets::redact_code_with_entries(&input);
        assert_eq!(rep.count, 1, "prefix {prefix:?}: {rep:?}");
        assert_eq!(rep.text, format!("{prefix}API_TOKEN = \"[redacted]\""));

        let sec_rep = secrets::redact_secrets_detailed(&input);
        assert_eq!(sec_rep.count, 1, "prefix {prefix:?}: {sec_rep:?}");
        assert_eq!(
            sec_rep.text,
            format!("{prefix}API_TOKEN = \"[REDACTED_API_TOKEN]\"")
        );
    }

    // Unicode word character before ASCII identifier (`código_token`): `\b` is not satisfied after `ó`.
    let non_boundary = format!("código_token = \"{val}\"");
    assert_eq!(secrets::redact_code_with_entries(&non_boundary).count, 0);
    assert_eq!(secrets::redact_secrets_counted(&non_boundary).1, 0);
}

// ---------------------------------------------------------------------------
// Per-project filters: always_include globs, .promptlensignore/.ignore & cache
// ---------------------------------------------------------------------------

#[test]
fn always_include_supports_exact_paths_globs_and_blocks_sensitive_or_escaping() {
    let d = TempDir::new("always_include_globs");
    d.write("src/auth/login.rs", "pub fn login() {}\n");
    d.write("src/auth/token.rs", "pub fn verify_token() {}\n");
    d.write("src/ui/view.rs", "pub fn render() {}\n");
    d.write("Cargo.toml", "[package]\nname = \"demo\"\n");
    d.write(".env", &format!("OPENAI_API_KEY={FAKE_OPENAI}\n"));

    let outside = TempDir::new("outside_pin");
    outside.write("secret.txt", "outside-secret\n");
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.0.join("secret.txt"), d.0.join("escape.txt")).unwrap();

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "review auth", Level::Standard);
    req.options.always_include = vec![
        "src/auth/*.rs".into(),
        "Cargo.toml".into(),
        "src/auth/login.rs".into(), // duplicate of glob match
        ".env".into(),
        "escape.txt".into(),
        "../outside.txt".into(),
    ];
    let block = engine.gather(&req, &CancellationToken::new()).unwrap();
    let extra_ids: Vec<&str> = block
        .items
        .iter()
        .filter(|i| i.id.starts_with("extra:"))
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(
        extra_ids,
        vec![
            "extra:src/auth/login.rs",
            "extra:src/auth/token.rs",
            "extra:Cargo.toml",
        ]
    );
    let xml = block.to_xml();
    assert!(!xml.contains("OPENAI_API_KEY"));
    assert!(!xml.contains("outside-secret"));
}

#[test]
fn ignore_files_exclude_paths_in_non_git_and_git_repos_and_invalidate_cache() {
    let d = TempDir::new("ignore_files_non_git");
    d.write("src/main.rs", "fn main() {}\n");
    d.write("src/app.generated.ts", "export const generatedNoise = 1;\n");
    d.write("fixtures/sample.json", "{\"fixture\": true}\n");
    d.write("notes/scratch.txt", "scratch content\n");

    let engine = ContextEngine::new();
    let req = request(&d.0, "generatedNoise fixture scratch", Level::Deep);

    // Before adding ignore files, all files are discovered.
    let before = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(before.files.contains(&"src/app.generated.ts".to_string()));
    assert!(before.files.contains(&"fixtures/sample.json".to_string()));
    assert!(before.files.contains(&"notes/scratch.txt".to_string()));
    assert_eq!(before.ignore_files.rule_count, 0);

    // Add .promptlensignore and .ignore — cache must invalidate automatically!
    d.write(
        ".promptlensignore",
        "# ignore generated\n*.generated.ts\nfixtures/\n",
    );
    d.write(".ignore", "notes/\n");

    let after = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(!after.files.contains(&"src/app.generated.ts".to_string()));
    assert!(!after.files.contains(&"fixtures/sample.json".to_string()));
    assert!(!after.files.contains(&"notes/scratch.txt".to_string()));
    assert!(after.files.contains(&"src/main.rs".to_string()));
    assert_eq!(
        after.ignore_files.files,
        vec![".promptlensignore".to_string(), ".ignore".to_string()]
    );
    assert_eq!(after.ignore_files.rule_count, 3);

    // Edit .promptlensignore to stop ignoring fixtures/ — cache must invalidate again.
    d.write(".promptlensignore", "*.generated.ts\n");
    let updated = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(!updated.files.contains(&"src/app.generated.ts".to_string()));
    assert!(updated.files.contains(&"fixtures/sample.json".to_string()));
    assert_eq!(updated.ignore_files.rule_count, 2);
}

#[test]
fn ignore_files_work_in_git_repo_and_respect_custom_excludes() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = TempDir::new("ignore_files_git");
    d.write("src/lib.rs", "pub fn keep_me() {}\n");
    d.write("src/gen.generated.ts", "export const gen = 1;\n");
    d.write("fixtures/data.txt", "fixture payload\n");
    d.write("custom/drop.txt", "custom drop\n");
    d.write(".promptlensignore", "*.generated.ts\n");
    d.write(".ignore", "fixtures/\n");
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "init"]);

    // Modify ignored and kept files so git diff is exercised too.
    d.write("src/lib.rs", "pub fn keep_me() { let _ = 1; }\n");
    d.write("src/gen.generated.ts", "export const gen = 2;\n");
    d.write("custom/drop.txt", "custom drop updated\n");

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "keep_me gen fixture custom", Level::Deep);
    req.options.exclude_patterns.push("custom/".into());

    let block = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(block.files.contains(&"src/lib.rs".to_string()));
    assert!(!block.files.contains(&"src/gen.generated.ts".to_string()));
    assert!(!block.files.contains(&"fixtures/data.txt".to_string()));
    assert!(!block.files.contains(&"custom/drop.txt".to_string()));
    let diff = block
        .items
        .iter()
        .find(|i| i.id == "git:diff")
        .expect("diff");
    assert!(diff.content.contains("src/lib.rs"));
    assert!(!diff.content.contains("src/gen.generated.ts"));
    assert!(!diff.content.contains("custom/drop.txt"));
}

#[cfg(unix)]
#[test]
fn escaping_symlink_promptlensignore_is_refused() {
    let d = TempDir::new("symlink_ignore");
    d.write("src/main.rs", "fn main() {}\n");
    let outside = TempDir::new("outside_ignore");
    outside.write("evil.ignore", "*.rs\n");
    std::os::unix::fs::symlink(outside.0.join("evil.ignore"), d.0.join(".promptlensignore"))
        .unwrap();

    let engine = ContextEngine::new();
    let req = request(&d.0, "main", Level::Standard);
    let block = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(block.ignore_files.files.is_empty());
    assert_eq!(block.ignore_files.rule_count, 0);
}

#[test]
fn warm_gather_reuses_content_and_redaction_cache_with_identical_output() {
    let d = sample_project();
    let ghp = "ghp_a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6";
    d.write(
        "src/auth/token.rs",
        &format!(
            "pub fn validate_token() -> &'static str {{\n    let key = \"{FAKE_OPENAI}\";\n    let gh = \"{ghp}\";\n    key\n}}\n"
        ),
    );
    d.write(
        "src/auth/refresh.rs",
        "pub fn refresh_token_flow() -> bool {\n    validate_token().len() > 0\n}\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(
        &d.0,
        "fix validate_token and refresh_token_flow",
        Level::Deep,
    );
    req.options.allow_git = false;

    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(
        engine.stats.disk_reads.load(Ordering::Relaxed) > 0,
        "cold gather should read files from disk"
    );
    assert!(
        engine.stats.redactions.load(Ordering::Relaxed) > 0,
        "cold gather should redact selected files"
    );
    assert!(cold.secrets_masked >= 2);
    assert!(
        !cold.to_xml().contains(FAKE_OPENAI) && !cold.to_xml().contains(ghp),
        "cold gather must mask secrets"
    );

    // Warm refresh: zero redundant disk reads and zero redundant redactions, byte-identical output.
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    engine.stats.redactions.store(0, Ordering::Relaxed);
    let warm = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.disk_reads.load(Ordering::Relaxed),
        0,
        "warm gather should perform zero disk reads for unchanged files"
    );
    assert_eq!(
        engine.stats.redactions.load(Ordering::Relaxed),
        0,
        "warm gather should perform zero redactions for unchanged files"
    );
    assert_eq!(warm.items, cold.items);
    assert_eq!(warm.secrets_masked, cold.secrets_masked);
    assert_eq!(warm.to_xml(), cold.to_xml());

    // Toggle mask_secrets = false: serves unmasked output from raw cache without cross-contamination.
    let mut unmasked_req = req.clone();
    unmasked_req.options.mask_secrets = false;
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    engine.stats.redactions.store(0, Ordering::Relaxed);
    let unmasked = engine.gather(&unmasked_req, &cancel).unwrap();
    assert_eq!(engine.stats.disk_reads.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.redactions.load(Ordering::Relaxed), 0);
    assert_eq!(unmasked.secrets_masked, 0);
    assert!(unmasked.to_xml().contains(FAKE_OPENAI));

    // Toggle mask_secrets = true again: still hits redaction cache and matches cold output.
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    engine.stats.redactions.store(0, Ordering::Relaxed);
    let warm_again = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.disk_reads.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.redactions.load(Ordering::Relaxed), 0);
    assert_eq!(warm_again.items, cold.items);
    assert_eq!(warm_again.secrets_masked, cold.secrets_masked);
}

#[test]
fn content_cache_invalidates_on_length_and_mtime_changes() {
    let d = sample_project();
    let path = "src/service.rs";
    d.write(
        path,
        &format!("pub fn handle_sync() {{ let _ = \"{FAKE_OPENAI}\"; }}\n// marker_v1\n"),
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "inspect handle_sync in src/service.rs", Level::Deep);
    req.options.allow_git = false;

    let first = engine.gather(&req, &cancel).unwrap();
    assert!(first.to_xml().contains("marker_v1"));
    assert!(!first.to_xml().contains(FAKE_OPENAI));

    // 1. Length change invalidates cache.
    d.write(
        path,
        &format!(
            "pub fn handle_sync() {{ let _ = \"{FAKE_OPENAI}\"; }}\n// marker_v2_longer_content\n"
        ),
    );
    let second = engine.gather(&req, &cancel).unwrap();
    assert!(second.to_xml().contains("marker_v2_longer_content"));
    assert!(!second.to_xml().contains("marker_v1"));
    assert!(!second.to_xml().contains(FAKE_OPENAI));

    // 2. Same byte length with updated mtime invalidates cache.
    let same_len = format!(
        "pub fn handle_sync() {{ let _ = \"{FAKE_OPENAI}\"; }}\n// marker_v3_longer_content\n"
    );
    assert_eq!(
        same_len.len(),
        std::fs::metadata(d.0.join(path)).unwrap().len() as usize
    );
    d.write(path, &same_len);
    let future = SystemTime::now() + Duration::from_secs(5);
    std::fs::OpenOptions::new()
        .write(true)
        .open(d.0.join(path))
        .unwrap()
        .set_modified(future)
        .unwrap();

    let third = engine.gather(&req, &cancel).unwrap();
    assert!(third.to_xml().contains("marker_v3_longer_content"));
    assert!(!third.to_xml().contains("marker_v2_longer_content"));
    assert!(!third.to_xml().contains(FAKE_OPENAI));
}

#[test]
fn content_cache_bypasses_symlinks() {
    let mut cc = ContentCache::default();
    let symlink_stamp = FileStamp {
        modified: Some(SystemTime::now()),
        len: 42,
        is_symlink: true,
    };
    let regular_stamp = FileStamp {
        modified: symlink_stamp.modified,
        len: 42,
        is_symlink: false,
    };

    // Never stores raw or redacted entries when is_symlink == true.
    assert!(!cc.insert_raw("src/link.rs".into(), symlink_stamp, Arc::from("secret")));
    assert!(cc.get_raw("src/link.rs", symlink_stamp).is_none());
    assert!(!cc.upsert_redacted(
        "src/link.rs".into(),
        symlink_stamp,
        Arc::from("secret"),
        RedactedContent {
            text: Arc::from("[redacted]"),
            count: 1,
            entries: Arc::from([]),
        }
    ));
    assert!(cc.get_redacted("src/link.rs", symlink_stamp).is_none());

    // If a regular file becomes a symlink, querying or inserting with is_symlink evicts it.
    assert!(cc.insert_raw("src/link.rs".into(), regular_stamp, Arc::from("old")));
    assert!(cc.get_raw("src/link.rs", regular_stamp).is_some());
    assert!(cc.get_raw("src/link.rs", symlink_stamp).is_none());
    assert!(cc.entries.is_empty());

    #[cfg(unix)]
    if git_available() {
        let d = sample_project();
        d.write(
            "src/target_a.rs",
            "pub fn sym_probe() { /* alpha_val */ }\n",
        );
        d.write(
            "src/target_b.rs",
            "pub fn sym_probe() { /* bravo_val */ }\n",
        );
        let link_path = d.0.join("src/active.rs");
        std::os::unix::fs::symlink(d.0.join("src/target_a.rs"), &link_path).unwrap();
        git(&d.0, &["init", "-q", "-b", "main"]);
        git(&d.0, &["add", "-A"]);
        git(&d.0, &["commit", "-q", "-m", "init"]);

        let engine = ContextEngine::new();
        let cancel = CancellationToken::new();
        let req = request(&d.0, "inspect sym_probe in src/active.rs", Level::Deep);

        let first = engine.gather(&req, &cancel).unwrap();
        let active_first = first
            .items
            .iter()
            .find(|i| i.id == "file:src/active.rs")
            .expect("active.rs item");
        assert!(active_first.content.contains("alpha_val"));

        // Verify symlink was never stored in ContentCache.
        {
            let cc_arc = engine.content_cache(&d.0);
            let cc_guard = cc_arc.lock().unwrap();
            assert!(!cc_guard.entries.contains_key("src/active.rs"));
        }

        // Retarget symlink without touching static cache; warm gather must read fresh target.
        std::fs::remove_file(&link_path).unwrap();
        std::os::unix::fs::symlink(d.0.join("src/target_b.rs"), &link_path).unwrap();

        let second = engine.gather(&req, &cancel).unwrap();
        let active_second = second
            .items
            .iter()
            .find(|i| i.id == "file:src/active.rs")
            .expect("active.rs item");
        assert!(active_second.content.contains("bravo_val"));
        assert!(!active_second.content.contains("alpha_val"));
    }
}

#[test]
fn content_cache_enforces_memory_cap_and_evicts_oldest() {
    let stamp = FileStamp {
        modified: Some(SystemTime::now()),
        len: 100,
        is_symlink: false,
    };
    let payload_a: Arc<str> = Arc::from("a".repeat(120));
    let payload_b: Arc<str> = Arc::from("b".repeat(120));
    let payload_c: Arc<str> = Arc::from("c".repeat(120));

    // Each entry is ~190 bytes (path + 120 + 64); cap of 420 bytes fits 2 entries, not 3.
    let mut cc = ContentCache::with_max_bytes(420);
    assert!(cc.insert_raw("src/a.rs".into(), stamp, Arc::clone(&payload_a)));
    assert!(cc.insert_raw("src/b.rs".into(), stamp, Arc::clone(&payload_b)));
    assert!(cc.approx_bytes <= 420);
    assert!(cc.get_raw("src/a.rs", stamp).is_some());
    assert!(cc.get_raw("src/b.rs", stamp).is_some());

    // Inserting c.rs evicts oldest (a.rs).
    assert!(cc.insert_raw("src/c.rs".into(), stamp, Arc::clone(&payload_c)));
    assert!(cc.approx_bytes <= 420);
    assert!(cc.get_raw("src/a.rs", stamp).is_none());
    assert!(cc.get_raw("src/b.rs", stamp).is_some());
    assert!(cc.get_raw("src/c.rs", stamp).is_some());

    // Adding redacted content to c.rs (~150 extra bytes) evicts b.rs to stay under cap.
    assert!(cc.upsert_redacted(
        "src/c.rs".into(),
        stamp,
        Arc::clone(&payload_c),
        RedactedContent {
            text: Arc::from("r".repeat(100)),
            count: 1,
            entries: Arc::from([]),
        }
    ));
    assert!(cc.approx_bytes <= 420);
    assert!(cc.get_raw("src/b.rs", stamp).is_none());
    assert!(cc.get_redacted("src/c.rs", stamp).is_some());

    // Single entry exceeding max_bytes is skipped without panicking or exceeding cap.
    assert!(!cc.insert_raw("src/huge.rs".into(), stamp, Arc::from("x".repeat(500))));
    assert!(cc.approx_bytes <= 420);
}

#[test]
fn clear_cache_resets_content_and_redaction_cache() {
    let d = sample_project();
    d.write(
        "src/reset_target.rs",
        &format!("pub fn reset_probe() {{ let _ = \"{FAKE_OPENAI}\"; }}\n"),
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(
        &d.0,
        "check reset_probe in src/reset_target.rs",
        Level::Deep,
    );
    req.options.allow_git = false;

    engine.gather(&req, &cancel).unwrap();
    assert!(!engine.contents.lock().unwrap().is_empty());

    engine.clear_cache();
    assert!(engine.contents.lock().unwrap().is_empty());
    assert!(engine.trigrams.lock().unwrap().is_empty());
    assert!(engine.cache.lock().unwrap().is_empty());

    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    engine.stats.redactions.store(0, Ordering::Relaxed);
    engine.gather(&req, &cancel).unwrap();
    assert!(engine.stats.disk_reads.load(Ordering::Relaxed) > 0);
    assert!(engine.stats.redactions.load(Ordering::Relaxed) > 0);
}

#[test]
fn git_diff_with_mask_preslices_oversized_chunks_without_leaking_or_splitting_keys() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "init"]);

    // Build a >250 KB file with:
    // 1. An API secret near the top (within the 2000-char diff budget)
    // 2. Padding up to near the preslice boundary (2000 * 2 + 4096 = 8096 chars)
    // 3. A multi-line PRIVATE KEY block that straddles the preslice boundary
    // 4. ~250 KB of trailing code lines so the full diff chunk is multi-hundred-KB
    let mut content = String::with_capacity(280_000);
    content.push_str(&format!("const TOP_SECRET: &str = \"{FAKE_OPENAI}\";\n"));
    for i in 0..145 {
        content.push_str(&format!(
            "pub fn padding_before_key_{i:04}() -> usize {{ {i} }}\n"
        ));
    }
    content.push_str("const PEM: &str = \"\n-----BEGIN RSA PRIVATE KEY-----\n");
    for _ in 0..40 {
        content.push_str("MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n");
    }
    content.push_str("-----END RSA PRIVATE KEY-----\n\";\n");
    for i in 0..4500 {
        content.push_str(&format!(
            "pub fn trailing_generated_line_{i:04}() -> usize {{ {i} + 1 }}\n"
        ));
    }
    assert!(content.len() > 250_000);
    d.write("src/huge_diff.rs", &content);
    git(&d.0, &["add", "-A"]);

    let diff = git::git_diff_with_mask(
        &d.0,
        2000,
        &files::Excludes::default(),
        true,
        &CancellationToken::new(),
    )
    .unwrap()
    .expect("oversized diff");

    assert!(diff.text.ends_with("…(diff truncated)"), "{}", diff.text);
    assert!(!diff.text.contains(FAKE_OPENAI), "secret leaked in diff");
    assert!(
        !diff.text.contains("MIIEvQIBADAN"),
        "private key leaked in diff"
    );
    assert!(diff.masked >= 2, "expected top secret + private key masked");
}

#[test]
fn single_wave_diff_filters_custom_excludes_and_agent_configs_from_stat_and_patch() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = TempDir::new("single_wave_filter");
    let long_excluded =
        "src/very/deeply/nested/directory/structure/that/is/quite/long/indeed/excluded_long.ts";
    d.write("src/app.rs", "pub fn kept_fn() -> u32 { 1 }\n");
    d.write("generated/output.ts", "export const gen = 1;\n");
    d.write(".claude/settings.json", r#"{"theme":"dark"}"#);
    d.write(".mcp.json", r#"{"mcpServers":{"local":{}}}"#);
    d.write(long_excluded, "export const long_gen = 1;\n");
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);

    d.write("src/app.rs", "pub fn kept_fn() -> u32 { 2 }\n");
    d.write("generated/output.ts", "export const gen = 999;\n");
    d.write(".claude/settings.json", r#"{"theme":"light"}"#);
    d.write(".mcp.json", r#"{"mcpServers":{"updated":{}}}"#);
    d.write(long_excluded, "export const long_gen = 999;\n");

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "update kept_fn", Level::Deep);
    req.options.exclude_patterns.push("generated/".into());
    req.options.exclude_patterns.push("excluded_long.ts".into());

    // Cold gather (1 wave of 4 spawns) and warm gather (1 wave of 3 spawns).
    for label in ["cold", "warm"] {
        let block = engine.gather(&req, &CancellationToken::new()).unwrap();
        let diff = block
            .items
            .iter()
            .find(|i| i.id == "git:diff")
            .unwrap_or_else(|| panic!("{label}: expected git:diff"));
        let (stat_part, patch_part) = diff
            .content
            .split_once("\n\n")
            .unwrap_or_else(|| panic!("{label}: expected stat + patch: {}", diff.content));

        assert!(
            stat_part.contains("src/app.rs"),
            "{label} stat: {stat_part}"
        );
        assert!(
            stat_part.contains("1 file changed"),
            "{label} stat summary must reflect kept files only: {stat_part}"
        );
        assert!(
            patch_part.contains("src/app.rs"),
            "{label} patch: {patch_part}"
        );
        assert!(
            patch_part.contains("kept_fn() -> u32 { 2 }"),
            "{label} patch: {patch_part}"
        );

        for forbidden in [
            "generated/output.ts",
            "export const gen = 999",
            ".claude/settings.json",
            r#""theme":"light""#,
            ".mcp.json",
            "updated",
            "excluded_long.ts",
            "long_gen = 999",
        ] {
            assert!(
                !stat_part.contains(forbidden) && !patch_part.contains(forbidden),
                "{label}: forbidden {forbidden:?} leaked into git:diff:\n{}",
                diff.content
            );
        }
    }

    // Direct git::git_diff_with_mask caller must match.
    let excludes = files::Excludes::compile(&["generated/", "excluded_long.ts"]);
    let direct = git::git_diff_with_mask(&d.0, 7_000, &excludes, true, &CancellationToken::new())
        .unwrap()
        .expect("direct git_diff_with_mask");
    assert!(direct.text.contains("src/app.rs"));
    assert!(!direct.text.contains("generated/output.ts"));
    assert!(!direct.text.contains(".claude/settings.json"));
    assert!(!direct.text.contains(".mcp.json"));
    assert!(!direct.text.contains("excluded_long.ts"));
}

#[test]
fn single_wave_diff_returns_none_when_refused_exceeds_max_diff_exclusions() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = TempDir::new("max_diff_exclusions");
    d.write("src/keep.rs", "pub fn keep() -> u32 { 1 }\n");
    let count = git::MAX_DIFF_EXCLUSIONS + 1;
    for i in 0..count {
        d.write(&format!("generated/file_{i:03}.txt"), "v1\n");
    }
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);

    d.write("src/keep.rs", "pub fn keep() -> u32 { 2 }\n");
    for i in 0..count {
        d.write(&format!("generated/file_{i:03}.txt"), "v2\n");
    }

    let excludes = files::Excludes::compile(&["generated/"]);
    let cancel = CancellationToken::new();
    let status = git::git_status(&d.0, &excludes, &cancel)
        .unwrap()
        .expect("status");
    assert!(status.has_tracked_changes);
    assert_eq!(status.kept_tracked_entries, 1);
    assert_eq!(status.refused_tracked.len(), count);
    assert!(
        git::git_diff_with_mask(&d.0, 7_000, &excludes, true, &cancel)
            .unwrap()
            .is_none(),
        "git_diff_with_mask must return None when refused.len() > MAX_DIFF_EXCLUSIONS"
    );

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "check keep", Level::Deep);
    req.options.exclude_patterns.push("generated/".into());
    for label in ["cold", "warm"] {
        let block = engine.gather(&req, &cancel).unwrap();
        assert!(
            block.items.iter().any(|i| i.id == "git:status"),
            "{label}: expected git:status"
        );
        assert!(
            block.items.iter().any(|i| i.id == "git:log"),
            "{label}: expected git:log"
        );
        assert!(
            !block.items.iter().any(|i| i.id == "git:diff"),
            "{label}: git:diff must be omitted when refused.len() > MAX_DIFF_EXCLUSIONS"
        );
    }
}

#[test]
fn single_wave_diff_overflow_fallback_recovers_kept_diff_past_4mb() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = TempDir::new("diff_4mb_fallback");
    d.write("src/keep.rs", "pub fn kept_after_fallback() -> u32 { 1 }\n");
    d.write("generated/huge.txt", "seed\n");
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);

    d.write(
        "src/keep.rs",
        "pub fn kept_after_fallback() -> u32 { 42 }\n",
    );
    // > 4 MB excluded diff to trigger GitOutput::TooLarge on the speculative Wave 1 diff.
    let mut huge = String::with_capacity(4_500_000);
    for i in 0..90_000 {
        huge.push_str(&format!(
            "generated_line_{i:06}_padding_0123456789_abcdef0123456789\n"
        ));
    }
    d.write("generated/huge.txt", &huge);

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "kept_after_fallback", Level::Deep);
    req.options.exclude_patterns.push("generated/".into());

    for label in ["cold", "warm"] {
        let block = engine.gather(&req, &CancellationToken::new()).unwrap();
        let diff = block
            .items
            .iter()
            .find(|i| i.id == "git:diff")
            .unwrap_or_else(|| panic!("{label}: fallback must recover kept git:diff"));
        assert!(
            diff.content.contains("src/keep.rs")
                && diff.content.contains("kept_after_fallback() -> u32 { 42 }"),
            "{label}: missing kept diff content: {}",
            diff.content
        );
        assert!(
            !diff.content.contains("generated/huge.txt"),
            "{label}: excluded huge file leaked into fallback diff"
        );
    }

    let excludes = files::Excludes::compile(&["generated/"]);
    let direct = git::git_diff_with_mask(&d.0, 7_000, &excludes, true, &CancellationToken::new())
        .unwrap()
        .expect("direct git_diff_with_mask fallback");
    assert!(direct.text.contains("src/keep.rs"));
    assert!(!direct.text.contains("generated/huge.txt"));
}

#[test]
fn fake_git_marker_falls_back_to_walk_files_without_is_git_repo_wave() {
    let d = TempDir::new("fake_git_marker");
    fs::create_dir_all(d.0.join(".git")).unwrap();
    d.write("src/main.rs", "pub fn hello_fallback() {}\n");

    let engine = ContextEngine::new();
    let req = request(&d.0, "hello_fallback", Level::Deep);
    let block = engine.gather(&req, &CancellationToken::new()).unwrap();
    assert!(block.files.contains(&"src/main.rs".to_string()));
    assert!(!block.items.iter().any(|i| i.kind == "git"));
}

#[test]
fn mid_wave_cancellation_kills_concurrent_git_subprocesses_and_returns_cancelled() {
    if !git_available() {
        eprintln!("git indisponível: teste ignorado");
        return;
    }
    let d = TempDir::new("mid_wave_cancel");
    let mut seed = String::with_capacity(2_500_000);
    let mut edited = String::with_capacity(2_500_000);
    for i in 0..50_000 {
        seed.push_str(&format!("line_old_{i:06}_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n"));
        edited.push_str(&format!("line_new_{i:06}_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n"));
    }
    d.write("src/big_a.txt", &seed);
    d.write("src/big_b.txt", &seed);
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "initial"]);
    // Use patience diff to ensure git diff stays in flight long enough for mid-wave cancel.
    git(&d.0, &["config", "diff.algorithm", "patience"]);
    d.write("src/big_a.txt", &edited);
    d.write("src/big_b.txt", &edited);

    let engine = ContextEngine::new();
    let req = request(&d.0, "inspect big_a", Level::Deep);
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let cancel_thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        trigger.cancel();
    });

    let started = Instant::now();
    let res = engine.gather(&req, &cancel);
    let elapsed = started.elapsed();
    cancel_thread.join().unwrap();

    assert_eq!(res.unwrap_err(), Cancelled);
    assert!(
        elapsed < Duration::from_secs(2),
        "mid-wave cancel should return promptly, took {elapsed:?}"
    );
}

// ---------------------------------------------------------------------------
// Precompiled scoped rule globs
// ---------------------------------------------------------------------------

#[test]
fn scoped_rules_use_precompiled_globs_ignore_invalid_and_cap_at_max_matches() {
    let d = TempDir::new("precompiled_scoped_rules");
    d.write(
        "src/auth/login.rs",
        "pub fn verify_login_token() { /* login */ }\n",
    );
    d.write("web/app.ts", "export const app = 1;\n");
    d.write(
        ".claude/rules/01-valid.md",
        "---\nglobs:\n  - src/**/*.rs\n---\nRule 1 body\n",
    );
    d.write(
        ".claude/rules/02-mixed.md",
        "---\nglobs:\n  - \"[unclosed\"\n  - src/**/*.rs\n---\nRule 2 body\n",
    );
    d.write(
        ".claude/rules/03-invalid-only.md",
        "---\nglobs:\n  - \"[unclosed\"\n---\nRule 3 invalid\n",
    );
    d.write(
        ".claude/rules/04-rust.md",
        "---\nglobs: [\"src/**/*.rs\"]\n---\nRule 4 body\n",
    );
    d.write(
        ".claude/rules/05-rust.md",
        "---\nglobs: [\"src/**/*.rs\"]\n---\nRule 5 body\n",
    );
    d.write(
        ".claude/rules/06-rust-over-limit.md",
        "---\nglobs: [\"src/**/*.rs\"]\n---\nRule 6 body\n",
    );
    d.write(
        ".claude/rules/07-web-only.md",
        "---\nglobs: [\"web/**/*.ts\"]\n---\nRule 7 web\n",
    );

    let known = files::walk_files(
        &d.0,
        files::MAX_WALK_FILES,
        files::MAX_WALK_DEPTH,
        &CancellationToken::new(),
    )
    .unwrap();
    let rules = instructions::read_project_rules_with_mask(
        &d.0,
        &known,
        &[],
        RULES_BUDGET,
        true,
        &CancellationToken::new(),
    )
    .unwrap();

    let rs_matches =
        instructions::match_scoped_rules(&rules.scoped, &["src/auth/login.rs".to_string()]);
    let rs_paths: Vec<&str> = rs_matches.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(rs_paths.len(), instructions::MAX_SCOPED_MATCHES);
    assert_eq!(
        rs_paths,
        vec![
            ".claude/rules/01-valid.md",
            ".claude/rules/02-mixed.md",
            ".claude/rules/04-rust.md",
            ".claude/rules/05-rust.md",
        ]
    );

    let ts_matches = instructions::match_scoped_rules(&rules.scoped, &["web/app.ts".to_string()]);
    let ts_paths: Vec<&str> = ts_matches.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(ts_paths, vec![".claude/rules/07-web-only.md"]);

    // End-to-end warm Deep gather reuses cached Static.scoped precompiled matchers.
    let engine = ContextEngine::new();
    let req = request(
        &d.0,
        "fix verify_login_token in `src/auth/login.rs`",
        Level::Deep,
    );
    for pass in 0..2 {
        let block = engine.gather(&req, &CancellationToken::new()).unwrap();
        let scoped_ids: Vec<&str> = block
            .items
            .iter()
            .filter(|i| i.note.as_deref() == Some("path-scoped rule"))
            .map(|i| i.id.as_str())
            .collect();
        assert_eq!(
            scoped_ids,
            vec![
                "rules:.claude/rules/01-valid.md",
                "rules:.claude/rules/02-mixed.md",
                "rules:.claude/rules/04-rust.md",
                "rules:.claude/rules/05-rust.md",
            ],
            "pass {pass}"
        );
    }
}

#[test]
fn concurrent_warm_refreshes_do_not_block_on_trigram_read_lock() {
    let d = TempDir::new("concurrent_warm_rwlock");
    for i in 0..80 {
        let extra = if i % 10 == 0 {
            "concurrent_target_symbol"
        } else {
            "background_worker"
        };
        d.write(
            &format!("src/mod_{i:02}.rs"),
            &format!("pub fn fn_{i}() {{ let _ = \"{extra}\"; }}\n"),
        );
    }

    let engine = Arc::new(ContextEngine::new());
    let mut req = request(&d.0, "fix concurrent_target_symbol", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(
        cold.items.iter().any(|i| i.id.starts_with("file:src/mod_")),
        "cold gather must find matching files"
    );

    let cc_arc = engine.content_cache(&d.0);
    let hits_before = cc_arc.lock().unwrap().hits;

    // Hold a shared read lock on TrigramIndex while two concurrent clean warm refreshes run.
    // Holding a Mutex or taking an exclusive write lock across symlink_metadata would deadlock.
    let index_arc = engine.trigram_index(&d.0);
    let _read_guard = index_arc.read().unwrap();

    let (b1, b2) = std::thread::scope(|s| {
        let e1 = Arc::clone(&engine);
        let e2 = Arc::clone(&engine);
        let r1 = req.clone();
        let r2 = req.clone();
        let h1 = s.spawn(move || e1.gather(&r1, &CancellationToken::new()).unwrap());
        let h2 = s.spawn(move || e2.gather(&r2, &CancellationToken::new()).unwrap());
        (h1.join().unwrap(), h2.join().unwrap())
    });

    drop(_read_guard);

    let cold_ids: Vec<&str> = cold.items.iter().map(|i| i.id.as_str()).collect();
    let b1_ids: Vec<&str> = b1.items.iter().map(|i| i.id.as_str()).collect();
    let b2_ids: Vec<&str> = b2.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(b1_ids, cold_ids);
    assert_eq!(b2_ids, cold_ids);

    // Reverting to a fresh empty cache per refresh would leave hits unchanged (0).
    let hits_after = cc_arc.lock().unwrap().hits;
    assert!(
        hits_after > hits_before,
        "warm refreshes must serve unchanged candidates from ContentCache (before={hits_before}, after={hits_after})"
    );
}

#[test]
fn text_cache_lru_eviction_enforces_byte_cap_and_rejects_symlinks() {
    let stamp1 = FileStamp {
        modified: Some(std::time::UNIX_EPOCH + Duration::from_secs(10)),
        len: 20,
        is_symlink: false,
    };
    let stamp2 = FileStamp {
        modified: Some(std::time::UNIX_EPOCH + Duration::from_secs(20)),
        len: 20,
        is_symlink: false,
    };
    let sym_stamp = FileStamp {
        modified: Some(std::time::UNIX_EPOCH + Duration::from_secs(10)),
        len: 20,
        is_symlink: true,
    };

    // Each entry ("a" + 20 bytes + 64 overhead = 85 bytes). Cap of 180 bytes holds 2 entries, not 3.
    let mut cache = ContentCache::with_max_bytes(180);
    let body = Arc::<str>::from("01234567890123456789");
    assert!(cache.insert_raw("a".into(), stamp1, Arc::clone(&body)));
    assert!(cache.insert_raw("b".into(), stamp1, Arc::clone(&body)));
    assert!(cache.approx_bytes <= 180);
    assert_eq!(cache.entries.len(), 2);

    // Touch "a" so "b" becomes LRU.
    assert!(cache.get_raw("a", stamp1).is_some());

    // Inserting "c" must evict "b" (LRU) and keep "a" (MRU).
    assert!(cache.insert_raw("c".into(), stamp1, Arc::clone(&body)));
    assert!(cache.approx_bytes <= 180);
    assert!(cache.get_raw("a", stamp1).is_some());
    assert!(cache.get_raw("c", stamp1).is_some());
    assert!(cache.get_raw("b", stamp1).is_none());

    // Stale stamp lookup returns None and evicts the stale entry.
    assert!(cache.get_raw("a", stamp2).is_none());
    assert!(!cache.entries.contains_key("a"));

    // Symlink entries are never cached and evict any prior regular entry for that path.
    assert!(!cache.insert_raw("c".into(), sym_stamp, Arc::clone(&body)));
    assert!(!cache.entries.contains_key("c"));
    assert!(cache.get_raw("c", sym_stamp).is_none());
}

#[test]
fn warm_refresh_invalidates_text_cache_on_mtime_and_len_edits() {
    let d = TempDir::new("text_cache_invalidation");
    d.write("src/target.rs", "pub fn alpha_v1_marker() {}\n");

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "inspect `src/target.rs` alpha_v1_marker", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let b1 = engine.gather(&req, &cancel).unwrap();
    let body1 = &b1
        .items
        .iter()
        .find(|i| i.id == "file:src/target.rs")
        .unwrap()
        .content;
    assert!(body1.contains("alpha_v1_marker"));

    // Warm hit serves from ContentCache.
    let hits_before = engine.content_cache(&d.0).lock().unwrap().hits;
    let _ = engine.gather(&req, &cancel).unwrap();
    assert!(engine.content_cache(&d.0).lock().unwrap().hits > hits_before);

    // 1. Same-length edit with updated mtime must invalidate cache.
    std::thread::sleep(Duration::from_millis(25));
    d.write("src/target.rs", "pub fn alpha_v2_marker() {}\n");
    let mut req2 = request(&d.0, "inspect `src/target.rs` alpha_v2_marker", Level::Deep);
    req2.options = req.options.clone();
    let b2 = engine.gather(&req2, &cancel).unwrap();
    let body2 = &b2
        .items
        .iter()
        .find(|i| i.id == "file:src/target.rs")
        .unwrap()
        .content;
    assert!(body2.contains("alpha_v2_marker"), "got: {body2}");
    assert!(!body2.contains("alpha_v1_marker"));

    // 2. Different-length edit must invalidate cache even without waiting for mtime tick.
    d.write(
        "src/target.rs",
        "pub fn alpha_v3_longer_marker() { let _ = 12345; }\n",
    );
    let mut req3 = request(
        &d.0,
        "inspect `src/target.rs` alpha_v3_longer_marker",
        Level::Deep,
    );
    req3.options = req.options.clone();
    let b3 = engine.gather(&req3, &cancel).unwrap();
    let body3 = &b3
        .items
        .iter()
        .find(|i| i.id == "file:src/target.rs")
        .unwrap()
        .content;
    assert!(body3.contains("alpha_v3_longer_marker"), "got: {body3}");
    assert!(!body3.contains("alpha_v2_marker"));
}

#[cfg(unix)]
#[test]
fn warm_refresh_rejects_cached_file_replaced_with_refused_or_escaping_symlink() {
    let d = TempDir::new("symlink_swap_warm");
    d.write("src/alpha.rs", "pub fn secret_swap_marker() {}\n");
    d.write(
        ".env",
        &format!("API_KEY={FAKE_OPENAI}\nsecret_swap_marker\n"),
    );

    let outside = TempDir::new("symlink_swap_outside");
    outside.write("leak.txt", "OUTSIDE_LEAK_PAYLOAD secret_swap_marker\n");

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(
        &d.0,
        "fix secret_swap_marker in `src/alpha.rs`",
        Level::Deep,
    );
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    // Warm up caches with the regular file.
    let b1 = engine.gather(&req, &cancel).unwrap();
    assert!(b1.items.iter().any(|i| i.id == "file:src/alpha.rs"));
    assert!(
        engine
            .content_cache(&d.0)
            .lock()
            .unwrap()
            .entries
            .contains_key("src/alpha.rs")
    );

    // Swap cached regular file with a symlink pointing to .env (WITHOUT clear_cache).
    fs::remove_file(d.0.join("src/alpha.rs")).unwrap();
    std::os::unix::fs::symlink(d.0.join(".env"), d.0.join("src/alpha.rs")).unwrap();

    let b2 = engine.gather(&req, &cancel).unwrap();
    assert!(
        !b2.items.iter().any(|i| i.id == "file:src/alpha.rs"),
        "symlink to .env must be rejected on warm refresh"
    );
    assert!(!b2.to_xml().contains("sk-proj-abcdef"));
    assert!(
        !engine
            .content_cache(&d.0)
            .lock()
            .unwrap()
            .entries
            .contains_key("src/alpha.rs"),
        "symlink must evict previous regular file from ContentCache"
    );

    // Swap with a symlink escaping real_root (WITHOUT clear_cache).
    fs::remove_file(d.0.join("src/alpha.rs")).unwrap();
    std::os::unix::fs::symlink(outside.0.join("leak.txt"), d.0.join("src/alpha.rs")).unwrap();

    let b3 = engine.gather(&req, &cancel).unwrap();
    assert!(
        !b3.items.iter().any(|i| i.id == "file:src/alpha.rs"),
        "escaping symlink must be rejected on warm refresh"
    );
    assert!(!b3.to_xml().contains("OUTSIDE_LEAK_PAYLOAD"));
}

#[test]
fn clear_cache_clears_trigrams_text_cache_and_readers() {
    let d = TempDir::new("clear_all_caches");
    d.write("src/lib.rs", "pub fn clear_cache_probe() {}\n");

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix clear_cache_probe", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let _ = engine.gather(&req, &cancel).unwrap();
    assert!(!engine.cache.lock().unwrap().is_empty());
    assert!(!engine.trigrams.lock().unwrap().is_empty());
    assert!(!engine.contents.lock().unwrap().is_empty());
    assert!(!engine.readers.lock().unwrap().is_empty());

    engine.clear_cache();
    assert!(engine.cache.lock().unwrap().is_empty());
    assert!(engine.trigrams.lock().unwrap().is_empty());
    assert!(engine.contents.lock().unwrap().is_empty());
    assert!(engine.readers.lock().unwrap().is_empty());
}

fn build_static_for_test(root: &Path, opts: &Options, cancel: &CancellationToken) -> Arc<Static> {
    let (real_root, ignore_files, excludes) = prepare_static_excludes(root, opts);
    let git_listed = if opts.allow_git && git::has_git_marker(root) {
        git::git_files(root, cancel).unwrap()
    } else {
        None
    };
    Arc::new(
        finish_build_static(
            root,
            opts,
            git_listed.is_some(),
            git_listed,
            real_root,
            ignore_files,
            excludes,
            cancel,
        )
        .unwrap(),
    )
}

#[test]
fn cancellation_stops_warm_metadata_and_read_phases() {
    let d = TempDir::new("cancel_warm_phases");
    for i in 0..80 {
        d.write(
            &format!("src/file_{i:02}.rs"),
            &format!("pub fn cancel_probe_{i}() {{ let _ = \"cancel_probe_common\"; }}\n"),
        );
    }

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "fix cancel_probe_common", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let ok_cancel = CancellationToken::new();
    let st = build_static_for_test(&d.0, &req.options, &ok_cancel);
    let caches = RelevantCaches {
        index: engine.trigram_index(&d.0),
        bg_index: engine.bg_index(&d.0),
        contents: engine.content_cache(&d.0),
        reader: engine.reader_for(&d.0, &st.real_root),
        stats: Arc::clone(&engine.stats),
    };

    // Cold dirty path cancels immediately during metadata/read.
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(
        relevant_files(RelevanceInputs {
            root: &d.0,
            st: &st,
            caches: &caches,
            req: &req,
            level: Level::Deep,
            changed: &HashSet::new(),
            git_sync: None,
            cancel: &cancelled,
        })
        .is_err()
    );

    // Warm up, then verify cancelled token stops warm metadata scan.
    let _ = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &ok_cancel,
    })
    .unwrap();
    assert!(
        relevant_files(RelevanceInputs {
            root: &d.0,
            st: &st,
            caches: &caches,
            req: &req,
            level: Level::Deep,
            changed: &HashSet::new(),
            git_sync: None,
            cancel: &cancelled,
        })
        .is_err()
    );
}

#[test]
fn cancellation_aborts_warm_high_df_probing_without_reads() {
    let d = TempDir::new("cancel_high_df_probe");
    for i in 0..60 {
        d.write(
            &format!("src/item_{i:02}.rs"),
            &format!("pub fn f_{i}() {{ let _ = \"cancel_high_df_marker\"; }}\n"),
        );
    }

    let engine = ContextEngine::new();
    let ok = CancellationToken::new();
    let mut req = request(&d.0, "fix cancel_high_df_marker", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let st = build_static_for_test(&d.0, &req.options, &ok);
    let caches = RelevantCaches {
        index: engine.trigram_index(&d.0),
        bg_index: engine.bg_index(&d.0),
        contents: engine.content_cache(&d.0),
        reader: engine.reader_for(&d.0, &st.real_root),
        stats: Arc::clone(&engine.stats),
    };

    // Warm TrigramIndex, then evict ContentCache.
    let _ = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &ok,
    })
    .unwrap();
    caches.contents.lock().unwrap().entries.clear();
    caches.contents.lock().unwrap().order.clear();
    caches.contents.lock().unwrap().approx_bytes = 0;
    engine.stats.disk_reads.store(0, Ordering::Relaxed);

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(
        relevant_files(RelevanceInputs {
            root: &d.0,
            st: &st,
            caches: &caches,
            req: &req,
            level: Level::Deep,
            changed: &HashSet::new(),
            git_sync: None,
            cancel: &cancelled,
        })
        .is_err()
    );
    assert_eq!(engine.stats.disk_reads.load(Ordering::Relaxed), 0);
}

fn init_git_repo_with_files(tag: &str, count: usize) -> TempDir {
    let d = TempDir::new(tag);
    git(&d.0, &["init", "-b", "main"]);
    for i in 0..count {
        let marker = if i == 0 {
            "alpha_target_symbol"
        } else {
            "background_filler"
        };
        d.write(
            &format!("src/mod_{i:03}.rs"),
            &format!("pub fn f_{i}() {{ let _ = \"{marker}\"; }}\n"),
        );
    }
    git(&d.0, &["add", "."]);
    git(&d.0, &["commit", "-m", "initial"]);
    d
}

#[test]
fn warm_git_gather_clean_does_zero_stats() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("warm_git_clean_zero_stats", 80);
    let engine = ContextEngine::new();
    let mut req = request(&d.0, "fix alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(cold.items.iter().any(|i| i.id == "file:src/mod_000.rs"));
    assert!(
        engine.stats.stat_calls.load(Ordering::Relaxed) >= 80,
        "cold gather must stat the full pool"
    );

    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    let warm = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        0,
        "clean warm Git gather must perform zero symlink_metadata calls"
    );
    assert_eq!(
        engine.stats.disk_reads.load(Ordering::Relaxed),
        0,
        "clean warm Git gather must serve candidates from ContentCache"
    );
    let cold_ids: Vec<&str> = cold.items.iter().map(|i| i.id.as_str()).collect();
    let warm_ids: Vec<&str> = warm.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(warm_ids, cold_ids);
}

#[test]
fn warm_git_gather_tracks_dirty_edit_and_revert_to_head() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("warm_git_dirty_and_revert", 80);
    let engine = ContextEngine::new();
    let mut req = request(&d.0, "investigate unique_edited_token", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(!cold.items.iter().any(|i| i.id == "file:src/mod_042.rs"));

    // Edit one tracked file: warm gather should stat only that dirty file.
    d.write(
        "src/mod_042.rs",
        "pub fn f_42() { let _ = \"unique_edited_token\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_edit = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        1,
        "warm Git gather should stat only the single dirty file"
    );
    assert!(
        after_edit
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_042.rs"),
        "edited file must be discovered by keyword search"
    );

    // Revert the file in-place back to its HEAD content (simulating editor undo):
    // bump mtime beyond `.git/index` so any index-refreshing read-only git command
    // would deterministically rewrite `.git/index` on both Linux and Windows.
    // `.git/index` and `HEAD` must stay unchanged while `git status` becomes clean,
    // so `last_dirty_paths` triggers a single stat to restore clean indexed text.
    d.write(
        "src/mod_042.rs",
        "pub fn f_42() { let _ = \"background_filler\"; }\n",
    );
    let reverted_path = d.0.join("src/mod_042.rs");
    let bumped_mtime = std::time::SystemTime::now() + Duration::from_secs(2);
    fs::OpenOptions::new()
        .write(true)
        .open(&reverted_path)
        .unwrap()
        .set_modified(bumped_mtime)
        .unwrap();
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_revert = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        1,
        "reverted file must be statted once via last_dirty_paths"
    );
    assert!(
        !after_revert
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_042.rs"),
        "reverted file must no longer match removed token"
    );

    // Subsequent clean gather must drop back to zero stats.
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let _clean = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        0,
        "subsequent clean gather after revert must do zero stats"
    );
}

#[test]
fn warm_git_gather_handles_untracked_directory_collapse_and_removal() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("warm_git_untracked_dir", 80);
    // Create an untracked directory before cold gather so its files are in Static::files,
    // while `git status --untracked-files=normal` collapses it to `scratch/`.
    d.write(
        "scratch/a.rs",
        "pub fn a() { let _ = \"zebra_initial_content\"; }\n",
    );
    d.write(
        "scratch/b.rs",
        "pub fn b() { let _ = \"other_sibling_content\"; }\n",
    );

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "find quasar_updated_token", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(!cold.items.iter().any(|i| i.id == "file:scratch/a.rs"));

    // Edit inside collapsed untracked directory: only files under `scratch/` are statted.
    d.write(
        "scratch/a.rs",
        "pub fn a() { let _ = \"quasar_updated_token\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_edit = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        2,
        "only files under collapsed untracked directory `scratch/` should be statted"
    );
    assert!(
        after_edit.items.iter().any(|i| i.id == "file:scratch/a.rs"),
        "edit inside collapsed untracked directory must be indexed"
    );

    // Delete the untracked directory: `prev_dirty_prefixes` stats the 2 paths once and evicts them.
    fs::remove_dir_all(d.0.join("scratch")).unwrap();
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_delete = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        2,
        "deleted untracked directory paths must be statted once via prev_dirty_prefixes"
    );
    assert!(
        !after_delete
            .items
            .iter()
            .any(|i| i.id == "file:scratch/a.rs")
    );

    // While Static::files is still cached, only the 2 unindexed deleted paths are checked (never the 80 clean tracked files).
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let _clean = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.stat_calls.load(Ordering::Relaxed), 2);
}

#[cfg(unix)]
#[test]
fn warm_git_gather_detects_symlink_swap() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("warm_git_symlink_swap", 80);
    let outside = TempDir::new("warm_git_symlink_outside");
    outside.write(
        "secret.rs",
        "pub fn leaked() { let _ = \"escaped_symlink_token\"; }\n",
    );

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "inspect alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(cold.items.iter().any(|i| i.id == "file:src/mod_000.rs"));

    // Replace tracked regular file with a symlink pointing outside the workspace.
    let target_file = d.0.join("src/mod_000.rs");
    fs::remove_file(&target_file).unwrap();
    std::os::unix::fs::symlink(outside.0.join("secret.rs"), &target_file).unwrap();

    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_swap = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        1,
        "symlink swap on tracked file must be statted on fast path"
    );
    assert!(
        !after_swap
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_000.rs"),
        "escaping symlink must be evicted from index and excluded from results"
    );
}

#[test]
fn warm_git_gather_resyncs_on_commit_and_checkout() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("warm_git_commit_checkout", 80);
    git(&d.0, &["checkout", "-b", "feature"]);
    d.write(
        "src/mod_010.rs",
        "pub fn f_10() { let _ = \"branch_feature_token\"; }\n",
    );
    git(&d.0, &["add", "src/mod_010.rs"]);
    git(&d.0, &["commit", "-m", "feature commit"]);
    git(&d.0, &["checkout", "main"]);

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "check branch_feature_token", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let on_main = engine.gather(&req, &cancel).unwrap();
    assert!(!on_main.items.iter().any(|i| i.id == "file:src/mod_010.rs"));

    // Switch branch: HEAD changes -> fingerprint mismatch -> full resync.
    git(&d.0, &["checkout", "feature"]);
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let on_feature = engine.gather(&req, &cancel).unwrap();
    assert!(
        engine.stats.stat_calls.load(Ordering::Relaxed) >= 80,
        "branch switch must trigger a full-pool resync"
    );
    assert!(
        on_feature
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_010.rs"),
        "branch switch must index content from the checked-out branch"
    );

    // Next clean warm gather on feature does 0 stats.
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let _warm_feature = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.stat_calls.load(Ordering::Relaxed), 0);

    // New commit on feature: resolved ref changes -> fingerprint mismatch -> full resync.
    d.write(
        "src/mod_011.rs",
        "pub fn f_11() { let _ = \"committed_new_token\"; }\n",
    );
    git(&d.0, &["add", "src/mod_011.rs"]);
    git(&d.0, &["commit", "-m", "second feature commit"]);

    let mut req2 = request(&d.0, "check committed_new_token", Level::Deep);
    req2.options.mask_secrets = false;
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_commit = engine.gather(&req2, &cancel).unwrap();
    assert!(
        engine.stats.stat_calls.load(Ordering::Relaxed) >= 80,
        "git commit must invalidate fingerprint and trigger a full-pool resync"
    );
    assert!(
        after_commit
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_011.rs")
    );
}

#[test]
fn non_git_workspace_keeps_full_pool_stat_invalidation() {
    let d = TempDir::new("non_git_full_stat");
    for i in 0..80 {
        d.write(
            &format!("src/mod_{i:03}.rs"),
            &format!("pub fn f_{i}() {{ let _ = \"baseline_word\"; }}\n"),
        );
    }

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "find non_git_edited_word", Level::Deep);
    req.options.allow_git = true;
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(!cold.items.iter().any(|i| i.id == "file:src/mod_005.rs"));

    d.write(
        "src/mod_005.rs",
        "pub fn f_5() { let _ = \"non_git_edited_word\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let warm = engine.gather(&req, &cancel).unwrap();
    assert!(
        engine.stats.stat_calls.load(Ordering::Relaxed) >= 80,
        "non-Git workspace must continue performing full-pool metadata checks"
    );
    assert!(warm.items.iter().any(|i| i.id == "file:src/mod_005.rs"));
}

#[test]
fn concurrent_warm_git_refreshes_do_not_block_on_trigram_read_lock() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("concurrent_warm_git_rwlock", 80);
    let engine = Arc::new(ContextEngine::new());
    let mut req = request(&d.0, "fix alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(cold.items.iter().any(|i| i.id == "file:src/mod_000.rs"));

    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let index_arc = engine.trigram_index(&d.0);
    let _read_guard = index_arc.read().unwrap();

    let (b1, b2) = std::thread::scope(|s| {
        let e1 = Arc::clone(&engine);
        let e2 = Arc::clone(&engine);
        let r1 = req.clone();
        let r2 = req.clone();
        let h1 = s.spawn(move || e1.gather(&r1, &CancellationToken::new()).unwrap());
        let h2 = s.spawn(move || e2.gather(&r2, &CancellationToken::new()).unwrap());
        (h1.join().unwrap(), h2.join().unwrap())
    });

    drop(_read_guard);

    assert_eq!(engine.stats.stat_calls.load(Ordering::Relaxed), 0);
    let cold_ids: Vec<&str> = cold.items.iter().map(|i| i.id.as_str()).collect();
    let b1_ids: Vec<&str> = b1.items.iter().map(|i| i.id.as_str()).collect();
    let b2_ids: Vec<&str> = b2.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(b1_ids, cold_ids);
    assert_eq!(b2_ids, cold_ids);
}

fn init_monorepo_with_subdir_files(tag: &str, subdir: &str, count: usize) -> (TempDir, PathBuf) {
    let d = TempDir::new(tag);
    git(&d.0, &["init", "-b", "main"]);
    d.write(
        "packages/sibling/src/lib.rs",
        "pub fn sibling_fn() { let _ = \"sibling_baseline\"; }\n",
    );
    for i in 0..count {
        let marker = if i == 0 {
            "alpha_target_symbol"
        } else {
            "background_filler"
        };
        d.write(
            &format!("{subdir}/src/mod_{i:03}.rs"),
            &format!("pub fn f_{i}() {{ let _ = \"{marker}\"; }}\n"),
        );
    }
    git(&d.0, &["add", "."]);
    git(&d.0, &["commit", "-m", "initial"]);
    let workspace = d.0.join(subdir);
    (d, workspace)
}

#[test]
fn warm_git_subdir_clean_and_sibling_edit_do_zero_stats() {
    if !git_available() {
        return;
    }
    let (d, workspace) =
        init_monorepo_with_subdir_files("warm_git_subdir_clean_sibling", "packages/app", 40);
    let engine = ContextEngine::new();
    let mut req = request(&workspace, "fix alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(cold.items.iter().any(|i| i.id == "file:src/mod_000.rs"));
    assert!(
        engine.stats.stat_calls.load(Ordering::Relaxed) >= 40,
        "cold subdirectory gather must stat the full workspace pool"
    );

    // Clean warm gather inside subdirectory workspace does 0 stats and 0 disk reads.
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    let warm = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        0,
        "clean warm subdirectory gather must perform zero stat calls"
    );
    assert_eq!(
        engine.stats.disk_reads.load(Ordering::Relaxed),
        0,
        "clean warm subdirectory gather must serve candidates from ContentCache"
    );
    let cold_ids: Vec<&str> = cold.items.iter().map(|i| i.id.as_str()).collect();
    let warm_ids: Vec<&str> = warm.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(warm_ids, cold_ids);

    // Editing a sibling package outside the workspace must not trigger stats in `packages/app`.
    d.write(
        "packages/sibling/src/lib.rs",
        "pub fn sibling_fn() { let _ = \"alpha_target_symbol\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_sibling = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        0,
        "sibling-directory edit must not trigger stats inside subdirectory workspace"
    );
    assert!(
        after_sibling
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_000.rs")
    );
    assert!(!after_sibling.items.iter().any(|i| i.id.contains("sibling")));
}

#[test]
fn warm_git_subdir_tracks_unstaged_edit_and_revert_to_head() {
    if !git_available() {
        return;
    }
    let (d, workspace) =
        init_monorepo_with_subdir_files("warm_git_subdir_edit_revert", "packages/app", 40);
    let engine = ContextEngine::new();
    let mut req = request(&workspace, "investigate subdir_edited_token", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(!cold.items.iter().any(|i| i.id == "file:src/mod_021.rs"));

    // Unstaged edit inside subdirectory workspace: warm gather must stat only that 1 file.
    d.write(
        "packages/app/src/mod_021.rs",
        "pub fn f_21() { let _ = \"subdir_edited_token\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_edit = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        1,
        "warm subdirectory gather should stat only the single edited file"
    );
    let edited_item = after_edit
        .items
        .iter()
        .find(|i| i.id == "file:src/mod_021.rs")
        .expect("edited file in subdirectory workspace must be discovered");
    assert_eq!(edited_item.note.as_deref(), Some("changed file"));
    let status_item = after_edit
        .items
        .iter()
        .find(|i| i.id == "git:status")
        .expect("git:status item should be present");
    assert!(
        status_item.content.contains("packages/app/src/mod_021.rs"),
        "git:status display must keep repository-root paths"
    );

    // Revert in-place back to HEAD content with bumped mtime: last_dirty_paths stats it once.
    d.write(
        "packages/app/src/mod_021.rs",
        "pub fn f_21() { let _ = \"background_filler\"; }\n",
    );
    let reverted_path = d.0.join("packages/app/src/mod_021.rs");
    let bumped_mtime = std::time::SystemTime::now() + Duration::from_secs(2);
    fs::OpenOptions::new()
        .write(true)
        .open(&reverted_path)
        .unwrap()
        .set_modified(bumped_mtime)
        .unwrap();
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_revert = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        1,
        "reverted subdirectory file must be statted once via last_dirty_paths"
    );
    assert!(
        !after_revert
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_021.rs"),
        "reverted file must no longer match removed token"
    );

    // Subsequent clean gather must drop back to zero stats.
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let _clean = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        0,
        "subsequent clean subdirectory gather after revert must do zero stats"
    );
}

#[test]
fn warm_git_subdir_handles_untracked_child_directory() {
    if !git_available() {
        return;
    }
    let (d, workspace) =
        init_monorepo_with_subdir_files("warm_git_subdir_untracked_child", "packages/app", 40);
    // Untracked child directory inside the subdirectory workspace:
    // `git status --untracked-files=normal` reports `?? packages/app/scratch/`.
    d.write(
        "packages/app/scratch/a.rs",
        "pub fn a() { let _ = \"zebra_initial_content\"; }\n",
    );
    d.write(
        "packages/app/scratch/b.rs",
        "pub fn b() { let _ = \"other_sibling_content\"; }\n",
    );

    let engine = ContextEngine::new();
    let mut req = request(&workspace, "find quasar_updated_token", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(!cold.items.iter().any(|i| i.id == "file:scratch/a.rs"));

    // Edit inside untracked child dir: only the 2 files under `scratch/` are statted.
    d.write(
        "packages/app/scratch/a.rs",
        "pub fn a() { let _ = \"quasar_updated_token\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_edit = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        2,
        "only files under collapsed untracked child directory `scratch/` should be statted"
    );
    assert!(
        after_edit.items.iter().any(|i| i.id == "file:scratch/a.rs"),
        "edit inside untracked child directory must be indexed"
    );

    // Delete the untracked child directory: `prev_dirty_prefixes` stats the 2 paths once and evicts them.
    fs::remove_dir_all(d.0.join("packages/app/scratch")).unwrap();
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_delete = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        2,
        "deleted untracked child directory paths must be statted once via prev_dirty_prefixes"
    );
    assert!(
        !after_delete
            .items
            .iter()
            .any(|i| i.id == "file:scratch/a.rs")
    );
}

#[test]
fn warm_git_subdir_handles_untracked_parent_directory() {
    if !git_available() {
        return;
    }
    let d = TempDir::new("warm_git_subdir_untracked_parent");
    git(&d.0, &["init", "-b", "main"]);
    d.write("README.md", "# monorepo\n");
    git(&d.0, &["add", "README.md"]);
    git(&d.0, &["commit", "-m", "initial"]);

    // Create an untracked ancestor directory `untracked_pkg/app/` so `git status`
    // collapses the entire subtree to `?? untracked_pkg/`.
    let workspace = d.0.join("untracked_pkg/app");
    for i in 0..10 {
        d.write(
            &format!("untracked_pkg/app/src/mod_{i:02}.rs"),
            &format!("pub fn f_{i}() {{ let _ = \"nebula_baseline_body\"; }}\n"),
        );
    }

    let engine = ContextEngine::new();
    let mut req = request(&workspace, "find pulsar_updated_token", Level::Deep);
    req.options.mask_secrets = false;

    let cancel = CancellationToken::new();
    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(!cold.items.iter().any(|i| i.id == "file:src/mod_03.rs"));

    // Edit inside untracked ancestor directory: normalized prefix `""` forces statting workspace files.
    d.write(
        "untracked_pkg/app/src/mod_03.rs",
        "pub fn f_3() { let _ = \"pulsar_updated_token\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_edit = engine.gather(&req, &cancel).unwrap();
    assert!(
        engine.stats.stat_calls.load(Ordering::Relaxed) >= 10,
        "collapsed untracked parent directory must stat all workspace files"
    );
    assert!(
        after_edit
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_03.rs"),
        "edit inside untracked parent directory must be discovered"
    );

    // Revert the edit in-place while still untracked: must detect removal of token.
    d.write(
        "untracked_pkg/app/src/mod_03.rs",
        "pub fn f_3() { let _ = \"nebula_baseline_body\"; }\n",
    );
    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    let after_revert = engine.gather(&req, &cancel).unwrap();
    assert!(
        engine.stats.stat_calls.load(Ordering::Relaxed) >= 10,
        "collapsed untracked parent directory must keep statting workspace files"
    );
    assert!(
        !after_revert
            .items
            .iter()
            .any(|i| i.id == "file:src/mod_03.rs"),
        "reverted file inside untracked parent directory must no longer match removed token"
    );
}

#[test]
fn warm_clean_deep_and_max_gathers_skip_git_log_and_diff() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("warm_clean_skip_log_diff", 20);
    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();

    let mut deep_req = request(&d.0, "inspect alpha_target_symbol", Level::Deep);
    deep_req.options.mask_secrets = false;

    let cold = engine.gather(&deep_req, &cancel).unwrap();
    let cold_log = cold
        .items
        .iter()
        .find(|i| i.id == "git:log")
        .expect("cold gather must include git:log")
        .content
        .clone();
    assert!(cold.items.iter().any(|i| i.id == "git:status"));
    assert!(!cold.items.iter().any(|i| i.id == "git:diff"));
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 1);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 1);

    // Warm clean Level::Deep gather must reuse cached git_log and skip run_combined_diff.
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let warm_deep = engine.gather(&deep_req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 0);
    assert_eq!(
        warm_deep
            .items
            .iter()
            .find(|i| i.id == "git:log")
            .map(|i| i.content.as_str()),
        Some(cold_log.as_str())
    );
    assert!(warm_deep.items.iter().any(|i| i.id == "git:status"));
    assert!(!warm_deep.items.iter().any(|i| i.id == "git:diff"));

    // Warm clean Level::Max gather must also reuse cached git_log and skip run_combined_diff.
    let mut max_req = request(&d.0, "inspect alpha_target_symbol", Level::Max);
    max_req.options.mask_secrets = false;
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let warm_max = engine.gather(&max_req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 0);
    assert_eq!(
        warm_max
            .items
            .iter()
            .find(|i| i.id == "git:log")
            .map(|i| i.content.as_str()),
        Some(cold_log.as_str())
    );

    // Untracked-only changes have no tracked changes, so run_combined_diff stays skipped.
    d.write("untracked_only.rs", "pub fn tmp() {}\n");
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let warm_untracked = engine.gather(&deep_req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 0);
    assert!(!warm_untracked.items.iter().any(|i| i.id == "git:diff"));
}

#[test]
fn git_log_cache_invalidates_on_commit_and_branch_switch() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("git_log_cache_invalidation", 20);
    git(&d.0, &["checkout", "-b", "feature"]);
    d.write("src/mod_001.rs", "pub fn f_1() { let _ = \"feature\"; }\n");
    git(&d.0, &["add", "src/mod_001.rs"]);
    git(&d.0, &["commit", "-m", "feature branch commit"]);
    git(&d.0, &["checkout", "main"]);

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "inspect alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;
    let cancel = CancellationToken::new();

    let on_main = engine.gather(&req, &cancel).unwrap();
    let main_log = on_main
        .items
        .iter()
        .find(|i| i.id == "git:log")
        .unwrap()
        .content
        .clone();
    assert!(!main_log.contains("feature branch commit"));

    // New commit on main invalidates HEAD key -> git_log runs once, diff stays skipped on clean tree.
    d.write("src/mod_002.rs", "pub fn f_2() { let _ = \"main_v2\"; }\n");
    git(&d.0, &["add", "src/mod_002.rs"]);
    git(&d.0, &["commit", "-m", "second commit on main"]);
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let after_commit = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 1);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 0);
    let after_commit_log = after_commit
        .items
        .iter()
        .find(|i| i.id == "git:log")
        .unwrap()
        .content
        .clone();
    assert!(after_commit_log.contains("second commit on main"));

    // Subsequent clean gather hits the refreshed cache.
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let _warm_again = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 0);

    // Branch switch invalidates HEAD key -> git_log runs once, diff stays skipped on clean tree.
    git(&d.0, &["checkout", "feature"]);
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let on_feature = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 1);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 0);
    let feature_log = on_feature
        .items
        .iter()
        .find(|i| i.id == "git:log")
        .unwrap()
        .content
        .clone();
    assert!(feature_log.contains("feature branch commit"));
}

#[test]
fn git_log_cache_survives_git_add_and_dirty_diff_matches_fresh_engine() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("git_log_cache_git_add", 20);
    d.write(".mcp.json", r#"{"mcpServers":{"demo":{"command":"old"}}}"#);
    git(&d.0, &["add", ".mcp.json"]);
    git(&d.0, &["commit", "-m", "add mcp config"]);

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "inspect alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;
    let cancel = CancellationToken::new();

    let _cold = engine.gather(&req, &cancel).unwrap();
    let fp_before = git::GitStateFingerprint::capture(&d.0).expect("fingerprint before git add");

    // Modifying only a refused tracked file (agent config) keeps kept_tracked_entries == 0 -> diff skipped.
    d.write(
        ".mcp.json",
        r#"{"mcpServers":{"demo":{"command":"updated_mcp_cmd"}}}"#,
    );
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let only_refused = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.diff_calls.load(Ordering::Relaxed), 0);
    assert!(!only_refused.items.iter().any(|i| i.id == "git:diff"));

    // Modify and stage an eligible tracked file: index changes, but HEAD key does not.
    d.write(
        "src/mod_000.rs",
        "pub fn f_0() { let _ = \"alpha_target_symbol_staged_edit\"; }\n",
    );
    git(&d.0, &["add", "src/mod_000.rs"]);

    let fp_after = git::GitStateFingerprint::capture(&d.0).expect("fingerprint after git add");
    assert_ne!(
        fp_before, fp_after,
        "git add must change full fingerprint (index_stamp)"
    );
    assert_eq!(
        fp_before.head_key(),
        fp_after.head_key(),
        "git add must not change GitHeadKey"
    );

    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    engine.stats.diff_calls.store(0, Ordering::Relaxed);
    let warm_dirty = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.git_log_calls.load(Ordering::Relaxed),
        0,
        "git add must preserve cached git_log"
    );
    assert_eq!(
        engine.stats.diff_calls.load(Ordering::Relaxed),
        1,
        "eligible tracked change must run combined diff once"
    );

    let warm_diff = warm_dirty
        .items
        .iter()
        .find(|i| i.id == "git:diff")
        .expect("dirty tree must include git:diff")
        .content
        .clone();
    assert!(warm_diff.contains("alpha_target_symbol_staged_edit"));
    assert!(!warm_diff.contains("updated_mcp_cmd"));

    // Output must match a cold uncached ContextEngine on the same dirty tree.
    let fresh_engine = ContextEngine::new();
    let fresh_dirty = fresh_engine.gather(&req, &cancel).unwrap();
    let fresh_diff = fresh_dirty
        .items
        .iter()
        .find(|i| i.id == "git:diff")
        .expect("fresh engine must include git:diff")
        .content
        .clone();
    assert_eq!(warm_diff, fresh_diff);
}

#[test]
fn git_log_cache_cleared_and_pruned() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("git_log_cache_prune", 10);
    let engine = ContextEngine::new();
    let mut req = request(&d.0, "inspect alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;
    let cancel = CancellationToken::new();

    let _cold = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.git_logs.lock().unwrap().len(), 1);
    assert_eq!(engine.prune_expired(), 0);
    assert_eq!(engine.git_logs.lock().unwrap().len(), 1);

    let removed = engine.prune_older_than(Duration::ZERO);
    assert!(removed >= 3);
    assert!(engine.git_logs.lock().unwrap().is_empty());

    // Repopulate and verify clear_cache empties git_logs too.
    engine.stats.git_log_calls.store(0, Ordering::Relaxed);
    let _refetched = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.git_log_calls.load(Ordering::Relaxed), 1);
    assert_eq!(engine.git_logs.lock().unwrap().len(), 1);

    engine.clear_cache();
    assert!(engine.git_logs.lock().unwrap().is_empty());
}

#[test]
#[ignore = "synthetic 10k-file benchmark; run with --release --ignored --nocapture"]
fn bench_warm_git_gather_10k_files() {
    if !git_available() {
        return;
    }
    const TOTAL_FILES: usize = 10_000;
    const ITERS: usize = 15;
    let d = TempDir::new("bench_warm_git_10k");
    git(&d.0, &["init", "-b", "main"]);
    for dir_idx in 0..50 {
        let dir = d.0.join(format!("src/pkg_{dir_idx:02}"));
        fs::create_dir_all(&dir).unwrap();
        for file_idx in 0..200 {
            let n = dir_idx * 200 + file_idx;
            let marker = if n % 1000 == 0 {
                "bench_target_symbol"
            } else {
                "ordinary_module_body"
            };
            fs::write(
                dir.join(format!("mod_{file_idx:03}.rs")),
                format!("pub fn fn_{n}() {{ let _ = \"{marker}\"; }}\n"),
            )
            .unwrap();
        }
    }
    git(&d.0, &["add", "."]);
    git(&d.0, &["commit", "-m", "initial 10k files"]);

    let engine = ContextEngine::new();
    let mut req = request(&d.0, "refactor bench_target_symbol", Level::Deep);
    req.options.mask_secrets = false;
    let cancel = CancellationToken::new();

    // Cold gather to warm Static, TrigramIndex, and ContentCache.
    let _cold = engine.gather(&req, &cancel).unwrap();

    let measure = |label: &str| {
        let mut samples = Vec::with_capacity(ITERS);
        let mut stats = Vec::with_capacity(ITERS);
        for _ in 0..ITERS {
            engine.stats.stat_calls.store(0, Ordering::Relaxed);
            let t0 = Instant::now();
            let block = engine.gather(&req, &cancel).unwrap();
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            assert!(block.items.iter().any(|i| i.id.starts_with("file:src/")));
            samples.push(elapsed_ms);
            stats.push(engine.stats.stat_calls.load(Ordering::Relaxed));
        }
        samples.sort_by(f64::total_cmp);
        let p50 = samples[samples.len() / 2];
        let p95 = samples[(samples.len() * 95) / 100];
        let avg_stats = stats.iter().sum::<usize>() as f64 / stats.len() as f64;
        eprintln!(
            "[bench_10k] {label}: files={TOTAL_FILES} iters={ITERS} p50={p50:.2}ms p95={p95:.2}ms stat_calls_avg={avg_stats:.1}"
        );
    };

    measure("0_dirty");

    for k in 0..5 {
        d.write(
            &format!("src/pkg_00/mod_{k:03}.rs"),
            &format!("pub fn fn_{k}() {{ let _ = \"bench_target_symbol dirty_{k}\"; }}\n"),
        );
    }
    // One warm-up gather after editing so dirty files are indexed and we measure steady-state warm gathers.
    let _ = engine.gather(&req, &cancel).unwrap();
    measure("5_dirty");
}

#[test]
fn as_material_neutralizes_structural_tags_and_preserves_other_angles() {
    assert_eq!(
        format::as_material("<item>a</item>"),
        "&lt;item>a&lt;/item>"
    );
    assert_eq!(
        format::as_material("<Item kind=\"x\">mixed</ITEM> <PROJECT_CONTEXT></ReQuEsT>"),
        "&lt;Item kind=\"x\">mixed&lt;/ITEM> &lt;PROJECT_CONTEXT>&lt;/ReQuEsT>"
    );
    assert_eq!(format::as_material("<item<item>"), "&lt;item&lt;item>");
    assert_eq!(
        format::as_material("<item_extra> <request2> <project_context_v2>"),
        "<item_extra> <request2> <project_context_v2>"
    );
    assert_eq!(
        format::as_material("fn f<T>(x: Vec<T>) -> <div>"),
        "fn f<T>(x: Vec<T>) -> <div>"
    );
}

#[test]
fn detect_stack_makefile_targets_handle_assignments_double_colon_dots_crlf_and_eof() {
    let d = TempDir::new("stack_make_targets");
    d.write(
        "Makefile",
        concat!(
            "CC:=gcc\r\n",
            "CFLAGS := -O2\r\n",
            ".PHONY: all build test\r\n",
            ".DEFAULT_GOAL: build\r\n",
            "all:: build test\r\n",
            "build:\r\n",
            "\tcargo build\r\n",
            "test:\n",
            "fmt:\n",
            "lint:",
        ),
    );

    let known = vec!["Makefile".to_string()];
    let stack = stack::detect_stack_with_mask(&d.0, &known, &[], false);
    assert_eq!(
        stack.text.as_deref(),
        Some("Makefile targets: all, build, test, fmt, lint")
    );
}

#[test]
fn max_content_df_matches_content_scores_cutoff() {
    assert_eq!(relevance::max_content_df(0), 20);
    assert_eq!(relevance::max_content_df(100), 20);
    assert_eq!(relevance::max_content_df(400), 20);
    assert_eq!(relevance::max_content_df(401), 20);
    assert_eq!(relevance::max_content_df(419), 20);
    assert_eq!(relevance::max_content_df(420), 21);
    assert_eq!(relevance::max_content_df(2000), 100);
}

#[test]
fn high_df_target_is_pruned_with_bounded_disk_reads() {
    let d = TempDir::new("high_df_pruning_reads");
    for i in 0..120 {
        d.write(
            &format!("src/mod_{i:03}.rs"),
            &format!("pub fn worker_{i}() {{ let _ = \"common_state_token\"; }}\n"),
        );
    }
    d.write(
        "src/rare_a.rs",
        "pub fn rare_needle_alpha() { let _ = 1; }\n",
    );
    d.write(
        "src/rare_b.rs",
        "pub fn rare_needle_alpha_helper() { let _ = 2; }\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(
        &d.0,
        "fix common_state_token and rare_needle_alpha",
        Level::Deep,
    );
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let st = build_static_for_test(&d.0, &req.options, &cancel);
    let caches = RelevantCaches {
        index: engine.trigram_index(&d.0),
        bg_index: engine.bg_index(&d.0),
        contents: engine.content_cache(&d.0),
        reader: engine.reader_for(&d.0, &st.real_root),
        stats: Arc::clone(&engine.stats),
    };

    // Cold pass warms TrigramIndex.
    let _ = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &cancel,
    })
    .unwrap();

    // Evict ContentCache to simulate a large repo where hot cache doesn't hold all files.
    caches.contents.lock().unwrap().entries.clear();
    caches.contents.lock().unwrap().order.clear();
    caches.contents.lock().unwrap().approx_bytes = 0;
    engine.stats.disk_reads.store(0, Ordering::Relaxed);

    let (items, _) = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &cancel,
    })
    .unwrap();

    let reads = engine.stats.disk_reads.load(Ordering::Relaxed);
    let max_df = relevance::max_content_df(st.files.len());
    // At most (max_df + 1) probe reads for the high-DF target + 2 reads for the rare target.
    assert!(
        reads <= max_df + 1 + 2,
        "expected bounded disk_reads <= {}, got {reads}",
        max_df + 1 + 2
    );
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert!(ids.contains(&"file:src/rare_a.rs"), "got: {ids:?}");
    assert!(ids.contains(&"file:src/rare_b.rs"), "got: {ids:?}");
}

#[test]
fn high_df_probing_preserves_hot_content_cache_entries() {
    let d = TempDir::new("high_df_cache_preserve");
    let filler = "x".repeat(1024);
    for i in 0..50 {
        d.write(
            &format!("src/noise_{i:02}.rs"),
            &format!("pub fn noise_{i}() {{ let _ = \"common_evict_probe\"; /* {filler} */ }}\n"),
        );
    }
    d.write("src/hot_keep.rs", "pub fn unrelated_hot_file() {}\n");

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "inspect common_evict_probe", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let st = build_static_for_test(&d.0, &req.options, &cancel);
    let small_cache = Arc::new(Mutex::new(ContentCache::with_max_bytes(4096)));
    let caches = RelevantCaches {
        index: engine.trigram_index(&d.0),
        bg_index: engine.bg_index(&d.0),
        contents: Arc::clone(&small_cache),
        reader: engine.reader_for(&d.0, &st.real_root),
        stats: Arc::clone(&engine.stats),
    };

    // Cold pass indexes all files into TrigramIndex.
    let _ = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &cancel,
    })
    .unwrap();

    // Seed small ContentCache with only the hot file.
    {
        let mut cc = small_cache.lock().unwrap();
        cc.entries.clear();
        cc.order.clear();
        cc.approx_bytes = 0;
        let hot_stamp = file_stamp(&d.0.join("src/hot_keep.rs")).unwrap();
        assert!(cc.insert_raw(
            "src/hot_keep.rs".to_string(),
            hot_stamp,
            Arc::from("pub fn unrelated_hot_file() {}\n"),
        ));
    }

    // Warm pass probes common_evict_probe (> max_df) from disk and must not evict hot_keep.rs.
    let _ = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &cancel,
    })
    .unwrap();

    let cc = small_cache.lock().unwrap();
    assert!(
        cc.entries.contains_key("src/hot_keep.rs"),
        "hot ContentCache entry was evicted by high-DF probing"
    );
    assert_eq!(
        cc.entries.len(),
        1,
        "probe reads for pruned high-DF target must not insert into ContentCache"
    );
}

#[test]
fn trigram_false_positives_do_not_drop_rare_keyword() {
    let d = TempDir::new("trigram_fp_survival");
    // Contains all trigrams of `zxqk_rare_pair` without containing the substring itself.
    for i in 0..40 {
        d.write(
            &format!("src/fp_{i:02}.rs"),
            &format!("pub fn fp_{i}() {{ let _ = \"zxqk_r k_rare_p e_pair\"; }}\n"),
        );
    }
    d.write(
        "src/true_hit_a.rs",
        "pub fn zxqk_rare_pair() { let _ = 1; }\n",
    );
    d.write(
        "src/true_hit_b.rs",
        "pub fn call_zxqk_rare_pair() { zxqk_rare_pair(); }\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix zxqk_rare_pair", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let st = build_static_for_test(&d.0, &req.options, &cancel);
    let caches = RelevantCaches {
        index: engine.trigram_index(&d.0),
        bg_index: engine.bg_index(&d.0),
        contents: engine.content_cache(&d.0),
        reader: engine.reader_for(&d.0, &st.real_root),
        stats: Arc::clone(&engine.stats),
    };

    // Cold pass warms TrigramIndex.
    let (cold_items, _) = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &cancel,
    })
    .unwrap();
    // Confirm TrigramIndex indeed returned > max_df candidates (including false positives).
    let trigram_cands = caches
        .index
        .read()
        .unwrap()
        .query_candidates("zxqk_rare_pair");
    assert!(
        trigram_cands.len() > relevance::max_content_df(st.files.len()),
        "expected > max_df trigram candidates, got {}",
        trigram_cands.len()
    );

    let cold_ids: Vec<&str> = cold_items.iter().map(|i| i.id.as_str()).collect();
    assert!(cold_ids.contains(&"file:src/true_hit_a.rs"), "{cold_ids:?}");
    assert!(cold_ids.contains(&"file:src/true_hit_b.rs"), "{cold_ids:?}");

    // Warm pass with evicted ContentCache must still keep the true matches after probing.
    caches.contents.lock().unwrap().entries.clear();
    caches.contents.lock().unwrap().order.clear();
    caches.contents.lock().unwrap().approx_bytes = 0;

    let (warm_items, _) = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &cancel,
    })
    .unwrap();
    let warm_ids: Vec<&str> = warm_items.iter().map(|i| i.id.as_str()).collect();
    assert!(warm_ids.contains(&"file:src/true_hit_a.rs"), "{warm_ids:?}");
    assert!(warm_ids.contains(&"file:src/true_hit_b.rs"), "{warm_ids:?}");
}

#[test]
fn overflow_paths_remain_searchable_per_target() {
    let d = TempDir::new("trigram_overflow_per_target");
    d.write("src/other.rs", "pub fn unrelated_fn() {}\n");
    d.write(
        "src/overflow_rare.rs",
        "pub fn overflow_unique_marker() { let _ = 42; }\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix overflow_unique_marker", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let st = build_static_for_test(&d.0, &req.options, &cancel);
    let caches = RelevantCaches {
        index: engine.trigram_index(&d.0),
        bg_index: engine.bg_index(&d.0),
        contents: engine.content_cache(&d.0),
        reader: engine.reader_for(&d.0, &st.real_root),
        stats: Arc::clone(&engine.stats),
    };

    // Simulate a TrigramIndex already at its byte budget so dirty files fall into overflow_paths.
    caches.index.write().unwrap().approx_bytes = MAX_TRIGRAM_INDEX_BYTES;

    let (items, _) = relevant_files(RelevanceInputs {
        root: &d.0,
        st: &st,
        caches: &caches,
        req: &req,
        level: Level::Deep,
        changed: &HashSet::new(),
        git_sync: None,
        cancel: &cancel,
    })
    .unwrap();

    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert!(
        ids.contains(&"file:src/overflow_rare.rs"),
        "overflow_paths entry must remain in per-target candidates; got: {ids:?}"
    );
}

#[test]
fn extract_trigrams_matches_reference_across_ascii_and_unicode() {
    fn reference_trigrams(text: &str) -> Vec<u64> {
        let chars: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
        let mut tris: Vec<u64> = chars
            .windows(3)
            .map(|w| ((w[0] as u64) << 42) | ((w[1] as u64) << 21) | (w[2] as u64))
            .collect();
        tris.sort_unstable();
        tris.dedup();
        tris
    }

    let mixed_source = format!(
        "{SESSION_TS}\n// Resumo — ação… Straße İSTANBUL 😀\nfn parse_tokens(input: &str) -> usize {{ input.len() }}\n"
    );
    let cases = [
        // Pure ASCII
        "abc",
        "AbCdEf",
        "aaaaaa",
        "fn validate_session(token: &str) -> bool { !token.is_empty() }",
        // Mixed UTF-8 source files
        SESSION_TS,
        mixed_source.as_str(),
        // Multi-character lowercase expansion (U+0130 -> 'i' + '\u{0307}')
        "İSTANBUL",
        "İa",
        "aİ",
        "İ",
        "prefix İSTANBUL suffix",
        // Sharp s
        "Straße",
        "straße",
        "ß",
        "aßb",
        // Accented punctuation
        "ação — resumo…",
        "CAFÉ — RÉSUMÉ… (v2)",
        // Short strings under 3 characters (including multi-byte >= 3 bytes)
        "",
        "a",
        "ab",
        "—",
        "éé",
        "😀",
        "😀a",
        "€€",
        // Multi-byte sequences >= 3 characters
        "😀😁😂",
        "日本語テスト",
    ];

    for case in cases {
        let mut actual = cache::extract_trigrams(case);
        actual.sort_unstable();
        let expected = reference_trigrams(case);
        assert_eq!(
            actual,
            expected,
            "trigram mismatch for input {case:?} (bytes={})",
            case.len()
        );
    }
}

#[test]
fn extract_trigrams_short_multibyte_returns_empty() {
    for short in ["", "a", "ab", "İ", "—", "éé", "😀", "😀a", "€€"] {
        assert!(
            cache::extract_trigrams(short).is_empty(),
            "expected no trigrams for short input {short:?} (bytes={})",
            short.len()
        );
    }
}

#[test]
fn trigram_index_queries_mixed_utf8_and_unicode_expansion() {
    let mut index = TrigramIndex::default();
    let stamp = FileStamp {
        modified: None,
        len: 128,
        is_symlink: false,
    };
    let doc = "fn main() { /* İSTANBUL — Straße: ação — resumo… */ }\n";
    assert!(index.upsert_trigrams("src/unicode.rs".into(), stamp, cache::extract_trigrams(doc)));

    for needle in ["İSTANBUL", "i\u{0307}stan", "straße", "AÇÃO —", "resumo…"] {
        assert_eq!(
            index.query_candidates(needle),
            vec!["src/unicode.rs".to_string()],
            "expected TrigramIndex to match needle {needle:?}"
        );
    }
}

#[test]
#[ignore = "microbenchmark manual: cargo test -p promptlens-core --release bench_relevance_scoring_and_scanning -- --ignored --nocapture"]
fn bench_relevance_scoring_and_scanning() {
    const NUM_PATHS: usize = 5_000;
    const SCORE_ITERS: usize = 50;
    const SCAN_ITERS: usize = 100;

    let files: Vec<String> = (0..NUM_PATHS)
        .map(|i| match i % 5 {
            0 => format!(
                "crates/service_{:02}/src/handlers/auth_token_{i:04}.rs",
                i % 20
            ),
            1 => format!("Packages/WebApp/Components/SessionModal_{i:04}.tsx"),
            2 => format!("src/auth/middleware/rate_limit_{i:04}.ts"),
            3 => format!("tests/integration/billing_invoice_{i:04}.test.ts"),
            _ => format!("docs/specs/observability_trace_{i:04}.md"),
        })
        .collect();

    let keywords: Vec<relevance::Weighted> = [
        ("auth", 5),
        ("session", 5),
        ("src/auth/middleware", 4),
        ("token", 4),
        ("invoice", 3),
        ("handler", 3),
        ("modal", 2),
        ("rate_limit", 2),
        ("observability", 2),
        ("billing", 1),
        ("trace", 1),
        ("refresh", 1),
    ]
    .into_iter()
    .map(|(w, wt)| relevance::Weighted::new(w, wt))
    .collect();

    let content: HashMap<String, f64> = files
        .iter()
        .step_by(25)
        .enumerate()
        .map(|(i, p)| (p.clone(), 1.5 + (i % 10) as f64))
        .collect();
    let changed: HashSet<String> = files.iter().step_by(500).cloned().collect();

    // Warm up
    let warm = relevance::score_files(&files, &keywords, &content, &changed, false);
    assert!(!warm.is_empty());

    let mut score_samples = Vec::with_capacity(SCORE_ITERS);
    let mut score_checksum = 0usize;
    for _ in 0..SCORE_ITERS {
        let t0 = Instant::now();
        let scored = relevance::score_files(&files, &keywords, &content, &changed, false);
        score_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        score_checksum += scored.len();
    }
    score_samples.sort_by(f64::total_cmp);
    let score_p50 = score_samples[score_samples.len() / 2];
    let score_p95 = score_samples[(score_samples.len() * 95) / 100];

    // Build a ~200 KB buffer with occasional hits and mixed-case lines.
    let mut buf = String::with_capacity(205_000);
    let mut line_idx = 0usize;
    while buf.len() < 200_000 {
        if line_idx.is_multiple_of(47) {
            buf.push_str(
                "    let result = validate_SessionToken(ctx, req_id); // SessionToken hit\n",
            );
        } else {
            buf.push_str(
                "    let value = compute_metrics_payload(state, timestamp, counter, flags);\n",
            );
        }
        line_idx += 1;
    }
    let matcher = LineMatcher::new("sessiontoken");

    // Warm up
    let expected_hits = buf.lines().filter(|l| matcher.matches(l)).count();
    assert_eq!(matcher.count_matching_lines(&buf), expected_hits);

    let mut scan_samples = Vec::with_capacity(SCAN_ITERS);
    let mut scan_checksum = 0usize;
    for _ in 0..SCAN_ITERS {
        let t0 = Instant::now();
        let count = matcher.count_matching_lines(&buf);
        scan_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        scan_checksum += count;
    }
    scan_samples.sort_by(f64::total_cmp);
    let scan_p50 = scan_samples[scan_samples.len() / 2];
    let scan_p95 = scan_samples[(scan_samples.len() * 95) / 100];

    eprintln!(
        "[bench_relevance] score_files (5000 paths, 12 kw): p50={score_p50:.3}ms p95={score_p95:.3}ms checksum={score_checksum}"
    );
    eprintln!(
        "[bench_relevance] line_scan (200KB buffer): p50={scan_p50:.3}ms p95={scan_p95:.3}ms checksum={scan_checksum}"
    );
}

#[test]
fn feature_pointer_selects_active_spec_on_main_without_merging() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join(".specify")).unwrap();
    fs::create_dir_all(root.join("specs/001-alpha")).unwrap();
    fs::create_dir_all(root.join("specs/002-beta")).unwrap();
    fs::write(
        root.join(".specify/feature.json"),
        r#"{"feature_directory":"specs/002-beta"}"#,
    )
    .unwrap();
    fs::write(root.join("specs/001-alpha/spec.md"), "ALPHA_SPEC").unwrap();
    fs::write(root.join("specs/001-alpha/plan.md"), "ALPHA_PLAN").unwrap();
    fs::write(root.join("specs/002-beta/spec.md"), "BETA_SPEC").unwrap();
    fs::write(root.join("specs/002-beta/plan.md"), "BETA_PLAN").unwrap();
    fs::write(root.join("specs/002-beta/tasks.md"), "BETA_TASKS").unwrap();

    let known = vec![
        "specs/001-alpha/spec.md".to_string(),
        "specs/001-alpha/plan.md".to_string(),
        "specs/002-beta/spec.md".to_string(),
        "specs/002-beta/plan.md".to_string(),
        "specs/002-beta/tasks.md".to_string(),
    ];
    let (items, masked) = ecosystem::find_branch_specs_with_mask(root, "main", &known, 4, true);
    assert_eq!(masked, 0);
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "spec:specs/002-beta/spec.md",
            "spec:specs/002-beta/plan.md",
            "spec:specs/002-beta/tasks.md",
        ]
    );

    let engine = ContextEngine::new();
    let req = request(root, "implementar beta", Level::Deep);
    let res = engine.gather(&req, &CancellationToken::new()).unwrap();
    let joined: String = res
        .items
        .iter()
        .map(|i| i.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("BETA_SPEC"));
    assert!(joined.contains("BETA_PLAN"));
    assert!(joined.contains("BETA_TASKS"));
    assert!(!joined.contains("ALPHA_SPEC"));
    assert!(!joined.contains("ALPHA_PLAN"));
}

#[test]
fn feature_pointer_overrides_branch_inference_without_merging() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join(".specify")).unwrap();
    fs::create_dir_all(root.join("specs/001-alpha")).unwrap();
    fs::create_dir_all(root.join("specs/002-beta")).unwrap();
    fs::write(
        root.join(".specify/feature.json"),
        r#"{"feature_directory":"specs/002-beta"}"#,
    )
    .unwrap();
    fs::write(root.join("specs/001-alpha/spec.md"), "ALPHA_SPEC").unwrap();
    fs::write(root.join("specs/002-beta/spec.md"), "BETA_SPEC").unwrap();

    let known = vec![
        "specs/001-alpha/spec.md".to_string(),
        "specs/002-beta/spec.md".to_string(),
    ];
    let (items, _) =
        ecosystem::find_branch_specs_with_mask(root, "feat/001-alpha", &known, 4, true);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "spec:specs/002-beta/spec.md");
    assert!(items[0].content.contains("BETA_SPEC"));
}

#[test]
fn feature_pointer_absent_preserves_branch_and_openspec_behavior() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("openspec/changes/003-gamma")).unwrap();
    fs::write(
        root.join("openspec/changes/003-gamma/spec.md"),
        "OPENSPEC_GAMMA",
    )
    .unwrap();

    let known = vec!["openspec/changes/003-gamma/spec.md".to_string()];
    let (items, _) =
        ecosystem::find_branch_specs_with_mask(root, "feat/003-gamma", &known, 4, true);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "spec:openspec/changes/003-gamma/spec.md");
    assert!(items[0].content.contains("OPENSPEC_GAMMA"));
}

#[test]
fn feature_pointer_rejects_invalid_json_traversal_and_absolute_paths_without_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join(".specify")).unwrap();
    fs::create_dir_all(root.join("specs/001-alpha")).unwrap();
    fs::write(root.join("specs/001-alpha/spec.md"), "ALPHA_SPEC").unwrap();
    let known = vec!["specs/001-alpha/spec.md".to_string()];

    let invalid_payloads = [
        "{bad json",
        r#"{"feature_directory":"../outside"}"#,
        r#"{"feature_directory":"specs/../outside"}"#,
        r#"{"feature_directory":"/etc/passwd"}"#,
        r#"{"feature_directory":"C:\\Windows\\System32"}"#,
        r#"{"feature_directory":"openspec/changes/001-alpha"}"#,
        r#"{"other":"value"}"#,
    ];

    for payload in invalid_payloads {
        fs::write(root.join(".specify/feature.json"), payload).unwrap();
        let (items, _) =
            ecosystem::find_branch_specs_with_mask(root, "feat/001-alpha", &known, 4, true);
        assert!(
            items.is_empty(),
            "expected no silent fallback for invalid pointer: {payload}"
        );
    }
}

#[test]
fn feature_pointer_rejects_symlink_escape_when_supported() {
    let outer = tempfile::tempdir().unwrap();
    fs::write(outer.path().join("spec.md"), "OUTSIDE_SECRET").unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join(".specify")).unwrap();
    fs::create_dir_all(root.join("specs")).unwrap();
    fs::write(
        root.join(".specify/feature.json"),
        r#"{"feature_directory":"specs/escaped"}"#,
    )
    .unwrap();

    let link_path = root.join("specs/escaped");
    #[cfg(unix)]
    let link_res = std::os::unix::fs::symlink(outer.path(), &link_path);
    #[cfg(windows)]
    let link_res = std::os::windows::fs::symlink_dir(outer.path(), &link_path);

    if let Err(e) = link_res {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            return;
        }
        panic!("unexpected symlink error: {e}");
    }

    let known = vec!["specs/escaped/spec.md".to_string()];
    let (items, _) = ecosystem::find_branch_specs_with_mask(root, "main", &known, 4, true);
    assert!(items.is_empty());
}

#[test]
fn feature_pointer_masks_secrets_and_enforces_file_limit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join(".specify")).unwrap();
    fs::create_dir_all(root.join("specs/004-sec")).unwrap();
    fs::write(
        root.join(".specify/feature.json"),
        r#"{"feature_directory":"specs/004-sec"}"#,
    )
    .unwrap();

    let secret = "sk-proj-1234567890abcdef1234567890abcdef";
    fs::write(
        root.join("specs/004-sec/spec.md"),
        format!("api_key={secret}"),
    )
    .unwrap();
    fs::write(root.join("specs/004-sec/plan.md"), "PLAN").unwrap();
    fs::write(root.join("specs/004-sec/design.md"), "DESIGN").unwrap();
    fs::write(root.join("specs/004-sec/tasks.md"), "TASKS").unwrap();
    fs::write(root.join("specs/004-sec/data-model.md"), "DATA_MODEL").unwrap();

    let known = vec![
        "specs/004-sec/spec.md".to_string(),
        "specs/004-sec/plan.md".to_string(),
        "specs/004-sec/design.md".to_string(),
        "specs/004-sec/tasks.md".to_string(),
        "specs/004-sec/data-model.md".to_string(),
    ];
    let (items, masked) = ecosystem::find_branch_specs_with_mask(root, "main", &known, 4, true);
    assert_eq!(items.len(), 4);
    assert!(masked >= 1);
    assert!(!items[0].content.contains(secret));
}

#[test]
fn cold_aho_corasick_scan_matches_warm_trigram_query_for_ascii_unicode_and_redactions() {
    let d = TempDir::new("cold_scan_parity_ascii_unicode");
    for i in 0..145 {
        d.write(
            &format!("src/mod_{i:03}.rs"),
            &format!("pub fn filler_{i}() {{ let _ = {i}; }}\n"),
        );
    }
    // Overlapping ASCII targets (`token` is a substring of `validate_token`) + secret redaction.
    d.write(
        "src/auth_validator.rs",
        &format!(
            "pub fn VALIDATE_TOKEN() -> &'static str {{\n    let key = \"{FAKE_OPENAI}\";\n    key\n}}\n"
        ),
    );
    // Standalone shorter ASCII target (`token`).
    d.write(
        "src/token_store.rs",
        "pub fn load_token_entry() -> usize {\n    // handles Token lookup\n    42\n}\n",
    );
    // Non-ASCII Unicode targets (`café` and `übersicht`).
    d.write(
        "src/i18n_panel.rs",
        "// Exibe o CAFÉ e a ÜBERSICHT do painel\npub fn render_resumo() {}\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix validate_token token café übersicht", Level::Deep);
    req.options.allow_git = false;

    let cold = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.cold_direct_scans.load(Ordering::Relaxed),
        1,
        "cold gather above threshold must use direct Aho-Corasick scan"
    );
    assert_eq!(
        engine.stats.sync_trigram_upserts.load(Ordering::Relaxed),
        0,
        "cold gather must not run synchronous trigram upserts on request thread"
    );
    assert_eq!(
        engine.stats.bg_index_spawns.load(Ordering::Relaxed),
        1,
        "cold gather must spawn one background TrigramIndex worker"
    );

    let cold_ids: Vec<&str> = cold.items.iter().map(|i| i.id.as_str()).collect();
    assert!(
        cold_ids.contains(&"file:src/auth_validator.rs"),
        "{cold_ids:?}"
    );
    assert!(
        cold_ids.contains(&"file:src/token_store.rs"),
        "{cold_ids:?}"
    );
    assert!(cold_ids.contains(&"file:src/i18n_panel.rs"), "{cold_ids:?}");
    assert!(cold.secrets_masked >= 1);
    assert!(!cold.to_xml().contains(FAKE_OPENAI));

    assert!(
        engine.wait_for_bg_index(&d.0, Duration::from_secs(10)),
        "background TrigramIndex build did not finish in time"
    );

    engine.stats.cold_direct_scans.store(0, Ordering::Relaxed);
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    engine.stats.redactions.store(0, Ordering::Relaxed);

    let warm = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.cold_direct_scans.load(Ordering::Relaxed),
        0,
        "warm gather after background build must query TrigramIndex"
    );
    assert_eq!(
        engine.stats.disk_reads.load(Ordering::Relaxed),
        0,
        "warm gather should reuse ContentCache"
    );
    assert_eq!(
        engine.stats.redactions.load(Ordering::Relaxed),
        0,
        "warm gather should reuse cached redactions"
    );
    assert_eq!(warm.items, cold.items);
    assert_eq!(warm.secrets_masked, cold.secrets_masked);
    assert_eq!(warm.to_xml(), cold.to_xml());
}

#[test]
fn cold_scan_high_df_target_probing_matches_warm_trigram_query() {
    let d = TempDir::new("cold_scan_high_df");
    for i in 0..145 {
        let body = if i < 60 {
            format!("pub fn noisy_{i}() {{ let _ = \"common_cold_noise\"; }}\n")
        } else {
            format!("pub fn quiet_{i}() {{ let _ = {i}; }}\n")
        };
        d.write(&format!("src/mod_{i:03}.rs"), &body);
    }
    d.write(
        "src/rare_alpha.rs",
        "pub fn rare_cold_beacon() -> usize { 1 }\n",
    );
    d.write(
        "src/rare_beta.rs",
        "pub fn call_rare_cold_beacon() -> usize { rare_cold_beacon() }\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(
        &d.0,
        "fix common_cold_noise and rare_cold_beacon",
        Level::Deep,
    );
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let cold = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.cold_direct_scans.load(Ordering::Relaxed), 1);
    assert_eq!(engine.stats.sync_trigram_upserts.load(Ordering::Relaxed), 0);

    let cold_ids: Vec<&str> = cold.items.iter().map(|i| i.id.as_str()).collect();
    assert!(cold_ids.contains(&"file:src/rare_alpha.rs"), "{cold_ids:?}");
    assert!(cold_ids.contains(&"file:src/rare_beta.rs"), "{cold_ids:?}");

    assert!(engine.wait_for_bg_index(&d.0, Duration::from_secs(10)));

    // Evict ContentCache to exercise warm high-DF probing from TrigramIndex.
    engine.contents.lock().unwrap().clear();
    engine.stats.cold_direct_scans.store(0, Ordering::Relaxed);
    engine.stats.disk_reads.store(0, Ordering::Relaxed);

    let warm = engine.gather(&req, &cancel).unwrap();
    assert_eq!(engine.stats.cold_direct_scans.load(Ordering::Relaxed), 0);
    assert_eq!(warm.items, cold.items);
    let max_df = relevance::max_content_df(cold.files.len());
    let reads = engine.stats.disk_reads.load(Ordering::Relaxed);
    assert!(
        reads <= max_df + 1 + 2,
        "expected bounded warm high-DF reads <= {}, got {reads}",
        max_df + 1 + 2
    );
}

#[test]
fn bg_trigram_index_respects_max_bytes_and_overflow_stays_searchable() {
    let d = TempDir::new("bg_trigram_overflow");
    for i in 0..145 {
        d.write(
            &format!("src/mod_{i:03}.rs"),
            &format!(
                "pub fn mod_fn_{i:03}() {{ let s = \"distinct_payload_{i:03}_alpha_beta_gamma\"; }}\n"
            ),
        );
    }
    d.write(
        "src/zzz_overflow_last.rs",
        "pub fn unique_overflow_beacon() -> usize { 777 }\n",
    );

    let engine = ContextEngine::new();
    let budget = 8 * 1024;
    engine.trigram_index(&d.0).write().unwrap().max_bytes = budget;

    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix unique_overflow_beacon", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let cold = engine.gather(&req, &cancel).unwrap();
    assert!(
        cold.items
            .iter()
            .any(|i| i.id == "file:src/zzz_overflow_last.rs")
    );
    assert_eq!(engine.stats.bg_index_spawns.load(Ordering::Relaxed), 1);

    assert!(engine.wait_for_bg_index(&d.0, Duration::from_secs(10)));

    {
        let idx = engine.trigram_index(&d.0);
        let guard = idx.read().unwrap();
        assert!(
            guard.approx_bytes <= budget,
            "background TrigramIndex exceeded budget: {} > {budget}",
            guard.approx_bytes
        );
        assert!(
            guard.budget_exhausted,
            "expected budget_exhausted flag when TrigramIndex hits byte cap"
        );
    }

    // Subsequent gather must still find the overflowed file and not loop spawning bg builds.
    let second = engine.gather(&req, &cancel).unwrap();
    assert!(
        second
            .items
            .iter()
            .any(|i| i.id == "file:src/zzz_overflow_last.rs")
    );
    assert_eq!(
        engine.stats.bg_index_spawns.load(Ordering::Relaxed),
        1,
        "saturated TrigramIndex must not repeatedly spawn background rebuilds"
    );
}

#[test]
fn clear_cache_and_prune_cancel_inflight_bg_index() {
    let d = TempDir::new("bg_index_cancel_clear_prune");
    for i in 0..145 {
        d.write(
            &format!("src/mod_{i:03}.rs"),
            &format!("pub fn cancel_test_fn_{i:03}() {{ let _ = {i}; }}\n"),
        );
    }
    d.write(
        "src/target.rs",
        "pub fn cancel_bg_probe_symbol() -> usize { 1 }\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix cancel_bg_probe_symbol", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    // Hold a read lock on the old TrigramIndex so the background worker cannot commit yet.
    let (old_idx, old_bg) = engine.trigram_entry(&d.0);
    let read_guard = old_idx.read().unwrap();

    let first = engine.gather(&req, &cancel).unwrap();
    assert!(first.items.iter().any(|i| i.id == "file:src/target.rs"));
    assert_eq!(engine.stats.bg_index_spawns.load(Ordering::Relaxed), 1);

    // clear_cache cancels and orphans the old background build before it can commit.
    engine.clear_cache();
    assert!(old_bg.is_cancelled());
    drop(read_guard);
    assert!(old_bg.wait_idle(Duration::from_secs(10)));
    assert!(
        old_idx.read().unwrap().docs.is_empty(),
        "cancelled background build must not commit into old TrigramIndex"
    );
    assert!(engine.trigrams.lock().unwrap().is_empty());

    // Now verify prune_older_than(Duration::ZERO) also cancels an in-flight background build.
    let (prune_idx, prune_bg) = engine.trigram_entry(&d.0);
    let read_guard2 = prune_idx.read().unwrap();

    let second = engine.gather(&req, &cancel).unwrap();
    assert!(second.items.iter().any(|i| i.id == "file:src/target.rs"));
    assert_eq!(engine.stats.bg_index_spawns.load(Ordering::Relaxed), 2);

    let removed = engine.prune_older_than(Duration::ZERO);
    assert!(removed >= 1);
    assert!(prune_bg.is_cancelled());
    drop(read_guard2);
    assert!(prune_bg.wait_idle(Duration::from_secs(10)));
    assert!(
        prune_idx.read().unwrap().docs.is_empty(),
        "pruned background build must not commit into evicted TrigramIndex"
    );
}

#[test]
fn cold_scan_deduplicates_bg_worker_and_does_not_block_on_inflight_build() {
    let d = TempDir::new("cold_scan_dedup_nonblocking");
    for i in 0..145 {
        d.write(
            &format!("src/mod_{i:03}.rs"),
            &format!("pub fn dedup_fn_{i:03}() {{ let _ = {i}; }}\n"),
        );
    }
    d.write(
        "src/needle.rs",
        "pub fn dedup_nonblocking_symbol() -> usize { 99 }\n",
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix dedup_nonblocking_symbol", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    // Pre-cancelled token aborts without spawning background indexing.
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(engine.gather(&req, &cancelled).is_err());
    assert_eq!(engine.stats.bg_index_spawns.load(Ordering::Relaxed), 0);

    // Hold a read lock on TrigramIndex so the first background worker stays in-flight.
    let (idx_arc, bg_arc) = engine.trigram_entry(&d.0);
    let read_guard = idx_arc.read().unwrap();

    let first = engine.gather(&req, &cancel).unwrap();
    assert!(first.items.iter().any(|i| i.id == "file:src/needle.rs"));
    assert_eq!(engine.stats.cold_direct_scans.load(Ordering::Relaxed), 1);
    assert_eq!(engine.stats.bg_index_spawns.load(Ordering::Relaxed), 1);

    // Second gather while bg build is still in-flight must NOT block and NOT spawn a second worker,
    // and should serve file contents from ContentCache without disk reads.
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    let second = engine.gather(&req, &cancel).unwrap();
    assert_eq!(second.items, first.items);
    assert_eq!(engine.stats.cold_direct_scans.load(Ordering::Relaxed), 2);
    assert_eq!(
        engine.stats.bg_index_spawns.load(Ordering::Relaxed),
        1,
        "must not spawn duplicate background worker while one is in-flight"
    );
    assert_eq!(
        engine.stats.disk_reads.load(Ordering::Relaxed),
        0,
        "second cold scan while bg build is in-flight should reuse ContentCache"
    );

    drop(read_guard);
    assert!(bg_arc.wait_idle(Duration::from_secs(10)));
    assert!(
        !idx_arc.read().unwrap().docs.is_empty(),
        "background build must commit once read lock is released"
    );
}

#[test]
fn unindexable_large_file_records_stamp_and_avoids_warm_cold_scan_loop() {
    let d = TempDir::new("unindexable_large_no_loop");
    let padding =
        "// padding line to cross cold scan dirty bytes threshold on first gather\n".repeat(180);
    for i in 0..30 {
        let content = if i == 0 {
            format!("pub fn unindexable_loop_beacon() -> usize {{ 42 }}\n{padding}")
        } else {
            format!("pub fn helper_{i:02}() -> usize {{ {i} }}\n{padding}")
        };
        d.write(&format!("src/mod_{i:02}.rs"), &content);
    }

    // 600 KiB extensionless file containing NUL bytes (enters pool, rejected by read_text).
    let mut blob = vec![b'A'; 600 * 1024];
    blob[16] = 0;
    let blob_path = d.0.join("data/opaque_blob");
    fs::create_dir_all(blob_path.parent().unwrap()).unwrap();
    fs::write(&blob_path, &blob).unwrap();

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix unindexable_loop_beacon", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let first = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.cold_direct_scans.load(Ordering::Relaxed),
        1,
        "initial gather above dirty-bytes threshold must run one cold scan"
    );
    assert_eq!(
        engine.stats.bg_index_spawns.load(Ordering::Relaxed),
        1,
        "initial cold gather must spawn one background TrigramIndex build"
    );
    assert!(first.items.iter().any(|i| i.id == "file:src/mod_00.rs"));
    assert!(!first.items.iter().any(|i| i.id == "file:data/opaque_blob"));

    assert!(
        engine.wait_for_bg_index(&d.0, Duration::from_secs(10)),
        "background TrigramIndex build did not finish in time"
    );

    {
        let idx = engine.trigram_index(&d.0);
        let guard = idx.read().unwrap();
        assert!(
            guard.path_to_id.contains_key("data/opaque_blob"),
            "unindexable non-symlink file stamp must be recorded in TrigramIndex"
        );
        assert!(
            !guard
                .query_candidates("AAA")
                .iter()
                .any(|p| p == "data/opaque_blob"),
            "unindexable file entry must not appear in TrigramIndex postings"
        );
    }

    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    for round in 1..=2 {
        let warm = engine.gather(&req, &cancel).unwrap();
        assert_eq!(
            engine.stats.cold_direct_scans.load(Ordering::Relaxed),
            1,
            "warm gather #{round} must not trigger another cold scan"
        );
        assert_eq!(
            engine.stats.bg_index_spawns.load(Ordering::Relaxed),
            1,
            "warm gather #{round} must not spawn another background index build"
        );
        assert_eq!(
            engine.stats.disk_reads.load(Ordering::Relaxed),
            0,
            "warm gather #{round} must not re-read unchanged unindexable files"
        );
        assert_eq!(warm.items, first.items);
    }
}

#[test]
fn warm_git_fast_path_skips_stat_for_unchanged_unindexable_file() {
    if !git_available() {
        return;
    }
    let d = init_git_repo_with_files("warm_git_unindexable_zero_stats", 30);
    let mut blob = vec![b'B'; 600 * 1024];
    blob[8] = 0;
    let blob_path = d.0.join("data/binary_fixture");
    fs::create_dir_all(blob_path.parent().unwrap()).unwrap();
    fs::write(&blob_path, &blob).unwrap();
    git(&d.0, &["add", "data/binary_fixture"]);
    git(&d.0, &["commit", "-m", "add binary fixture"]);

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix alpha_target_symbol", Level::Deep);
    req.options.mask_secrets = false;

    let first = engine.gather(&req, &cancel).unwrap();
    assert!(first.items.iter().any(|i| i.id == "file:src/mod_000.rs"));
    assert!(engine.wait_for_bg_index(&d.0, Duration::from_secs(10)));

    engine.stats.stat_calls.store(0, Ordering::Relaxed);
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    engine.stats.cold_direct_scans.store(0, Ordering::Relaxed);
    engine.stats.bg_index_spawns.store(0, Ordering::Relaxed);

    let warm = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.stat_calls.load(Ordering::Relaxed),
        0,
        "warm Git fast-path must skip symlink_metadata for unchanged unindexable files"
    );
    assert_eq!(engine.stats.disk_reads.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.cold_direct_scans.load(Ordering::Relaxed), 0);
    assert_eq!(engine.stats.bg_index_spawns.load(Ordering::Relaxed), 0);
    assert_eq!(warm.items, first.items);
}

#[test]
fn editing_large_valid_text_file_uses_incremental_index_dirty_files() {
    let d = TempDir::new("edit_large_text_incremental");
    for i in 0..20 {
        d.write(
            &format!("src/mod_{i:02}.rs"),
            &format!("pub fn small_fn_{i:02}() -> usize {{ {i} }}\n"),
        );
    }
    let filler =
        "// large generated source filler line for testing capped dirty bytes\n".repeat(9500);
    assert!(filler.len() >= 600 * 1024);
    d.write(
        "src/large_generated.rs",
        &format!("pub fn initial_large_symbol() -> usize {{ 1 }}\n{filler}"),
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix initial_large_symbol", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let initial = engine.gather(&req, &cancel).unwrap();
    assert!(
        initial
            .items
            .iter()
            .any(|i| i.id == "file:src/large_generated.rs")
    );
    assert!(engine.wait_for_bg_index(&d.0, Duration::from_secs(10)));

    // Edit the single 600 KiB valid text file with a new symbol and changed length.
    d.write(
        "src/large_generated.rs",
        &format!(
            "pub fn edited_large_incremental_beacon() -> usize {{ 2 }}\n// extra line\n{filler}"
        ),
    );

    engine.stats.cold_direct_scans.store(0, Ordering::Relaxed);
    engine.stats.bg_index_spawns.store(0, Ordering::Relaxed);
    engine
        .stats
        .sync_trigram_upserts
        .store(0, Ordering::Relaxed);

    let mut req2 = request(&d.0, "fix edited_large_incremental_beacon", Level::Deep);
    req2.options.allow_git = false;
    req2.options.mask_secrets = false;

    let updated = engine.gather(&req2, &cancel).unwrap();
    assert_eq!(
        engine.stats.cold_direct_scans.load(Ordering::Relaxed),
        0,
        "editing a single 600 KiB text file must not trigger a full cold scan"
    );
    assert_eq!(
        engine.stats.bg_index_spawns.load(Ordering::Relaxed),
        0,
        "editing a single 600 KiB text file must not spawn a background rebuild"
    );
    assert_eq!(
        engine.stats.sync_trigram_upserts.load(Ordering::Relaxed),
        1,
        "editing a single 600 KiB text file must update only that file incrementally"
    );
    assert!(
        updated
            .items
            .iter()
            .any(|i| i.id == "file:src/large_generated.rs"),
        "edited large text file must be returned as a relevant match"
    );
}

#[test]
fn replacing_nul_byte_file_with_valid_text_indexes_and_matches() {
    let d = TempDir::new("replace_nul_with_text");
    d.write("src/other.rs", "pub fn unrelated_fn() -> usize { 1 }\n");
    let mut nul_payload = vec![b'X'; 4096];
    nul_payload[10] = 0;
    let target_path = d.0.join("src/switchable_file");
    fs::create_dir_all(target_path.parent().unwrap()).unwrap();
    fs::write(&target_path, &nul_payload).unwrap();

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "fix replaced_nul_beacon", Level::Deep);
    req.options.allow_git = false;
    req.options.mask_secrets = false;

    let first = engine.gather(&req, &cancel).unwrap();
    assert!(
        !first
            .items
            .iter()
            .any(|i| i.id == "file:src/switchable_file")
    );

    // Warm gather while still NUL-byte must not re-read it.
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    let _warm = engine.gather(&req, &cancel).unwrap();
    assert_eq!(
        engine.stats.disk_reads.load(Ordering::Relaxed),
        0,
        "unchanged NUL-byte file stamp must prevent repeated disk reads"
    );

    // Replace with valid UTF-8 text (different byte length guarantees FileStamp change).
    d.write(
        "src/switchable_file",
        "pub fn replaced_nul_beacon() -> usize { 999 }\n",
    );

    let after = engine.gather(&req, &cancel).unwrap();
    assert!(
        after
            .items
            .iter()
            .any(|i| i.id == "file:src/switchable_file"),
        "replacing a previously NUL-byte file with valid text must invalidate its stamp and match"
    );
}

#[test]
fn expanded_binary_extensions_are_excluded_by_is_candidate() {
    let new_exts = [
        "sqlite3", "pb", "onnx", "parquet", "wav", "flac", "ogg", "tar", "xz", "zst", "apk", "dex",
        "class", "rlib", "icns", "avif",
    ];
    for ext in new_exts {
        let lower = format!("assets/fixture.{ext}");
        let upper = format!("assets/fixture.{}", ext.to_ascii_uppercase());
        assert!(
            files::is_binary_path(&lower),
            "{lower} should be recognized as binary"
        );
        assert!(
            files::is_binary_path(&upper),
            "{upper} should be recognized as binary (case-insensitive)"
        );
        assert!(
            !relevance::is_candidate(&lower),
            "{lower} should be excluded by is_candidate"
        );
        assert!(
            !relevance::is_candidate(&upper),
            "{upper} should be excluded by is_candidate"
        );
    }
}

#[test]
#[ignore]
fn bench_cold_aho_corasick_vs_warm_trigram_repo() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cancel = CancellationToken::new();
    let req = request(
        &repo_root,
        "optimize ContextEngine gather and git_diff secret redaction",
        Level::Deep,
    );

    let mut cold_ms = Vec::new();
    let mut cold_ref_xml = String::new();
    for _ in 0..5 {
        let engine = ContextEngine::new();
        let t0 = Instant::now();
        let block = engine.gather(&req, &cancel).unwrap();
        let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(engine.stats.cold_direct_scans.load(Ordering::Relaxed), 1);
        assert_eq!(engine.stats.sync_trigram_upserts.load(Ordering::Relaxed), 0);
        if cold_ref_xml.is_empty() {
            cold_ref_xml = block.to_xml();
        }
        cold_ms.push(elapsed);
        engine.clear_cache();
    }
    cold_ms.sort_by(|a, b| a.total_cmp(b));

    let warm_engine = ContextEngine::new();
    let cold_block = warm_engine.gather(&req, &cancel).unwrap();
    assert!(warm_engine.wait_for_bg_index(&repo_root, Duration::from_secs(30)));
    warm_engine
        .stats
        .cold_direct_scans
        .store(0, Ordering::Relaxed);

    let mut warm_ms = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        let block = warm_engine.gather(&req, &cancel).unwrap();
        let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(
            warm_engine.stats.cold_direct_scans.load(Ordering::Relaxed),
            0
        );
        assert_eq!(block.items, cold_block.items);
        warm_ms.push(elapsed);
    }
    warm_ms.sort_by(|a, b| a.total_cmp(b));

    eprintln!(
        "BENCH prompt-lens Level::Deep (5 runs): cold median={:.2} ms (min={:.2}, max={:.2}, all={cold_ms:?}) | warm median={:.2} ms (min={:.2}, max={:.2}, all={warm_ms:?})",
        cold_ms[2], cold_ms[0], cold_ms[4], warm_ms[2], warm_ms[0], warm_ms[4]
    );
}

#[test]
fn ephemeral_mention_file_resolves_at_basic_level_and_redacts_secrets() {
    let d = sample_project();
    let secret = concat!("sk-", "proj-1234567890abcdefghijklmnop");
    d.write(
        "src/config.ts",
        &format!("export const apiKey = \"{secret}\";\nexport const timeout = 5000;\n"),
    );

    let mut req = request(&d.0, "inspect config", Level::Basic);
    req.ephemeral_mentions = vec![EphemeralMention::File("src/config.ts".to_owned())];
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    let item = block
        .items
        .iter()
        .find(|i| i.id == "mention:file:src/config.ts")
        .expect("mentioned file should resolve at Level::Basic");
    assert_eq!(item.kind, "mention");
    assert!(item.content.contains("timeout = 5000"));
    assert!(
        !item.content.contains(secret),
        "secret must be redacted: {}",
        item.content
    );
    assert!(item.secrets_masked >= 1);
}

#[test]
fn ephemeral_mention_blocks_sensitive_and_traversal_paths() {
    let d = sample_project();
    d.write(".env", "DB_PASS=super-secret-value\n");
    d.write("CLAUDE.local.md", "private notes\n");
    d.write("assets/logo.png", "not-text");

    let mut req = request(&d.0, "check secrets", Level::Standard);
    req.ephemeral_mentions = vec![
        EphemeralMention::File(".env".to_owned()),
        EphemeralMention::File("../outside.txt".to_owned()),
        EphemeralMention::File("CLAUDE.local.md".to_owned()),
        EphemeralMention::File("assets/logo.png".to_owned()),
    ];
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    assert!(
        block.items.iter().all(|i| i.kind != "mention"),
        "blocked mentions must never be included: {:?}",
        block.items.iter().map(|i| &i.id).collect::<Vec<_>>()
    );
}

#[test]
fn ephemeral_mention_folder_lists_and_skips_sensitive_children() {
    let d = sample_project();
    d.write(
        "src/auth/login.ts",
        "export function login() { return true; }\n",
    );
    d.write("src/auth/.env", "TOKEN=should-never-appear\n");

    let mut req = request(&d.0, "review auth folder", Level::Standard);
    req.ephemeral_mentions = vec![EphemeralMention::Folder("src/auth".to_owned())];
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    let item = block
        .items
        .iter()
        .find(|i| i.id == "mention:folder:src/auth")
        .expect("mentioned folder should resolve");
    assert_eq!(item.kind, "mention");
    assert!(item.content.contains("src/auth/login.ts"));
    assert!(!item.content.contains(".env"));
    assert!(!item.content.contains("should-never-appear"));
}

#[test]
fn ephemeral_mention_git_diff_resolves_at_standard_level() {
    if !git_available() {
        return;
    }
    let d = sample_project();
    git(&d.0, &["init", "-q", "-b", "main"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "init"]);
    d.write("src/auth/session.ts", "export const changed = 42;\n");

    let mut req = request(&d.0, "check diff", Level::Standard);
    req.ephemeral_mentions = vec![EphemeralMention::GitDiff];
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    let item = block
        .items
        .iter()
        .find(|i| i.id == "mention:git-diff")
        .expect("@git-diff should resolve at Level::Standard");
    assert_eq!(item.kind, "mention");
    assert!(item.content.contains("changed = 42"));
}

#[test]
fn ephemeral_mention_outranks_auto_files_in_budget() {
    assert!(format::priority("mention") < format::priority("file"));
    assert!(format::priority("mention") < format::priority("git"));
    assert!(format::priority("mention") < format::priority("tree"));
}

#[test]
fn compress_code_extracts_rust_ts_python_signatures_and_labels_compressed() {
    let d = TempDir::new("compress_rust_ts_py");
    d.write(
        "src/auth_service.rs",
        r#"use std::collections::HashMap;

pub struct AuthSession {
    pub user_id: String,
}

pub fn verify_auth_token(token: &str) -> Result<AuthSession, String> {
    let mut cache = HashMap::new();
    cache.insert("raw_body_marker_rs", token.to_string());
    if token.is_empty() {
        return Err("empty".into());
    }
    Ok(AuthSession { user_id: token.to_string() })
}
"#,
    );
    d.write(
        "src/auth_client.ts",
        r#"import { fetchJson } from "./http";

export interface AuthTokenPayload {
    sub: string;
}

export class AuthClient {
    async verifyAuthToken(token: string): Promise<AuthTokenPayload> {
        const internalMarker = "raw_body_marker_ts";
        return fetchJson(token + internalMarker);
    }
}
"#,
    );
    d.write(
        "src/auth_worker.py",
        r#"from typing import Optional

class AuthWorker:
    def verify_auth_token(self, token: str) -> Optional[str]:
        secret_body = "raw_body_marker_py"
        if not token:
            return None
        return token + secret_body
"#,
    );

    let mut req = request(&d.0, "verify_auth_token auth", Level::Deep);
    req.options.compress_code = true;
    req.options.mask_secrets = false;
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    let rs = block
        .items
        .iter()
        .find(|i| i.id == "file:src/auth_service.rs")
        .expect("rust file should be included");
    assert!(rs.note.as_deref().unwrap_or("").contains("compressed"));
    assert!(rs.content.contains("use std::collections::HashMap;"));
    assert!(rs.content.contains("pub struct AuthSession"));
    assert!(rs.content.contains(
        "pub fn verify_auth_token(token: &str) -> Result<AuthSession, String> { /* ... */ }"
    ));
    assert!(!rs.content.contains("raw_body_marker_rs"));

    let ts = block
        .items
        .iter()
        .find(|i| i.id == "file:src/auth_client.ts")
        .expect("ts file should be included");
    assert!(ts.note.as_deref().unwrap_or("").contains("compressed"));
    assert!(ts.content.contains("export interface AuthTokenPayload"));
    assert!(ts.content.contains("export class AuthClient"));
    assert!(
        ts.content.contains(
            "async verifyAuthToken(token: string): Promise<AuthTokenPayload> { /* ... */ }"
        )
    );
    assert!(!ts.content.contains("raw_body_marker_ts"));

    let py = block
        .items
        .iter()
        .find(|i| i.id == "file:src/auth_worker.py")
        .expect("python file should be included");
    assert!(py.note.as_deref().unwrap_or("").contains("compressed"));
    assert!(py.content.contains("from typing import Optional"));
    assert!(py.content.contains("class AuthWorker:"));
    assert!(
        py.content
            .contains("def verify_auth_token(self, token: str) -> Optional[str]: ...")
    );
    assert!(!py.content.contains("raw_body_marker_py"));
}

#[test]
fn compress_code_redacts_secrets_before_ast_compression_and_preserves_counts() {
    let d = TempDir::new("compress_redaction_order");
    d.write("src/unrelated.rs", "pub fn noop() {}\n");
    let fake_key_a = "AKIAIOSFODNN7EXAMPLE";
    let fake_key_b = "ghp_1234567890abcdefghijklmnopqrstuvwxyz";
    d.write(
        "src/billing_sync.rs",
        &format!(
            r#"pub const PRIMARY_AWS_KEY: &str = "{fake_key_a}";

pub fn sync_billing_token() -> String {{
    let token = "{fake_key_b}";
    token.to_string()
}}
"#
        ),
    );

    let mut req = request(&d.0, "billing_sync sync_billing_token", Level::Deep);
    req.options.compress_code = true;
    req.options.mask_secrets = true;
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    let item = block
        .items
        .iter()
        .find(|i| i.id == "file:src/billing_sync.rs")
        .expect("file should be included");
    assert!(item.note.as_deref().unwrap_or("").contains("compressed"));
    assert!(!item.content.contains(fake_key_a));
    assert!(!item.content.contains(fake_key_b));
    assert!(item.content.contains("PRIMARY_AWS_KEY"));
    assert!(secrets::contains_redaction_marker(&item.content));
    assert!(item.secrets_masked >= 2);
    assert_eq!(item.masked_secrets.len(), item.secrets_masked);
}

#[test]
fn compress_code_falls_back_cleanly_for_unsupported_and_malformed_files() {
    let d = TempDir::new("compress_fallback");
    d.write("src/unrelated.rs", "pub fn noop() {}\n");
    d.write(
        "docs/quasar_notes.md",
        "# Architecture\nDetails about quasar_fallback_keyword in docs.\n",
    );
    d.write(
        "src/broken_quasar.rs",
        "pub fn broken_quasar_fallback_keyword( { {{{ let x = 1;\n",
    );

    let mut req = request(&d.0, "quasar_fallback_keyword quasar", Level::Deep);
    req.options.compress_code = true;
    req.options.mask_secrets = false;
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    let md = block
        .items
        .iter()
        .find(|i| i.id == "file:docs/quasar_notes.md")
        .expect("markdown file should fall back to snippet");
    assert!(!md.note.as_deref().unwrap_or("").contains("compressed"));
    assert!(md.content.contains("1: # Architecture"));

    let broken = block
        .items
        .iter()
        .find(|i| i.id == "file:src/broken_quasar.rs")
        .expect("malformed rust file should fall back to snippet");
    assert!(!broken.note.as_deref().unwrap_or("").contains("compressed"));
    assert!(
        broken
            .content
            .contains("1: pub fn broken_quasar_fallback_keyword")
    );
}

#[test]
fn compress_code_reduces_packed_size_significantly() {
    let d = TempDir::new("compress_budget_savings");
    d.write("src/unrelated.rs", "pub fn noop() {}\n");
    let body_lines: String = (0..25)
        .map(|n| format!("    let worker_module_step_{n} = input.len().wrapping_add({n});\n"))
        .collect();
    for i in 0..4 {
        d.write(
            &format!("src/worker_module_{i}.rs"),
            &format!(
                "use std::fmt;\n\npub struct Worker{i} {{ pub id: usize }}\n\npub fn run_budget_benchmark_{i}(input: &str) -> usize {{\n{body_lines}    input.len()\n}}\n\npub fn second_budget_benchmark_{i}(input: &str) -> usize {{\n{body_lines}    input.len()\n}}\n"
            ),
        );
    }

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();

    let mut raw_req = request(&d.0, "worker_module run_budget_benchmark", Level::Deep);
    raw_req.options.compress_code = false;
    raw_req.options.mask_secrets = false;
    let raw_block = engine.gather(&raw_req, &cancel).unwrap();

    let mut comp_req = raw_req.clone();
    comp_req.options.compress_code = true;
    let comp_block = engine.gather(&comp_req, &cancel).unwrap();

    let raw_file_chars: usize = raw_block
        .items
        .iter()
        .filter(|i| i.kind == "file")
        .map(|i| i.chars)
        .sum();
    let comp_file_chars: usize = comp_block
        .items
        .iter()
        .filter(|i| i.kind == "file")
        .map(|i| i.chars)
        .sum();

    assert!(raw_file_chars > 0);
    assert!(
        comp_file_chars * 2 < raw_file_chars,
        "expected AST compression to cut file chars by >50% (raw={raw_file_chars}, compressed={comp_file_chars})"
    );
}

#[test]
fn compress_code_applies_to_ephemeral_file_mentions_and_redacts_first() {
    let d = TempDir::new("compress_ephemeral_mention");
    let fake_key = "AKIAIOSFODNN7EXAMPLE";
    d.write(
        "src/handler.rs",
        &format!(
            r#"pub const API_KEY: &str = "{fake_key}";

pub fn handle_request(req: &str) -> String {{
    let internal = "elided_mention_body";
    format!("{{req}}:{{internal}}")
}}
"#
        ),
    );
    d.write("notes.txt", "plain text mention content\n");

    let mut req = request(&d.0, "check handler", Level::Standard);
    req.options.compress_code = true;
    req.options.mask_secrets = true;
    req.ephemeral_mentions = vec![
        EphemeralMention::File("src/handler.rs".into()),
        EphemeralMention::File("notes.txt".into()),
    ];
    let block = ContextEngine::new()
        .gather(&req, &CancellationToken::new())
        .unwrap();

    let rs = block
        .items
        .iter()
        .find(|i| i.id == "mention:file:src/handler.rs")
        .expect("compressed mention should exist");
    assert_eq!(rs.note.as_deref(), Some("ephemeral mention, compressed"));
    assert!(
        rs.content
            .contains("pub fn handle_request(req: &str) -> String { /* ... */ }")
    );
    assert!(!rs.content.contains("elided_mention_body"));
    assert!(!rs.content.contains(fake_key));
    assert!(rs.secrets_masked >= 1);

    let txt = block
        .items
        .iter()
        .find(|i| i.id == "mention:file:notes.txt")
        .expect("unsupported mention should fall back cleanly");
    assert_eq!(txt.note.as_deref(), Some("ephemeral mention"));
    assert!(txt.content.contains("plain text mention content"));
}

#[test]
fn compress_code_reuses_content_cache_and_formats_xml_and_markdown() {
    let d = TempDir::new("compress_cache_and_format");
    d.write("src/unrelated.rs", "pub fn noop() {}\n");
    d.write(
        "src/xml_tag_test.rs",
        r#"pub const TAG_EXAMPLE: &str = "<item>unsafe</item>";

pub fn format_preview_demo() -> &'static str {
    let hidden_body = "should_not_appear";
    hidden_body
}
"#,
    );

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let mut req = request(&d.0, "xml_tag_test format_preview_demo", Level::Deep);
    req.options.compress_code = true;

    let first = engine.gather(&req, &cancel).unwrap();
    engine.stats.disk_reads.store(0, Ordering::Relaxed);
    engine.stats.redactions.store(0, Ordering::Relaxed);
    let second = engine.gather(&req, &cancel).unwrap();

    assert_eq!(
        engine.stats.disk_reads.load(Ordering::Relaxed),
        0,
        "warm compressed gather should not re-read unchanged files from disk"
    );
    assert_eq!(
        engine.stats.redactions.load(Ordering::Relaxed),
        0,
        "warm compressed gather should not re-run redaction on unchanged files"
    );
    assert_eq!(first.items, second.items);

    let xml = format_project_context_with(
        &second.items,
        ContextFormatOptions {
            format: ContextFormat::Xml,
            line_numbers: true,
        },
    );
    assert!(xml.contains("note=\"keyword match, compressed\""));
    assert!(xml.contains("&lt;item>unsafe&lt;/item>"));
    assert!(xml.contains("1: pub const TAG_EXAMPLE"));

    let md = format_project_context_with(
        &second.items,
        ContextFormatOptions {
            format: ContextFormat::Markdown,
            line_numbers: false,
        },
    );
    assert!(md.contains("## [file] src/xml_tag_test.rs (keyword match, compressed)"));
    assert!(md.contains("```rust\n"));
}

#[test]
fn ephemeral_url_mention_includes_redacted_markdown_in_project_and_no_project_modes() {
    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let url = "https://docs.example.com/api/auth".to_owned();
    let fake_key = concat!("sk-", "test1234567890abcdefghij1234567890");
    engine.insert_cached_url(
        url.clone(),
        CachedUrlContent {
            url: url.clone(),
            title: Some("Auth API".to_owned()),
            markdown: format!("# Auth API\n\nOPENAI_API_KEY={fake_key}\n\nUse Bearer tokens."),
            fetched_at: Instant::now(),
        },
    );

    // No-project mode (`root = None`) still resolves URL mentions and skips local file mentions.
    let mut no_proj = Request::new("explain auth", Level::Standard);
    no_proj.ephemeral_mentions = vec![
        EphemeralMention::File("src/main.rs".into()),
        EphemeralMention::Url(url.clone()),
        EphemeralMention::Url("https://uncached.example.com/missing".into()),
    ];
    let block = engine.gather(&no_proj, &cancel).unwrap();
    let item = block
        .items
        .iter()
        .find(|i| i.id == format!("mention:url:{url}"))
        .expect("resolved URL mention should appear in no-project mode");
    assert_eq!(item.kind, "mention");
    assert_eq!(item.label, format!("@{url}"));
    assert!(item.content.contains("# Auth API"));
    assert!(item.content.contains("Use Bearer tokens."));
    assert!(!item.content.contains(fake_key), "secret must be redacted");
    assert!(item.secrets_masked >= 1);
    assert!(block.secrets_masked >= 1);
    assert!(
        !block
            .items
            .iter()
            .any(|i| i.id.starts_with("mention:file:")),
        "local file mentions must be skipped without a project"
    );
    assert!(
        !block
            .items
            .iter()
            .any(|i| i.id == "mention:url:https://uncached.example.com/missing"),
        "uncached URL must not block or fabricate content"
    );

    let xml = block.to_xml();
    assert!(xml.contains("<project_context>"));
    assert!(xml.contains("kind=\"mention\""));
    assert!(xml.contains(&format!("@{url}")));
}

#[test]
fn ephemeral_url_mention_respects_token_budget_and_keeps_local_context_on_uncached_url() {
    let d = TempDir::new("url_mention_budget_and_local");
    d.write("src/local.rs", "pub fn keep_me() -> u32 { 7 }\n");

    let engine = ContextEngine::new();
    let cancel = CancellationToken::new();
    let url = "https://docs.example.com/large".to_owned();
    let huge_md = format!("# Large Doc\n\n{}", "paragraph content ".repeat(1_500));
    engine.insert_cached_url(
        url.clone(),
        CachedUrlContent {
            url: url.clone(),
            title: Some("Large Doc".to_owned()),
            markdown: huge_md,
            fetched_at: Instant::now(),
        },
    );

    let mut req = request(&d.0, "use docs", Level::Standard);
    req.options.custom_token_budget = Some(400);
    req.ephemeral_mentions = vec![
        EphemeralMention::File("src/local.rs".into()),
        EphemeralMention::Url(url.clone()),
        EphemeralMention::Url("https://failed.example.com/500".into()),
    ];

    let block = engine.gather(&req, &cancel).unwrap();
    assert!(block.used_tokens <= 400);
    assert!(
        block
            .items
            .iter()
            .any(|i| i.id == "mention:file:src/local.rs"),
        "local mention must stay visible even when another URL is uncached/failed"
    );
    let url_item = block
        .items
        .iter()
        .find(|i| i.id == format!("mention:url:{url}"))
        .expect("cached URL mention should be packed within budget");
    assert_eq!(url_item.kind, "mention");
    assert!(url_item.tokens <= 400);
}
