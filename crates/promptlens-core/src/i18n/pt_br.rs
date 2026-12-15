//! Dicionário PT-BR. As chaves precisam ser idênticas às de `en.rs` (verificado por teste).

pub const ENTRIES: &[(&str, &str)] = &[
    // --- melhorar ---
    (
        "improve.placeholder",
        "Descreva o que você quer que o agente faça…",
    ),
    ("improve.cancel", "Cancelar"),
    // --- modos rápidos / estilos ---
    ("style.balanced", "Equilibrado"),
    ("style.concise", "Conciso"),
    ("style.detailed", "Especificação detalhada"),
    ("style.bugfix", "Correção de bug"),
    ("style.feature", "Nova funcionalidade"),
    ("style.refactor", "Refatoração"),
    ("style.review", "Revisão de código"),
    ("style.plan", "Planejar primeiro"),
    ("style.custom", "Só instruções personalizadas"),
    ("structure.brief", "Resumo da tarefa"),
    ("structure.steps", "Passos"),
    ("structure.spec", "Especificação de funcionalidade (SDD)"),
    ("structure.plan", "Plano técnico (SDD)"),
    // --- contexto ---
    ("context.level.off", "Desligado"),
    ("context.level.basic", "Básico"),
    ("context.level.standard", "Padrão"),
    ("context.level.deep", "Profundo"),
    ("context.level.max", "Máximo"),
    ("context.project", "Projeto"),
    ("context.no_project", "Sem projeto"),
    ("context.unpin", "Desafixar projeto"),
    // --- modelos e fallback ---
    ("models.fallback_on", "Trocar de modelo quando"),
    (
        "models.fallback_transient",
        "Houver timeout, limite de uso ou erro do servidor",
    ),
    ("models.fallback_any", "Houver qualquer erro"),
    ("models.latency", "Latência média: {ms} ms"),
    // --- regras e estruturas ---
    ("rules.tab_rules", "Regras"),
    ("rules.tab_structures", "Estruturas"),
    ("rules.sub", "Instruções aplicadas ao melhorar um pedido."),
    ("rules.new", "Nova regra"),
    ("rules.new_project", "Regra do projeto"),
    ("rules.editor", "Editar regra"),
    ("rules.scope_global", "Global"),
    ("rules.scope_project", "Projeto"),
    ("rules.empty", "Nenhuma regra criada."),
    ("rules.struct_new", "Nova estrutura"),
    ("rules.struct_sub", "Defina as seções do prompt final."),
    ("rules.struct_name", "Nome da estrutura"),
    ("rules.struct_sections", "Seções, uma por linha"),
    ("rules.default", "Padrão"),
    ("rules.set_default", "Usar como padrão"),
    ("rules.duplicate", "Duplicar"),
    ("rules.copy_suffix", "(cópia)"),
    ("rules.preview_toggle", "Pré-visualizar prompt"),
    (
        "rules.preview_title",
        "Pré-visualização do prompt de sistema",
    ),
    (
        "rules.preview_meta_structure",
        "{project} · Estrutura: {structure} · {rules}",
    ),
    (
        "rules.preview_meta_style",
        "{project} · Estilo: {style} · {rules}",
    ),
    ("rules.preview_rules_one", "1 regra ativa"),
    ("rules.preview_rules_many", "{count} regras ativas"),
    (
        "rules.struct_limit_reached",
        "Limite de {max} estruturas personalizadas atingido.",
    ),
    ("rules.title", "Regras"),
    (
        "rules.placeholder",
        "Uma regra que o prompt melhorado deve sempre seguir",
    ),
    // --- geral ---
    ("common.retry", "Tentar de novo"),
    // --- avisos ---
    (
        "note.command_only",
        "O prompt é só um comando, então foi mantido como está.",
    ),
    (
        "note.project_files_off",
        "Os arquivos do projeto estão desligados; só o seu pedido foi usado.",
    ),
    (
        "note.no_project",
        "Nenhum projeto selecionado; o prompt foi melhorado sem contexto de projeto.",
    ),
    // --- erros ---
    (
        "error.https_only",
        "Só endereços https:// são permitidos (http:// vale apenas para localhost).",
    ),
    (
        "error.key_in_url",
        "Coloque a chave de API no campo de chave, não no endereço.",
    ),
    ("error.invalid_url", "O endereço não é uma URL válida."),
    ("error.no_key", "Este modelo precisa de uma chave de API."),
    (
        "error.refused",
        "O modelo se recusou a responder a este pedido.",
    ),
    (
        "error.cut_off",
        "A resposta foi cortada no limite de tokens. Aumente o limite ou encurte o pedido.",
    ),
    (
        "error.empty_answer",
        "O modelo devolveu uma resposta vazia.",
    ),
    ("error.http", "O provedor devolveu um erro."),
    ("error.http_auth", "Chave de API inválida ou expirada."),
    (
        "error.http_not_found",
        "Modelo ou endpoint não encontrado. Confira o ID do modelo e o endereço.",
    ),
    (
        "error.http_rate_limited",
        "Limite de requisições atingido. Aguarde um momento ou troque de modelo.",
    ),
    (
        "error.http_rate_limited_wait",
        "Limite de requisições atingido. Aguarde {secs}s ou troque de modelo.",
    ),
    (
        "error.http_server",
        "O servidor do provedor está temporariamente indisponível. Tente novamente ou troque de modelo.",
    ),
    (
        "error.connection_refused",
        "Conexão recusada. Verifique se o servidor local está em execução e acessível.",
    ),
    ("error.wait_secs", "aguarde {secs}s"),
    ("error.class_timeout", "Tempo esgotado"),
    ("error.class_rate_limited", "Limite de requisições"),
    ("error.class_server", "Erro no servidor do provedor"),
    ("error.class_auth", "Erro de autenticação"),
    ("error.class_cancelled", "Cancelado"),
    ("error.class_other", "Erro do provedor"),
    ("error.network", "Não foi possível falar com o provedor."),
    (
        "error.bad_response",
        "O provedor enviou uma resposta inesperada.",
    ),
    (
        "error.model_timeout",
        "O modelo demorou demais para responder.",
    ),
    ("error.cancelled", "Cancelado."),
    (
        "error.no_model_ran",
        "Nenhum modelo estava disponível. Confira os modelos ativados.",
    ),
    (
        "error.not_api_profile",
        "Este perfil não é um provedor de API.",
    ),
    (
        "error.not_cli_profile",
        "Este perfil não é uma ferramenta de linha de comando.",
    ),
    (
        "error.cli_empty",
        "A ferramenta de linha de comando não devolveu nada.",
    ),
    (
        "error.cli_sign_in",
        "Entre na ferramenta de linha de comando primeiro e tente de novo.",
    ),
    (
        "error.cli_failed",
        "A ferramenta de linha de comando falhou.",
    ),
    (
        "error.cli_not_found",
        "A ferramenta de linha de comando não foi encontrada. Instale-a ou adicione ao PATH.",
    ),
    (
        "error.cli_unsafe_arg",
        "Um argumento contém caracteres que não são permitidos.",
    ),
    (
        "error.cli_unclosed_quote",
        "Os argumentos extras contêm aspas não fechadas.",
    ),
];
