//! Camada de texto da interface: `PT-BR` e `EN`, trocados em tempo de execução.
//!
//! Chaves `ui.*` vivem aqui (telas do Stitch); o resto vem do dicionário do núcleo
//! (`promptlens_core::i18n`). Chave desconhecida volta como está, nunca quebra a UI.

mod area;
mod chat;
mod editor;
mod origins;
mod projects;
mod sections;
mod skills;
mod swarm;

use crate::app::HotkeyRebindError;
use crate::backend::{StorageDomain, StorageLoadWarning, StorageWarningKind};
use crate::state::SaveError;
use gpui::SharedString;
use promptlens_core::attachments::{AttachmentError, MAX_IMAGES};
pub use promptlens_core::i18n::Lang;
use promptlens_core::storage::sync::DomainSyncReport;
use promptlens_core::storage::{SecretGuardTarget, StorageError};
use promptlens_platform::autostart::AutostartError;
use promptlens_platform::terminal::TerminalMessages;
use promptlens_platform::traits::{
    ClipboardError, FileOpenError, HotkeyError, HotkeyParseError, PasteError, SecretError,
    TerminalLaunchError,
};

/// `(chave, PT-BR, EN)`: cada texto traz os dois idiomas, então nenhum fica sem par.
type Entry = (&'static str, &'static str, &'static str);

/// Uma tabela por área; uma chave existe em uma só.
const TABLES: [&[Entry]; 9] = [
    TABLE,
    area::TABLE,
    chat::TABLE,
    skills::TABLE,
    swarm::TABLE,
    projects::TABLE,
    editor::TABLE,
    origins::TABLE,
    sections::TABLE,
];

const TABLE: &[Entry] = &[
    ("ui.fidelity_missing", "Faltou ({n})", "Missing ({n})"),
    ("ui.fidelity_added", "Foi acrescentado ({n})", "Added ({n})"),
    (
        "ui.fidelity_note",
        "Conferência automática: pode errar. Compare antes de usar.",
        "Automatic check: it can be wrong. Compare before using.",
    ),
    ("ui.fidelity_prepare", "Preparar correção", "Prepare a fix"),
    ("ui.fresh_reader_btn", "Leitor novo", "Fresh reader"),
    (
        "ui.fresh_reader_loading",
        "Lendo como leitor novo…",
        "Reading as a fresh reader…",
    ),
    ("ui.fresh_reader_title", "Leitor novo", "Fresh reader"),
    ("ui.fresh_reader_dismiss", "Dispensar", "Dismiss"),
    (
        "ui.fresh_reader_err_no_provider",
        "Nenhum provedor configurado.",
        "No provider configured.",
    ),
    (
        "ui.fresh_reader_err_cancelled",
        "Leitor novo cancelado.",
        "Fresh reader cancelled.",
    ),
    (
        "ui.fresh_reader_err_empty",
        "O modelo devolveu uma resposta vazia.",
        "The model returned an empty response.",
    ),
    (
        "ui.fresh_reader_err_unexpected",
        "Não foi possível consultar o leitor novo.",
        "Could not run fresh reader.",
    ),
    (
        "ui.fresh_reader_hint",
        "Só o prompt final foi enviado (sem pedido original nem histórico). Gasta 1 chamada e não altera o prompt.",
        "Only the final prompt was sent (no original request or history). Uses 1 call and never modifies the prompt.",
    ),
    (
        "ui.fidelity_fix_intro",
        "Corrija o prompt:",
        "Fix the prompt:",
    ),
    (
        "ui.fidelity_fix_missing",
        "restaure o que faltou: {items}.",
        "restore what is missing: {items}.",
    ),
    (
        "ui.fidelity_fix_added",
        "Remova ou justifique o que foi acrescentado: {items}.",
        "Remove or justify what was added: {items}.",
    ),
    ("ui.clarify_title", "Antes de melhorar", "Before improving"),
    (
        "ui.clarify_answer_ph",
        "Resposta opcional…",
        "Optional answer…",
    ),
    (
        "ui.clarify_submit",
        "Melhorar com respostas",
        "Improve with answers",
    ),
    ("ui.clarify_skip", "Seguir assim mesmo", "Proceed anyway"),
    (
        "ui.ctx_basic",
        "Projeto, branch e agente",
        "Project, branch and agent",
    ),
    ("ui.previous_version", "Versão anterior", "Previous version"),
    (
        "ui.use_version",
        "Usar versão anterior",
        "Use previous version",
    ),
    ("ui.compare", "Ver alterações", "View changes"),
    (
        "ui.restore_original",
        "Restaurar original",
        "Restore original",
    ),
    ("ui.truncated", "cortado", "trimmed"),
    ("ui.search_style", "Buscar estilo", "Search styles"),
    // --- comum ---
    ("ui.expand", "Expandir", "Expand"),
    ("ui.floating_mode", "Modo Flutuante", "Floating mode"),
    // --- modo mini ---
    ("ui.mini_mode", "Modo Mini", "Mini mode"),
    ("ui.mini_button", "Mini", "Mini"),
    (
        "ui.mini_peek",
        "Passe o mouse para abrir o PromptLens",
        "Hover to open PromptLens",
    ),
    ("ui.mini_auto_hide", "Auto-ocultar", "Auto-hide"),
    ("ui.mini_pin", "Fixar", "Pin"),
    (
        "ui.mini_auto_hide_label",
        "Auto-ocultar (aparecer ao passar o mouse)",
        "Auto-hide (show on mouse hover)",
    ),
    ("ui.mini_enhance", "Melhorar", "Enhance"),
    ("ui.mini_paste", "Colar", "Paste"),
    ("ui.mini_working", "Melhorando…", "Enhancing…"),
    (
        "ui.mini_project_tip",
        "Projeto ativo: {name} (clique para trocar)",
        "Active project: {name} (click to switch)",
    ),
    (
        "ui.mini_context_tip",
        "Contexto: {level} · {count} itens ativos (clique para alterar)",
        "Context: {level} · {count} active items (click to change)",
    ),
    (
        "ui.mini_attach_tip",
        "Anexos: {count} (clique para anexar arquivos)",
        "Attachments: {count} (click to attach files)",
    ),
    (
        "ui.mini_attach_manage_tip",
        "Anexos: {count} (clique para ver ou remover)",
        "Attachments: {count} (click to view or remove)",
    ),
    (
        "ui.attachments_title",
        "Anexos ({count})",
        "Attachments ({count})",
    ),
    ("ui.sec_mini", "Modo Mini", "Mini mode"),
    ("ui.mini_corner_label", "Canto da tela", "Screen corner"),
    (
        "ui.mini_hint",
        "Janela pequena, sempre por cima, encaixada num canto. Com auto-ocultar ela recolhe numa aba e reaparece quando o mouse passa por cima.",
        "Small always-on-top window docked to a corner. With auto-hide it collapses into a tab and reappears when the mouse moves over it.",
    ),
    ("ui.corner_tl", "Superior esquerdo", "Top left"),
    ("ui.corner_tr", "Superior direito", "Top right"),
    ("ui.corner_bl", "Inferior esquerdo", "Bottom left"),
    ("ui.corner_br", "Inferior direito", "Bottom right"),
    ("ui.anchor_top", "Borda superior", "Top edge"),
    ("ui.anchor_bottom", "Borda inferior", "Bottom edge"),
    ("ui.anchor_left", "Borda esquerda", "Left edge"),
    ("ui.anchor_right", "Borda direita", "Right edge"),
    ("ui.close", "Fechar", "Close"),
    ("ui.cancel", "Cancelar", "Cancel"),
    ("ui.save", "Salvar", "Save"),
    ("ui.copy", "Copiar", "Copy"),
    ("ui.copied", "Copiado", "Copied"),
    ("ui.delete", "Excluir", "Delete"),
    ("ui.apply", "Aplicar", "Apply"),
    ("ui.loading", "Carregando…", "Loading…"),
    (
        "ui.scroll_more",
        "↓ role para ver mais",
        "↓ scroll for more",
    ),
    (
        "ui.empty_prompt",
        "Digite uma ideia antes de melhorar.",
        "Type an idea before enhancing.",
    ),
    (
        "ui.warnings_summary",
        "{first} (+{more} avisos)",
        "{first} (+{more} more warnings)",
    ),
    // --- bandeja e avisos de inicialização ---
    ("ui.tray_open", "Abrir PromptLens", "Open PromptLens"),
    (
        "ui.tray_toggle",
        "Alternar Flutuante / Janela",
        "Toggle Floating / Window",
    ),
    ("ui.tray_mini", "Modo Mini", "Mini mode"),
    (
        "ui.tray_pause_expander",
        "Pausar expansão automática",
        "Pause auto-expand",
    ),
    (
        "ui.tray_resume_expander",
        "Retomar expansão automática",
        "Resume auto-expand",
    ),
    (
        "ui.tray_expander_off",
        "Expansão automática: Desativada",
        "Auto-expand: Off",
    ),
    ("ui.tray_exit", "Sair", "Exit"),
    // --- entrega ---
    ("ui.paste_back", "Colar de volta", "Paste back"),
    (
        "ui.paste_hint",
        "Cola sem pressionar Enter automaticamente",
        "Pastes without pressing Enter",
    ),
    ("ui.paste_retry", "Tentar colar", "Retry paste"),
    (
        "ui.paste_recovery_focus_timeout",
        "Não foi possível colar automaticamente — a janela anterior não recuperou o foco. Seu prompt está na área de transferência (Ctrl+V).",
        "Could not paste automatically — the previous window did not regain focus. Your prompt is on the clipboard (Ctrl+V).",
    ),
    (
        "ui.paste_recovery_keys_held",
        "Não foi possível colar automaticamente — as teclas do atalho permaneceram pressionadas. Seu prompt está na área de transferência (Ctrl+V).",
        "Could not paste automatically — shortcut keys remained pressed. Your prompt is on the clipboard (Ctrl+V).",
    ),
    (
        "ui.paste_notify_title",
        "PromptLens — Falha ao colar",
        "PromptLens — Paste failed",
    ),
    (
        "ui.clipboard_restore_notify_title",
        "PromptLens — Área de transferência",
        "PromptLens — Clipboard",
    ),
    (
        "ui.warn_clipboard_restore_failed",
        "Prompt colado, mas não foi possível restaurar a área de transferência anterior ({error}).",
        "Prompt pasted, but the previous clipboard could not be restored ({error}).",
    ),
    (
        "ui.attach_skipped_one",
        "1 anexo foi ignorado: {name} ({reason})",
        "1 attachment was skipped: {name} ({reason})",
    ),
    (
        "ui.attach_skipped_many",
        "{count} anexos foram ignorados (incluindo {first})",
        "{count} attachments were skipped (including {first})",
    ),
    ("ui.attach_details", "Detalhes", "Details"),
    (
        "ui.attach_reason_not_found",
        "arquivo não encontrado",
        "file not found",
    ),
    (
        "ui.attach_reason_permission",
        "sem permissão de leitura",
        "permission denied",
    ),
    ("ui.attach_reason_empty", "arquivo vazio", "empty file"),
    (
        "ui.attach_reason_too_large",
        "arquivo grande demais",
        "file too large",
    ),
    (
        "ui.attach_reason_unsupported",
        "tipo não suportado",
        "unsupported type",
    ),
    (
        "ui.attach_reason_too_many_images",
        "limite de imagens excedido",
        "too many images",
    ),
    (
        "ui.attach_reason_model_no_image",
        "modelo não suporta imagens",
        "model does not support images",
    ),
    (
        "ui.attach_hint_not_found",
        "Verifique se o arquivo ainda existe e anexe-o novamente.",
        "Check that the file still exists and attach it again.",
    ),
    (
        "ui.attach_hint_permission",
        "Verifique as permissões de leitura do arquivo e tente novamente.",
        "Check file read permissions and try again.",
    ),
    (
        "ui.attach_hint_io",
        "Verifique se o arquivo está acessível e tente novamente.",
        "Check that the file is accessible and try again.",
    ),
    (
        "ui.attach_hint_empty",
        "Remova o arquivo vazio ou adicione conteúdo antes de anexar.",
        "Remove the empty file or add content before attaching.",
    ),
    (
        "ui.attach_hint_too_large",
        "Reduza o tamanho do arquivo ou anexe apenas o trecho relevante.",
        "Reduce the file size or attach only the relevant excerpt.",
    ),
    (
        "ui.attach_hint_unsupported",
        "Converta para um formato de texto ou imagem suportado e anexe novamente.",
        "Convert to a supported text or image format and attach again.",
    ),
    (
        "ui.attach_hint_too_many_images",
        "Remova algumas imagens para respeitar o limite por envio.",
        "Remove some images to stay within the per-request limit.",
    ),
    (
        "ui.attach_hint_model_no_image",
        "Troque para um modelo com suporte a imagens (ex.: OpenAI, Anthropic, Gemini ou Codex).",
        "Switch to a vision-capable model (e.g., OpenAI, Anthropic, Gemini, or Codex).",
    ),
    ("ui.undo", "Desfazer", "Undo"),
    ("ui.regenerate", "Regenerar", "Regenerate"),
    ("ui.refine", "Refinar", "Refine"),
    (
        "ui.refine_placeholder",
        "Ajustar resultado (ex.: deixe mais curto, adicione testes)…",
        "Refine result (e.g., make it shorter, add tests)…",
    ),
    ("ui.edit_draft", "Editar rascunho", "Edit draft"),
    ("ui.done_editing", "Concluir edição", "Done editing"),
    ("ui.fire_cli", "Disparar CLI", "Launch CLI"),
    (
        "ui.send_to_agent",
        "Enviar para agente CLI",
        "Send to CLI agent",
    ),
    (
        "ui.open_wt",
        "Abrir no Windows Terminal",
        "Open in Windows Terminal",
    ),
    (
        "ui.cli_copied_note",
        "Terminal aberto na pasta do projeto. O prompt também está na área de transferência (Ctrl+Shift+V).",
        "Terminal opened in the project folder. The prompt is also on the clipboard (Ctrl+Shift+V).",
    ),
    // --- melhorar ---
    ("ui.improve", "Melhorar", "Enhance"),
    ("ui.gathering", "Coletando contexto…", "Gathering context…"),
    ("ui.calling", "Chamando {model}…", "Calling {model}…"),
    (
        "ui.waiting_first_token",
        "Aguardando o primeiro token…",
        "Waiting for the first token…",
    ),
    (
        "ui.streaming",
        "Transmitindo resposta…",
        "Streaming response…",
    ),
    ("ui.jump_to_latest", "Ir para o final", "Jump to latest"),
    (
        "ui.truncated_badge",
        "Truncado · {secs}s · {model}",
        "Truncated · {secs}s · {model}",
    ),
    (
        "ui.truncated_title",
        "Limite de tokens atingido",
        "Token limit reached",
    ),
    (
        "ui.truncated_desc",
        "A resposta parou no limite de tokens. Todo o texto gerado foi preservado e pode ser copiado ou colado.",
        "The response stopped at the token limit. All generated text was preserved and can still be copied or pasted.",
    ),
    ("ui.continue", "Continuar", "Continue"),
    ("ui.raise_limit", "Aumentar limite", "Raise limit"),
    (
        "ui.edit_credentials",
        "Editar credenciais",
        "Edit credentials",
    ),
    (
        "ui.increase_timeout",
        "Aumentar timeout",
        "Increase timeout",
    ),
    ("ui.attach", "Anexar", "Attach"),
    ("ui.skills", "Skills", "Skills"),
    (
        "ui.improved_in",
        "Melhorado em {secs}s · {model}",
        "Enhanced in {secs}s · {model}",
    ),
    (
        "ui.kept_as_is",
        "Mantido como está · {model}",
        "Kept as is · {model}",
    ),
    (
        "ui.fallback_active",
        "Fallback ativo · {model} ({secs}s)",
        "Fallback active · {model} ({secs}s)",
    ),
    (
        "ui.ready_for_delivery",
        "Estrutura pronta para entrega",
        "Structure ready for delivery",
    ),
    ("ui.fallback_log", "Fallback Log", "Fallback Log"),
    ("ui.fallback_hop_one", "1 troca", "1 hop"),
    ("ui.fallback_hops", "{count} trocas", "{count} hops"),
    ("ui.max_tokens_label", "Máximo de tokens", "Max tokens"),
    (
        "ui.max_tokens_hint",
        "Limite de saída por resposta (128–32000).",
        "Output token limit per response (128–32000).",
    ),
    (
        "ui.max_tokens_invalid",
        "Informe um número válido entre 128 e 32000.",
        "Enter a valid number between 128 and 32000.",
    ),
    ("ui.sec_limits", "Limites e execução", "Limits & Execution"),
    (
        "ui.timeout_label",
        "Timeout (segundos)",
        "Timeout (seconds)",
    ),
    (
        "ui.timeout_hint",
        "Tempo máximo de espera por provedor antes de falhar ou acionar fallback (5–600s).",
        "Maximum wait time per provider before failing or triggering fallback (5–600s).",
    ),
    (
        "ui.timeout_invalid",
        "Informe um número válido entre 5 e 600 segundos.",
        "Enter a valid number between 5 and 600 seconds.",
    ),
    (
        "ui.timeout_saved",
        "Timeout atualizado para {secs}s.",
        "Timeout updated to {secs}s.",
    ),
    (
        "ui.failed_title",
        "Não foi possível melhorar",
        "Could not enhance",
    ),
    ("ui.copy_error", "Copiar erro", "Copy error"),
    ("ui.switch_model", "Trocar modelo", "Switch model"),
    (
        "ui.switch_model_title",
        "Selecionar modelo ativo",
        "Select active model",
    ),
    (
        "ui.switch_model_subtitle",
        "Atualiza próxima execução · Shift+Enter executa agora",
        "Updates next run · Shift+Enter to run now",
    ),
    ("ui.back", "Voltar", "Back"),
    ("ui.back_to_input", "Voltar ao prompt", "Back to input"),
    ("ui.compare_short", "Comparar", "Compare"),
    ("ui.model_ready", "Pronto", "Ready"),
    ("ui.model_offline", "Offline", "Offline"),
    ("ui.model_vision", "Visão", "Vision"),
    ("ui.dismiss_error", "Dispensar", "Dismiss"),
    (
        "ui.back_to_result",
        "Voltar ao resultado anterior",
        "Back to previous result",
    ),
    ("ui.shortcut_retry", "Tentar", "Retry"),
    ("ui.shortcut_model", "Modelo", "Model"),
    (
        "ui.chain_summary",
        "{first} · Fallback: {next}",
        "{first} · Fallback: {next}",
    ),
    ("ui.chain_single", "{first}", "{first}"),
    (
        "ui.chain_empty",
        "Nenhum modelo configurado",
        "No model configured",
    ),
    ("ui.chain_auto", "Detectando modelos…", "Detecting models…"),
    (
        "ui.configure_models",
        "Configurar modelos",
        "Configure models",
    ),
    ("ui.model_default", "padrão", "default"),
    ("ui.model_label", "Modelo", "Model"),
    ("ui.effort_label", "Esforço", "Effort"),
    ("ui.effort_auto", "Auto", "Auto"),
    ("ui.effort_low", "Low", "Low"),
    ("ui.effort_medium", "Medium", "Medium"),
    ("ui.effort_high", "High", "High"),
    ("ui.model_custom", "Outro…", "Other…"),
    ("ui.subscription", "Assinatura", "Subscription"),
    ("ui.custom_cli", "CLI personalizada", "Custom CLI"),
    (
        "ui.save_quick_prompt",
        "Salvar como Quick Prompt",
        "Save as Quick Prompt",
    ),
    (
        "ui.ctx_budget_chars",
        "~{used}k / {budget}k tokens ({chars} chars)",
        "~{used}k / {budget}k tokens ({chars} chars)",
    ),
    ("ui.ctx_item_tokens", "~{tokens}t", "~{tokens}t"),
    // --- modos rápidos e skills ---
    ("ui.target_user_prompt", "Prompt de usuário", "User prompt"),
    (
        "ui.target_system_prompt",
        "Prompt de sistema",
        "System prompt",
    ),
    ("ui.mode_auto", "Auto", "Auto"),
    ("ui.mode_bugfix", "Bug Fix", "Bug Fix"),
    ("ui.mode_sdd", "Feature Spec (SDD)", "Feature Spec (SDD)"),
    ("ui.mode_refactor", "Refactor", "Refactor"),
    ("ui.mode_review", "Code Review", "Code Review"),
    ("ui.skill_fix", "Bug Fix Estruturado", "Structured Bug Fix"),
    (
        "ui.skill_fix_desc",
        "Isola causa raiz, arquivos e critério de teste",
        "Isolates root cause, files and test criteria",
    ),
    ("ui.skill_sdd", "Feature Spec (SDD)", "Feature Spec (SDD)"),
    (
        "ui.skill_sdd_desc",
        "Gera especificação completa antes do código",
        "Writes a full spec before the code",
    ),
    ("ui.skill_refactor", "Refatoração Segura", "Safe Refactor"),
    (
        "ui.skill_refactor_desc",
        "Preserva contratos públicos e testes",
        "Preserves public contracts and tests",
    ),
    (
        "ui.skill_review",
        "Code Review Rigoroso",
        "Strict Code Review",
    ),
    (
        "ui.skill_review_desc",
        "Analisa git diff buscando regressões",
        "Reads the git diff looking for regressions",
    ),
    (
        "ui.skills_count",
        "{count} skills disponíveis",
        "{count} skills available",
    ),
    (
        "ui.nav_hint",
        "↑↓ Navegar · Enter Aplicar",
        "↑↓ Navigate · Enter Apply",
    ),
    ("ui.skill_project", "Skill do projeto", "Project skill"),
    // --- projetos e contexto ---
    ("ui.projects_search", "Buscar projeto…", "Search project…"),
    ("ui.pinned", "FIXADOS", "PINNED"),
    ("ui.recent", "RECENTES", "RECENT"),
    (
        "ui.no_project_desc",
        "Modo rápido sem contexto de repositório",
        "Quick mode without repository context",
    ),
    ("ui.add_folder", "Adicionar pasta…", "Add folder…"),
    ("ui.ctx_depth", "Profundidade de Contexto", "Context Depth"),
    (
        "ui.ctx_select_hint",
        "1–5 Selecionar nível · Esc Fechar",
        "1–5 Select level · Esc Close",
    ),
    (
        "ui.ctx_budget",
        "~{used}k / {budget}k tokens",
        "~{used}k / {budget}k tokens",
    ),
    (
        "ui.ctx_item_rules",
        "AGENTS.md e regras locais do projeto",
        "AGENTS.md and the project's local rules",
    ),
    (
        "ui.ctx_item_tree",
        "Árvore de diretórios, stack e README",
        "Directory tree, stack and README",
    ),
    (
        "ui.ctx_item_git",
        "git status e git log",
        "git status and git log",
    ),
    (
        "ui.ctx_item_diff",
        "git diff dos arquivos modificados",
        "git diff of the modified files",
    ),
    (
        "ui.ctx_item_files",
        "Arquivos mais relevantes para o pedido",
        "Files most relevant to the request",
    ),
    (
        "ui.ctx_item_max",
        "Até 10 arquivos e mais espaço para o diff",
        "Up to 10 files and a larger diff",
    ),
    (
        "ui.secret_filter_on",
        "Filtro de segredos ativo",
        "Secret filter on",
    ),
    (
        "ui.secret_filter_off",
        "Filtro de segredos desligado",
        "Secret filter off",
    ),
    (
        "ui.ctx_empty",
        "Sem contexto de projeto",
        "No project context",
    ),
    ("ui.ctx_gathering", "Coletando…", "Gathering…"),
    ("ui.secrets_n", "{count} segredos", "{count} secrets"),
    (
        "ui.secrets_banner",
        "{count} segredos mascarados antes do envio.",
        "{count} secrets masked before sending.",
    ),
    (
        "ui.secrets_banner_compact",
        "{count} segredos mascarados",
        "{count} secrets masked",
    ),
    ("ui.fallback_compact", "Fallback → {to}", "Fallback → {to}"),
    ("ui.redact_src_prompt", "Prompt", "Prompt"),
    (
        "ui.redact_src_prior_result",
        "Resultado anterior",
        "Previous result",
    ),
    ("ui.redact_src_refinement", "Refinamento", "Refinement"),
    ("ui.redact_src_rules", "Regras", "Rules"),
    ("ui.redact_src_structure", "Estrutura", "Structure"),
    (
        "ui.redact_src_instructions",
        "Instruções personalizadas",
        "Custom instructions",
    ),
    ("ui.redact_src_attachments", "Anexo", "Attachment"),
    ("ui.inspect", "Inspecionar", "Inspect"),
    ("ui.view_payload", "Ver payload", "View payload"),
    ("ui.hide_payload", "Ocultar payload", "Hide payload"),
    ("ui.copy_context", "Copiar contexto", "Copy context"),
    ("ui.copy_full_xml", "Copiar XML completo", "Copy full XML"),
    (
        "ui.copy_full_markdown",
        "Copiar Markdown completo",
        "Copy full Markdown",
    ),
    ("ui.payload_format_xml", "XML", "XML"),
    ("ui.payload_format_markdown", "Markdown", "Markdown"),
    (
        "ui.payload_line_numbers",
        "Números de linha",
        "Line numbers",
    ),
    (
        "ui.payload_compress_code",
        "Comprimir código",
        "Compress code",
    ),
    ("ui.token_tree_toggle", "Árvore de tokens", "Token tree"),
    (
        "ui.tokenizer_o200k_label",
        "GPT-4o / série o",
        "GPT-4o / o-series",
    ),
    (
        "ui.tokenizer_cl100k_label",
        "GPT-4 / Legado",
        "GPT-4 / Legacy",
    ),
    (
        "ui.token_budget_title",
        "Orçamento de tokens",
        "Token budget",
    ),
    ("ui.token_budget_reset", "Redefinir", "Reset"),
    (
        "ui.token_budget_level_default",
        "Padrão do nível",
        "Level default",
    ),
    (
        "ui.token_budget_custom_label",
        "Tokens personalizados",
        "Custom tokens",
    ),
    ("ui.token_budget_placeholder", "Ex.: 16000", "e.g. 16000"),
    (
        "ui.directive_skill_prefix",
        "Skill: {label}",
        "Skill: {label}",
    ),
    (
        "ui.directive_swarm_prefix",
        "Enxame: {label}",
        "Swarm: {label}",
    ),
    (
        "ui.directive_clear_tip",
        "Desativar diretiva",
        "Turn directive off",
    ),
    ("ui.directive_mode_auto", "Automático", "Auto"),
    ("ui.directive_mode_off", "Desligado", "Off"),
    (
        "ui.directive_open_workbench",
        "Personalizar no Melhorar",
        "Customize in Improve",
    ),
    (
        "ui.directive_combined_count",
        "{count} selecionados",
        "{count} selected",
    ),
    (
        "ui.token_tree_empty",
        "Nenhum arquivo acima do limite de tokens selecionado.",
        "No files above the selected token threshold.",
    ),
    ("ui.token_tree_all", "Todos", "All"),
    (
        "ui.payload_bar_meta",
        "XML · {lines} linhas · ~{tokens} tokens (cópia inclui tudo)",
        "XML · {lines} lines · ~{tokens} tokens (copy includes full payload)",
    ),
    (
        "ui.payload_bar_meta_markdown",
        "Markdown · {lines} linhas · ~{tokens} tokens (cópia inclui tudo)",
        "Markdown · {lines} lines · ~{tokens} tokens (copy includes full payload)",
    ),
    (
        "ui.context_copied_toast",
        "Contexto XML copiado ({items} itens · ~{tokens} tokens · {secrets} segredos mascarados)",
        "XML context copied ({items} items · ~{tokens} tokens · {secrets} secrets masked)",
    ),
    (
        "ui.context_copied_toast_markdown",
        "Contexto Markdown copiado ({items} itens · ~{tokens} tokens · {secrets} segredos mascarados)",
        "Markdown context copied ({items} items · ~{tokens} tokens · {secrets} secrets masked)",
    ),
    (
        "ui.omitted_by_budget",
        "Omitidos pelo orçamento ({count})",
        "Omitted by budget ({count})",
    ),
    ("ui.omitted_chip", "Omitidos ({count})", "Omitted ({count})"),
    (
        "ui.omitted_chars_total",
        "{chars} chars omitidos",
        "{chars} chars omitted",
    ),
    ("ui.omitted_chars", "{chars} chars", "{chars} chars"),
    (
        "ui.omission_budget_exhausted",
        "orçamento cheio",
        "budget exhausted",
    ),
    (
        "ui.omission_insufficient_room",
        "espaço insuficiente",
        "insufficient room",
    ),
    ("ui.omitted_kind_workspace", "Workspace", "Workspace"),
    ("ui.omitted_kind_agent", "Agente", "Agent"),
    ("ui.omitted_kind_skill", "Skill", "Skill"),
    ("ui.omitted_kind_rules", "Regras", "Rules"),
    ("ui.omitted_kind_spec", "Especificação", "Spec"),
    ("ui.omitted_kind_stack", "Stack", "Stack"),
    ("ui.omitted_kind_skills", "Skills", "Skills"),
    ("ui.omitted_kind_file", "Arquivo", "File"),
    ("ui.omitted_kind_git", "Git", "Git"),
    ("ui.omitted_kind_mention", "Menção @", "@ Mention"),
    ("ui.omitted_kind_tree", "Árvore", "Tree"),
    ("ui.omitted_kind_other", "Outro", "Other"),
    ("ui.omitted_pin_action", "Fixar", "Pin"),
    (
        "ui.omitted_step_up_budget",
        "↑ Aumentar para {level}",
        "↑ Raise to {level}",
    ),
    (
        "ui.omitted_budget_at_max",
        "Orçamento no máximo",
        "Budget at maximum",
    ),
    (
        "ui.preview_context",
        "Pré-visualizar conteúdo redigido",
        "Preview redacted content",
    ),
    (
        "ui.auto_masking_active",
        "Mascaramento automático ativo",
        "Automatic masking active",
    ),
    (
        "ui.payload_empty_active",
        "Nenhum item de contexto ativo para enviar.",
        "No active context items to send.",
    ),
    (
        "ui.preview_lines_more",
        "… (+{count} linhas)",
        "… (+{count} lines)",
    ),
    (
        "ui.inspect_none",
        "Os segredos foram mascarados no pedido ou em itens de contexto.",
        "Secrets were masked in the request or in context items.",
    ),
    ("ui.n_items", "+{count} itens", "+{count} items"),
    ("ui.show_less", "Mostrar menos", "Show less"),
    ("ui.pin_file", "+ Fixar arquivo", "+ Pin file"),
    (
        "ui.pin_file_title",
        "Fixar arquivo ou glob",
        "Pin file or glob",
    ),
    (
        "ui.pin_file_placeholder",
        "Buscar arquivo ou glob (ex: src/auth/*.rs)…",
        "Search file or glob (e.g. src/auth/*.rs)…",
    ),
    (
        "ui.pin_pattern_action",
        "Fixar padrão: {pattern}",
        "Pin pattern: {pattern}",
    ),
    ("ui.pinned_badge", "Fixado", "Pinned"),
    ("ui.unpin_file", "Desafixar", "Unpin"),
    (
        "ui.remove_exclusion",
        "Remover exclusão {name}",
        "Remove exclusion {name}",
    ),
    (
        "ui.pin_files_empty",
        "Nenhum arquivo encontrado.",
        "No files found.",
    ),
    (
        "ui.pin_file_blocked",
        "Arquivo sensível ou binário não pode ser fixado.",
        "Sensitive or binary files cannot be pinned.",
    ),
    ("ui.filters", "Filtros", "Filters"),
    (
        "ui.exclude_glob_placeholder",
        "Adicionar glob de exclusão (ex: *.snap)…",
        "Add exclude glob (e.g. *.snap)…",
    ),
    (
        "ui.restore_defaults",
        "Restaurar padrões",
        "Restore defaults",
    ),
    (
        "ui.ignore_file_detected",
        "{files} detectado ({count} regras ativas)",
        "{files} detected ({count} active rules)",
    ),
    (
        "ui.ignore_file_detected_one",
        "{files} detectado (1 regra ativa)",
        "{files} detected (1 active rule)",
    ),
    // --- workbench ---
    ("ui.nav_improve", "Melhorar", "Enhance"),
    ("ui.nav_models", "Modelos", "Models"),
    ("ui.nav_rules", "Regras & Estruturas", "Rules & Structures"),
    ("ui.nav_history", "Histórico", "History"),
    ("ui.nav_settings", "Configurações", "Settings"),
    ("ui.nav_agent", "Agentes", "Agents"),
    // --- agent hub (V3) ---
    ("ui.agent_private_mode", "Modo Privado", "Private Mode"),
    ("ui.agent_private_badge", "Privado", "Private"),
    (
        "ui.agent_private_mode_active_note",
        "Modo Privado ativo: histórico local e turnos de sessão não estão sendo salvos.",
        "Private Mode active: local history and session turns are not being saved.",
    ),
    ("ui.agent_tab_session", "Sessão", "Session"),
    (
        "ui.agent_tab_accounts",
        "Contas & Cotas",
        "Accounts & Quotas",
    ),
    (
        "ui.agent_tab_memory",
        "Memória & Handoff",
        "Memory & Handoff",
    ),
    (
        "ui.agent_tab_workspace",
        "Projeto & GitHub",
        "Workspace & GitHub",
    ),
    ("ui.agent_tab_tools", "Skills & MCP", "Skills & MCP"),
    (
        "ui.agent_autonomy_title",
        "Modo de Autonomia",
        "Autonomy Mode",
    ),
    (
        "ui.agent_autonomy_supervised",
        "Supervisionado",
        "Supervised",
    ),
    ("ui.agent_autonomy_moderate", "Moderado", "Moderate"),
    ("ui.agent_autonomy_advanced", "Avançado", "Advanced"),
    (
        "ui.agent_session_turns",
        "Turnos da Sessão",
        "Session Turns",
    ),
    ("ui.agent_turn_count_one", "{count} turno", "{count} turn"),
    (
        "ui.agent_turn_count_many",
        "{count} turnos",
        "{count} turns",
    ),
    (
        "ui.agent_turns_empty",
        "Nenhum turno registrado nesta sessão ainda. Melhore um prompt para iniciar o histórico.",
        "No turns recorded in this session yet. Enhance a prompt to start the history.",
    ),
    ("ui.agent_role_user", "Usuário", "User"),
    ("ui.agent_role_assistant", "Assistente", "Assistant"),
    ("ui.agent_role_system", "Sistema", "System"),
    ("ui.agent_turn_state_pending", "Pendente", "Pending"),
    ("ui.agent_turn_state_streaming", "Em andamento", "Streaming"),
    ("ui.agent_turn_state_completed", "Concluído", "Completed"),
    ("ui.agent_turn_state_cancelled", "Cancelado", "Cancelled"),
    ("ui.agent_turn_state_failed", "Falhou", "Failed"),
    ("ui.agent_turn_state_uncertain", "Incerto", "Uncertain"),
    ("ui.agent_cancel_turn", "Cancelar turno", "Cancel turn"),
    (
        "ui.agent_pending_approvals",
        "Aprovações Pendentes",
        "Pending Approvals",
    ),
    (
        "ui.agent_no_pending_approvals",
        "Nenhuma ação pendente de aprovação.",
        "No actions awaiting approval.",
    ),
    ("ui.agent_approve", "Aprovar", "Approve"),
    ("ui.agent_reject", "Rejeitar", "Reject"),
    (
        "ui.agent_routing_label",
        "Roteamento ativo",
        "Active routing",
    ),
    ("ui.agent_routing_default", "Padrão", "Default"),
    (
        "ui.agent_active_accounts_label",
        "Contas ativas",
        "Active accounts",
    ),
    ("ui.agent_quota_window_label", "Janela", "Window"),
    ("ui.agent_not_available", "n/d", "N/A"),
    (
        "ui.agent_accounts_note",
        "Credenciais protegidas via Windows Credential Manager. Sem saldo fabricado.",
        "Credentials protected via Windows Credential Manager. No fabricated balances.",
    ),
    (
        "ui.agent_build_handoff",
        "Gerar resumo sanitizado",
        "Build sanitized handoff",
    ),
    ("ui.agent_copy_handoff", "Copiar handoff", "Copy handoff"),
    (
        "ui.agent_send_to_improve",
        "Enviar para Melhorar",
        "Send to Improve",
    ),
    (
        "ui.agent_handoff_objective",
        "Continuidade do projeto {project}",
        "Project continuity for {project}",
    ),
    (
        "ui.agent_handoff_empty",
        "Nenhum resumo de continuidade gerado ainda.",
        "No continuity handoff generated yet.",
    ),
    ("ui.agent_ttl_manual", "Manual", "Manual"),
    ("ui.agent_ttl_days_one", "{count} dia", "{count} day"),
    ("ui.agent_ttl_days_many", "{count} dias", "{count} days"),
    ("ui.agent_ttl_hours_one", "{count} hora", "{count} hour"),
    ("ui.agent_ttl_hours_many", "{count} horas", "{count} hours"),
    ("ui.agent_ttl_minutes", "{count} min", "{count} min"),
    ("ui.agent_ttl_seconds", "{count} seg", "{count} sec"),
    ("ui.agent_state_on", "Ativo", "On"),
    ("ui.agent_state_off", "Inativo", "Off"),
    ("ui.agent_none", "Nenhum", "None"),
    (
        "ui.agent_changeset_label",
        "Changeset ativo",
        "Active changeset",
    ),
    (
        "ui.agent_task_label",
        "Última tarefa isolada",
        "Last isolated task",
    ),
    (
        "ui.agent_github_branch_label",
        "Branch GitHub",
        "GitHub branch",
    ),
    (
        "ui.agent_github_guard_label",
        "Proteção contra force-push/main",
        "Force-push/main guard",
    ),
    (
        "ui.agent_mcp_connected_label",
        "Servidores conectados",
        "Connected servers",
    ),
    (
        "ui.agent_mcp_tools_label",
        "Ferramentas descobertas",
        "Discovered tools",
    ),
    (
        "ui.agent_mcp_denied_label",
        "Chamadas bloqueadas",
        "Blocked calls",
    ),
    ("ui.agent_mcp_import", "Importar JSON", "Import JSON"),
    (
        "ui.agent_mcp_reload",
        "Recarregar workspace",
        "Reload workspace",
    ),
    (
        "ui.agent_mcp_reload_no_project_tip",
        "Selecione um projeto para recarregar os servidores MCP do workspace",
        "Select a project first to reload workspace MCP servers",
    ),
    ("ui.agent_mcp_remove", "Remover", "Remove"),
    ("ui.agent_mcp_disable", "Desativar", "Disable"),
    ("ui.agent_mcp_enable", "Ativar", "Enable"),
    ("ui.agent_mcp_disabled_badge", "Desativado", "Disabled"),
    (
        "ui.agent_mcp_empty",
        "Nenhum servidor MCP registrado. Importe um arquivo JSON ou abra um projeto com .mcp.json.",
        "No MCP servers registered. Import a JSON file or open a project with .mcp.json.",
    ),
    (
        "ui.agent_mcp_warnings_title",
        "Avisos de importação MCP ({count})",
        "MCP import warnings ({count})",
    ),
    ("ui.agent_mcp_dismiss_warnings", "Dispensar", "Dismiss"),
    ("ui.agent_mcp_scope_global", "Global", "Global"),
    ("ui.agent_mcp_scope_workspace", "Workspace", "Workspace"),
    ("ui.agent_mcp_transport_stdio", "stdio", "stdio"),
    ("ui.agent_mcp_transport_http", "HTTP", "HTTP"),
    (
        "ui.agent_mcp_import_toast",
        "{count} servidor(es) MCP importado(s).",
        "Imported {count} MCP server(s).",
    ),
    (
        "ui.agent_mcp_import_none",
        "Nenhum servidor MCP válido importado. Verifique os avisos.",
        "No valid MCP servers imported. Check the warnings.",
    ),
    ("ui.agent_mcp_connect", "Conectar", "Connect"),
    ("ui.agent_mcp_reconnect", "Reconectar", "Reconnect"),
    ("ui.agent_mcp_disconnect", "Desconectar", "Disconnect"),
    ("ui.agent_mcp_status_connected", "Conectado", "Connected"),
    (
        "ui.agent_mcp_status_connecting",
        "Conectando…",
        "Connecting…",
    ),
    ("ui.agent_mcp_status_error", "Erro", "Error"),
    (
        "ui.agent_mcp_status_disconnected",
        "Desconectado",
        "Disconnected",
    ),
    (
        "ui.agent_mcp_confirm_launch",
        "Confirmar execução?",
        "Confirm launch?",
    ),
    (
        "ui.agent_mcp_stdio_confirm_tip",
        "Clique novamente para confirmar a execução deste comando MCP local",
        "Click again to confirm launching this local MCP command",
    ),
    (
        "ui.agent_mcp_tools_toggle",
        "Ferramentas ({count})",
        "Tools ({count})",
    ),
    ("ui.agent_mcp_tool_read", "leitura", "read"),
    ("ui.agent_mcp_tool_write", "escrita", "write"),
    ("ui.projects_label", "PROJETOS", "PROJECTS"),
    ("ui.original_idea", "Ideia original", "Original idea"),
    ("ui.style", "Estilo", "Style"),
    ("ui.context", "Contexto", "Context"),
    ("ui.output", "Saída", "Output"),
    ("ui.structure", "Estrutura", "Structure"),
    ("ui.output_auto", "Automático", "Automatic"),
    ("ui.output_en", "Inglês", "English"),
    ("ui.output_pt", "Português", "Portuguese"),
    ("ui.structure_none", "Nenhuma", "None"),
    (
        "ui.project_context",
        "Contexto do Projeto",
        "Project Context",
    ),
    (
        "ui.secrets_masked_n",
        "Segredos mascarados: {count}",
        "Masked secrets: {count}",
    ),
    ("ui.result", "Resultado", "Result"),
    (
        "ui.result_empty",
        "O prompt melhorado aparece aqui.",
        "The enhanced prompt appears here.",
    ),
    (
        "ui.result_hint",
        "Escreva a ideia à esquerda e pressione Melhorar.",
        "Write the idea on the left and press Enhance.",
    ),
    // --- modelos ---
    (
        "ui.models_title",
        "Modelos & Cadeia de Fallback",
        "Models & Fallback Chain",
    ),
    (
        "ui.models_sub",
        "Priorize CLIs por assinatura sem API Key e defina provedores secundários para contingência automática.",
        "Prefer subscription CLIs without an API key and set secondary providers for automatic contingency.",
    ),
    (
        "ui.cli_section",
        "CLIs por Assinatura (Sem API Key)",
        "Subscription CLIs (No API Key)",
    ),
    (
        "ui.cli_detect_auto",
        "Detecção automática no PATH",
        "Automatic detection on PATH",
    ),
    ("ui.cli_connected", "Conectado", "Connected"),
    ("ui.cli_installed", "Instalado", "Installed"),
    (
        "ui.cli_sign_in_required",
        "Login necessário",
        "Sign-in required",
    ),
    (
        "ui.cli_sign_in_cmd",
        "Execute `{cmd}` no terminal para autenticar.",
        "Run `{cmd}` in your terminal to sign in.",
    ),
    ("ui.cli_missing", "Não encontrado", "Not found"),
    ("ui.move_up", "Subir", "Move up"),
    ("ui.move_down", "Descer", "Move down"),
    ("ui.custom_command", "Comando da CLI", "CLI command"),
    (
        "ui.rule_needs_project",
        "Escolha um projeto para criar regras só dele.",
        "Pick a project to create project-only rules.",
    ),
    (
        "ui.history_pick",
        "Selecione um item para ver o detalhe.",
        "Select an item to see its details.",
    ),
    (
        "ui.setup_title",
        "Configure um provedor para começar",
        "Configure a provider to get started",
    ),
    (
        "ui.setup_desc",
        "Adicione uma CLI por assinatura ou uma chave de API para melhorar prompts.",
        "Add a subscription CLI or an API key to enhance prompts.",
    ),
    (
        "ui.setup_configure",
        "Configurar provedor",
        "Configure provider",
    ),
    (
        "ui.setup_required_notice",
        "Configure um provedor de IA antes de melhorar prompts.",
        "Configure an AI provider before enhancing prompts.",
    ),
    (
        "ui.setup_use_env_keys",
        "Usar chaves do ambiente",
        "Use Env API Keys",
    ),
    (
        "ui.env_keys_enabled",
        "Chaves de ambiente ativadas.",
        "Environment API keys enabled.",
    ),
    ("ui.quick_import", "Importar snippets", "Import Snippets"),
    (
        "ui.quick_import_tooltip",
        "Importar snippets de PromptLens JSON, Raycast JSON ou Espanso YAML.",
        "Import snippets from PromptLens JSON, Raycast JSON, or Espanso YAML.",
    ),
    (
        "ui.quick_import_prompt",
        "Selecionar arquivo de snippets (PromptLens JSON, Raycast JSON ou Espanso YAML)",
        "Select snippet file (PromptLens JSON, Raycast JSON, or Espanso YAML)",
    ),
    (
        "ui.quick_import_warnings_banner",
        "{count} snippet(s) importado(s) com {warnings} aviso(s).",
        "Imported {count} snippet(s) with {warnings} warning(s).",
    ),
    (
        "ui.quick_import_warnings_show",
        "Mostrar avisos",
        "Show warnings",
    ),
    (
        "ui.quick_import_warnings_hide",
        "Recolher avisos",
        "Hide warnings",
    ),
    (
        "ui.quick_import_warn_invalid_trigger",
        "Gatilho inválido descartado: {trigger}",
        "Invalid trigger dropped: {trigger}",
    ),
    (
        "ui.quick_import_warn_invalid_regex_trigger",
        "Regex inválido descartado ({trigger}): {reason}",
        "Invalid regex trigger dropped ({trigger}): {reason}",
    ),
    (
        "ui.quick_import_warn_duplicate_trigger",
        "Gatilho duplicado no arquivo: {trigger}",
        "Duplicate trigger in file: {trigger}",
    ),
    (
        "ui.quick_import_warn_colliding_trigger",
        "Gatilho em conflito na biblioteca: {trigger}",
        "Trigger collides with existing snippet: {trigger}",
    ),
    (
        "ui.quick_import_warn_unsupported_placeholders",
        "Placeholder(s) não suportado(s): {tokens}",
        "Unsupported placeholder(s): {tokens}",
    ),
    ("ui.quick_export_json", "Exportar JSON", "Export JSON"),
    ("ui.quick_export_yaml", "Exportar YAML", "Export YAML"),
    (
        "ui.quick_exported",
        "{count} snippet(s) exportado(s) para {file}.",
        "Exported {count} snippet(s) to {file}.",
    ),
    (
        "ui.quick_exported_skipped",
        "{count} snippet(s) exportado(s) para {file} ({skipped} ignorado(s) por conter chave).",
        "Exported {count} snippet(s) to {file} ({skipped} skipped for containing a key).",
    ),
    (
        "ui.quick_export_empty",
        "Nenhum snippet para exportar.",
        "No snippets to export.",
    ),
    (
        "ui.quick_export_all_secrets",
        "Nenhum snippet exportado: {skipped} ignorado(s) por conter chave.",
        "No snippets exported: {skipped} skipped for containing a key.",
    ),
    (
        "ui.quick_export_error",
        "Não foi possível exportar snippets: {error}",
        "Could not export snippets: {error}",
    ),
    ("ui.rules_export", "Exportar JSON", "Export JSON"),
    ("ui.rules_import", "Importar JSON", "Import JSON"),
    (
        "ui.rules_exported",
        "{count} regra(s) exportada(s) para {file}.",
        "Exported {count} rule(s) to {file}.",
    ),
    (
        "ui.rules_exported_skipped",
        "{count} regra(s) exportada(s) para {file} ({skipped} ignorada(s) por conter chave).",
        "Exported {count} rule(s) to {file} ({skipped} skipped for containing a key).",
    ),
    (
        "ui.rules_export_empty",
        "Nenhuma regra para exportar.",
        "No rules to export.",
    ),
    (
        "ui.rules_export_all_secrets",
        "Nenhuma regra exportada: {skipped} ignorada(s) por conter chave.",
        "No rules exported: {skipped} skipped for containing a key.",
    ),
    (
        "ui.rules_imported",
        "{count} regra(s) importada(s).",
        "Imported {count} rule(s).",
    ),
    (
        "ui.rules_imported_skipped",
        "{count} regra(s) importada(s) ({skipped} ignorada(s) por conter chave).",
        "Imported {count} rule(s) ({skipped} skipped for containing a key).",
    ),
    (
        "ui.rules_import_empty",
        "Nenhuma regra nova encontrada no arquivo.",
        "No new rules found in the file.",
    ),
    ("ui.structures_export", "Exportar JSON", "Export JSON"),
    ("ui.structures_import", "Importar JSON", "Import JSON"),
    (
        "ui.structures_exported",
        "{count} estrutura(s) exportada(s) para {file}.",
        "Exported {count} structure(s) to {file}.",
    ),
    (
        "ui.structures_exported_skipped",
        "{count} estrutura(s) exportada(s) para {file} ({skipped} ignorada(s) por conter chave).",
        "Exported {count} structure(s) to {file} ({skipped} skipped for containing a key).",
    ),
    (
        "ui.structures_export_empty",
        "Nenhuma estrutura personalizada para exportar.",
        "No custom structures to export.",
    ),
    (
        "ui.structures_export_all_secrets",
        "Nenhuma estrutura exportada: {skipped} ignorada(s) por conter chave.",
        "No structures exported: {skipped} skipped for containing a key.",
    ),
    (
        "ui.structures_imported",
        "{count} estrutura(s) importada(s).",
        "Imported {count} structure(s).",
    ),
    (
        "ui.structures_imported_skipped",
        "{count} estrutura(s) importada(s) ({skipped} ignorada(s) por conter chave).",
        "Imported {count} structure(s) ({skipped} skipped for containing a key).",
    ),
    (
        "ui.structures_import_empty",
        "Nenhuma estrutura nova encontrada no arquivo.",
        "No new structures found in the file.",
    ),
    (
        "ui.quick_restore_starters",
        "Restaurar pacote inicial",
        "Restore Starter Pack",
    ),
    (
        "ui.quick_restored",
        "Pacote inicial restaurado.",
        "Starter pack restored.",
    ),
    (
        "ui.quick_imported",
        "{count} snippet(s) importado(s).",
        "Imported {count} snippet(s).",
    ),
    (
        "ui.quick_imported_with_warnings",
        "{count} snippet(s) importado(s) ({triggers} gatilho(s) descartado(s), {placeholders} placeholder(s) não suportado(s)).",
        "Imported {count} snippet(s) ({triggers} trigger(s) dropped, {placeholders} unsupported placeholder(s)).",
    ),
    (
        "ui.quick_import_empty",
        "Nenhum snippet novo encontrado no arquivo.",
        "No new snippets found in the file.",
    ),
    (
        "ui.quick_import_error",
        "Não foi possível importar snippets: {error}",
        "Could not import snippets: {error}",
    ),
    (
        "ui.api_key_required",
        "Informe a chave de API deste provedor.",
        "Enter an API key for this provider.",
    ),
    (
        "ui.modal_title_cli",
        "Configurar {name}",
        "Configure {name}",
    ),
    (
        "ui.cli_model_id",
        "ID do modelo (vazio = padrão da CLI)",
        "Model ID (empty = CLI default)",
    ),
    ("ui.custom_args", "Argumentos extras", "Extra arguments"),
    (
        "ui.custom_args_hint",
        "Suporta argumentos entre aspas e caminhos do Windows.",
        "Supports quoted arguments and Windows paths.",
    ),
    ("ui.command_preview", "Prévia do comando", "Command preview"),
    ("ui.command_preview_empty_cmd", "<comando>", "<command>"),
    (
        "ui.command_preview_stdin",
        "< prompt via stdin",
        "< prompt via stdin",
    ),
    (
        "ui.cli_desc_claude",
        "Usa a sessão autenticada da CLI claude local.",
        "Uses the authenticated session of the local claude CLI.",
    ),
    (
        "ui.cli_desc_codex",
        "Executa pela assinatura OpenAI na CLI codex.",
        "Runs through your OpenAI subscription in the codex CLI.",
    ),
    (
        "ui.cli_desc_agy",
        "Usa a sessão autenticada da CLI agy local.",
        "Uses the authenticated session of the local agy CLI.",
    ),
    ("ui.cli_add_chain", "Adicionar à cadeia", "Add to chain"),
    (
        "ui.cli_add_all",
        "Adicionar todas detectadas",
        "Add all detected",
    ),
    ("ui.detect_again", "Detectar novamente", "Detect again"),
    (
        "ui.chain_title",
        "Provedores por API & Locais (Cadeia de Fallback)",
        "API & Local Providers (Fallback Chain)",
    ),
    (
        "ui.chain_empty_list",
        "A cadeia está vazia. Adicione uma CLI detectada ou um provedor de API.",
        "The chain is empty. Add a detected CLI or an API provider.",
    ),
    (
        "ui.auto_fallback",
        "Fallback automático",
        "Automatic fallback",
    ),
    ("ui.test", "Testar", "Test"),
    ("ui.testing", "Testando…", "Testing…"),
    (
        "ui.conn_ok",
        "Conexão validada · {ms}ms",
        "Connection verified · {ms}ms",
    ),
    (
        "ui.conn_ok_models",
        "Conectado · {ms} ms · {count} modelos encontrados",
        "Connected · {ms} ms · {count} models found",
    ),
    (
        "ui.live_models_from_provider",
        "Modelos ao vivo do provedor · Lista online ativa",
        "Live models from provider · Online list active",
    ),
    (
        "ui.live_models_local",
        "Modelos ao vivo do provedor local",
        "Live models from local provider",
    ),
    (
        "ui.model_search_placeholder",
        "Filtrar modelos…",
        "Filter models…",
    ),
    (
        "ui.model_picker_count",
        "{shown} de {total} modelos",
        "{shown} of {total} models",
    ),
    (
        "ui.model_picker_no_matches",
        "Nenhum modelo corresponde ao filtro",
        "No models match the filter",
    ),
    (
        "ui.model_picker_more",
        "+{count} modelos — refine a busca para ver mais",
        "+{count} more models — refine your search",
    ),
    ("ui.model_badge_default", "Padrão", "Default"),
    (
        "ui.model_confirmed",
        "Confirmado pela conta · consultado em {at}",
        "Confirmed by the account · checked {at}",
    ),
    (
        "ui.model_suggested",
        "Sugestão não confirmada · use Testar para consultar a conta",
        "Unconfirmed suggestion · use Test to ask the account",
    ),
    (
        "ui.model_unavailable",
        "Indisponível: não veio no catálogo de {at}. Escolha outro modelo.",
        "Unavailable: not in the catalog of {at}. Choose another model.",
    ),
    (
        "ui.cli_model_note",
        "Sugestão não confirmada: o acesso depende da conta conectada na CLI.",
        "Unconfirmed suggestion: access depends on the account signed in to the CLI.",
    ),
    (
        "ui.online_models_disabled_notice",
        "Lista de modelos online desativada nas Configurações. Escolha o padrão ou digite o ID do modelo.",
        "Online model lists are off in Settings. Pick the default or type any model ID manually.",
    ),
    (
        "ui.conn_online_models_disabled",
        "Lista online desativada · busca remota ignorada",
        "Online list off · remote fetch skipped",
    ),
    ("ui.conn_fail", "Falhou: {error}", "Failed: {error}"),
    (
        "ui.add_provider_row",
        "Adicionar provedor (OpenAI, Anthropic, Gemini, Groq, DeepSeek, Mistral, LM Studio...)",
        "Add provider (OpenAI, Anthropic, Gemini, Groq, DeepSeek, Mistral, LM Studio...)",
    ),
    (
        "ui.key_ok",
        "Windows Credential Manager",
        "Windows Credential Manager",
    ),
    ("ui.key_env", "Variável de ambiente", "Environment variable"),
    ("ui.key_none", "Sem chave", "No key"),
    ("ui.key_local", "Local (sem chave)", "Local (no key)"),
    (
        "ui.modal_title",
        "Adicionar Provedor de IA",
        "Add AI Provider",
    ),
    (
        "ui.modal_title_edit",
        "Editar Provedor de IA",
        "Edit AI Provider",
    ),
    ("ui.provider", "Provedor", "Provider"),
    ("ui.display_name", "Nome de exibição", "Display name"),
    (
        "ui.display_name_placeholder",
        "Opcional — usa o nome do provedor",
        "Optional — uses provider name",
    ),
    ("ui.api_key_for", "API Key ({name})", "API Key ({name})"),
    (
        "ui.cred_note",
        "Nunca gravada em texto claro ou arquivos do repositório.",
        "Never written in clear text or to repository files.",
    ),
    (
        "ui.key_saved_hint",
        "Chave já guardada. Deixe em branco para manter.",
        "Key already stored. Leave blank to keep it.",
    ),
    (
        "ui.default_model",
        "Modelo padrão na cadeia",
        "Default model in the chain",
    ),
    ("ui.base_url", "URL base", "Base URL"),
    ("ui.test_conn", "Testar conexão", "Test connection"),
    ("ui.save_provider", "Salvar provedor", "Save provider"),
    ("ui.remove", "Remover", "Remove"),
    ("ui.edit", "Editar", "Edit"),
    // --- regras e estruturas ---
    ("ui.all_projects", "Todos os projetos", "All projects"),
    ("ui.built_in", "Embutida", "Built-in"),
    ("ui.struct_name", "Nome da estrutura", "Structure name"),
    // --- histórico ---
    ("ui.search_history", "Buscar no histórico", "Search history"),
    ("ui.all_models", "Todos os modelos", "All models"),
    ("ui.all_styles", "Todos os estilos", "All styles"),
    ("ui.history_pinned_filter", "Fixados", "Pinned"),
    ("ui.history_pin", "Fixar", "Pin"),
    ("ui.history_pinned", "Fixado", "Pinned"),
    ("ui.history_cards", "Cartões", "Cards"),
    ("ui.history_export", "Exportar", "Export"),
    ("ui.history_export_item", "Exportar item", "Export item"),
    (
        "ui.history_exported",
        "{n} itens exportados para {name}.",
        "Exported {n} items to {name}.",
    ),
    (
        "ui.history_exported_one",
        "Item exportado para {name}.",
        "Exported item to {name}.",
    ),
    ("ui.no_project_short", "Sem projeto", "No project"),
    ("ui.reuse", "Reutilizar no Composer", "Reuse in Composer"),
    (
        "ui.history_empty",
        "Cada prompt que você melhorar aparece aqui, pronto para reutilizar.",
        "Every prompt you improve shows up here, ready to reuse.",
    ),
    (
        "ui.history_empty_filtered",
        "Nenhum item corresponde aos filtros atuais.",
        "No entries match the active filters.",
    ),
    (
        "ui.history_empty_disabled",
        "O salvamento de histórico está desativado nas Configurações.",
        "History saving is disabled in Settings.",
    ),
    ("ui.open_settings", "Abrir Configurações", "Open Settings"),
    (
        "ui.history_error_title",
        "Não foi possível carregar o histórico.",
        "Could not load history.",
    ),
    (
        "ui.history_load_more_error",
        "Não foi possível carregar mais itens do histórico.",
        "Could not load more history entries.",
    ),
    (
        "ui.history_detail_error_title",
        "Não foi possível carregar este item.",
        "Could not load this entry.",
    ),
    (
        "ui.history_detail_error_desc",
        "Não foi possível ler este prompt no banco local. Tente carregar novamente.",
        "Could not read this prompt from the local database. Try loading it again.",
    ),
    ("ui.retry", "Tentar novamente", "Retry"),
    ("ui.ago_now", "agora", "now"),
    ("ui.ago_min", "há {n} min", "{n} min ago"),
    ("ui.ago_hour", "há {n} h", "{n} h ago"),
    ("ui.ago_day", "há {n} d", "{n} d ago"),
    ("ui.original", "Original", "Original"),
    ("ui.improved", "Melhorado", "Improved"),
    ("ui.history_title", "Histórico", "History"),
    ("ui.history_count", "{n} itens", "{n} items"),
    ("ui.clear_history", "Limpar histórico", "Clear history"),
    ("ui.clear_filtered", "Limpar filtrados", "Clear filtered"),
    (
        "ui.confirm_clear_all",
        "Confirmar: apagar tudo ({n})",
        "Confirm: clear all ({n})",
    ),
    (
        "ui.confirm_clear_scoped",
        "Confirmar: apagar {scope} ({n})",
        "Confirm: clear {scope} ({n})",
    ),
    ("ui.history_scope_filtered", "filtrados", "filtered"),
    (
        "ui.history_cleared_all",
        "{n} itens removidos do histórico.",
        "Cleared {n} items from history.",
    ),
    (
        "ui.history_cleared_filtered",
        "{n} itens filtrados removidos do histórico.",
        "Cleared {n} filtered items from history.",
    ),
    // --- configurações ---
    (
        "ui.settings_title",
        "Configurações & Privacidade",
        "Settings & Privacy",
    ),
    (
        "ui.settings_sub",
        "Ajuste atalhos globais do Windows, comportamento de Paste-back e proteções locais de dados.",
        "Tune Windows global shortcuts, Paste-back behavior and local data protections.",
    ),
    ("ui.sec_windows", "Windows & Entrega", "Windows & Delivery"),
    ("ui.global_hotkey", "Atalho global", "Global shortcut"),
    (
        "ui.hotkey_note",
        "Clique em Gravar atalho e pressione a combinação, ou escolha um atalho pronto. Vale na hora, sem reiniciar. Precisa de Ctrl, Alt ou Win; teclas A–Z, 0–9, Espaço e F1–F12.",
        "Click Record shortcut and press the combination, or pick a ready-made one. Applies instantly, no restart. Needs Ctrl, Alt or Win; keys A–Z, 0–9, Space and F1–F12.",
    ),
    ("ui.hotkey_record", "Gravar atalho", "Record shortcut"),
    (
        "ui.hotkey_recording",
        "Pressione o atalho… (Esc cancela)",
        "Press the shortcut… (Esc cancels)",
    ),
    ("ui.hotkey_active", "Ativo: {hotkey}", "Active: {hotkey}"),
    (
        "ui.hotkey_need_modifier",
        "Use Ctrl, Alt ou Win junto com a tecla.",
        "Hold Ctrl, Alt or Win together with the key.",
    ),
    (
        "ui.hotkey_bad_key",
        "Tecla não suportada ({key}). Use A–Z, 0–9, Espaço ou F1–F12.",
        "Unsupported key ({key}). Use A–Z, 0–9, Space or F1–F12.",
    ),
    (
        "ui.hotkey_inactive",
        "Nenhum atalho global ativo. Use o ícone da bandeja.",
        "No global shortcut active. Use the tray icon.",
    ),
    (
        "ui.confirm_again",
        "Clique de novo para confirmar",
        "Click again to confirm",
    ),
    (
        "ui.confirm_launch",
        "Clique de novo para disparar",
        "Click again to launch",
    ),
    (
        "ui.confirm_launch_key",
        "Pressione Ctrl+T de novo para abrir o terminal.",
        "Press Ctrl+T again to open the terminal.",
    ),
    (
        "ui.confirm_discard_draft",
        "Alterações não salvas no rascunho. Pressione Esc de novo para descartar.",
        "Unsaved draft edits. Press Esc again to discard.",
    ),
    (
        "ui.draft_saved_on_navigation",
        "Alterações do rascunho salvas.",
        "Draft edits saved.",
    ),
    (
        "ui.confirm_discard_provider",
        "Alterações não salvas no provedor. Clique ou pressione Esc de novo para descartar.",
        "Unsaved provider edits. Click or press Esc again to discard.",
    ),
    (
        "ui.confirm_discard_edit",
        "Alterações não salvas. Clique ou pressione Esc de novo para descartar.",
        "Unsaved changes. Click or press Esc again to discard.",
    ),
    (
        "ui.confirm_undo_discard_draft",
        "Alterações não salvas no rascunho. Clique em Desfazer de novo para descartar e restaurar.",
        "Unsaved draft edits. Click Undo again to discard and restore.",
    ),
    (
        "ui.paste_elevated",
        "A janela de destino roda como administrador e o Windows bloqueia a colagem automática. O texto está na área de transferência: cole com Ctrl+V.",
        "The target window runs as administrator and Windows blocks automatic pasting. The text is on the clipboard: paste with Ctrl+V.",
    ),
    (
        "ui.cli_template",
        "Template de CLI personalizado",
        "Custom CLI template",
    ),
    (
        "ui.cli_template_note",
        "Comando PowerShell para \"Abrir no Windows Terminal\". Use {{prompt}} e {{dir}}. Vazio = só abre o terminal.",
        "PowerShell command for \"Open in Windows Terminal\". Use {{prompt}} and {{dir}}. Empty = just opens the terminal.",
    ),
    (
        "ui.cli_template_saved",
        "Template de CLI salvo.",
        "CLI template saved.",
    ),
    (
        "ui.sec_sync",
        "Sync entre máquinas (JSON)",
        "Multi-machine sync (JSON)",
    ),
    (
        "ui.sync_file",
        "Arquivo de sync compartilhado",
        "Shared sync file",
    ),
    (
        "ui.sync_file_saved",
        "Arquivo de sync salvo.",
        "Sync file saved.",
    ),
    (
        "ui.sync_file_cleared",
        "Sync desativado (arquivo removido).",
        "Sync disabled (file cleared).",
    ),
    ("ui.sync_browse", "Escolher…", "Browse…"),
    ("ui.sync_clear", "Limpar", "Clear"),
    ("ui.syncing", "Sincronizando…", "Syncing…"),
    (
        "ui.sync_status_unconfigured",
        "Sync desativado — escolha um arquivo JSON para ativar.",
        "Sync disabled — choose a JSON file to enable.",
    ),
    (
        "ui.sync_status_no_scope",
        "Nenhum domínio selecionado — ative ao menos um escopo acima.",
        "No domains selected — enable at least one scope above.",
    ),
    (
        "ui.sync_status_ready",
        "Pronto para sincronizar.",
        "Ready to sync.",
    ),
    (
        "ui.sync_status_last",
        "Último sync às {at}: {summary}",
        "Last synced at {at}: {summary}",
    ),
    (
        "ui.sync_status_error",
        "Erro no sync: {error}",
        "Sync error: {error}",
    ),
    (
        "ui.sync_path_placeholder",
        r"C:\Users\você\OneDrive\PromptLens\sync.json",
        r"C:\Users\you\OneDrive\PromptLens\sync.json",
    ),
    (
        "ui.sync_note",
        "Sincroniza os domínios selecionados (regras, estruturas, Quick Prompts, pastas, slots fixos e filtros de projeto) mantendo a alteração mais recente e exclusões por 90 dias. Chaves de API nunca são sincronizadas.",
        "Syncs selected domains (rules, structures, Quick Prompts, folders, pinned slots, and project filters) using newest-wins and 90-day deletions. API keys are never synced.",
    ),
    ("ui.sync_scope_rules", "Regras", "Rules"),
    ("ui.sync_scope_structures", "Estruturas", "Structures"),
    (
        "ui.sync_scope_quick",
        "Quick Prompts e pastas (inclui slots fixos)",
        "Quick Prompts & folders (includes pinned slots)",
    ),
    ("ui.sync_now", "Sincronizar agora", "Sync now"),
    ("ui.sync_export", "Exportar JSON…", "Export JSON…"),
    ("ui.sync_import", "Importar JSON…", "Import JSON…"),
    (
        "ui.sync_no_path",
        "Informe o arquivo de sync (ex.: numa pasta do OneDrive) e clique em Aplicar.",
        "Enter the sync file (e.g. in a OneDrive folder) and click Apply.",
    ),
    (
        "ui.sync_done",
        "Sync concluído: regras {rules} · estruturas {structures} · Quick Prompts {quick} · {skipped} ignorados por conter chave.",
        "Sync done: rules {rules} · structures {structures} · Quick Prompts {quick} · {skipped} skipped for containing a key.",
    ),
    (
        "ui.paste_shortcut",
        "Atalho de Paste-back",
        "Paste-back shortcut",
    ),
    ("ui.paste_auto", "Auto", "Auto"),
    (
        "ui.paste_shortcut_hint",
        "No modo Auto, terminais comuns usam Ctrl+Shift+V e editores ou navegadores usam Ctrl+V.",
        "In Auto mode, common terminals use Ctrl+Shift+V and editors or browsers use Ctrl+V.",
    ),
    (
        "ui.paste_custom_apps",
        "Executáveis extras com Ctrl+Shift+V",
        "Extra Ctrl+Shift+V executables",
    ),
    (
        "ui.paste_custom_apps_placeholder",
        "ex.: myterm.exe, cmder.exe",
        "e.g. myterm.exe, cmder.exe",
    ),
    (
        "ui.paste_custom_apps_hint",
        "Separe executáveis por vírgula (ex.: myterm.exe). Usado apenas no modo Auto.",
        "Separate executable names with commas (e.g. myterm.exe). Used only in Auto mode.",
    ),
    (
        "ui.paste_builtin_apps",
        "Terminais reconhecidos automaticamente: {apps}",
        "Built-in terminals detected automatically: {apps}",
    ),
    (
        "ui.paste_custom_apps_saved",
        "Executáveis extras de paste-back salvos.",
        "Extra paste-back executables saved.",
    ),
    (
        "ui.capture_selection",
        "Capturar texto selecionado ao abrir",
        "Capture selected text on open",
    ),
    (
        "ui.preserve_clipboard",
        "Restaurar área de transferência após colar",
        "Restore clipboard after paste-back",
    ),
    (
        "ui.system_trigger_expansion",
        "Expandir gatilhos automaticamente em outros apps (Windows)",
        "Auto-expand triggers in external apps (Windows)",
    ),
    (
        "ui.system_trigger_expansion_hint",
        "Opcional (desativado por padrão). Detecta gatilhos de Quick Prompts em outros apps sem gravar teclas em disco e pode ser pausado pela bandeja.",
        "Opt-in (off by default). Expands Quick Prompt triggers in external apps without logging keystrokes, and can be paused from the tray.",
    ),
    (
        "ui.trigger_undo_backspace",
        "Desfazer expansão com Backspace",
        "Undo expansion with Backspace",
    ),
    (
        "ui.trigger_undo_backspace_hint",
        "Pressionar Backspace logo após expandir um gatilho restaura o texto original digitado.",
        "Pressing Backspace right after a trigger expands restores the original typed trigger.",
    ),
    (
        "ui.trigger_blocked_apps",
        "Apps bloqueados para expansão automática",
        "Blocked apps for auto-expansion",
    ),
    (
        "ui.trigger_blocked_apps_placeholder",
        "ex.: myvault.exe, banking.exe",
        "e.g. myvault.exe, banking.exe",
    ),
    (
        "ui.trigger_blocked_apps_hint",
        "Separe executáveis por vírgula. Janelas elevadas (Administrador) e o próprio PromptLens são sempre ignorados.",
        "Separate executable names with commas. Elevated (Administrator) windows and PromptLens itself are always skipped.",
    ),
    (
        "ui.trigger_builtin_blocked_apps",
        "Apps sensíveis bloqueados automaticamente: {apps}",
        "Sensitive apps blocked automatically: {apps}",
    ),
    (
        "ui.trigger_blocked_apps_saved",
        "Lista de apps bloqueados salva.",
        "Blocked apps list saved.",
    ),
    (
        "ui.external_terminal",
        "Terminal externo",
        "External terminal",
    ),
    (
        "ui.external_terminal_saved",
        "Terminal externo salvo.",
        "External terminal saved.",
    ),
    (
        "ui.editor",
        "Editor ao abrir arquivo",
        "Editor to open files",
    ),
    ("ui.editor_saved", "Editor salvo.", "Editor saved."),
    (
        "ui.start_windows",
        "Iniciar com o Windows",
        "Start with Windows",
    ),
    (
        "ui.sec_privacy",
        "Privacidade & Segurança",
        "Privacy & Security",
    ),
    (
        "ui.mask_secrets",
        "Mascarar segredos antes de enviar",
        "Mask secrets before sending",
    ),
    (
        "ui.save_history",
        "Salvar histórico local em SQLite",
        "Save local history in SQLite",
    ),
    (
        "ui.use_env",
        "Usar variáveis de ambiente quando sem chave salva",
        "Use environment variables when no key is saved",
    ),
    (
        "ui.online_models",
        "Buscar listas de modelos online",
        "Fetch model lists online",
    ),
    (
        "ui.privacy_footer",
        "100% local · Chaves no Windows Credential Manager",
        "100% local · Keys in Windows Credential Manager",
    ),
    (
        "ui.sec_appearance",
        "Aparência & Idioma",
        "Appearance & Language",
    ),
    ("ui.theme_label", "Tema", "Theme"),
    ("ui.theme_dark", "Escuro", "Dark"),
    ("ui.theme_light", "Claro", "Light"),
    ("ui.theme_system", "Sistema", "System"),
    ("ui.language", "Idioma da interface", "Interface language"),
    ("ui.lang_pt", "Português (BR)", "Português (BR)"),
    ("ui.lang_en", "English", "English"),
    ("ui.data_folder", "Pasta de dados", "Data folder"),
    // --- Quick Prompts (P5) ---
    ("ui.nav_quick", "Quick Prompts", "Quick Prompts"),
    ("ui.quick_title", "Quick Prompts", "Quick Prompts"),
    (
        "ui.quick_sub",
        "Snippets prontos disparados na hora, sem LLM e sem rede. Variáveis: {{branch}}, {{workspace}}, {{clipboard}}, {{date}}, {{time}}, {{datetime}}, {{selection}}, {{cursor}}.",
        "Ready-made snippets fired instantly, no LLM and no network. Variables: {{branch}}, {{workspace}}, {{clipboard}}, {{date}}, {{time}}, {{datetime}}, {{selection}}, {{cursor}}.",
    ),
    ("ui.quick_new", "Novo snippet", "New snippet"),
    ("ui.quick_new_folder", "Nova pasta", "New folder"),
    (
        "ui.quick_empty",
        "Nenhum snippet ainda. Crie o primeiro, fixe-o num slot 1–8 ou importe de PromptLens JSON, Raycast JSON ou Espanso YAML.",
        "No snippets yet. Create the first one, pin it to a slot 1–8, or import from PromptLens JSON, Raycast JSON, or Espanso YAML.",
    ),
    ("ui.quick_grid", "Grade", "Grid"),
    ("ui.quick_list", "Lista", "List"),
    ("ui.quick_append", "Append", "Append"),
    (
        "ui.quick_append_hint",
        "Anexa ao rascunho (Shift+Clique)",
        "Appends to the draft (Shift+Click)",
    ),
    ("ui.quick_run", "Usar", "Use"),
    ("ui.quick_root", "Sem pasta", "No folder"),
    ("ui.quick_folder_none", "Sem pasta", "No folder"),
    ("ui.quick_folder_label", "Pasta", "Folder"),
    ("ui.quick_folder_name", "Nome da pasta", "Folder name"),
    ("ui.quick_title_label", "Título", "Title"),
    ("ui.quick_trigger_label", "Gatilho", "Trigger"),
    (
        "ui.quick_trigger_placeholder",
        ":review (opcional)",
        ":review (optional)",
    ),
    ("ui.quick_include_apps_label", "Só nos apps", "Only in apps"),
    (
        "ui.quick_exclude_apps_label",
        "Excluir nos apps",
        "Exclude in apps",
    ),
    (
        "ui.quick_app_filter_placeholder",
        "windowsterminal.exe, code.exe (opcional)",
        "windowsterminal.exe, code.exe (optional)",
    ),
    (
        "ui.err_quick_trigger_whitespace",
        "O gatilho não pode conter espaços.",
        "Trigger cannot contain spaces.",
    ),
    (
        "ui.err_quick_trigger_duplicate",
        "Já existe outro snippet com este gatilho neste escopo.",
        "Another snippet already uses this trigger in this scope.",
    ),
    ("ui.quick_trigger_mode_literal", "Literal", "Literal"),
    ("ui.quick_trigger_mode_regex", "Regex", "Regex"),
    (
        "ui.quick_trigger_regex_captures",
        "Variáveis capturadas: {vars}",
        "Captured variables: {vars}",
    ),
    (
        "ui.err_quick_trigger_regex_invalid",
        "Padrão regex inválido.",
        "Invalid regex pattern.",
    ),
    (
        "ui.err_quick_trigger_regex_empty_match",
        "O padrão regex não pode casar com texto vazio.",
        "Regex pattern must not match empty text.",
    ),
    (
        "ui.err_quick_trigger_regex_too_long",
        "O padrão regex excede o limite máximo de caracteres.",
        "Regex pattern exceeds the maximum length.",
    ),
    (
        "ui.err_quick_trigger_regex_multiline",
        "O padrão regex não pode conter quebras de linha.",
        "Regex pattern cannot contain line breaks.",
    ),
    (
        "ui.err_folder_filter_trigger_conflict",
        "Este filtro cria conflito de gatilho para: {triggers}",
        "This filter creates a trigger conflict for: {triggers}",
    ),
    (
        "ui.err_folder_delete_trigger_conflict",
        "Não é possível excluir a pasta porque causaria conflito de gatilho para: {triggers}",
        "Cannot delete folder because it would create a trigger conflict for: {triggers}",
    ),
    ("ui.trigger_pop_title", "Triggers", "Triggers"),
    ("ui.trigger_pop_expand", "expandir", "expand"),
    ("ui.trigger_pop_close", "fechar", "close"),
    ("ui.mention_pop_title", "Contexto @", "@ Context"),
    ("ui.mention_pop_add", "anexar", "attach"),
    ("ui.mention_kind_file", "Arquivo", "File"),
    ("ui.mention_kind_folder", "Pasta", "Folder"),
    ("ui.mention_kind_git", "Git", "Git"),
    ("ui.mention_kind_url", "URL", "URL"),
    ("ui.url_mention_loading", "carregando…", "loading…"),
    ("ui.url_mention_failed", "falhou", "failed"),
    ("ui.url_mention_retry", "Tentar novamente", "Retry"),
    (
        "ui.url_mention_blocked",
        "URL inválida ou bloqueada por segurança.",
        "Invalid or blocked URL.",
    ),
    ("ui.remove_mention", "Remover menção", "Remove mention"),
    (
        "ui.quick_insert_placeholder",
        "Inserir marcador",
        "Insert placeholder",
    ),
    ("ui.quick_text_label", "Texto do snippet", "Snippet text"),
    (
        "ui.quick_slot_label",
        "Slot fixo (Ctrl+1…8)",
        "Pinned slot (Ctrl+1…8)",
    ),
    ("ui.quick_slot_none", "Nenhum", "None"),
    ("ui.quick_slot_empty", "vazio", "empty"),
    (
        "ui.quick_scope_project",
        "Só neste projeto",
        "This project only",
    ),
    ("ui.quick_scope_badge_project", "Projeto", "Project"),
    ("ui.quick_confirm_2", "Exigir 2 cliques", "Require 2 clicks"),
    ("ui.quick_confirm_2_badge", "2 cliques", "2 clicks"),
    (
        "ui.quick_confirm_hint",
        "Clique de novo (ou repita o atalho) para disparar o Quick Prompt.",
        "Click again (or repeat the shortcut) to fire the Quick Prompt.",
    ),
    ("ui.quick_mode_send", "Enviar direto", "Send directly"),
    ("ui.quick_badge_send", "Envia", "Sends"),
    ("ui.quick_icon_label", "Ícone", "Icon"),
    ("ui.quick_color_label", "Cor", "Color"),
    ("ui.quick_color_accent", "Acento", "Accent"),
    ("ui.quick_color_ok", "Verde", "Green"),
    ("ui.quick_color_warn", "Âmbar", "Amber"),
    ("ui.quick_color_muted", "Neutro", "Neutral"),
    (
        "ui.quick_appended",
        "Anexado ao rascunho.",
        "Appended to the draft.",
    ),
    ("ui.quick_slots_bar", "Slots", "Slots"),
    ("ui.quick_history", "Histórico ({n})", "History ({n})"),
    (
        "ui.quick_history_empty",
        "Nenhuma revisão anterior salva ainda.",
        "No previous revisions saved yet.",
    ),
    (
        "ui.quick_history_before",
        "Revisão selecionada",
        "Selected revision",
    ),
    ("ui.quick_history_after", "Texto atual", "Current text"),
    (
        "ui.quick_history_title_changed",
        "Título na revisão: {title}",
        "Revision title: {title}",
    ),
    (
        "ui.quick_history_restore",
        "Restaurar esta revisão",
        "Restore this revision",
    ),
    (
        "ui.quick_history_restored",
        "Revisão restaurada. A versão anterior foi salva no histórico.",
        "Revision restored. The previous version was saved to history.",
    ),
    (
        "ui.quick_search_placeholder",
        "Buscar quick prompts por título, texto ou pasta…",
        "Search quick prompts by title, text, or folder…",
    ),
    ("ui.quick_scope_all", "Todos", "All"),
    ("ui.quick_scope_global", "Global", "Global"),
    ("ui.quick_badge_insert", "Insere", "Insert"),
    ("ui.quick_slot_badge", "Slot {n}", "Slot {n}"),
    ("ui.quick_matches_count", "{n} resultados", "{n} matches"),
    (
        "ui.quick_search_empty",
        "Nenhum quick prompt corresponde ao filtro atual.",
        "No quick prompts match the current filter.",
    ),
    (
        "ui.quick_open_picker",
        "Abrir Quick Prompts (Ctrl+K)",
        "Open Quick Prompts (Ctrl+K)",
    ),
    (
        "ui.quick_confirm_armed",
        "Pressione Enter ou clique de novo para disparar",
        "Press Enter or click again to run",
    ),
    (
        "ui.quick_no_project",
        "Abra um projeto para criar snippets só dele.",
        "Open a project to create project-only snippets.",
    ),
    // --- validação inline e tooltips ---
    (
        "ui.err_rule_body_required",
        "O conteúdo da regra é obrigatório.",
        "Rule content is required.",
    ),
    (
        "ui.err_struct_name_required",
        "O nome da estrutura é obrigatório.",
        "Structure name is required.",
    ),
    (
        "ui.err_struct_sections_required",
        "Informe ao menos uma seção.",
        "Enter at least one section.",
    ),
    (
        "ui.err_quick_text_required",
        "O texto do snippet é obrigatório.",
        "Snippet text is required.",
    ),
    (
        "ui.err_folder_name_required",
        "O nome da pasta é obrigatório.",
        "Folder name is required.",
    ),
    (
        "ui.err_field_required",
        "Preencha este campo.",
        "This field is required.",
    ),
    ("ui.remove_attachment", "Remover anexo", "Remove attachment"),
    ("ui.pin_project", "Fixar projeto", "Pin project"),
    ("ui.unpin_project", "Desafixar projeto", "Unpin project"),
    ("ui.open_file", "Abrir arquivo", "Open file"),
    // --- navegação, validação, histórico e revisão ---
    ("ui.tab_navigate", "Navegar", "Navigate"),
    (
        "ui.style_empty",
        "Nenhum estilo encontrado para \"{query}\".",
        "No styles match \"{query}\".",
    ),
    (
        "ui.projects_empty",
        "Nenhum projeto encontrado para \"{query}\".",
        "No projects match \"{query}\".",
    ),
    (
        "ui.base_url_required",
        "Informe a URL base do provedor.",
        "Enter the provider base URL.",
    ),
    (
        "ui.model_required",
        "Informe o modelo padrão.",
        "Enter the default model.",
    ),
    (
        "ui.command_required",
        "Informe o comando da CLI.",
        "Enter the CLI command.",
    ),
    (
        "ui.custom_args_unclosed_quote",
        "Feche todas as aspas abertas em Argumentos extras.",
        "Close all open quotes in Extra arguments.",
    ),
    (
        "ui.custom_args_control_char",
        "Argumentos extras não podem conter quebras de linha ou caracteres nulos.",
        "Extra arguments cannot contain newlines or NUL characters.",
    ),
    (
        "ui.custom_args_unsafe_cmd_shim",
        "Scripts .cmd/.bat não aceitam metacaracteres de shell (\", %, ^, &, |, <, >, !) nos argumentos.",
        ".cmd/.bat shims cannot accept shell metacharacters (\", %, ^, &, |, <, >, !) in arguments.",
    ),
    ("ui.clear_filters", "Limpar filtros", "Clear filters"),
    ("ui.load_more", "Carregar mais", "Load more"),
    ("ui.loading_more", "Carregando…", "Loading…"),
    ("ui.history_loaded", "{n} carregados", "{n} loaded"),
    (
        "ui.large_diff_notice",
        "Texto muito longo para comparação palavra a palavra. Exibindo diferença simplificada.",
        "Text is too large for word-by-word diff. Showing a simplified comparison.",
    ),
    ("ui.hunk_revert_title", "Reverter trechos", "Revert hunks"),
    (
        "ui.hunk_overflow",
        "+{n} alterações ocultas",
        "+{n} more changes hidden",
    ),
    ("ui.quick_choice_group", "Opções {n}", "Options {n}"),
];

fn find(key: &str) -> Option<&'static Entry> {
    TABLES
        .iter()
        .flat_map(|table| table.iter())
        .find(|(k, _, _)| *k == key)
}

