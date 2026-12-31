package io.github.playertwo1.promptlens.ui.library

import android.content.ClipboardManager
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.composable
import androidx.navigation.navArgument
import io.github.playertwo1.promptlens.AppGraph
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.runQuick
import io.github.playertwo1.promptlens.editor.phoneVariables
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.ui.navigation.AreaFrame
import io.github.playertwo1.promptlens.ui.navigation.DetailFrame
import io.github.playertwo1.promptlens.ui.skills.SkillCatalogContent
import io.github.playertwo1.promptlens.ui.skills.SkillDetailContent
import java.time.LocalDateTime

private val CLIPBOARD_TOKEN_REGEX = Regex(
    "\\{\\{\\s*clipboard(?:\\s*\\|[^}]*)?\\s*\\}\\}",
    RegexOption.IGNORE_CASE,
)

/**
 * Põe [prompt] no rascunho, com as variáveis resolvidas. Devolve falso se não sobrou texto. Com
 * `{{clipboard}}`, o rascunho atual vira o conteúdo da variável; sem rascunho, vale a área de transferência.
 */
private fun insertPrompt(context: Context, graph: AppGraph, prompt: QuickPrompt): Boolean {
    val mentionsClipboard = CLIPBOARD_TOKEN_REGEX.containsMatchIn(prompt.text)
    val activeDraft = graph.editor.state.value.draft.text
    val wrapDraft = mentionsClipboard && activeDraft.isNotBlank()
    val clipboardText = if (wrapDraft) {
        activeDraft
    } else if (mentionsClipboard) {
        context.getSystemService(ClipboardManager::class.java)
            ?.primaryClip
            ?.takeIf { it.itemCount > 0 }
            ?.getItemAt(0)
            ?.coerceToText(context)
            ?.toString()
            .orEmpty()
    } else {
        null
    }
    val resolved = runQuick(prompt, phoneVariables(LocalDateTime.now()).copy(clipboard = clipboardText)).text
    if (resolved.isBlank()) return false
    if (wrapDraft) graph.editor.replaceText(resolved) else graph.editor.insertText(resolved)
    return true
}

/**
 * Rotas da área Biblioteca: início, Prompts rápidos, editor de prompt e Regras.
 * [onOpenEditor] leva ao Início depois de inserir um prompt no rascunho.
 */
fun NavGraphBuilder.libraryRoutes(
    navController: NavHostController,
    graph: AppGraph,
    onOpenSettings: () -> Unit,
    onOpenEditor: () -> Unit,
    onOpenConversation: (String) -> Unit,
    onOpenAccounts: () -> Unit,
) {
    val repo = graph.library
    composable(LensDestination.Biblioteca.id) {
        AreaFrame(onOpenSettings = onOpenSettings) {
            val state by repo.state.collectAsStateWithLifecycle()
            val context = LocalContext.current
            LibraryPage {
                LibraryHomeContent(
                    state = state,
                    onOpenPrompts = { navController.navigate(LensRoutes.BIBLIOTECA_PROMPTS) },
                    onOpenRules = { navController.navigate(LensRoutes.BIBLIOTECA_REGRAS) },
                    onOpenSkills = { navController.navigate(LensRoutes.BIBLIOTECA_SKILLS) },
                    onInsertPrompt = { prompt -> if (insertPrompt(context, graph, prompt)) onOpenEditor() },
                    onEditPrompt = { navController.navigate(LensRoutes.promptRoute(it.id, it.pinSlot)) },
                )
            }
        }
    }
    composable(LensRoutes.BIBLIOTECA_SKILLS) {
        DetailFrame(
            title = stringResource(R.string.area_biblioteca),
            onBack = { navController.popBackStack() },
            onOpenSettings = onOpenSettings,
        ) {
            val editor by graph.editor.state.collectAsStateWithLifecycle()
            SkillCatalogContent(
                catalog = graph.skillCatalog,
                onOpenSkill = { navController.navigate(LensRoutes.skillRoute(it)) },
                enhancer = graph.skillPromptEnhancer,
                generation = graph.skillGeneration,
                memory = graph.skillForm,
                initialDraft = editor.draft.text,
                onUseInEditor = { generated ->
                    graph.editor.replaceText(generated)
                    onOpenEditor()
                },
            )
        }
    }
    composable(
        route = LensRoutes.BIBLIOTECA_SKILL,
        arguments = listOf(navArgument("id") { type = NavType.StringType }),
    ) { entry ->
        DetailFrame(
            title = stringResource(R.string.library_skills_title),
            onBack = { navController.popBackStack() },
            onOpenSettings = onOpenSettings,
        ) {
            val editor by graph.editor.state.collectAsStateWithLifecycle()
            SkillDetailContent(
                skills = graph.skills,
                useCases = graph.agents,
                skillId = entry.arguments?.getString("id").orEmpty(),
                draft = editor.draft.text,
                onStarted = onOpenConversation,
                onOpenAccounts = onOpenAccounts,
                onRemoved = { navController.popBackStack() },
            )
        }
    }
    composable(LensRoutes.BIBLIOTECA_PROMPTS) {
        DetailFrame(
            title = stringResource(R.string.area_biblioteca),
            onBack = { navController.popBackStack() },
            onOpenSettings = onOpenSettings,
        ) {
            val state by repo.state.collectAsStateWithLifecycle()
            val context = LocalContext.current
            QuickPromptsContent(
                state = state,
                onOpenPrompt = { id, slot ->
                    navController.navigate(LensRoutes.promptRoute(id ?: LensRoutes.NEW_PROMPT_ID, slot))
                },
                onRestoreStarters = { repo.restoreStarterPack() },
                onInsertPrompt = { prompt -> if (insertPrompt(context, graph, prompt)) onOpenEditor() },
            )
        }
    }
    composable(
        route = LensRoutes.BIBLIOTECA_PROMPT,
        arguments = listOf(
            navArgument("id") { type = NavType.StringType },
            navArgument("slot") { type = NavType.IntType },
        ),
    ) { entry ->
        val id = entry.arguments?.getString("id") ?: LensRoutes.NEW_PROMPT_ID
        val slot = entry.arguments?.getInt("slot")?.takeIf { it in 1..8 }
        DetailFrame(
            title = stringResource(R.string.library_prompt_title),
            onBack = { navController.popBackStack() },
            onOpenSettings = onOpenSettings,
        ) {
            PromptEditorContent(
                repo = repo,
                promptId = id,
                initialSlot = slot,
                onDone = { navController.popBackStack() },
                onInsert = { text ->
                    graph.editor.insertText(text)
                    onOpenEditor()
                },
            )
        }
    }
    composable(LensRoutes.BIBLIOTECA_REGRAS) {
        DetailFrame(
            title = stringResource(R.string.area_biblioteca),
            onBack = { navController.popBackStack() },
            onOpenSettings = onOpenSettings,
        ) {
            val state by repo.state.collectAsStateWithLifecycle()
            RulesContent(repo = repo, state = state)
        }
    }
}
