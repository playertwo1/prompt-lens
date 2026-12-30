package io.github.playertwo1.promptlens.ui.skills

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.skills.InstructionOrigin
import io.github.playertwo1.promptlens.skills.OriginKind
import io.github.playertwo1.promptlens.skills.OriginReason
import io.github.playertwo1.promptlens.skills.OriginSource
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/**
 * Painel recolhível "Ver origem" compartilhado entre a prévia do editor e a prévia da conversa (S15.2).
 * Exibe apenas metadados seguros (ID, tipo, origem, revisão, projeto, motivo e descartadas), nunca caminho
 * absoluto, credencial ou corpo. Fontes [OriginSource.Indisponivel] ficam fora da lista de ativos.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun InstructionOriginsSection(
    origins: List<InstructionOrigin>,
    modifier: Modifier = Modifier,
    initiallyExpanded: Boolean = false,
) {
    val colors = LensTheme.colors
    var expanded by rememberSaveable(origins.size) { mutableStateOf(initiallyExpanded) }
    val active = origins.filter { it.active }
    val unavailable = origins.filterNot { it.active }

    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        TextButton(
            onClick = { expanded = !expanded },
            modifier = Modifier.defaultMinSize(minHeight = 48.dp),
        ) {
            Text(
                text = stringResource(if (expanded) R.string.origins_hide_action else R.string.origins_view_action),
                style = LensTheme.type.caption,
                fontWeight = FontWeight.SemiBold,
                color = colors.accent,
            )
        }
        if (!expanded) return@Column

        if (active.isEmpty() && unavailable.isEmpty()) {
            LensCaption(stringResource(R.string.origins_empty))
            return@Column
        }

        active.forEach { origin ->
            LensCard {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    LensChip(label = originKindLabel(origin.kind, origin.source))
                    LensChip(label = originSourceLabel(origin.source))
                }
                Spacer(Modifier.height(6.dp))
                Text(
                    text = origin.id,
                    style = LensTheme.type.action,
                    color = colors.text,
                )
                LensCaption(originReasonLabel(origin.reason))
                if (origin.revision.isNotEmpty()) {
                    LensCaption(stringResource(R.string.origins_revision, origin.revision))
                }
                origin.project?.takeIf { it.isNotBlank() }?.let { project ->
                    LensCaption(stringResource(R.string.origins_project, project))
                }
                if (origin.discarded.isNotEmpty()) {
                    Spacer(Modifier.height(6.dp))
                    LensCaption(stringResource(R.string.origins_discarded_title))
                    origin.discarded.forEach { discarded ->
                        LensCaption(
                            stringResource(
                                R.string.origins_discarded_item,
                                discarded.id,
                                originSourceLabel(discarded.source),
                                originReasonLabel(discarded.reason),
                            ),
                        )
                    }
                }
            }
        }

        if (unavailable.isNotEmpty()) {
            LensCaption(stringResource(R.string.origins_unavailable_title))
            unavailable.forEach { item ->
                LensNote(
                    text = stringResource(
                        R.string.origins_unavailable_item,
                        item.id,
                        originSourceLabel(OriginSource.Indisponivel),
                        originReasonLabel(item.reason),
                    ),
                    borderColor = colors.approval,
                )
            }
        }
    }
}

@Composable
fun originKindLabel(kind: OriginKind, source: OriginSource): String = stringResource(
    when (kind) {
        OriginKind.InstrucaoInterna -> R.string.origins_kind_instrucao_interna
        OriginKind.Skill -> if (source == OriginSource.Importada) {
            R.string.origins_kind_skill_importada
        } else {
            R.string.origins_kind_skill_embutida
        }
        OriginKind.RegraProjeto -> R.string.origins_kind_regra_projeto
        OriginKind.AlteracaoUsuario -> R.string.origins_kind_alteracao_usuario
    },
)

@Composable
fun originSourceLabel(source: OriginSource): String = stringResource(
    when (source) {
        OriginSource.Embutida -> R.string.origins_source_embutida
        OriginSource.Importada -> R.string.origins_source_importada
        OriginSource.Projeto -> R.string.origins_source_projeto
        OriginSource.Usuario -> R.string.origins_source_usuario
        OriginSource.Indisponivel -> R.string.origins_source_indisponivel
    },
)

@Composable
fun originReasonLabel(code: String): String = when (code) {
    OriginReason.PADRAO_EMBUTIDO -> stringResource(R.string.origins_reason_padrao_embutido)
    OriginReason.ESTRUTURA_SELECIONADA -> stringResource(R.string.origins_reason_estrutura_selecionada)
    OriginReason.SKILL_ATIVA -> stringResource(R.string.origins_reason_skill_ativa)
    OriginReason.ENXAME_ATIVO -> stringResource(R.string.origins_reason_enxame_ativo)
    OriginReason.DIRETIVAS_HARMONIA -> stringResource(R.string.origins_reason_diretivas_harmonia)
    OriginReason.VERSAO_FIXADA -> stringResource(R.string.origins_reason_versao_fixada)
    OriginReason.REGRA_PROJETO -> stringResource(R.string.origins_reason_regra_projeto)
    OriginReason.REGRA_GLOBAL -> stringResource(R.string.origins_reason_regra_global)
    OriginReason.ALTERACAO_USUARIO -> stringResource(R.string.origins_reason_alteracao_usuario)
    OriginReason.FONTE_INDISPONIVEL -> stringResource(R.string.origins_reason_fonte_indisponivel)
    OriginReason.ARQUIVO_REMOVIDO -> stringResource(R.string.origins_reason_arquivo_removido)
    OriginReason.VERSAO_ANTERIOR -> stringResource(R.string.origins_reason_versao_anterior)
    OriginReason.VERSAO_MAIS_NOVA_IGNORADA -> stringResource(R.string.origins_reason_versao_mais_nova_ignorada)
    OriginReason.DESATIVADA -> stringResource(R.string.origins_reason_desativada)
    OriginReason.OUTRO_PROJETO -> stringResource(R.string.origins_reason_outro_projeto)
    OriginReason.INCOMPATIVEL -> stringResource(R.string.origins_reason_incompativel)
    OriginReason.SECAO_CONFLITO -> stringResource(R.string.section_origin_reason_conflict)
    else -> stringResource(R.string.origins_reason_outro, code)
}