/// Texto de `key` no idioma: tabela da interface primeiro, depois o dicionário do núcleo.
pub fn tx(lang: Lang, key: &'static str) -> &'static str {
    match find(key) {
        Some((_, pt, en)) => match lang {
            Lang::PtBr => pt,
            Lang::En => en,
        },
        None => promptlens_core::i18n::t(lang, key),
    }
}

/// Como [`tx`], trocando `{nome}` pelos valores de `args`.
pub fn trx(lang: Lang, key: &'static str, args: &[(&str, &str)]) -> String {
    let mut text = tx(lang, key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// Atalho curto usado pelas views: `l.t("ui.copy")`.
#[derive(Clone, Copy)]
pub struct L(pub Lang);

impl L {
    pub fn t(self, key: &'static str) -> SharedString {
        tx(self.0, key).into()
    }

    pub fn f(self, key: &'static str, args: &[(&str, &str)]) -> String {
        trx(self.0, key, args)
    }

    pub fn lang(self) -> Lang {
        self.0
    }

    pub fn fresh_reader_error(self, err: &crate::engine::FreshReaderError) -> String {
        match err {
            crate::engine::FreshReaderError::NoProvider => {
                self.t("ui.fresh_reader_err_no_provider").to_string()
            }
            crate::engine::FreshReaderError::Cancelled => {
                self.t("ui.fresh_reader_err_cancelled").to_string()
            }
            crate::engine::FreshReaderError::EmptyResponse => {
                self.t("ui.fresh_reader_err_empty").to_string()
            }
            crate::engine::FreshReaderError::Provider(msg) if !msg.trim().is_empty() => msg.clone(),
            crate::engine::FreshReaderError::Provider(_)
            | crate::engine::FreshReaderError::Unexpected => {
                self.t("ui.fresh_reader_err_unexpected").to_string()
            }
        }
    }
}

fn pick(lang: Lang, pt: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::PtBr => pt,
        Lang::En => en,
    }
}

/// Mensagens exibidas no script PowerShell ao abrir o terminal externo (ASCII para compatibilidade com PowerShell 5.1).
pub fn terminal_messages(lang: Lang) -> TerminalMessages {
    match lang {
        Lang::PtBr => TerminalMessages {
            terminal_ready: "PromptLens: terminal pronto na pasta do projeto.".to_string(),
            prompt_copied_hint: "O prompt esta na area de transferencia (Ctrl+Shift+V para colar)."
                .to_string(),
        },
        Lang::En => TerminalMessages::default(),
    }
}

fn format_secret_guard_target(lang: Lang, target: SecretGuardTarget) -> &'static str {
    match target {
        SecretGuardTarget::Settings => pick(lang, "configurações", "settings"),
        SecretGuardTarget::Profiles => pick(lang, "perfis de modelos", "model profiles"),
        SecretGuardTarget::Prefs => pick(lang, "preferências", "preferences"),
        SecretGuardTarget::SyncFile => pick(lang, "arquivo de sync", "sync file"),
        SecretGuardTarget::SessionDraft => pick(lang, "rascunho da sessão", "session draft"),
        SecretGuardTarget::SwarmDraft => pick(lang, "rascunho do Swarm", "Swarm draft"),
        SecretGuardTarget::McpServers => pick(lang, "servidores MCP", "MCP servers"),
    }
}

fn format_storage_domain(lang: Lang, domain: StorageDomain) -> &'static str {
    match domain {
        StorageDomain::Settings => pick(lang, "Configurações", "Settings"),
        StorageDomain::Profiles => pick(lang, "Perfis de modelos", "Model profiles"),
        StorageDomain::Projects => pick(lang, "Projetos recentes", "Recent projects"),
        StorageDomain::ProjectFilters => pick(lang, "Filtros de projeto", "Project filters"),
        StorageDomain::Rules => pick(lang, "Regras", "Rules"),
        StorageDomain::Structures => pick(lang, "Estruturas", "Structures"),
        StorageDomain::EvalCases => pick(lang, "Casos de avaliação", "Evaluation cases"),
        StorageDomain::Quick => pick(lang, "Quick Prompts", "Quick Prompts"),
        StorageDomain::Telemetry => pick(lang, "Estatísticas locais", "Local telemetry"),
        StorageDomain::History => pick(lang, "Histórico em SQLite", "SQLite history"),
        StorageDomain::McpServers => pick(lang, "Servidores MCP", "MCP servers"),
    }
}

