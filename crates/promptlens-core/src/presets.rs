//! Presets de provedores e perfis (`src/presets.ts` + `src/models.ts` do fork).

use serde::{Deserialize, Serialize};

pub const DEFAULT_MAX_TOKENS: u32 = 8000;
pub const MIN_MAX_TOKENS: u32 = 128;
pub const MAX_MAX_TOKENS: u32 = 32000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    OpenAi,
    Anthropic,
    Cli,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub provider: ProviderKind,
    pub base_url: &'static str,
    pub model: &'static str,
    /// Variável de ambiente com a chave (`""` = nenhuma).
    pub env: &'static str,
}

const fn p(
    id: &'static str,
    label: &'static str,
    provider: ProviderKind,
    base_url: &'static str,
    model: &'static str,
    env: &'static str,
) -> Preset {
    Preset {
        id,
        label,
        provider,
        base_url,
        model,
        env,
    }
}

use ProviderKind::{Anthropic, Cli, OpenAi};

pub const PRESETS: [Preset; 14] = [
    p(
        "openai",
        "OpenAI",
        OpenAi,
        "https://api.openai.com/v1",
        "gpt-4.1-mini",
        "OPENAI_API_KEY",
    ),
    p(
        "anthropic",
        "Anthropic",
        Anthropic,
        "https://api.anthropic.com",
        "claude-haiku-4-5",
        "ANTHROPIC_API_KEY",
    ),
    p(
        "openrouter",
        "OpenRouter",
        OpenAi,
        "https://openrouter.ai/api/v1",
        "openai/gpt-4.1-mini",
        "OPENROUTER_API_KEY",
    ),
    p(
        "gemini",
        "Google Gemini",
        OpenAi,
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "gemini-2.5-flash",
        "GEMINI_API_KEY",
    ),
    p(
        "groq",
        "Groq",
        OpenAi,
        "https://api.groq.com/openai/v1",
        "llama-3.3-70b-versatile",
        "GROQ_API_KEY",
    ),
    p(
        "deepseek",
        "DeepSeek",
        OpenAi,
        "https://api.deepseek.com/v1",
        "deepseek-chat",
        "DEEPSEEK_API_KEY",
    ),
    p(
        "mistral",
        "Mistral",
        OpenAi,
        "https://api.mistral.ai/v1",
        "mistral-small-latest",
        "MISTRAL_API_KEY",
    ),
    p(
        "ollama",
        "Ollama (local)",
        OpenAi,
        "http://localhost:11434/v1",
        "qwen2.5-coder",
        "",
    ),
    p(
        "lmstudio",
        "LM Studio (local)",
        OpenAi,
        "http://localhost:1234/v1",
        "local-model",
        "",
    ),
    p("custom", "Custom (OpenAI-compatible)", OpenAi, "", "", ""),
    p(
        "claude-code",
        "Claude Code (subscription)",
        Cli,
        "",
        "haiku",
        "",
    ),
    p("codex", "Codex CLI (ChatGPT subscription)", Cli, "", "", ""),
    p("agy-cli", "Agy CLI (Google account)", Cli, "", "", ""),
    p(
        "custom-cli",
        "Custom CLI (prompt on stdin)",
        Cli,
        "",
        "",
        "",
    ),
];

pub fn preset_by_id(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Como o fork: preset desconhecido cai em `custom`.
pub fn preset_or_custom(id: &str) -> &'static Preset {
    preset_by_id(id).unwrap_or(&PRESETS[9])
}

/// Variáveis de ambiente que o fallback opt-in sabe ler, na ordem dos presets.
pub fn env_var_names() -> Vec<&'static str> {
    PRESETS
        .iter()
        .map(|p| p.env)
        .filter(|e| !e.is_empty())
        .collect()
}

/// Leitura opt-in de chaves do ambiente. Desligado (`allowed = false`), sempre devolve `None`.
#[derive(Debug, Clone, Copy)]
pub struct EnvKeyFallback {
    allowed: bool,
}

