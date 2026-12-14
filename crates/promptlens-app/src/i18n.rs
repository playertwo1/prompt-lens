//! Camada de texto da interface: `PT-BR` e `EN`, trocados em tempo de execução.
//!
//! Chaves `ui.*` vivem aqui (telas do Stitch); o resto vem do dicionário do núcleo
//! (`promptlens_core::i18n`). Chave desconhecida volta como está, nunca quebra a UI.

use gpui::SharedString;
pub use promptlens_core::i18n::Lang;

/// `(chave, PT-BR, EN)`. Uma única tabela garante paridade entre os idiomas.
pub const TABLE: &[(&str, &str, &str)] = &[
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
        "ui.storage_error",
        "Não foi possível abrir a pasta de dados: {error}",
        "Could not open the data folder: {error}",
    ),
    (
        "ui.empty_prompt",
        "Digite uma ideia antes de melhorar.",
        "Type an idea before enhancing.",
    ),
    (
        "ui.attach_error",
        "Não foi possível anexar: {error}",
        "Could not attach: {error}",
    ),
    (
        "ui.save_error",
        "Não foi possível salvar: {error}",
        "Could not save: {error}",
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
    ("ui.tray_exit", "Sair", "Exit"),
    (
        "ui.warn_hotkey_invalid",
        "Atalho configurado inválido ({error}). Usando {fallback}.",
        "Invalid configured shortcut ({error}). Using {fallback}.",
    ),
    (
        "ui.warn_hotkey_fallback",
        "O atalho {requested} estava ocupado ({error}). Usando {active}.",
        "Shortcut {requested} was in use ({error}). Using {active}.",
    ),
    (
        "ui.warn_hotkey_failed",
        "Nenhum atalho global pôde ser registrado ({error}). Use o ícone da bandeja.",
        "No global shortcut could be registered ({error}). Use the tray icon.",
    ),
    (
        "ui.hotkey_rebind_unavailable",
        "o registro de atalhos globais não está disponível",
        "global shortcut registration is unavailable",
    ),
    (
        "ui.paste_win32_unavailable",
        "janela do Windows indisponível",
        "Windows window handle unavailable",
    ),
    // --- entrega ---
    ("ui.paste_back", "Colar de volta", "Paste back"),
    (
        "ui.paste_hint",
        "Cola sem pressionar Enter automaticamente",
        "Pastes without pressing Enter",
    ),
    (
        "ui.paste_error",
        "Não foi possível colar: {error}",
        "Could not paste: {error}",
    ),
    ("ui.paste_retry", "Tentar colar", "Retry paste"),
    (
        "ui.paste_recovery_restore_focus",
        "Não foi possível colar automaticamente — falha ao devolver o foco à janela anterior ({error}). Seu prompt está na área de transferência (Ctrl+V).",
        "Could not paste automatically — failed to return focus to the previous window ({error}). Your prompt is on the clipboard (Ctrl+V).",
    ),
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
        "ui.paste_recovery_paste_failed",
        "Não foi possível colar automaticamente — falha ao enviar o comando de colar ({error}). Seu prompt está na área de transferência (Ctrl+V).",
        "Could not paste automatically — paste command failed ({error}). Your prompt is on the clipboard (Ctrl+V).",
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
    (
        "ui.cli_launch_error",
        "Não foi possível abrir o terminal: {error}",
        "Could not open the terminal: {error}",
    ),
    // --- melhorar ---
    ("ui.improve", "Melhorar", "Enhance"),
    ("ui.gathering", "Coletando contexto…", "Gathering context…"),
    ("ui.calling", "Chamando {model}…", "Calling {model}…"),
    (
        "ui.streaming",
        "Transmitindo resposta…",
        "Streaming response…",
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
    (
        "ui.fallback_line",
        "{from} ({reason}) → Alternado automaticamente para {to}",
        "{from} ({reason}) → Switched automatically to {to}",
    ),
    (
        "ui.failed_title",
        "Não foi possível melhorar",
        "Could not enhance",
    ),
    ("ui.copy_error", "Copiar erro", "Copy error"),
    ("ui.switch_model", "Trocar modelo", "Switch model"),
    ("ui.switch_model_title", "Selecionar modelo", "Select model"),
    ("ui.model_ready", "Pronto", "Ready"),
    ("ui.model_offline", "Offline", "Offline"),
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
    ("ui.redact_src_rules", "Regras", "Rules"),
    ("ui.redact_src_structure", "Estrutura", "Structure"),
    (
        "ui.redact_src_instructions",
        "Instruções personalizadas",
        "Custom instructions",
    ),
    ("ui.redact_src_attachments", "Anexo", "Attachment"),
    ("ui.inspect", "Inspecionar", "Inspect"),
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
    ("ui.no_project_short", "Sem projeto", "No project"),
    ("ui.reuse", "Reutilizar no Composer", "Reuse in Composer"),
    (
        "ui.history_empty",
        "Ainda não há nada aqui.",
        "Nothing here yet.",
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
        "ui.hotkey_taken",
        "{hotkey} está ocupado por outro programa ({error}). Continua ativo: {active}.",
        "{hotkey} is in use by another program ({error}). Still active: {active}.",
    ),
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
        "ui.hotkey_failed",
        "Não foi possível registrar o atalho: {error}",
        "Could not register the shortcut: {error}",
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
        "ui.autostart_error",
        "Não foi possível alterar \"Iniciar com o Windows\": {error}",
        "Could not change \"Start with Windows\": {error}",
    ),
    (
        "ui.open_file_error",
        "Não foi possível abrir o arquivo: {error}",
        "Could not open the file: {error}",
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
        "ui.sync_path_placeholder",
        r"C:\Users\você\OneDrive\PromptLens\sync.json",
        r"C:\Users\you\OneDrive\PromptLens\sync.json",
    ),
    (
        "ui.sync_note",
        "Regras e estruturas, por data de alteração. Chaves de API nunca são sincronizadas.",
        "Rules and structures, newest change wins. API keys are never synced.",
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
        "Sync concluído: {pulled} recebidos, {pushed} enviados, {skipped} ignorados por conter chave.",
        "Sync done: {pulled} pulled, {pushed} pushed, {skipped} skipped for containing a key.",
    ),
    (
        "ui.sync_error",
        "Falha no sync: {error}",
        "Sync failed: {error}",
    ),
    (
        "ui.paste_shortcut",
        "Atalho de Paste-back",
        "Paste-back shortcut",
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
        "ui.external_terminal",
        "Terminal externo",
        "External terminal",
    ),
    (
        "ui.editor",
        "Editor ao abrir arquivo",
        "Editor to open files",
    ),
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
        "Nenhum snippet ainda. Crie o primeiro e fixe-o num slot 1–8.",
        "No snippets yet. Create the first one and pin it to a slot 1–8.",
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

fn find(key: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    TABLE.iter().find(|(k, _, _)| *k == key)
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
        for (key, pt, en) in TABLE {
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
                    stack.push(p);
                    continue;
                }
                if p.extension().is_none_or(|e| e != "rs")
                    || p.file_name().is_some_and(|n| n == "i18n.rs")
                {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                let mut rest = text.as_str();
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
        let unused: Vec<&str> = TABLE
            .iter()
            .map(|(k, _, _)| *k)
            .filter(|k| !used.contains(*k))
            .collect();
        assert!(unused.is_empty(), "chaves sem uso em TABLE: {unused:?}");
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