pub fn format_storage_warning(lang: Lang, warning: StorageLoadWarning) -> String {
    let domain = format_storage_domain(lang, warning.domain);
    match warning.kind {
        StorageWarningKind::Io => match lang {
            Lang::PtBr => {
                format!("{domain}: não foi possível ler o arquivo local; usando valores padrão.")
            }
            Lang::En => format!("{domain}: could not read local file; using default values."),
        },
        StorageWarningKind::Json => match lang {
            Lang::PtBr => {
                format!("{domain}: arquivo local inválido; usando valores padrão.")
            }
            Lang::En => format!("{domain}: local file was invalid; using default values."),
        },
        StorageWarningKind::Sql => match lang {
            Lang::PtBr => {
                format!("{domain}: não foi possível abrir o banco SQLite; usando histórico vazio.")
            }
            Lang::En => {
                format!("{domain}: could not open the SQLite database; using empty history.")
            }
        },
        StorageWarningKind::Other => match lang {
            Lang::PtBr => {
                format!(
                    "{domain}: não foi possível carregar os dados locais; usando valores padrão."
                )
            }
            Lang::En => format!("{domain}: could not load local data; using default values."),
        },
    }
}

pub fn format_storage_open_cancelled(lang: Lang) -> String {
    pick(
        lang,
        "A inicialização da pasta de dados foi cancelada. Tente reabrir o PromptLens.",
        "Data folder initialization was cancelled. Try reopening PromptLens.",
    )
    .to_string()
}