impl EnvKeyFallback {
    pub fn new(allowed: bool) -> Self {
        Self { allowed }
    }

    pub fn is_allowed(&self) -> bool {
        self.allowed
    }

    /// Valor de `var` se o fallback está ligado, `var` está na lista permitida e não está vazia.
    pub fn get(&self, var: &str) -> Option<String> {
        self.get_from(var, |v| std::env::var(v).ok())
    }

    /// Igual a [`get`](Self::get) com um ambiente injetável (testes).
    pub fn get_from(&self, var: &str, env: impl Fn(&str) -> Option<String>) -> Option<String> {
        if !self.allowed || !env_var_names().contains(&var) {
            return None;
        }
        env(var)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    /// Variáveis permitidas que existem agora no ambiente (para mostrar na UI: nunca os valores).
    pub fn present(&self) -> Vec<&'static str> {
        env_var_names()
            .into_iter()
            .filter(|v| self.get(v).is_some())
            .collect()
    }
}

/// Detects standard provider API key environment variables that are currently set and non-empty.
/// Returns only variable names (never values) so the UI can offer an explicit opt-in without
/// enabling `allow_env_keys` automatically.
pub fn detect_present_env_vars() -> Vec<&'static str> {
    detect_present_env_vars_from(|v| std::env::var(v).ok())
}

/// Injectable variant of [`detect_present_env_vars`] for deterministic tests.
pub fn detect_present_env_vars_from(env: impl Fn(&str) -> Option<String>) -> Vec<&'static str> {
    env_var_names()
        .into_iter()
        .filter(|v| env(v).is_some_and(|val| !val.trim().is_empty()))
        .collect()
}

/// Perfil de modelo salvo pelo usuário. **Nunca** carrega a chave: ela mora no `SecretStore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub preset: String,
    #[serde(default)]
    pub label: String,
    pub provider: ProviderKind,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    /// Executável do `custom-cli` (nome no `PATH` ou caminho absoluto).
    #[serde(default)]
    pub command: String,
    /// Argumentos extras do `custom-cli` (filtrados por `SAFE_TOKEN` na execução).
    #[serde(default)]
    pub custom_args: String,
    /// Esforço de raciocínio dos CLIs de assinatura: `None` = Auto (padrão do CLI);
    /// `Some("low" | "medium" | "high")` vira `--effort` (Claude Code e Agy CLI) ou
    /// `-c model_reasoning_effort=` (Codex). Arquivos antigos sem o campo continuam válidos.
    #[serde(default)]
    pub effort: Option<String>,
}

/// Preset antigo (Gemini CLI), substituído pelo `agy-cli`; `normalize_profile` migra os perfis salvos.
const LEGACY_GEMINI_CLI: &str = "gemini-cli";

/// Valores aceitos em `Profile::effort`.
pub const EFFORTS: [&str; 3] = ["low", "medium", "high"];

fn yes() -> bool {
    true
}

fn default_max_tokens() -> u32 {
    DEFAULT_MAX_TOKENS
}

