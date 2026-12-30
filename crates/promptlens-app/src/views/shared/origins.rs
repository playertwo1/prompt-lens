//! Painel recolhível "Ver origem" compartilhado entre a prévia do editor e a confirmação de envio
//! da conversa (S15.2). Exibe apenas metadados seguros (ID, tipo, origem, revisão, projeto, motivo
//! e descartadas), nunca caminho absoluto, credencial ou corpo.

use super::*;
use promptlens_core::context::secrets::redact_secrets;
use promptlens_core::skills::origins::{
    InstructionOrigin, OriginKind, OriginSource, reason, sanitize_origin_id, sanitize_project_label,
};

/// Rótulo localizado do tipo da instrução.
pub fn origin_kind_label(l: L, kind: OriginKind, source: OriginSource) -> SharedString {
    l.t(match kind {
        OriginKind::InstrucaoInterna => "ui.origins_kind_instrucao_interna",
        OriginKind::Skill => match source {
            OriginSource::Importada => "ui.origins_kind_skill_importada",
            _ => "ui.origins_kind_skill_embutida",
        },
        OriginKind::RegraProjeto => "ui.origins_kind_regra_projeto",
        OriginKind::AlteracaoUsuario => "ui.origins_kind_alteracao_usuario",
    })
}

/// Rótulo localizado da fonte da instrução.
pub fn origin_source_label(l: L, source: OriginSource) -> SharedString {
    l.t(match source {
        OriginSource::Embutida => "ui.origins_source_embutida",
        OriginSource::Importada => "ui.origins_source_importada",
        OriginSource::Projeto => "ui.origins_source_projeto",
        OriginSource::Usuario => "ui.origins_source_usuario",
        OriginSource::Indisponivel => "ui.origins_source_indisponivel",
    })
}

/// Rótulo localizado do código de motivo de escolha ou descarte.
pub fn origin_reason_label(l: L, code: &str) -> String {
    match code {
        reason::PADRAO_EMBUTIDO => l.t("ui.origins_reason_padrao_embutido").to_string(),
        reason::ESTRUTURA_SELECIONADA => l.t("ui.origins_reason_estrutura_selecionada").to_string(),
        reason::SKILL_ATIVA => l.t("ui.origins_reason_skill_ativa").to_string(),
        reason::ENXAME_ATIVO => l.t("ui.origins_reason_enxame_ativo").to_string(),
        reason::DIRETIVAS_HARMONIA => l.t("ui.origins_reason_diretivas_harmonia").to_string(),
        reason::VERSAO_FIXADA => l.t("ui.origins_reason_versao_fixada").to_string(),
        reason::REGRA_PROJETO => l.t("ui.origins_reason_regra_projeto").to_string(),
        reason::REGRA_GLOBAL => l.t("ui.origins_reason_regra_global").to_string(),
        reason::ALTERACAO_USUARIO => l.t("ui.origins_reason_alteracao_usuario").to_string(),
        reason::FONTE_INDISPONIVEL => l.t("ui.origins_reason_fonte_indisponivel").to_string(),
        reason::ARQUIVO_REMOVIDO => l.t("ui.origins_reason_arquivo_removido").to_string(),
        reason::VERSAO_ANTERIOR => l.t("ui.origins_reason_versao_anterior").to_string(),
        reason::VERSAO_MAIS_NOVA_IGNORADA => l
            .t("ui.origins_reason_versao_mais_nova_ignorada")
            .to_string(),
        reason::DESATIVADA => l.t("ui.origins_reason_desativada").to_string(),
        reason::OUTRO_PROJETO => l.t("ui.origins_reason_outro_projeto").to_string(),
        reason::INCOMPATIVEL => l.t("ui.origins_reason_incompativel").to_string(),
        reason::SECAO_CONFLITO => l.t("ui.section_origin_reason_conflict").to_string(),
        other => l.f("ui.origins_reason_outro", &[("code", other)]),
    }
}

/// Dados seguros já formatados de uma origem ativa para renderização na tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginCardView {
    pub id: String,
    pub kind_label: SharedString,
    pub source_label: SharedString,
    pub reason_label: String,
    pub revision_line: Option<String>,
    pub project_line: Option<String>,
    pub discarded_lines: Vec<String>,
    pub highlight_directive: bool,
}

/// Modelo de apresentação do painel "Ver origem", separando ativos e indisponíveis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginsViewModel {
    pub active: Vec<OriginCardView>,
    pub unavailable_lines: Vec<String>,
}