pub fn format_storage_open_error(lang: Lang, error: &StorageError) -> String {
    match error {
        StorageError::InsideRepository(_) => pick(
            lang,
            "Não foi possível abrir a pasta de dados: ela não pode ficar dentro de um repositório Git.",
            "Could not open the data folder: it cannot be inside a Git repository.",
        )
        .to_string(),
        StorageError::Io(_) => pick(
            lang,
            "Não foi possível abrir a pasta de dados. Verifique as permissões de leitura e escrita.",
            "Could not open the data folder. Check read and write permissions.",
        )
        .to_string(),
        StorageError::Json(_) => pick(
            lang,
            "Não foi possível abrir a pasta de dados porque um arquivo local está corrompido.",
            "Could not open the data folder because a local file is corrupted.",
        )
        .to_string(),
        StorageError::Sql(_) => pick(
            lang,
            "Não foi possível abrir o histórico local em SQLite.",
            "Could not open the local SQLite history database.",
        )
        .to_string(),
        StorageError::SecretDetected(target) => {
            let area = format_secret_guard_target(lang, *target);
            match lang {
                Lang::PtBr => format!(
                    "Gravação bloqueada em {area}: foi detectada uma chave de API em texto puro."
                ),
                Lang::En => format!(
                    "Save blocked for {area}: a plaintext API key was detected."
                ),
            }
        }
        StorageError::InvalidProfile(_) => pick(
            lang,
            "Não foi possível abrir a pasta de dados devido a um perfil de modelo inválido.",
            "Could not open the data folder due to an invalid model profile.",
        )
        .to_string(),
        StorageError::NotFound => pick(
            lang,
            "Não foi possível encontrar a pasta de dados.",
            "Could not find the data folder.",
        )
        .to_string(),
        StorageError::UnsupportedSyncVersion(version) => match lang {
            Lang::PtBr => format!(
                "O arquivo de sync usa a versão {version}, criada por uma versão mais nova do PromptLens."
            ),
            Lang::En => format!(
                "The sync file uses version {version}, created by a newer version of PromptLens."
            ),
        },
    }
}

