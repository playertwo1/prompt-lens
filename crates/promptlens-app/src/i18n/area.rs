//! Textos: base das áreas de agentes e barra inferior.

pub const TABLE: &[super::Entry] = &[
    ("ui.nav_skills", "Skills", "Skills"),
    ("ui.nav_swarm", "Enxame", "Swarm"),
    ("ui.nav_projects", "Projetos", "Projects"),
    ("ui.nav_tools", "Contas e ferramentas", "Accounts & tools"),
    ("ui.area_confirm", "Confirmar", "Confirm"),
    (
        "ui.area_project_context",
        "CONTEXTO DO PROJETO",
        "PROJECT CONTEXT",
    ),
    ("ui.area_mask_on", "Mascaramento ativo", "Masking on"),
    ("ui.area_mask_off", "Mascaramento desligado", "Masking off"),
    (
        "ui.area_status_opening",
        "Abrindo conversas…",
        "Opening conversations…",
    ),
    (
        "ui.area_status_failed",
        "Agentes indisponíveis",
        "Agents unavailable",
    ),
    (
        "ui.area_status_saved",
        "Conversas salvas neste computador",
        "Conversations saved on this computer",
    ),
    (
        "ui.area_status_off",
        "Conversas só nesta sessão",
        "Conversations in this session only",
    ),
    (
        "ui.area_status_quarantined",
        "Histórico danificado foi separado; um novo está em uso",
        "Damaged history was set aside; a new one is in use",
    ),
    (
        "ui.area_status_newer",
        "Histórico de uma versão mais nova: nada é gravado",
        "History from a newer version: nothing is saved",
    ),
    (
        "ui.area_status_write_failed",
        "Não foi possível salvar as conversas",
        "Could not save the conversations",
    ),
    (
        "ui.area_opening_body",
        "Abrindo as conversas guardadas neste computador.",
        "Opening the conversations saved on this computer.",
    ),
    (
        "ui.area_failed_body",
        "Não foi possível iniciar os agentes. Feche e abra o PromptLens para tentar de novo.",
        "Agents could not start. Close and reopen PromptLens to try again.",
    ),
];