impl Profile {
    /// Perfil novo com os padrões do preset.
    pub fn from_preset(id: &str, preset_id: &str) -> Self {
        let preset = preset_or_custom(preset_id);
        Self {
            id: id.to_string(),
            preset: preset.id.to_string(),
            label: preset.label.to_string(),
            provider: preset.provider,
            base_url: String::new(),
            model: String::new(),
            enabled: true,
            max_tokens: DEFAULT_MAX_TOKENS,
            command: String::new(),
            custom_args: String::new(),
            effort: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    InvalidId,
}

fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `normalizeProfile`: valida o id, limita `maxTokens` a [128, 32000] e força o `provider`
/// coerente com o preset. Não existe campo de temperatura: parâmetros de amostragem são descartados.
pub fn normalize_profile(mut p: Profile) -> Result<Profile, ProfileError> {
    if !valid_id(&p.id) {
        return Err(ProfileError::InvalidId);
    }
    if p.preset == LEGACY_GEMINI_CLI {
        // Perfil salvo com o Gemini CLI: vira Agy CLI; os modelos `gemini-2.5-*` não existem nele.
        p.preset = "agy-cli".to_string();
        p.model.clear();
    }
    let preset = preset_or_custom(&p.preset);
    p.preset = preset.id.to_string();
    p.provider = match (preset.provider, p.provider) {
        (Cli, _) => Cli,
        (_, Anthropic) => Anthropic,
        _ => OpenAi,
    };
    p.max_tokens = p.max_tokens.clamp(MIN_MAX_TOKENS, MAX_MAX_TOKENS);
    p.base_url = p.base_url.trim().to_string();
    p.model = p.model.trim().to_string();
    p.effort = p
        .effort
        .take()
        .map(|e| e.trim().to_lowercase())
        .filter(|e| EFFORTS.contains(&e.as_str()));
    Ok(p)
}

pub fn effective_base_url(p: &Profile) -> String {
    if p.base_url.is_empty() {
        preset_or_custom(&p.preset).base_url.to_string()
    } else {
        p.base_url.clone()
    }
}

/// CLI: `""` continua `""` (sem `--model`, "padrão do CLI"). API: cai no modelo do preset.
pub fn effective_model(p: &Profile) -> String {
    if p.provider == Cli || !p.model.is_empty() {
        p.model.clone()
    } else {
        preset_or_custom(&p.preset).model.to_string()
    }
}

pub fn needs_key(p: &Profile) -> bool {
    match p.provider {
        Cli => false,
        OpenAi if crate::providers::is_local_url(&effective_base_url(p)) => false,
        _ => true,
    }
}

/// Nome da chave no `SecretStore` para um perfil.
pub fn secret_key_name(profile_id: &str) -> String {
    format!("apiKey.{profile_id}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Subscription,
    Secret,
    NotNeeded,
    Env,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedKey {
    pub key: Option<String>,
    pub source: KeySource,
}

/// `resolveKey`: assinatura → segredo salvo → "não precisa" → variável de ambiente (só se
/// `allow_env_keys`, que no PromptLens é opt-in) → nenhuma.
pub fn resolve_key(
    p: &Profile,
    secret: impl Fn(&str) -> Option<String>,
    env: impl Fn(&str) -> Option<String>,
    allow_env_keys: bool,
) -> ResolvedKey {
    let found = |key: Option<String>, source| ResolvedKey {
        key: key.filter(|k| !k.trim().is_empty()),
        source,
    };
    if p.provider == Cli {
        return ResolvedKey {
            key: None,
            source: KeySource::Subscription,
        };
    }
    if let Some(k) = secret(&secret_key_name(&p.id)).filter(|k| !k.trim().is_empty()) {
        return found(Some(k), KeySource::Secret);
    }
    if !needs_key(p) {
        return ResolvedKey {
            key: None,
            source: KeySource::NotNeeded,
        };
    }
    let var = preset_or_custom(&p.preset).env;
    if allow_env_keys
        && !var.is_empty()
        && let Some(k) = env(var).filter(|k| !k.trim().is_empty())
    {
        return found(Some(k), KeySource::Env);
    }
    ResolvedKey {
        key: None,
        source: KeySource::None,
    }
}

/// `envProfiles`: sem perfis salvos e com o fallback de ambiente permitido, sintetiza um perfil
/// habilitado (`env-<preset>`) para cada preset cuja variável existe, na ordem dos `PRESETS`.
pub fn env_profiles(
    saved: usize,
    allow_env_keys: bool,
    env: impl Fn(&str) -> Option<String>,
) -> Vec<Profile> {
    if saved > 0 || !allow_env_keys {
        return Vec::new();
    }
    PRESETS
        .iter()
        .filter(|p| !p.env.is_empty() && env(p.env).is_some_and(|v| !v.trim().is_empty()))
        .map(|p| Profile::from_preset(&format!("env-{}", p.id), p.id))
        .collect()
}

/// `candidates`: só habilitados; o preferido (se habilitado) vai para o início; sem fallback, só o primeiro.
pub fn candidates(
    profiles: &[Profile],
    preferred_id: Option<&str>,
    fallback: bool,
) -> Vec<Profile> {
    let mut list: Vec<Profile> = profiles.iter().filter(|p| p.enabled).cloned().collect();
    if let Some(pos) = preferred_id.and_then(|id| list.iter().position(|p| p.id == id)) {
        let preferred = list.remove(pos);
        list.insert(0, preferred);
    }
    if !fallback {
        list.truncate(1);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn presets_table_matches_the_fork() {
        assert_eq!(PRESETS.len(), 14);
        let ollama = preset_by_id("ollama").unwrap();
        assert_eq!(
            (ollama.base_url, ollama.model, ollama.env),
            ("http://localhost:11434/v1", "qwen2.5-coder", "")
        );
        assert_eq!(
            preset_by_id("anthropic").unwrap().provider,
            ProviderKind::Anthropic
        );
        assert_eq!(preset_by_id("claude-code").unwrap().model, "haiku");
        assert_eq!(preset_by_id("gemini").unwrap().env, "GEMINI_API_KEY");
        assert_eq!(preset_or_custom("nope").id, "custom");
        assert!(env_var_names().contains(&"OPENAI_API_KEY"));
        assert_eq!(env_var_names().len(), 7);
    }

    #[test]
    fn normalize_profile_validates_and_clamps() {
        let mut p = Profile::from_preset("my-openai", "openai");
        p.max_tokens = 5;
        assert_eq!(
            normalize_profile(p.clone()).unwrap().max_tokens,
            MIN_MAX_TOKENS
        );
        p.max_tokens = 999_999;
        assert_eq!(
            normalize_profile(p.clone()).unwrap().max_tokens,
            MAX_MAX_TOKENS
        );
        p.id = "Bad Id".into();
        assert_eq!(normalize_profile(p.clone()), Err(ProfileError::InvalidId));
        p.id = "x".repeat(41);
        assert_eq!(normalize_profile(p), Err(ProfileError::InvalidId));
    }

    #[test]
    fn agy_cli_preset_exists_and_legacy_gemini_cli_profiles_migrate() {
        let agy = preset_by_id("agy-cli").unwrap();
        assert_eq!((agy.provider, agy.model), (ProviderKind::Cli, ""));
        assert!(preset_by_id("gemini-cli").is_none());
        let mut old = Profile::from_preset("g", "agy-cli");
        old.preset = "gemini-cli".into();
        old.model = "gemini-2.5-pro".into();
        old.provider = ProviderKind::OpenAi;
        let migrated = normalize_profile(old).unwrap();
        assert_eq!(
            (
                migrated.preset.as_str(),
                migrated.provider,
                migrated.model.as_str()
            ),
            ("agy-cli", ProviderKind::Cli, "")
        );
    }

    #[test]
    fn provider_is_forced_by_preset() {
        let mut cli = Profile::from_preset("cc", "claude-code");
        cli.provider = ProviderKind::OpenAi;
        assert_eq!(normalize_profile(cli).unwrap().provider, ProviderKind::Cli);
        let mut api = Profile::from_preset("oa", "openai");
        api.provider = ProviderKind::Cli;
        assert_eq!(
            normalize_profile(api).unwrap().provider,
            ProviderKind::OpenAi
        );
        let mut anth = Profile::from_preset("an", "anthropic");
        anth.provider = ProviderKind::Anthropic;
        assert_eq!(
            normalize_profile(anth).unwrap().provider,
            ProviderKind::Anthropic
        );
    }

    #[test]
    fn effective_values_follow_the_fork() {
        let oa = Profile::from_preset("oa", "openai");
        assert_eq!(effective_base_url(&oa), "https://api.openai.com/v1");
        assert_eq!(effective_model(&oa), "gpt-4.1-mini");
        let cli = Profile::from_preset("cx", "codex");
        assert_eq!(effective_model(&cli), "");
        let mut cc = Profile::from_preset("cc", "claude-code");
        cc.model = "sonnet".into();
        assert_eq!(effective_model(&cc), "sonnet");
    }

    #[test]
    fn needs_key_rules() {
        assert!(needs_key(&Profile::from_preset("a", "openai")));
        assert!(needs_key(&Profile::from_preset("a", "anthropic")));
        assert!(!needs_key(&Profile::from_preset("a", "ollama")));
        assert!(!needs_key(&Profile::from_preset("a", "claude-code")));
        let mut custom = Profile::from_preset("a", "custom");
        custom.base_url = "http://127.0.0.1:8080/v1".into();
        assert!(!needs_key(&custom));
        custom.base_url = "https://example.com/v1".into();
        assert!(needs_key(&custom));
    }

    #[test]
    fn resolve_key_order_and_env_opt_in() {
        let store: HashMap<String, String> =
            [("apiKey.oa".to_string(), "stored-key".to_string())].into();
        let env: HashMap<&str, &str> = [
            ("OPENAI_API_KEY", "env-key"),
            ("ANTHROPIC_API_KEY", "env-anthropic"),
        ]
        .into();
        let get_secret = |k: &str| store.get(k).cloned();
        let get_env = |k: &str| env.get(k).map(|v| v.to_string());

        let oa = Profile::from_preset("oa", "openai");
        let r = resolve_key(&oa, get_secret, get_env, true);
        assert_eq!(
            (r.key.as_deref(), r.source),
            (Some("stored-key"), KeySource::Secret)
        );

        let other = Profile::from_preset("other", "openai");
        let r = resolve_key(&other, get_secret, get_env, true);
        assert_eq!(
            (r.key.as_deref(), r.source),
            (Some("env-key"), KeySource::Env)
        );
        // opt-in: com o fallback desligado a variável é ignorada.
        let r = resolve_key(&other, get_secret, get_env, false);
        assert_eq!((r.key, r.source), (None, KeySource::None));

        let cli = Profile::from_preset("cc", "claude-code");
        assert_eq!(
            resolve_key(&cli, get_secret, get_env, true).source,
            KeySource::Subscription
        );
        let local = Profile::from_preset("ol", "ollama");
        assert_eq!(
            resolve_key(&local, get_secret, get_env, true).source,
            KeySource::NotNeeded
        );
        let groq = Profile::from_preset("gq", "groq");
        assert_eq!(
            resolve_key(&groq, get_secret, get_env, true).source,
            KeySource::None
        );
    }

    #[test]
    fn env_profiles_only_without_saved_profiles() {
        let env = |k: &str| (k == "GROQ_API_KEY" || k == "OPENAI_API_KEY").then(|| "v".to_string());
        let list = env_profiles(0, true, env);
        assert_eq!(
            list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["env-openai", "env-groq"]
        );
        assert!(list.iter().all(|p| p.enabled));
        assert!(env_profiles(1, true, env).is_empty());
        assert!(env_profiles(0, false, env).is_empty());
    }

    #[test]
    fn candidates_prefers_and_limits() {
        let mk = |id: &str, enabled: bool| Profile {
            enabled,
            ..Profile::from_preset(id, "openai")
        };
        let list = vec![mk("a", true), mk("b", false), mk("c", true), mk("d", true)];
        let ids = |v: Vec<Profile>| v.into_iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids(candidates(&list, None, true)), ["a", "c", "d"]);
        assert_eq!(ids(candidates(&list, Some("d"), true)), ["d", "a", "c"]);
        assert_eq!(ids(candidates(&list, Some("b"), true)), ["a", "c", "d"]);
        assert_eq!(ids(candidates(&list, Some("d"), false)), ["d"]);
    }

    #[test]
    fn profile_effort_is_backward_compatible_and_normalized() {
        // JSON salvo por versões anteriores (sem `effort`) continua carregando como Auto.
        let old = r#"{"id":"cc","preset":"claude-code","provider":"cli","model":"haiku"}"#;
        let p: Profile = serde_json::from_str(old).unwrap();
        assert_eq!(p.effort, None);
        // Round-trip com esforço definido.
        let mut p = Profile::from_preset("cc", "claude-code");
        p.effort = Some(" HIGH ".into());
        let n = normalize_profile(p).unwrap();
        assert_eq!(n.effort.as_deref(), Some("high"));
        let back: Profile = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back.effort.as_deref(), Some("high"));
        // Valor desconhecido volta a Auto.
        let mut bad = Profile::from_preset("cc", "claude-code");
        bad.effort = Some("ultra".into());
        assert_eq!(normalize_profile(bad).unwrap().effort, None);
    }

    #[test]
    fn profile_json_never_has_a_key_field() {
        let json = serde_json::to_string(&Profile::from_preset("oa", "openai")).unwrap();
        assert!(!json.to_lowercase().contains("apikey"), "{json}");
        assert!(!json.contains("temperature"));
    }

    fn env_of(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: HashMap<&'static str, &'static str> = pairs.iter().copied().collect();
        move |k| map.get(k).map(|v| v.to_string())
    }

    #[test]
    fn env_fallback_is_off_unless_opted_in() {
        let env = env_of(&[("OPENAI_API_KEY", "sk-from-env")]);
        assert_eq!(
            EnvKeyFallback::new(false).get_from("OPENAI_API_KEY", &env),
            None
        );
        assert_eq!(
            EnvKeyFallback::new(true)
                .get_from("OPENAI_API_KEY", &env)
                .as_deref(),
            Some("sk-from-env")
        );
        assert!(!EnvKeyFallback::new(false).is_allowed());
    }

    #[test]
    fn env_fallback_only_reads_the_allow_list() {
        let env = env_of(&[
            ("AWS_SECRET_ACCESS_KEY", "nope"),
            ("PATH", "x"),
            ("GROQ_API_KEY", "  gsk-1  "),
            ("MISTRAL_API_KEY", "   "),
        ]);
        let f = EnvKeyFallback::new(true);
        assert_eq!(f.get_from("AWS_SECRET_ACCESS_KEY", &env), None);
        assert_eq!(f.get_from("PATH", &env), None);
        assert_eq!(
            f.get_from("GROQ_API_KEY", &env).as_deref(),
            Some("gsk-1"),
            "aparado"
        );
        assert_eq!(f.get_from("MISTRAL_API_KEY", &env), None, "vazia não conta");
        assert_eq!(f.get_from("OPENROUTER_API_KEY", &env), None);
    }

    #[test]
    fn env_fallback_accepts_every_non_empty_preset_env_var() {
        let f = EnvKeyFallback::new(true);
        let expected: Vec<&str> = PRESETS
            .iter()
            .map(|p| p.env)
            .filter(|e| !e.is_empty())
            .collect();
        assert_eq!(expected, env_var_names());
        for var in expected {
            let val = f.get_from(var, |k| (k == var).then(|| format!("key-{k}")));
            assert_eq!(val.as_deref(), Some(format!("key-{var}").as_str()), "{var}");
        }
        assert_eq!(
            f.get_from("UNLISTED_API_KEY", |_| Some("secret".into())),
            None
        );
    }

    #[test]
    fn detect_present_env_vars_reports_only_non_empty_known_vars() {
        let env = env_of(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("ANTHROPIC_API_KEY", "   "),
            ("GEMINI_API_KEY", "gm-key"),
            ("AWS_SECRET_ACCESS_KEY", "ignored"),
        ]);
        assert_eq!(
            detect_present_env_vars_from(env),
            vec!["OPENAI_API_KEY", "GEMINI_API_KEY"]
        );
    }
}
