package io.github.playertwo1.promptlens

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.agent.oauth.AndroidOAuthKmpSessionHost
import io.github.playertwo1.promptlens.agent.oauth.OAuthKmpProviderConfig
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.DEFAULT_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.DraftSnapshot
import io.github.playertwo1.promptlens.editor.EditorMode
import io.github.playertwo1.promptlens.editor.EditorNotice
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.overlay.OverlayGate
import io.github.playertwo1.promptlens.overlay.OverlayPickerCleanup
import io.github.playertwo1.promptlens.ui.navigation.LensApp
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme

class MainActivity : ComponentActivity() {
    private val graph: AppGraph
        get() = (application as PromptLensApp).graph

    private val oauthHost: AndroidOAuthKmpSessionHost
        get() = AndroidOAuthKmpSessionHost.shared(this)

    /** Rota pedida por Intent extra (id de área ou rota interna); consumida por [LensApp] uma única vez. */
    private var pendingRoute by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        restoreDraft(savedInstanceState)
        // Rotação e recriação repetem o mesmo Intent: o texto compartilhado e o deep link OAuth só entram na primeira vez.
        if (savedInstanceState == null) {
            handleOAuthRedirect(intent)
            offerSharedText(intent)
        }
        pendingRoute = routeFrom(intent)
        setContent {
            val themeMode by graph.settings.themeMode.collectAsStateWithLifecycle()
            PromptLensTheme(mode = themeMode) {
                LensApp(
                    graph = graph,
                    pendingRoute = pendingRoute,
                    onRouteConsumed = { pendingRoute = null },
                )
            }
        }
    }

    /**
     * Balão oculto enquanto o app está visível (tela cheia, tela dividida ou diálogo de permissão por cima).
     * Rotação não altera o valor: a Activity é recriada sem sair do estado "visível", então o balão não pisca.
     */
    override fun onStart() {
        super.onStart()
        oauthHost.attachActivity(this)
        OverlayGate.setAppVisible(true)
        if (OverlayGate.pickerVisible.value || OverlayPickerCleanup.hasPickerTask(this)) {
            OverlayPickerCleanup.abandonPicker(this, (application as PromptLensApp).graph.sessions)
        }
    }

    override fun onStop() {
        oauthHost.detachActivity(this)
        if (!isChangingConfigurations) OverlayGate.setAppVisible(false)
        super.onStop()
    }

    override fun onDestroy() {
        oauthHost.detachActivity(this)
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleOAuthRedirect(intent)
        offerSharedText(intent)
        routeFrom(intent)?.let { pendingRoute = it }
    }

    /**
     * Encaminha redirects OAuth (`promptlens://oauth/...`) para o host compartilhado de `oauth-kmp`.
     */
    private fun handleOAuthRedirect(intent: Intent?): Boolean {
        val data = intent?.data ?: return false
        if (data.scheme != OAuthKmpProviderConfig.REDIRECT_SCHEME || data.host != "oauth") return false
        return oauthHost.handleRedirectCallback(data.toString())
    }

    /**
     * Texto vindo de outro app (ACTION_SEND text/plain). Nunca melhora sozinho: só preenche o
     * rascunho ou pede escolha quando já existe rascunho.
     */
    private fun offerSharedText(intent: Intent?) {
        if (intent?.action != Intent.ACTION_SEND || intent.type != "text/plain") return
        val text = intent.getStringExtra(Intent.EXTRA_TEXT) ?: return
        graph.editor.offerSharedText(text)
    }

    /**
     * Só o essencial vai para o SavedState: texto (até [MAX_SAVED_TEXT_CHARS]), modo, nível, estrutura e
     * a quantidade de anexos. O conteúdo dos anexos fica na sessão do processo; um Bundle grande estoura
     * a transação do Binder (TransactionTooLargeException). Nada é gravado em disco nem em log.
     */
    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        val snapshot = graph.editor.snapshot()
        if (snapshot.text.length <= MAX_SAVED_TEXT_CHARS) outState.putString(KEY_TEXT, snapshot.text)
        outState.putString(KEY_MODE, snapshot.mode.name)
        outState.putInt(KEY_LEVEL, snapshot.level)
        outState.putString(KEY_STRUCTURE, snapshot.structureId)
        outState.putInt(KEY_ATTACHMENT_COUNT, snapshot.attachments.size)
    }

    /**
     * Recriação com a sessão viva: a sessão ignora a restauração e mantém anexos. Processo morto: a sessão
     * está vazia, então restaura o que foi salvo e avisa que os anexos precisam ser adicionados de novo.
     */
    private fun restoreDraft(saved: Bundle?) {
        if (saved == null) return
        val mode = saved.getString(KEY_MODE)?.let { runCatching { EditorMode.valueOf(it) }.getOrNull() }
            ?: EditorMode.Auto
        val level = saved.getInt(KEY_LEVEL, DEFAULT_CONTEXT_LEVEL)
        val structureId = saved.getString(KEY_STRUCTURE)
        graph.editor.restore(
            DraftSnapshot(saved.getString(KEY_TEXT).orEmpty(), mode, level, null, emptyList<Attachment>(), structureId),
        )
        if (saved.getInt(KEY_ATTACHMENT_COUNT, 0) > 0 && graph.editor.snapshot().attachments.isEmpty()) {
            graph.editor.announce(EditorNotice.AttachmentsLost)
        }
    }

    private fun routeFrom(intent: Intent?): String? =
        intent?.getStringExtra(LensDestination.EXTRA_ROUTE)?.takeIf { it.isNotBlank() }

    private companion object {
        /** Limite do texto no SavedState. Acima disso o texto não é salvo (a sessão do processo continua).. */
        const val MAX_SAVED_TEXT_CHARS = 64_000
        const val KEY_TEXT = "draft.text"
        const val KEY_MODE = "draft.mode"
        const val KEY_LEVEL = "draft.level"
        const val KEY_STRUCTURE = "draft.structure"
        const val KEY_ATTACHMENT_COUNT = "draft.attachmentCount"
    }
}
