package io.github.playertwo1.promptlens.ui.agent

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.PreparedAttachment
import io.github.playertwo1.promptlens.agent.PreparedChatSend
import io.github.playertwo1.promptlens.skills.DiscardedOrigin
import io.github.playertwo1.promptlens.skills.InstructionOrigin
import io.github.playertwo1.promptlens.skills.OriginKind
import io.github.playertwo1.promptlens.skills.OriginReason
import io.github.playertwo1.promptlens.skills.OriginSource
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Fluxo de tela S15.2: "Ver origem" na prévia distingue instrução interna, skill importada,
 * regra do projeto, alteração do usuário e fonte indisponível fora da lista de ativos.
 */
@RunWith(AndroidJUnit4::class)
class InstructionOriginsFlowTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private fun str(id: Int): String = rule.activity.getString(id)

    @Test
    fun previewViewOriginDistinguishesAllKindsAndUnavailableSource() {
        val prepared = PreparedChatSend(
            sessionId = "sess-1",
            account = AccountRef("simulado", "simulado-1"),
            accountName = "Simulado",
            modelId = "simulado-padrao",
            modelName = "Simulado padrão",
            draftRevision = 1L,
            rawText = "Revisar entrega",
            maskedUserText = "Revisar entrega",
            attachments = listOf(
                PreparedAttachment(
                    id = "att-1",
                    name = "spec.md",
                    bytes = 32L,
                    maskedText = "Conteúdo da especificação",
                    maskedSecretsCount = 0,
                ),
            ),
            finalUserPayload = "Revisar entrega",
            sensitive = false,
            projectId = "local:alpha",
            projectName = "Alpha",
            origins = listOf(
                InstructionOrigin(
                    id = "editor:auto",
                    kind = OriginKind.InstrucaoInterna,
                    source = OriginSource.Embutida,
                    revision = "1111111111111111",
                    project = "Alpha",
                    reason = OriginReason.PADRAO_EMBUTIDO,
                ),
                InstructionOrigin(
                    id = "guia-importado",
                    kind = OriginKind.Skill,
                    source = OriginSource.Importada,
                    revision = "2222222222222222",
                    project = "Alpha",
                    reason = OriginReason.SKILL_ATIVA,
                    discarded = listOf(
                        DiscardedOrigin("guia-importado", OriginSource.Importada, OriginReason.VERSAO_ANTERIOR),
                    ),
                ),
                InstructionOrigin(
                    id = "regra-alpha",
                    kind = OriginKind.RegraProjeto,
                    source = OriginSource.Projeto,
                    revision = "3333333333333333",
                    project = "Alpha",
                    reason = OriginReason.REGRA_PROJETO,
                ),
                InstructionOrigin(
                    id = "regra-global",
                    kind = OriginKind.AlteracaoUsuario,
                    source = OriginSource.Usuario,
                    revision = "4444444444444444",
                    reason = OriginReason.REGRA_GLOBAL,
                ),
                InstructionOrigin(
                    id = "regras.md",
                    kind = OriginKind.RegraProjeto,
                    source = OriginSource.Indisponivel,
                    revision = "",
                    project = "Alpha",
                    reason = OriginReason.ARQUIVO_REMOVIDO,
                ),
            ),
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                AttachmentSendPreviewPanel(
                    prepared = prepared,
                    onConfirm = {},
                    onCancel = {},
                )
            }
        }

        rule.onNode(hasText(str(R.string.origins_view_action)) and hasClickAction()).performClick()

        rule.onNodeWithText(str(R.string.origins_kind_instrucao_interna)).performScrollTo().assertIsDisplayed()
        rule.onNodeWithText(str(R.string.origins_kind_skill_importada)).performScrollTo().assertIsDisplayed()
        rule.onNodeWithText(str(R.string.origins_kind_regra_projeto)).performScrollTo().assertIsDisplayed()
        rule.onNodeWithText(str(R.string.origins_kind_alteracao_usuario)).performScrollTo().assertIsDisplayed()
        rule.onNodeWithText(str(R.string.origins_unavailable_title)).performScrollTo().assertIsDisplayed()
    }
}