fn format_storage_save_error(lang: Lang, error: &StorageError) -> String {
    match error {
        StorageError::Io(_) => pick(
            lang,
            "Não foi possível salvar no disco. Verifique espaço livre e permissões da pasta de dados.",
            "Could not save to disk. Check free space and data folder permissions.",
        )
        .to_string(),
        StorageError::Json(_) => pick(
            lang,
            "Não foi possível serializar os dados locais para salvar.",
            "Could not serialize local data for saving.",
        )
        .to_string(),
        StorageError::Sql(_) => pick(
            lang,
            "Não foi possível atualizar o histórico local em SQLite.",
            "Could not update the local SQLite history database.",
        )
        .to_string(),
        StorageError::InsideRepository(_) => pick(
            lang,
            "Não foi possível salvar: a pasta de dados não pode ficar dentro de um repositório Git.",
            "Could not save: the data folder cannot be inside a Git repository.",
        )
        .to_string(),
        StorageError::SecretDetected(target) => {
            let area = format_secret_guard_target(lang, *target);
            match lang {
                Lang::PtBr => format!(
                    "Não foi possível salvar {area}: foi detectado um segredo em texto puro. Chaves de API ficam no Windows Credential Manager."
                ),
                Lang::En => format!(
                    "Could not save {area}: a plaintext secret was detected. API keys belong in Windows Credential Manager."
                ),
            }
        }
        StorageError::InvalidProfile(_) => pick(
            lang,
            "Não foi possível salvar: o perfil de modelo tem dados inválidos.",
            "Could not save: the model profile contains invalid data.",
        )
        .to_string(),
        StorageError::NotFound => pick(
            lang,
            "Não foi possível salvar: arquivo de destino não encontrado.",
            "Could not save: target file was not found.",
        )
        .to_string(),
        StorageError::UnsupportedSyncVersion(version) => match lang {
            Lang::PtBr => format!(
                "Não foi possível salvar: o arquivo de sync usa a versão {version}, criada por uma versão mais nova do PromptLens."
            ),
            Lang::En => format!(
                "Could not save: the sync file uses version {version}, created by a newer version of PromptLens."
            ),
        },
    }
}

