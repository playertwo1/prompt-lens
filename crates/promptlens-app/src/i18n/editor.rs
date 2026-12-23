//! Textos: skills e conversas no editor e catálogo por conta em Modelos.

pub const TABLE: &[super::Entry] = &[
    ("ui.deepen_title", "Aprofundar a ideia", "Go deeper"),
    ("ui.deepen_more", "Mais", "More"),
    ("ui.deepen_start", "Começar {name}", "Start {name}"),
    ("ui.deepen_remove", "Remover", "Remove"),
    ("ui.deepen_continue", "Continuar trabalho", "Continue work"),
    (
        "ui.deepen_failed",
        "Não foi possível começar. O texto está guardado na conversa.",
        "Could not start. Your text is kept in the conversation.",
    ),
    ("ui.models_all", "Todas as contas", "All accounts"),
    ("ui.models_add", "Adicionar conta", "Add account"),
    (
        "ui.models_side_sub",
        "Escolha uma conta para ver os modelos dela.",
        "Choose an account to see its models.",
    ),
    ("ui.models_catalog", "Modelos da conta", "Account models"),
    ("ui.models_refresh", "Atualizar catálogo", "Refresh catalog"),
    (
        "ui.models_no_catalog",
        "Os modelos desta conta ainda não foram consultados nesta sessão. Atualize o catálogo para ver o que ela oferece.",
        "This account's models have not been checked in this session. Refresh the catalog to see what it offers.",
    ),
    (
        "ui.models_cli_note",
        "Na assinatura, a lista de modelos é uma sugestão. O próprio aplicativo confirma o acesso ao usar.",
        "On a subscription, the model list is a suggestion. The app itself confirms access when used.",
    ),
    (
        "ui.models_choose",
        "Disponível nesta conta",
        "Available on this account",
    ),
    ("ui.models_chosen", "Em uso", "In use"),
    (
        "ui.models_replace",
        "Indisponível nesta conta. Escolha outro abaixo.",
        "Unavailable on this account. Choose another below.",
    ),
    (
        "ui.models_remaining",
        "Mais {n} modelos. Para buscar, edite a conta.",
        "{n} more models. To search, edit the account.",
    ),
];
