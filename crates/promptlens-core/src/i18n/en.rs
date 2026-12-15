//! English dictionary. Keys must match `pt_br.rs` exactly (checked by a test).

pub const ENTRIES: &[(&str, &str)] = &[
    // --- improve ---
    (
        "improve.placeholder",
        "Describe what you want the agent to do…",
    ),
    ("improve.cancel", "Cancel"),
    // --- quick modes / styles ---
    ("style.balanced", "Balanced"),
    ("style.concise", "Concise"),
    ("style.detailed", "Detailed spec"),
    ("style.bugfix", "Bug fix"),
    ("style.feature", "New feature"),
    ("style.refactor", "Refactor"),
    ("style.review", "Code review"),
    ("style.plan", "Plan first"),
    ("style.custom", "Custom only"),
    ("structure.brief", "Task brief"),
    ("structure.steps", "Steps"),
    ("structure.spec", "Feature spec (SDD)"),
    ("structure.plan", "Technical plan (SDD)"),
    // --- context ---
    ("context.level.off", "Off"),
    ("context.level.basic", "Basic"),
    ("context.level.standard", "Standard"),
    ("context.level.deep", "Deep"),
    ("context.level.max", "Max"),
    ("context.project", "Project"),
    ("context.no_project", "No project"),
    ("context.unpin", "Unpin project"),
    // --- models & fallback ---
    ("models.fallback_on", "Fall back on"),
    (
        "models.fallback_transient",
        "Timeouts, rate limits and server errors",
    ),
    ("models.fallback_any", "Any error"),
    ("models.latency", "Average latency: {ms} ms"),
    // --- rules & structures ---
    ("rules.tab_rules", "Rules"),
    ("rules.tab_structures", "Structures"),
    ("rules.sub", "Instructions applied when enhancing a prompt."),
    ("rules.new", "New rule"),
    ("rules.new_project", "Project rule"),
    ("rules.editor", "Edit rule"),
    ("rules.scope_global", "Global"),
    ("rules.scope_project", "Project"),
    ("rules.empty", "No rules yet."),
    ("rules.struct_new", "New structure"),
    (
        "rules.struct_sub",
        "Choose the sections of the final prompt.",
    ),
    ("rules.struct_name", "Structure name"),
    ("rules.struct_sections", "Sections, one per line"),
    ("rules.default", "Default"),
    ("rules.set_default", "Set as default"),
    ("rules.duplicate", "Duplicate"),
    ("rules.copy_suffix", "(copy)"),
    ("rules.preview_toggle", "Preview prompt"),
    ("rules.preview_title", "System prompt preview"),
    (
        "rules.preview_meta_structure",
        "{project} · Structure: {structure} · {rules}",
    ),
    (
        "rules.preview_meta_style",
        "{project} · Style: {style} · {rules}",
    ),
    ("rules.preview_rules_one", "1 active rule"),
    ("rules.preview_rules_many", "{count} active rules"),
    (
        "rules.struct_limit_reached",
        "Limit of {max} custom structures reached.",
    ),
    ("rules.title", "Rules"),
    (
        "rules.placeholder",
        "A rule the improved prompt must always follow",
    ),
    // --- generic ---
    ("common.retry", "Try again"),
    // --- notes ---
    (
        "note.command_only",
        "The prompt is just a command, so it was left as it is.",
    ),
    (
        "note.project_files_off",
        "Project files are turned off; only your request was used.",
    ),
    (
        "note.no_project",
        "No project selected; the prompt was improved without project context.",
    ),
    // --- errors ---
    (
        "error.https_only",
        "Only https:// addresses are allowed (http:// works only for localhost).",
    ),
    (
        "error.key_in_url",
        "Put the API key in the key field, not in the address.",
    ),
    ("error.invalid_url", "The address is not a valid URL."),
    ("error.no_key", "This model needs an API key."),
    ("error.refused", "The model refused to answer this request."),
    (
        "error.cut_off",
        "The answer was cut off at the token limit. Raise the limit or shorten the request.",
    ),
    ("error.empty_answer", "The model returned an empty answer."),
    ("error.http", "The provider returned an error."),
    ("error.http_auth", "Invalid or expired API key."),
    (
        "error.http_not_found",
        "Model or endpoint not found. Check the model ID and address.",
    ),
    (
        "error.http_rate_limited",
        "Rate limit reached. Wait a moment or switch models.",
    ),
    (
        "error.http_rate_limited_wait",
        "Rate limit reached. Wait {secs}s or switch models.",
    ),
    (
        "error.http_server",
        "The provider server is temporarily unavailable. Try again or switch models.",
    ),
    (
        "error.connection_refused",
        "Connection refused. Make sure the local server is running and reachable.",
    ),
    ("error.wait_secs", "wait {secs}s"),
    ("error.class_timeout", "Timed out"),
    ("error.class_rate_limited", "Rate limit reached"),
    ("error.class_server", "Provider server error"),
    ("error.class_auth", "Authentication error"),
    ("error.class_cancelled", "Cancelled"),
    ("error.class_other", "Provider error"),
    ("error.network", "Could not reach the provider."),
    (
        "error.bad_response",
        "The provider sent an unexpected response.",
    ),
    ("error.model_timeout", "The model took too long to answer."),
    ("error.cancelled", "Cancelled."),
    (
        "error.no_model_ran",
        "No model was available to run. Check the enabled models.",
    ),
    (
        "error.not_api_profile",
        "This profile is not an API provider.",
    ),
    (
        "error.not_cli_profile",
        "This profile is not a command-line tool.",
    ),
    ("error.cli_empty", "The command-line tool returned nothing."),
    (
        "error.cli_sign_in",
        "Sign in to the command-line tool first, then try again.",
    ),
    ("error.cli_failed", "The command-line tool failed."),
    (
        "error.cli_not_found",
        "The command-line tool was not found. Install it or add it to PATH.",
    ),
    (
        "error.cli_unsafe_arg",
        "An argument contains characters that are not allowed.",
    ),
    (
        "error.cli_unclosed_quote",
        "Extra arguments contain an unclosed quote.",
    ),
];