fn format_secret_error(lang: Lang, error: &SecretError) -> String {
    match error {
        SecretError::EmptyKey => pick(
            lang,
            "Não foi possível salvar a chave de API no Windows Credential Manager: identificador inválido.",
            "Could not save the API key in Windows Credential Manager: invalid key identifier.",
        )
        .to_string(),
        SecretError::BackendFailed { .. } => pick(
            lang,
            "Não foi possível acessar o Windows Credential Manager para salvar a chave de API.",
            "Could not access Windows Credential Manager to save the API key.",
        )
        .to_string(),
    }
}

pub fn format_save_error(lang: Lang, error: &SaveError) -> String {
    match error {
        SaveError::Storage(e) => format_storage_save_error(lang, e),
        SaveError::Secret(e) => format_secret_error(lang, e),
    }
}

pub fn format_sync_domain_status(lang: Lang, report: DomainSyncReport, enabled: bool) -> String {
    if !enabled {
        return pick(lang, "(pausado)", "(paused)").to_string();
    }
    match lang {
        Lang::PtBr => format!("{} recebidos, {} enviados", report.pulled, report.pushed),
        Lang::En => format!("{} pulled, {} pushed", report.pulled, report.pushed),
    }
}

pub fn format_sync_error(lang: Lang, error: &StorageError) -> String {
    match error {
        StorageError::Io(_) => pick(
            lang,
            "Falha no sync: não foi possível ler ou gravar o arquivo de sync. Verifique se o caminho existe e está acessível.",
            "Sync failed: could not read or write the sync file. Check that the path exists and is accessible.",
        )
        .to_string(),
        StorageError::Json(_) => pick(
            lang,
            "Falha no sync: o arquivo JSON está inválido ou corrompido.",
            "Sync failed: the JSON file is invalid or corrupted.",
        )
        .to_string(),
        StorageError::UnsupportedSyncVersion(version) => match lang {
            Lang::PtBr => format!(
                "Falha no sync: o arquivo usa a versão {version}, criada por uma versão mais nova do PromptLens."
            ),
            Lang::En => format!(
                "Sync failed: the file uses version {version}, created by a newer version of PromptLens."
            ),
        },
        StorageError::SecretDetected(target) => {
            let area = format_secret_guard_target(lang, *target);
            match lang {
                Lang::PtBr => format!(
                    "Falha no sync: foi detectada uma chave de API em texto puro ao gravar {area}."
                ),
                Lang::En => format!(
                    "Sync failed: a plaintext API key was detected while writing {area}."
                ),
            }
        }
        StorageError::InsideRepository(_) => pick(
            lang,
            "Falha no sync: o destino não pode ficar dentro de um repositório Git.",
            "Sync failed: the destination cannot be inside a Git repository.",
        )
        .to_string(),
        StorageError::Sql(_) | StorageError::InvalidProfile(_) | StorageError::NotFound => pick(
            lang,
            "Falha no sync: não foi possível concluir a sincronização.",
            "Sync failed: could not complete synchronization.",
        )
        .to_string(),
    }
}

pub fn format_attachment_error(lang: Lang, error: &AttachmentError) -> String {
    match error {
        AttachmentError::Empty => pick(
            lang,
            "Não foi possível anexar: o arquivo está vazio.",
            "Could not attach: the file is empty.",
        )
        .to_string(),
        AttachmentError::TooLarge { limit, .. } => {
            let mb = (*limit / (1024 * 1024)).max(1);
            match lang {
                Lang::PtBr => {
                    format!("Não foi possível anexar: o arquivo excede o limite de {mb} MB.")
                }
                Lang::En => format!("Could not attach: the file exceeds the {mb} MB limit."),
            }
        }
        AttachmentError::UnsupportedType => pick(
            lang,
            "Não foi possível anexar: tipo de arquivo não suportado.",
            "Could not attach: unsupported file type.",
        )
        .to_string(),
        AttachmentError::TooManyImages => match lang {
            Lang::PtBr => {
                format!("Não foi possível anexar: no máximo {MAX_IMAGES} imagens por prompt.")
            }
            Lang::En => {
                format!("Could not attach: at most {MAX_IMAGES} images per prompt.")
            }
        },
        AttachmentError::Io(_) => pick(
            lang,
            "Não foi possível anexar: falha ao ler ou salvar o arquivo.",
            "Could not attach: failed to read or save the file.",
        )
        .to_string(),
    }
}

pub fn format_autostart_error(lang: Lang, error: &AutostartError) -> String {
    match error {
        AutostartError::ExecutablePathUnavailable { .. } => pick(
            lang,
            "Não foi possível alterar \"Iniciar com o Windows\": não foi possível localizar o executável do PromptLens.",
            "Could not change \"Start with Windows\": could not locate the PromptLens executable.",
        )
        .to_string(),
        AutostartError::RegistryKeyUnavailable
        | AutostartError::RegistryOpenFailed { .. }
        | AutostartError::RegistryReadFailed { .. }
        | AutostartError::RegistryWriteFailed { .. }
        | AutostartError::RegistryDeleteFailed { .. } => pick(
            lang,
            "Não foi possível alterar \"Iniciar com o Windows\": o Windows recusou o acesso ao registro de inicialização.",
            "Could not change \"Start with Windows\": Windows denied access to the startup registry.",
        )
        .to_string(),
    }
}

pub fn format_file_open_error(lang: Lang, error: &FileOpenError) -> String {
    match error {
        FileOpenError::FileNotFound(_) => pick(
            lang,
            "Não foi possível abrir o arquivo: ele não existe mais na pasta do projeto.",
            "Could not open the file: it no longer exists in the project folder.",
        )
        .to_string(),
        FileOpenError::EditorLaunchFailed { program, .. } => match lang {
            Lang::PtBr => format!(
                "Não foi possível abrir o arquivo no editor configurado ({program}). Verifique se ele está instalado."
            ),
            Lang::En => format!(
                "Could not open the file in the configured editor ({program}). Check that it is installed."
            ),
        },
        FileOpenError::SystemDefaultFailed { .. } => pick(
            lang,
            "Não foi possível abrir o arquivo com o aplicativo padrão do Windows.",
            "Could not open the file with the Windows default application.",
        )
        .to_string(),
    }
}

pub fn format_terminal_launch_error(lang: Lang, error: &TerminalLaunchError) -> String {
    match error {
        TerminalLaunchError::ProjectDirNotFound(_) => pick(
            lang,
            "Não foi possível abrir o terminal: a pasta do projeto não existe mais.",
            "Could not open the terminal: the project folder no longer exists.",
        )
        .to_string(),
        TerminalLaunchError::TempDirFailed { .. }
        | TerminalLaunchError::PromptFileWriteFailed { .. } => pick(
            lang,
            "Não foi possível abrir o terminal: falha ao preparar o arquivo temporário do prompt.",
            "Could not open the terminal: failed to prepare the temporary prompt file.",
        )
        .to_string(),
        TerminalLaunchError::NoTerminalAvailable => pick(
            lang,
            "Não foi possível abrir o terminal: nenhum terminal compatível (Windows Terminal ou PowerShell) foi encontrado.",
            "Could not open the terminal: no compatible terminal (Windows Terminal or PowerShell) was found.",
        )
        .to_string(),
        TerminalLaunchError::SpawnFailed { .. } => pick(
            lang,
            "Não foi possível abrir o terminal externo. Verifique o terminal configurado nas Configurações.",
            "Could not open the external terminal. Check the configured terminal in Settings.",
        )
        .to_string(),
    }
}

fn format_clipboard_error(lang: Lang, error: &ClipboardError) -> &'static str {
    match error {
        ClipboardError::OpenFailed { .. } => pick(
            lang,
            "a área de transferência está ocupada por outro programa",
            "the clipboard is busy in another program",
        ),
        ClipboardError::AllocationFailed { .. }
        | ClipboardError::LockFailed
        | ClipboardError::WriteFailed { .. }
        | ClipboardError::CloseFailed { .. } => pick(
            lang,
            "não foi possível copiar o texto para a área de transferência",
            "could not copy the text to the clipboard",
        ),
    }
}

pub fn format_paste_error(lang: Lang, error: &PasteError) -> String {
    match error {
        PasteError::NoPreviousWindow => pick(
            lang,
            "Não foi possível colar: nenhuma janela anterior foi encontrada. O texto está na área de transferência (Ctrl+V).",
            "Could not paste: no previous window was found. The text is on the clipboard (Ctrl+V).",
        )
        .to_string(),
        PasteError::PreviousWindowClosed => pick(
            lang,
            "Não foi possível colar: a janela anterior foi fechada. O texto está na área de transferência (Ctrl+V).",
            "Could not paste: the previous window was closed. The text is on the clipboard (Ctrl+V).",
        )
        .to_string(),
        PasteError::RestoreFocusDenied => pick(
            lang,
            "Não foi possível colar: o Windows impediu devolver o foco à janela anterior. O texto está na área de transferência (Ctrl+V).",
            "Could not paste: Windows prevented returning focus to the previous window. The text is on the clipboard (Ctrl+V).",
        )
        .to_string(),
        PasteError::ElevatedTarget => tx(lang, "ui.paste_elevated").to_string(),
        PasteError::FocusLostBeforePaste => pick(
            lang,
            "Não foi possível colar: o foco saiu da janela anterior antes de colar. O texto está na área de transferência (Ctrl+V).",
            "Could not paste: focus left the previous window before pasting. The text is on the clipboard (Ctrl+V).",
        )
        .to_string(),
        PasteError::SendInputIncomplete { .. } => pick(
            lang,
            "Não foi possível colar: o Windows bloqueou o envio do atalho de colagem. O texto está na área de transferência (Ctrl+V).",
            "Could not paste: Windows blocked the paste shortcut input. The text is on the clipboard (Ctrl+V).",
        )
        .to_string(),
        PasteError::WindowHandleUnavailable { .. } => pick(
            lang,
            "Não foi possível colar: a janela do Windows não está disponível. O texto está na área de transferência (Ctrl+V).",
            "Could not paste: the Windows window is unavailable. The text is on the clipboard (Ctrl+V).",
        )
        .to_string(),
        PasteError::Clipboard(e) => {
            let reason = format_clipboard_error(lang, e);
            match lang {
                Lang::PtBr => format!(
                    "Não foi possível colar: {reason}. Tente novamente ou use Ctrl+V."
                ),
                Lang::En => format!("Could not paste: {reason}. Try again or use Ctrl+V."),
            }
        }
    }
}

