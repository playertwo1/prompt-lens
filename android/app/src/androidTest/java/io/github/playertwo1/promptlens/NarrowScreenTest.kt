package io.github.playertwo1.promptlens

import android.content.res.Configuration
import android.graphics.Bitmap
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.DeviceConfigurationOverride
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.ForcedSize
import androidx.compose.ui.test.Locales
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.then
import androidx.compose.ui.text.intl.Locale
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.SkillImportResult
import io.github.playertwo1.promptlens.skills.SkillRef
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.ui.navigation.LensApp
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Telas das fases S8 a S18 em 320 dp e em inglês, com fonte padrão: nada fora da tela, nenhuma letra
 * cortada, todo controle com nome e alcançável pela tecla Tab. Dados e conta são só do teste.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class NarrowScreenTest {
    @get:Rule
    val rule = createComposeRule()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val base = instrumentation.targetContext
    private val english = base.createConfigurationContext(
        Configuration(base.resources.configuration).apply { setLocale(java.util.Locale.ENGLISH) },
    )
    private val context = IsolatedContext(english, "estreita")
    private val agent = FakeAgent()
    private lateinit var app: AppGraph
    private var shown by mutableStateOf<AppGraph?>(null)

    @Before
    fun setUp() {
        instrumentation.setInTouchMode(false)
        context.clear()
        app = AppGraph(context, listOf(agent))
        runBlocking { app.agents.awaitRestored() }
        rule.waitUntil(WAIT) { app.swarm.loaded.value }
        shown = app
        rule.setContent {
            DeviceConfigurationOverride(
                DeviceConfigurationOverride.ForcedSize(DpSize(320.dp, 640.dp)) then
                    DeviceConfigurationOverride.Locales(LocaleList(Locale("en"))),
            ) {
                PromptLensTheme(mode = ThemeMode.Dark) {
                    shown?.let { current -> key(current) { LensApp(current, pendingRoute = null, onRouteConsumed = {}) } }
                }
            }
        }
    }

    @After
    fun tearDown() {
        instrumentation.resetInTouchMode()
        context.clear()
    }

    private fun str(id: Int, vararg args: Any): String = english.getString(id, *args)

    private fun waitText(text: String) =
        rule.waitUntil("texto: $text", WAIT) { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }

    private fun click(text: String) {
        val button = hasText(text) and hasClickAction()
        rule.waitUntil("botão: $text", WAIT) { rule.onAllNodes(button).fetchSemanticsNodes().isNotEmpty() }
        rule.onAllNodes(button).onFirst().also { runCatching { it.performScrollTo() } }.performClick()
        rule.waitForIdle()
    }

    private fun tap(tag: String) {
        rule.waitUntil("marca: $tag", WAIT) { rule.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty() }
        rule.onAllNodes(hasTestTag(tag)).onFirst().performScrollTo().performClick()
        rule.waitForIdle()
    }

    private fun back() {
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        rule.waitForIdle()
    }

    private fun check(name: String) {
        val shortened = rule.auditWidth()
        rule.auditControls()
        shot(name)
        Log.i(TAG, "$name: reticências em $shortened")
        auditTab(name)
    }

    /** Tab passa por todo controle habilitado e sai de todo campo. */
    private fun auditTab(name: String) {
        val expected = rule.onAllNodes(hasClickAction() and isEnabled()).fetchSemanticsNodes()
            .filter { it.config.contains(SemanticsProperties.Focused) }
            .associate { it.id to it.spokenNames() }
        val seen = linkedSetOf<Int>()
        var stuck = 0
        while (stuck < 3 && seen.size < 200) {
            rule.onRoot().performKeyInput { pressKey(Key.Tab) }
            rule.waitForIdle()
            val now = rule.onAllNodes(isFocused()).fetchSemanticsNodes().map { it.id }
            if (seen.addAll(now)) stuck = 0 else stuck++
        }
        val missed = expected - seen
        assertTrue("$name, Tab não alcança: ${missed.values}", missed.isEmpty())
    }

    private fun shot(name: String) {
        val out = File(base.getExternalFilesDir(null), "qa").apply { mkdirs() }
        File(out, "320-$name.png").outputStream().use {
            rule.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }

    private fun reply(text: String) = FakeAgent.Script.success(text, chunks = 1, delayMs = 10)

    private fun session() = app.sessions.sessions.value.first()

    private fun conversation(skill: String, goal: String, vararg scripts: String) {
        agent.enqueue(*scripts.map(::reply).toTypedArray())
        val id = checkNotNull(runBlocking { app.agents.newConversation() })
        rule.runOnIdle { app.skills.start(id, skill, goal, goal) }
        rule.waitUntil(WAIT) { session().let { it.activeRequestId == null && it.interview != null } }
        openConversation()
    }

    private fun openConversation() {
        rule.openArea(str(R.string.area_agentes))
        click(session().title.ifEmpty { str(R.string.agents_untitled) })
    }

    @Test
    fun interviewAndProposal() {
        conversation(BuiltInSkills.BRAINSTORM, GOAL)
        waitText(str(R.string.brainstorm_choose, 1).substringBefore('1').trim())
        check("s9-ideias")
        click(str(R.string.brainstorm_choose, 1))
        click(str(R.string.skill_plan))
        rule.waitUntil(WAIT) { session().let { it.activeRequestId == null && it.interview?.proposal != null } }
        check("s9-proposta")
    }

    @Test
    fun versionNotice() {
        fun version(n: Int) = checkNotNull(
            app.skillCatalog.preview("---\nname: Local script\nversion: $n\n---\nVersion $n.", "v$n.md") as? SkillImportResult.Preview,
        ).preview
        runBlocking { app.skillCatalog.install(version(1)) }
        val id = checkNotNull(runBlocking { app.agents.newConversation() })
        assertTrue(app.skills.guide(id, "local-script", once = false))
        runBlocking { app.skillCatalog.install(version(2)) }
        openConversation()
        waitText(str(R.string.skill_version_keep_previous))
        check("s8-versao")
        rule.runOnIdle { app.sessions.setSkill(id, SkillRef(BuiltInSkills.QUESTIONNAIRE, 1, digest = null)) }
        waitText(str(R.string.skill_version_unknown_title))
        check("s8-desconhecida")
    }

    @Test
    fun assessment() {
        conversation(BuiltInSkills.ASSESS, GOAL, ASSESSMENT)
        waitText(str(R.string.assess_title))
        check("s11-avaliacao")
    }

    @Test
    fun quality() {
        conversation(BuiltInSkills.QUALITY_REVIEW, "Sync quickly even offline", FINDINGS)
        waitText(str(R.string.quality_title))
        check("s13-achados")
        click(str(R.string.quality_fix))
        check("s13-correcao")
    }

    @Test
    fun bug() {
        conversation(BuiltInSkills.INVESTIGATE_BUG, "The last answer is lost after a restart", BUG)
        waitText(str(R.string.bug_uncertain))
        check("s14-bug")
        click(str(R.string.bug_approve))
        click(str(R.string.bug_proof_after_pass))
        waitText(str(R.string.bug_regression_missing))
        check("s14-provas")
    }

    @Test
    fun skillsLibrary() {
        rule.openArea(str(R.string.area_biblioteca))
        click(str(R.string.library_skills_title))
        check("s8-skills")
        click(str(R.string.skill_plan))
        check("s12-skill")
    }

    @Test
    fun swarmEditorAndRoutine() {
        rule.runOnIdle { app.projects.createProject("notifications-service") }
        rule.runOnIdle { app.editor.updateText(GOAL) }
        click(str(R.string.shortcut_swarm))
        check("s17-modos")
        tap("swarm_mode_teamwork")
        tap("swarm_define")
        rule.waitUntil(WAIT) { app.swarm.draft.value?.plan?.tasks?.isNotEmpty() == true }
        check("s15-plano")
        back()
        tap("swarm_routine_pilot")
        tap("swarm_define")
        rule.waitUntil(WAIT) { app.swarm.draft.value?.plan?.tasks?.size == 3 }
        check("s17-rotina")
        tap("swarm_variant_offer")
        waitText(str(R.string.swarm_variant_cost_compare, 3, 4))
        check("s18-previa")
        tap("swarm_variant_apply")
        rule.waitUntil(WAIT) { app.swarm.draft.value?.plan?.tasks?.size == 4 }
        check("s18-ativa")
        agent.enqueue(reply(CLARIFIED), reply(PLANNED), reply(REVIEWED), reply(REVIEWED))
        tap("swarm_start")
        rule.waitUntil(WAIT) { app.swarm.runs.value.values.singleOrNull()?.finalSummary?.isNotEmpty() == true }
        check("s17-execucao")
    }

    @Test
    fun swarmModes() {
        listOf("parallel", "boost", "teamwork", "debate").forEach { mode ->
            rule.openArea(str(R.string.area_inicio))
            rule.runOnIdle { app.editor.updateText("$GOAL ($mode)") }
            click(str(R.string.shortcut_swarm))
            tap("swarm_mode_$mode")
            tap("swarm_define")
            rule.waitUntil(WAIT) { app.swarm.draft.value?.plan?.let { it.tasks.isNotEmpty() && it.mode.wireName == mode } == true }
            tap("swarm_start")
            rule.waitUntil(WAIT) { app.swarm.runs.value.values.any { it.plan.mode.wireName == mode && it.status != SwarmTaskStatus.Running } }
            check("s15-$mode")
        }
    }

    private companion object {
        const val WAIT = 15_000L
        const val TAG = "NarrowScreenTest"
        const val GOAL = "Keep the saved search filters when the person comes back to the list"
        const val CLARIFIED = """{"escopo":"Keep the search","criterios":["Restored on return"]}"""
        const val PLANNED = """{"plano":"Store the filters by product","etapas":["Save","Restore"]}"""
        const val REVIEWED = """{"parecer":"approve","pendencias":["Measure the opening time"]}"""
        const val ASSESSMENT = """{"assessment":{"facts":[{"text":"Interviews stay on the device","source":"Local history"}],
            "assumptions":["Two devices in use"],"gaps":["No evidence of demand"],
            "experiment":{"action":"Measure exports for 14 days","abandon":"Fewer than 3 uses"},
            "recommendation":"experimentar"},"next":null,"done":true,"summary":"Demand is not proven."}"""
        const val FINDINGS = """{"findings":[
            {"id":"deadline","kind":"ausencia","domain":"criterios","why":"There is no maximum time.","question":"What is the maximum time after reconnecting?"},
            {"id":"offline","kind":"ambiguidade","domain":"excecoes","quote":"even offline","why":"The reconnection condition is missing.","question":"When does it reconnect?"}],
            "next":null,"done":true,"summary":"Review ready."}"""
        const val BUG = """{"bug":{"version":"1.4.0","environment":"Android 15","steps":"1. Send a message\n2. Restart",
            "expected":"The last answer is kept","observed":"The last answer is gone","frequency":"always",
            "diagnosis":{"evidence":[],"hypothesis":"The write is lost on exit","rival":"Private mode","certain":true,"collect":["Capture the exit log"]}},
            "next":null,"done":true,"summary":"The cause is uncertain without a log."}"""
    }
}