/// Monta os textos seguros mostrados na tela para um conjunto de origens.
pub fn build_origins_view_model(l: L, origins: &[InstructionOrigin]) -> OriginsViewModel {
    let mut active = Vec::new();
    let mut unavailable_lines = Vec::new();

    for origin in origins {
        let safe_id = sanitize_origin_id(&origin.id, redact_secrets);
        if origin.is_active() {
            let revision_line = (!origin.revision.is_empty())
                .then(|| l.f("ui.origins_revision", &[("rev", &origin.revision)]));
            let project_line = sanitize_project_label(origin.project.as_deref(), redact_secrets)
                .map(|proj| l.f("ui.origins_project", &[("project", &proj)]));
            let discarded_lines = origin
                .discarded
                .iter()
                .map(|d| {
                    let disc_id = sanitize_origin_id(&d.id, redact_secrets);
                    let src = origin_source_label(l, d.source);
                    let rsn = origin_reason_label(l, &d.reason);
                    l.f(
                        "ui.origins_discarded_item",
                        &[("id", &disc_id), ("source", src.as_ref()), ("reason", &rsn)],
                    )
                })
                .collect();
            let is_swarm = safe_id.starts_with("swarm:");
            let highlight_directive = safe_id.starts_with("skill:") || is_swarm;
            let kind_label = if is_swarm {
                l.t("ui.origins_kind_swarm")
            } else {
                origin_kind_label(l, origin.kind, origin.source)
            };
            active.push(OriginCardView {
                id: safe_id,
                kind_label,
                source_label: origin_source_label(l, origin.source),
                reason_label: origin_reason_label(l, &origin.reason),
                revision_line,
                project_line,
                discarded_lines,
                highlight_directive,
            });
        } else {
            let src = origin_source_label(l, OriginSource::Indisponivel);
            let rsn = origin_reason_label(l, &origin.reason);
            unavailable_lines.push(l.f(
                "ui.origins_unavailable_item",
                &[("id", &safe_id), ("source", src.as_ref()), ("reason", &rsn)],
            ));
        }
    }

    OriginsViewModel {
        active,
        unavailable_lines,
    }
}

/// Botão compacto "Ver origem" / "Ocultar origem" (recolhido por padrão).
pub fn origins_toggle_button(
    this: &PromptLens,
    ui: &Ui,
    id: &'static str,
    expanded: bool,
    on_toggle: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let label = if expanded {
        ui.l.t("ui.origins_hide_action")
    } else {
        ui.l.t("ui.origins_view_action")
    };
    div()
        .id(id)
        .px(px(8.))
        .py(px(3.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .cursor_pointer()
        .when(expanded, |d| {
            d.border_color(p.primary())
                .bg(p.primary_tint())
                .text_color(p.primary())
        })
        .when(!expanded, |d| {
            d.border_color(p.border_control())
                .bg(p.surface())
                .text_color(p.text2())
                .hover(move |s| s.bg(p.hover()))
        })
        .focusable_ring(this.focus.get(id, cx), p)
        .child(
            ui.micro(label)
                .text_color(if expanded { p.primary() } else { p.text2() }),
        )
        .on_activate(cx, on_toggle)
        .into_any_element()
}

/// Painel rolável exibindo as origens ativas, descartadas e fontes indisponíveis (fora do envio).
pub fn origins_panel(
    ui: &Ui,
    id: &'static str,
    origins: &[InstructionOrigin],
    max_h: f32,
) -> AnyElement {
    let p = ui.p;
    let vm = build_origins_view_model(ui.l, origins);

    let mut panel = div()
        .id(id)
        .max_h(px(max_h))
        .overflow_y_scroll()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface())
        .flex()
        .flex_col()
        .gap(px(8.));

    if vm.active.is_empty() && vm.unavailable_lines.is_empty() {
        return panel
            .child(ui.body_sm(ui.l.t("ui.origins_empty")).text_color(p.muted()))
            .into_any_element();
    }

    for card in vm.active {
        let mut box_ = div()
            .px(px(8.))
            .py(px(6.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if card.highlight_directive {
                p.primary()
            } else {
                p.border()
            })
            .when(card.highlight_directive, |d| d.border_l_2())
            .bg(if card.highlight_directive {
                p.primary_tint()
            } else {
                p.card()
            })
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .px(px(5.))
                            .py(px(1.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(if card.highlight_directive {
                                p.primary()
                            } else {
                                p.border()
                            })
                            .bg(p.surface())
                            .child(ui.micro(card.kind_label).text_color(
                                if card.highlight_directive {
                                    p.primary()
                                } else {
                                    p.text()
                                },
                            )),
                    )
                    .child(
                        div()
                            .px(px(5.))
                            .py(px(1.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.border())
                            .bg(p.surface())
                            .child(ui.micro(card.source_label).text_color(p.text2())),
                    ),
            )
            .child(
                ui.mono(card.id, TEXT_MICRO)
                    .text_color(if card.highlight_directive {
                        p.primary()
                    } else {
                        p.text()
                    })
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(ui.micro(card.reason_label).text_color(p.text2()));

        if let Some(rev) = card.revision_line {
            box_ = box_.child(ui.mono(rev, TEXT_MICRO).text_color(p.muted()));
        }
        if let Some(proj) = card.project_line {
            box_ = box_.child(ui.micro(proj).text_color(p.muted()));
        }
        if !card.discarded_lines.is_empty() {
            box_ = box_.child(
                ui.micro(ui.l.t("ui.origins_discarded_title"))
                    .text_color(p.muted()),
            );
            for line in card.discarded_lines {
                box_ = box_.child(ui.micro(line).text_color(p.muted()));
            }
        }
        panel = panel.child(box_);
    }

    if !vm.unavailable_lines.is_empty() {
        let mut unavail = div()
            .px(px(8.))
            .py(px(6.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                ui.micro(ui.l.t("ui.origins_unavailable_title"))
                    .text_color(p.warning())
                    .font_weight(FontWeight::SEMIBOLD),
            );
        for line in vm.unavailable_lines {
            unavail = unavail.child(ui.micro(line).text_color(p.text()));
        }
        panel = panel.child(unavail);
    }

    panel.into_any_element()
}