pub fn format_paste_recovery_restore_focus(lang: Lang, error: &PasteError) -> String {
    let detail = match error {
        PasteError::NoPreviousWindow => pick(
            lang,
            "nenhuma janela anterior estava disponível",
            "no previous window was available",
        ),
        PasteError::PreviousWindowClosed => pick(
            lang,
            "a janela anterior foi fechada",
            "the previous window was closed",
        ),
        PasteError::ElevatedTarget => pick(
            lang,
            "a janela de destino roda como administrador",
            "the target window runs as administrator",
        ),
        PasteError::RestoreFocusDenied
        | PasteError::FocusLostBeforePaste
        | PasteError::SendInputIncomplete { .. }
        | PasteError::WindowHandleUnavailable { .. }
        | PasteError::Clipboard(_) => pick(
            lang,
            "o Windows recusou devolver o foco",
            "Windows refused to restore focus",
        ),
    };
    match lang {
        Lang::PtBr => format!(
            "Não foi possível colar automaticamente — {detail}. Seu prompt está na área de transferência (Ctrl+V)."
        ),
        Lang::En => format!(
            "Could not paste automatically — {detail}. Your prompt is on the clipboard (Ctrl+V)."
        ),
    }
}

pub fn format_paste_recovery_paste_failed(lang: Lang, error: &PasteError) -> String {
    let detail = match error {
        PasteError::ElevatedTarget => pick(
            lang,
            "a janela de destino roda como administrador",
            "the target window runs as administrator",
        ),
        PasteError::FocusLostBeforePaste => pick(
            lang,
            "a janela anterior perdeu o foco antes da colagem",
            "the previous window lost focus before pasting",
        ),
        PasteError::PreviousWindowClosed | PasteError::NoPreviousWindow => pick(
            lang,
            "a janela anterior não está mais aberta",
            "the previous window is no longer open",
        ),
        PasteError::Clipboard(e) => format_clipboard_error(lang, e),
        PasteError::RestoreFocusDenied
        | PasteError::SendInputIncomplete { .. }
        | PasteError::WindowHandleUnavailable { .. } => pick(
            lang,
            "o Windows bloqueou o comando de colagem",
            "Windows blocked the paste command",
        ),
    };
    match lang {
        Lang::PtBr => format!(
            "Não foi possível colar automaticamente — {detail}. Seu prompt está na área de transferência (Ctrl+V)."
        ),
        Lang::En => format!(
            "Could not paste automatically — {detail}. Your prompt is on the clipboard (Ctrl+V)."
        ),
    }
}

fn format_hotkey_parse_error(lang: Lang, error: &HotkeyParseError) -> String {
    match error {
        HotkeyParseError::EmptyPart => pick(
            lang,
            "formato de atalho incompleto",
            "incomplete shortcut format",
        )
        .to_string(),
        HotkeyParseError::DuplicateModifier(modifier) => match lang {
            Lang::PtBr => format!("modificador repetido ({modifier})"),
            Lang::En => format!("duplicate modifier ({modifier})"),
        },
        HotkeyParseError::MultipleKeys => pick(
            lang,
            "mais de uma tecla principal no atalho",
            "more than one main key in the shortcut",
        )
        .to_string(),
        HotkeyParseError::UnsupportedKey(key) => match lang {
            Lang::PtBr => format!("tecla não suportada ({key})"),
            Lang::En => format!("unsupported key ({key})"),
        },
        HotkeyParseError::MissingKey => pick(
            lang,
            "faltou a tecla principal do atalho",
            "missing main key in the shortcut",
        )
        .to_string(),
        HotkeyParseError::NeedsModifier => pick(
            lang,
            "precisa de Ctrl, Alt ou Win",
            "requires Ctrl, Alt, or Win",
        )
        .to_string(),
    }
}

fn format_hotkey_error(lang: Lang, error: &HotkeyError) -> String {
    match error {
        HotkeyError::UnsupportedKey(key) => match lang {
            Lang::PtBr => format!("tecla não suportada ({key})"),
            Lang::En => format!("unsupported key ({key})"),
        },
        HotkeyError::ManagerInit { .. } => pick(
            lang,
            "o registro de atalhos globais do Windows não respondeu",
            "Windows global shortcut manager could not start",
        )
        .to_string(),
        HotkeyError::RegistrationFailed { .. } | HotkeyError::RequestedFallbackFailed { .. } => {
            pick(
                lang,
                "o atalho pode estar em uso por outro programa",
                "the shortcut may be in use by another program",
            )
            .to_string()
        }
        HotkeyError::FallbackUnavailable { .. } => pick(
            lang,
            "o atalho configurado e o atalho reserva estão em uso por outros programas",
            "both the configured and fallback shortcuts are in use by other programs",
        )
        .to_string(),
    }
}

fn format_hotkey_rebind_error(lang: Lang, error: &HotkeyRebindError) -> String {
    match error {
        HotkeyRebindError::Unavailable => pick(
            lang,
            "o registro de atalhos globais não está disponível",
            "global shortcut registration is unavailable",
        )
        .to_string(),
        HotkeyRebindError::ChannelClosed => pick(
            lang,
            "o serviço de atalhos globais não respondeu",
            "the global shortcut service did not respond",
        )
        .to_string(),
        HotkeyRebindError::Platform(e) => format_hotkey_error(lang, e),
        HotkeyRebindError::Parse(e) => format_hotkey_parse_error(lang, e),
    }
}

pub fn format_startup_hotkey_invalid(
    lang: Lang,
    error: &HotkeyParseError,
    fallback: &str,
) -> String {
    let reason = format_hotkey_parse_error(lang, error);
    match lang {
        Lang::PtBr => format!("Atalho configurado inválido ({reason}). Usando {fallback}."),
        Lang::En => format!("Invalid configured shortcut ({reason}). Using {fallback}."),
    }
}

pub fn format_startup_hotkey_fallback(
    lang: Lang,
    requested: &str,
    active: &str,
    error: &HotkeyError,
) -> String {
    let reason = format_hotkey_error(lang, error);
    match lang {
        Lang::PtBr => format!("O atalho {requested} estava ocupado ({reason}). Usando {active}."),
        Lang::En => format!("Shortcut {requested} was unavailable ({reason}). Using {active}."),
    }
}

pub fn format_startup_hotkey_failed(lang: Lang, error: &HotkeyError) -> String {
    let reason = format_hotkey_error(lang, error);
    match lang {
        Lang::PtBr => {
            format!("Nenhum atalho global pôde ser registrado ({reason}). Use o ícone da bandeja.")
        }
        Lang::En => {
            format!("No global shortcut could be registered ({reason}). Use the tray icon.")
        }
    }
}

pub fn format_hotkey_taken(
    lang: Lang,
    wanted: &str,
    reason: &HotkeyError,
    active: Option<&str>,
) -> String {
    let detail = format_hotkey_error(lang, reason);
    let current = active.unwrap_or("—");
    match lang {
        Lang::PtBr => {
            format!("{wanted} não pôde ser registrado ({detail}). Continua ativo: {current}.")
        }
        Lang::En => {
            format!("{wanted} could not be registered ({detail}). Still active: {current}.")
        }
    }
}

pub fn format_hotkey_failed(lang: Lang, error: &HotkeyRebindError) -> String {
    let reason = format_hotkey_rebind_error(lang, error);
    match lang {
        Lang::PtBr => format!("Não foi possível registrar o atalho: {reason}."),
        Lang::En => format!("Could not register the shortcut: {reason}."),
    }
}

pub fn format_context_budget(
    lang: Lang,
    used_tokens: usize,
    budget_tokens: usize,
    used_chars: Option<usize>,
) -> String {
    let used_k = format!("{:.2}", used_tokens as f64 / 1000.0);
    let budget_k = format!("{:.2}", budget_tokens as f64 / 1000.0);
    if let Some(chars) = used_chars {
        let chars_str = chars.to_string();
        trx(
            lang,
            "ui.ctx_budget_chars",
            &[
                ("used", &used_k),
                ("budget", &budget_k),
                ("chars", &chars_str),
            ],
        )
    } else {
        trx(
            lang,
            "ui.ctx_budget",
            &[("used", &used_k), ("budget", &budget_k)],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let Some(len) = rest[start..].find('}') else {
                break;
            };
            out.insert(rest[start + 1..start + len].to_string());
            rest = &rest[start + len + 1..];
        }
        out
    }

    #[test]
    fn both_languages_have_the_same_placeholders() {
        let mut seen = BTreeSet::new();
        for (key, pt, en) in TABLES.into_iter().flatten() {
            assert!(seen.insert(*key), "chave repetida: {key}");
            assert!(key.starts_with("ui."), "{key}");
            assert!(!pt.trim().is_empty() && !en.trim().is_empty(), "{key}");
            assert_eq!(placeholders(pt), placeholders(en), "{key}");
        }
    }

    #[test]
    fn language_switch_is_instant() {
        assert_eq!(tx(Lang::PtBr, "ui.copy"), "Copiar");
        assert_eq!(tx(Lang::En, "ui.copy"), "Copy");
        // cai no dicionário do núcleo
        assert_eq!(tx(Lang::PtBr, "common.retry"), "Tentar de novo");
        assert_eq!(
            trx(Lang::En, "ui.secrets_n", &[("count", "3")]),
            "3 secrets"
        );
    }

    fn collect_used_ui_keys() -> (BTreeSet<String>, Vec<String>) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![dir];
        let mut used = BTreeSet::new();
        let mut missing = Vec::new();
        while let Some(path) = stack.pop() {
            for entry in std::fs::read_dir(path).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    // As tabelas das áreas declaram chaves; não contam como uso.
                    if p.file_name().is_none_or(|n| n != "i18n") {
                        stack.push(p);
                    }
                    continue;
                }
                if p.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                let scan: String;
                let mut rest = if p.file_name().is_some_and(|n| n == "i18n.rs") {
                    let after_table = text
                        .split_once("\nfn find(")
                        .map(|(_, tail)| tail)
                        .unwrap_or("");
                    let before_tests = after_table
                        .split_once("\n#[cfg(test)]")
                        .map(|(head, _)| head)
                        .unwrap_or(after_table);
                    scan = before_tests
                        .lines()
                        .filter(|line| !line.trim_start().starts_with("//"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    scan.as_str()
                } else {
                    text.as_str()
                };
                while let Some(i) = rest.find("\"ui.") {
                    let after = &rest[i + 1..];
                    let end = after.find('"').unwrap_or(after.len());
                    let key = &after[..end];
                    if key.chars().all(|c| {
                        c.is_ascii_lowercase() || c == '_' || c == '.' || c.is_ascii_digit()
                    }) {
                        used.insert(key.to_string());
                        if find(key).is_none() {
                            missing.push(format!("{}: {key}", p.display()));
                        }
                    }
                    rest = &after[end..];
                }
            }
        }
        (used, missing)
    }

    #[test]
    fn every_ui_key_used_in_the_sources_exists() {
        let (_, missing) = collect_used_ui_keys();
        assert!(missing.is_empty(), "chaves sem tradução: {missing:?}");
    }

    #[test]
    fn every_ui_key_in_table_is_used_in_sources() {
        let (used, _) = collect_used_ui_keys();
        let unused: Vec<&str> = TABLES
            .into_iter()
            .flatten()
            .map(|(k, _, _)| *k)
            .filter(|k| !used.contains(*k))
            .collect();
        assert!(unused.is_empty(), "chaves sem uso em TABLE: {unused:?}");
    }

    /// `.t("chave")` não preenche `{nome}`: o texto sairia com as chaves na tela.
    #[test]
    fn keys_with_placeholders_are_never_read_without_values() {
        let mut stack = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut wrong = Vec::new();
        while let Some(path) = stack.pop() {
            for entry in std::fs::read_dir(path).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                for call in text.split(".t(").skip(1) {
                    let Some(key) = call
                        .trim_start()
                        .strip_prefix('"')
                        .and_then(|rest| rest.split('"').next())
                    else {
                        continue;
                    };
                    // `{{branch}}` é texto literal e chega aqui como `{branch`.
                    let shown = match find(key) {
                        Some((_, _, en)) => en,
                        None => promptlens_core::i18n::t(Lang::En, key),
                    };
                    if placeholders(shown)
                        .iter()
                        .any(|name| name.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
                    {
                        wrong.push(format!("{}: {key}", p.display()));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "use `.f` com os valores: {wrong:?}");
    }

    const FORBIDDEN_TOKENS: &[&str] = &[
        "OpenClipboard",
        "GlobalAlloc",
        "GlobalLock",
        "CloseClipboard",
        "ShellExecute",
        "SendInput",
        "RAW_OS_ERR_SENTINEL",
    ];

    fn assert_clean_bilingual(pt: &str, en: &str, label: &str) {
        assert!(!pt.trim().is_empty(), "{label}: empty PT-BR");
        assert!(!en.trim().is_empty(), "{label}: empty EN");
        assert_ne!(pt, en, "{label}: PT-BR and EN must differ");
        for token in FORBIDDEN_TOKENS {
            assert!(
                !pt.contains(token),
                "{label}: PT-BR leaked forbidden token {token:?}: {pt}"
            );
            assert!(
                !en.contains(token),
                "{label}: EN leaked forbidden token {token:?}: {en}"
            );
        }
    }

    #[test]
    fn storage_and_save_errors_localize_without_jargon() {
        let io_err = || StorageError::Io(std::io::Error::other("RAW_OS_ERR_SENTINEL"));
        let json_err = || {
            StorageError::Json(
                serde_json::from_str::<serde_json::Value>("{RAW_OS_ERR_SENTINEL").unwrap_err(),
            )
        };
        let sql_err = || {
            promptlens_core::storage::history::History::open(&std::env::temp_dir())
                .err()
                .expect("opening a directory as SQLite history should fail")
        };
        let variants: Vec<StorageError> = vec![
            io_err(),
            json_err(),
            sql_err(),
            StorageError::InsideRepository(std::path::PathBuf::from("C:/RAW_OS_ERR_SENTINEL")),
            StorageError::SecretDetected(SecretGuardTarget::Settings),
            StorageError::SecretDetected(SecretGuardTarget::Profiles),
            StorageError::SecretDetected(SecretGuardTarget::Prefs),
            StorageError::SecretDetected(SecretGuardTarget::SyncFile),
            StorageError::SecretDetected(SecretGuardTarget::SessionDraft),
            StorageError::SecretDetected(SecretGuardTarget::SwarmDraft),
            StorageError::SecretDetected(SecretGuardTarget::McpServers),
            StorageError::InvalidProfile("RAW_OS_ERR_SENTINEL".into()),
            StorageError::NotFound,
            StorageError::UnsupportedSyncVersion(99),
        ];

        for (i, err) in variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_storage_open_error(Lang::PtBr, err),
                &format_storage_open_error(Lang::En, err),
                &format!("storage_open[{i}]"),
            );
            assert_clean_bilingual(
                &format_storage_save_error(Lang::PtBr, err),
                &format_storage_save_error(Lang::En, err),
                &format!("storage_save[{i}]"),
            );
            assert_clean_bilingual(
                &format_sync_error(Lang::PtBr, err),
                &format_sync_error(Lang::En, err),
                &format!("sync[{i}]"),
            );
        }

        let secret_variants = [
            SecretError::EmptyKey,
            SecretError::BackendFailed {
                detail: Some("RAW_OS_ERR_SENTINEL".into()),
            },
        ];
        for (i, err) in secret_variants.iter().enumerate() {
            let save_err = SaveError::Secret(err.clone());
            assert_clean_bilingual(
                &format_save_error(Lang::PtBr, &save_err),
                &format_save_error(Lang::En, &save_err),
                &format!("secret_save[{i}]"),
            );
        }

        for domain in [
            StorageDomain::Settings,
            StorageDomain::Profiles,
            StorageDomain::Projects,
            StorageDomain::ProjectFilters,
            StorageDomain::Rules,
            StorageDomain::Structures,
            StorageDomain::EvalCases,
            StorageDomain::Quick,
            StorageDomain::Telemetry,
            StorageDomain::History,
            StorageDomain::McpServers,
        ] {
            for kind in [
                StorageWarningKind::Io,
                StorageWarningKind::Json,
                StorageWarningKind::Sql,
                StorageWarningKind::Other,
            ] {
                let w = StorageLoadWarning { domain, kind };
                assert_clean_bilingual(
                    &format_storage_warning(Lang::PtBr, w),
                    &format_storage_warning(Lang::En, w),
                    &format!("warning[{domain:?}/{kind:?}]"),
                );
            }
        }
    }

    #[test]
    fn platform_and_attachment_errors_localize_without_jargon() {
        let sentinel = Some("OpenClipboard GlobalAlloc RAW_OS_ERR_SENTINEL".to_string());

        let attach_variants = [
            AttachmentError::Empty,
            AttachmentError::TooLarge {
                limit: 5 * 1024 * 1024,
                actual: 6 * 1024 * 1024,
            },
            AttachmentError::UnsupportedType,
            AttachmentError::TooManyImages,
            AttachmentError::Io(std::io::Error::other("RAW_OS_ERR_SENTINEL")),
        ];
        for (i, err) in attach_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_attachment_error(Lang::PtBr, err),
                &format_attachment_error(Lang::En, err),
                &format!("attachment[{i}]"),
            );
        }

        let autostart_variants = [
            AutostartError::ExecutablePathUnavailable {
                detail: sentinel.clone(),
            },
            AutostartError::RegistryKeyUnavailable,
            AutostartError::RegistryOpenFailed {
                detail: sentinel.clone(),
            },
            AutostartError::RegistryReadFailed {
                detail: sentinel.clone(),
            },
            AutostartError::RegistryWriteFailed {
                detail: sentinel.clone(),
            },
            AutostartError::RegistryDeleteFailed {
                detail: sentinel.clone(),
            },
        ];
        for (i, err) in autostart_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_autostart_error(Lang::PtBr, err),
                &format_autostart_error(Lang::En, err),
                &format!("autostart[{i}]"),
            );
        }

        let file_open_variants = [
            FileOpenError::FileNotFound(std::path::PathBuf::from("C:/RAW_OS_ERR_SENTINEL")),
            FileOpenError::EditorLaunchFailed {
                program: "code".into(),
                detail: sentinel.clone(),
            },
            FileOpenError::SystemDefaultFailed { code: 5 },
        ];
        for (i, err) in file_open_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_file_open_error(Lang::PtBr, err),
                &format_file_open_error(Lang::En, err),
                &format!("file_open[{i}]"),
            );
        }

        let term_variants = [
            TerminalLaunchError::ProjectDirNotFound(std::path::PathBuf::from(
                "C:/RAW_OS_ERR_SENTINEL",
            )),
            TerminalLaunchError::TempDirFailed {
                detail: sentinel.clone(),
            },
            TerminalLaunchError::PromptFileWriteFailed {
                detail: sentinel.clone(),
            },
            TerminalLaunchError::NoTerminalAvailable,
            TerminalLaunchError::SpawnFailed {
                program: "wt".into(),
                detail: sentinel.clone(),
            },
        ];
        for (i, err) in term_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_terminal_launch_error(Lang::PtBr, err),
                &format_terminal_launch_error(Lang::En, err),
                &format!("terminal[{i}]"),
            );
        }

        let paste_variants = [
            PasteError::NoPreviousWindow,
            PasteError::PreviousWindowClosed,
            PasteError::RestoreFocusDenied,
            PasteError::ElevatedTarget,
            PasteError::FocusLostBeforePaste,
            PasteError::SendInputIncomplete {
                mode: promptlens_platform::traits::PasteMode::CtrlV,
            },
            PasteError::WindowHandleUnavailable {
                detail: sentinel.clone(),
            },
            PasteError::Clipboard(ClipboardError::OpenFailed {
                detail: sentinel.clone(),
            }),
            PasteError::Clipboard(ClipboardError::AllocationFailed {
                detail: sentinel.clone(),
            }),
            PasteError::Clipboard(ClipboardError::LockFailed),
            PasteError::Clipboard(ClipboardError::WriteFailed {
                detail: sentinel.clone(),
            }),
            PasteError::Clipboard(ClipboardError::CloseFailed {
                detail: sentinel.clone(),
            }),
        ];
        for (i, err) in paste_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_paste_error(Lang::PtBr, err),
                &format_paste_error(Lang::En, err),
                &format!("paste[{i}]"),
            );
            assert_clean_bilingual(
                &format_paste_recovery_restore_focus(Lang::PtBr, err),
                &format_paste_recovery_restore_focus(Lang::En, err),
                &format!("paste_recovery_focus[{i}]"),
            );
            assert_clean_bilingual(
                &format_paste_recovery_paste_failed(Lang::PtBr, err),
                &format_paste_recovery_paste_failed(Lang::En, err),
                &format!("paste_recovery_cmd[{i}]"),
            );
        }

        let spec = promptlens_platform::traits::HotkeySpec::default_hotkey();
        let hotkey_parse_variants = [
            HotkeyParseError::EmptyPart,
            HotkeyParseError::DuplicateModifier("Ctrl".into()),
            HotkeyParseError::MultipleKeys,
            HotkeyParseError::UnsupportedKey("Tab".into()),
            HotkeyParseError::MissingKey,
            HotkeyParseError::NeedsModifier,
        ];
        for (i, err) in hotkey_parse_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_startup_hotkey_invalid(Lang::PtBr, err, "Ctrl+Shift+Space"),
                &format_startup_hotkey_invalid(Lang::En, err, "Ctrl+Shift+Space"),
                &format!("hotkey_parse[{i}]"),
            );
        }

        let hotkey_variants = [
            HotkeyError::UnsupportedKey("Tab".into()),
            HotkeyError::ManagerInit {
                detail: sentinel.clone(),
            },
            HotkeyError::RegistrationFailed {
                detail: sentinel.clone(),
            },
            HotkeyError::RequestedFallbackFailed {
                requested: spec.clone(),
                detail: sentinel.clone(),
            },
            HotkeyError::FallbackUnavailable {
                requested: spec.clone(),
                fallback: spec,
                requested_detail: sentinel.clone(),
                fallback_detail: sentinel,
            },
        ];
        for (i, err) in hotkey_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_startup_hotkey_fallback(Lang::PtBr, "Ctrl+Shift+P", "Ctrl+Alt+P", err),
                &format_startup_hotkey_fallback(Lang::En, "Ctrl+Shift+P", "Ctrl+Alt+P", err),
                &format!("hotkey_fallback[{i}]"),
            );
            assert_clean_bilingual(
                &format_startup_hotkey_failed(Lang::PtBr, err),
                &format_startup_hotkey_failed(Lang::En, err),
                &format!("hotkey_failed[{i}]"),
            );
            assert_clean_bilingual(
                &format_hotkey_taken(Lang::PtBr, "Ctrl+Shift+P", err, Some("Ctrl+Alt+P")),
                &format_hotkey_taken(Lang::En, "Ctrl+Shift+P", err, Some("Ctrl+Alt+P")),
                &format!("hotkey_taken[{i}]"),
            );
        }

        let rebind_variants = [
            HotkeyRebindError::Unavailable,
            HotkeyRebindError::ChannelClosed,
            HotkeyRebindError::Platform(HotkeyError::RegistrationFailed {
                detail: Some("RAW_OS_ERR_SENTINEL".into()),
            }),
            HotkeyRebindError::Parse(HotkeyParseError::MissingKey),
        ];
        for (i, err) in rebind_variants.iter().enumerate() {
            assert_clean_bilingual(
                &format_hotkey_failed(Lang::PtBr, err),
                &format_hotkey_failed(Lang::En, err),
                &format!("hotkey_rebind[{i}]"),
            );
        }

        let pt_term = terminal_messages(Lang::PtBr);
        let en_term = terminal_messages(Lang::En);
        assert_clean_bilingual(
            &pt_term.terminal_ready,
            &en_term.terminal_ready,
            "term_ready",
        );
        assert_clean_bilingual(
            &pt_term.prompt_copied_hint,
            &en_term.prompt_copied_hint,
            "term_hint",
        );
    }

    #[test]
    fn sync_note_and_done_report_cover_all_domains_in_both_languages() {
        let pt_note = tx(Lang::PtBr, "ui.sync_note");
        let en_note = tx(Lang::En, "ui.sync_note");
        assert_clean_bilingual(pt_note, en_note, "sync_note");
        for term in [
            "regras",
            "estruturas",
            "Quick Prompts",
            "pastas",
            "slots fixos",
            "90",
        ] {
            assert!(
                pt_note.contains(term),
                "PT-BR sync_note missing {term:?}: {pt_note}"
            );
        }
        for term in [
            "rules",
            "structures",
            "Quick Prompts",
            "folders",
            "pinned slots",
            "90-day",
        ] {
            assert!(
                en_note.contains(term),
                "EN sync_note missing {term:?}: {en_note}"
            );
        }

        let r = DomainSyncReport {
            pulled: 3,
            pushed: 1,
            skipped_secrets: 0,
        };
        let s = DomainSyncReport {
            pulled: 1,
            pushed: 0,
            skipped_secrets: 0,
        };
        let q = DomainSyncReport::default();

        let pt_done = trx(
            Lang::PtBr,
            "ui.sync_done",
            &[
                ("rules", &format_sync_domain_status(Lang::PtBr, r, true)),
                (
                    "structures",
                    &format_sync_domain_status(Lang::PtBr, s, true),
                ),
                ("quick", &format_sync_domain_status(Lang::PtBr, q, false)),
                ("skipped", "0"),
            ],
        );
        let en_done = trx(
            Lang::En,
            "ui.sync_done",
            &[
                ("rules", &format_sync_domain_status(Lang::En, r, true)),
                ("structures", &format_sync_domain_status(Lang::En, s, true)),
                ("quick", &format_sync_domain_status(Lang::En, q, false)),
                ("skipped", "0"),
            ],
        );
        assert_clean_bilingual(&pt_done, &en_done, "sync_done");
        assert!(pt_done.contains("regras 3 recebidos, 1 enviados"));
        assert!(pt_done.contains("Quick Prompts (pausado)"));
        assert!(en_done.contains("rules 3 pulled, 1 pushed"));
        assert!(en_done.contains("Quick Prompts (paused)"));
    }

    #[test]
    fn format_context_budget_scales_tokens_and_matches_across_locales() {
        use promptlens_core::context::Level;

        let cases = [
            (Level::Off, 0usize, 0usize, "~0.00k / 0.00k tokens"),
            (Level::Basic, 1, 4, "~0.00k / 0.25k tokens"),
            (Level::Basic, 250, 1_000, "~0.25k / 0.25k tokens"),
            (Level::Standard, 1_500, 6_000, "~1.50k / 3.00k tokens"),
            (Level::Deep, 3_500, 14_001, "~3.50k / 7.00k tokens"),
            (Level::Max, 11_250, 45_000, "~11.25k / 11.25k tokens"),
            (Level::Basic, 625, 2_500, "~0.62k / 0.25k tokens"),
            (Level::Max, 15_000, 60_000, "~15.00k / 11.25k tokens"),
        ];

        for lang in [Lang::PtBr, Lang::En] {
            for (level, used_tokens, used_chars, expected_base) in cases {
                let budget_tokens = level.budget();
                let without_chars = format_context_budget(lang, used_tokens, budget_tokens, None);
                let with_chars =
                    format_context_budget(lang, used_tokens, budget_tokens, Some(used_chars));

                assert_eq!(without_chars, expected_base);
                assert_eq!(with_chars, format!("{expected_base} ({used_chars} chars)"));
                assert!(
                    !without_chars.contains('{') && !without_chars.contains('}'),
                    "unexpanded placeholder in {without_chars:?}"
                );
                assert!(
                    !with_chars.contains('{') && !with_chars.contains('}'),
                    "unexpanded placeholder in {with_chars:?}"
                );
                assert!(
                    with_chars.starts_with(&without_chars),
                    "with_chars {with_chars:?} should share prefix with {without_chars:?}"
                );
            }
        }
    }
}

#[test]
fn rules_have_localized_labels() {
    for token in include_str!("views/rules.rs")
        .split('"')
        .filter(|s| s.starts_with("rules."))
    {
        for lang in [Lang::PtBr, Lang::En] {
            assert_ne!(tx(lang, token), token);
        }
    }
}

#[test]
fn ctx_budget_badges_format_without_unreplaced_placeholders() {
    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        let full = crate::views::shared::format_ctx_budget_chars(l, 2_400, 7_000, 9_600);
        assert_eq!(full, "~2.40k / 7.00k tokens (9600 chars)");
        assert!(!full.contains('{') && !full.contains('}'));

        let compact = crate::views::shared::format_ctx_budget(l, 2_400, 7_000);
        assert_eq!(compact, "~2.40k / 7.00k tokens");
        assert!(!compact.contains('{') && !compact.contains('}'));
    }
}

#[test]
fn packed_context_copy_and_omission_labels_localize_cleanly_in_both_languages() {
    use promptlens_core::context::OmissionReason;

    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        for key in [
            "ui.copy_context",
            "ui.copy_full_xml",
            "ui.copy_full_markdown",
            "ui.payload_format_xml",
            "ui.payload_format_markdown",
            "ui.payload_line_numbers",
            "ui.payload_compress_code",
            "ui.omission_budget_exhausted",
            "ui.omission_insufficient_room",
            "ui.omitted_pin_action",
            "ui.omitted_budget_at_max",
        ] {
            let val = l.t(key);
            assert_ne!(val, key, "missing translation for {key}");
            assert!(!val.is_empty());
        }

        let step_up = l.f("ui.omitted_step_up_budget", &[("level", "Deep")]);
        assert!(step_up.contains("Deep"));
        assert!(!step_up.contains('{') && !step_up.contains('}'));

        for kind in [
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
        ] {
            let label = crate::views::shared::omitted_kind_label(l, kind);
            assert!(!label.is_empty(), "empty kind label for {kind}");
            assert_ne!(
                label.as_ref(),
                kind,
                "raw internal kind leaked for {kind} in {lang:?}"
            );
        }
        let fallback = crate::views::shared::omitted_kind_label(l, "unknown_future_kind");
        assert!(!fallback.is_empty());
        assert_ne!(fallback.as_ref(), "unknown_future_kind");

        let toast = crate::views::shared::format_packed_context_copied_toast_for(
            l,
            promptlens_core::context::ContextFormat::Xml,
            4,
            3_000,
            2,
        );
        assert!(
            toast.contains("XML")
                && toast.contains('4')
                && toast.contains("3.0k")
                && toast.contains('2')
        );
        assert!(!toast.contains('{') && !toast.contains('}'));

        let md_toast = crate::views::shared::format_packed_context_copied_toast_for(
            l,
            promptlens_core::context::ContextFormat::Markdown,
            4,
            3_000,
            2,
        );
        assert!(
            md_toast.contains("Markdown")
                && md_toast.contains('4')
                && md_toast.contains("3.0k")
                && md_toast.contains('2')
        );
        assert!(!md_toast.contains('{') && !md_toast.contains('}'));

        let bar_meta = l.f(
            "ui.payload_bar_meta",
            &[("lines", "342"), ("tokens", "3.0k")],
        );
        assert!(bar_meta.contains("342") && bar_meta.contains("3.0k"));
        assert!(!bar_meta.contains('{') && !bar_meta.contains('}'));

        let md_bar_meta = l.f(
            "ui.payload_bar_meta_markdown",
            &[("lines", "342"), ("tokens", "3.0k")],
        );
        assert!(
            md_bar_meta.contains("Markdown")
                && md_bar_meta.contains("342")
                && md_bar_meta.contains("3.0k")
        );
        assert!(!md_bar_meta.contains('{') && !md_bar_meta.contains('}'));

        let omitted_header = l.f("ui.omitted_by_budget", &[("count", "3")]);
        assert!(omitted_header.contains('3'));
        assert!(!omitted_header.contains('{') && !omitted_header.contains('}'));

        let omitted_chip = l.f("ui.omitted_chip", &[("count", "3")]);
        assert!(omitted_chip.contains('3'));
        assert!(!omitted_chip.contains('{') && !omitted_chip.contains('}'));

        let omitted_total = l.f("ui.omitted_chars_total", &[("chars", "10.1k")]);
        assert!(omitted_total.contains("10.1k"));
        assert!(!omitted_total.contains('{') && !omitted_total.contains('}'));

        assert_ne!(
            crate::views::shared::omission_reason_label(l, OmissionReason::BudgetExhausted),
            crate::views::shared::omission_reason_label(
                l,
                OmissionReason::InsufficientRemainingRoom
            )
        );
    }
    assert_eq!(crate::views::shared::format_compact_count(850), "850");
    assert_eq!(crate::views::shared::format_compact_count(4_200), "4.2k");
}

#[test]
fn quick_import_warnings_and_format_hints_localize_in_both_languages() {
    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        for key in [
            "ui.quick_import_tooltip",
            "ui.quick_import_prompt",
            "ui.quick_empty",
        ] {
            let val = l.t(key);
            assert_ne!(val, key, "missing translation for {key} in {lang:?}");
            assert!(
                val.contains("PromptLens JSON")
                    && val.contains("Raycast JSON")
                    && val.contains("Espanso YAML"),
                "{key} in {lang:?} must mention all three supported formats, got: {val}"
            );
        }

        for key in [
            "ui.quick_import_warnings_show",
            "ui.quick_import_warnings_hide",
        ] {
            let val = l.t(key);
            assert_ne!(val, key, "missing translation for {key} in {lang:?}");
            assert!(!val.is_empty());
        }

        let banner = l.f(
            "ui.quick_import_warnings_banner",
            &[("count", "4"), ("warnings", "2")],
        );
        assert!(banner.contains('4') && banner.contains('2'));
        assert!(!banner.contains('{') && !banner.contains('}'));

        for key in [
            "ui.quick_import_warn_invalid_trigger",
            "ui.quick_import_warn_duplicate_trigger",
            "ui.quick_import_warn_colliding_trigger",
        ] {
            let formatted = l.f(key, &[("trigger", ":dup")]);
            assert!(formatted.contains(":dup"), "{key} in {lang:?}: {formatted}");
            assert!(!formatted.contains('{') && !formatted.contains('}'));
        }

        let placeholders = l.f(
            "ui.quick_import_warn_unsupported_placeholders",
            &[("tokens", "{uuid}, {date offset=\"+1d\"}")],
        );
        assert!(placeholders.contains("{uuid}"));
        assert!(placeholders.contains("{date offset=\"+1d\"}"));
        assert!(!placeholders.contains("{tokens}"));
    }
}

#[test]
fn agent_handoff_action_keys_localize_in_both_languages() {
    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        for key in [
            "ui.agent_copy_handoff",
            "ui.agent_send_to_improve",
            "ui.copy",
            "ui.copied",
        ] {
            let val = l.t(key);
            assert_ne!(val, key, "missing translation for {key} in {lang:?}");
            assert!(!val.is_empty());
        }
    }
}

#[test]
fn scope_action_keys_localize_in_both_languages() {
    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        for key in [
            "ui.scope_btn",
            "ui.scope_title",
            "ui.scope_mode_essencial",
            "ui.scope_mode_equilibrado",
            "ui.scope_mode_expandido",
            "ui.scope_mode_livre",
            "ui.scope_requirements",
            "ui.scope_exclusions",
            "ui.scope_suggestions",
            "ui.scope_none",
            "ui.scope_diff",
            "ui.scope_no_changes",
            "ui.scope_apply",
            "ui.scope_original",
            "ui.scope_cancel",
        ] {
            let val = l.t(key);
            assert_ne!(val, key, "missing translation for {key} in {lang:?}");
            assert!(!val.is_empty());
        }
    }
}
