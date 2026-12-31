package io.github.playertwo1.promptlens.overlay

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.PixelFormat
import android.os.Build
import android.util.DisplayMetrics
import android.util.Log
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowManager
import android.view.animation.OvershootInterpolator
import android.widget.FrameLayout
import androidx.activity.setViewTreeOnBackPressedDispatcherOwner
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import io.github.playertwo1.promptlens.navigation.LensDestination
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlin.math.roundToInt

/** Métricas de layout que a UI precisa: largura do painel e altura máxima em dp. */
data class OverlayLayout(val panelWidthPx: Int, val panelMaxHeightDp: Int) {
    companion object {
        val Empty = OverlayLayout(panelWidthPx = 0, panelMaxHeightDp = 0)
    }
}

/** Ações que a UI do balão pode disparar. Implementadas só pelo [OverlayWindowController]. */
interface OverlayActions {
    fun onLensTap()

    /** Lente segurada: abre as pétalas. */
    fun onLensHold()
    fun onClosePetals()
    fun onPetal(petal: OverlayPetal)
    fun onLensDragStart()
    fun onLensDrag(totalDx: Float, totalDy: Float)
    fun onLensDragEnd()
    fun onMove(direction: MoveDirection)
    fun onCollapse()
    fun onSelectTab(tab: OverlayTab)
    fun onImeChanged(visible: Boolean)

    /** Abre o app na rota pedida (id de área ou rota interna). A sessão continua no processo. */
    fun onOpenApp(route: String)
}

/**
 * Dona da única janela TYPE_APPLICATION_OVERLAY do balão. Recolhida = lente de 56 dp, sem foco.
 * Com pétalas = a mesma lente numa janela maior, ainda sem foco. Expandida = painel na base da área útil, focável, sem interceptar toques fora dele.
 * A mesma janela muda de tamanho e de flags; nunca são criadas duas.
 */
class OverlayWindowController(
    private val appContext: Context,
    private val prefs: OverlayPrefs,
    /** Movimento reduzido escolhido no app, somado ao do aparelho. */
    private val reduceMotion: () -> Boolean = { false },
    /** Recebe a rota de destino: id de área ou rota interna (ex.: resultado). */
    private val openApp: (route: String) -> Unit,
) : OverlayActions {
    private val windowManager: WindowManager = appContext.getSystemService(WindowManager::class.java)

    /** Densidade atual: recalculada em [onConfigurationChanged] (rotação, tamanho de fonte, modo de tela). */
    private var density = appContext.resources.displayMetrics.density
    private val lensPx get() = dp(OverlayGeometry.LENS_DP)
    private val marginPx get() = dp(MARGIN_DP)
    private val maxPanelPx get() = dp(OverlayGeometry.PANEL_MAX_WIDTH_DP)

    private val panelFlow = MutableStateFlow(OverlayPanelState())
    val panel: StateFlow<OverlayPanelState> = panelFlow.asStateFlow()

    private val anchorFlow = MutableStateFlow(prefs.readAnchor())
    val anchor: StateFlow<LensAnchor> = anchorFlow.asStateFlow()

    private val layoutFlow = MutableStateFlow(OverlayLayout.Empty)
    val layout: StateFlow<OverlayLayout> = layoutFlow.asStateFlow()

    private val petalFlow = MutableStateFlow<PetalWindow?>(null)

    /** Janela das pétalas, preenchida enquanto elas estão abertas. */
    val petalWindow: StateFlow<PetalWindow?> = petalFlow.asStateFlow()

    private var host: OverlayHostView? = null
    private var owner: OverlayComposeOwner? = null
    private var params: WindowManager.LayoutParams? = null
    private var attached = false
    private var screenOff = false
    private var animator: ValueAnimator? = null
    private var dragOriginX = 0
    private var dragOriginY = 0
    private var screen = Area(0, 0, 0, 0)
    private var usable = Area(0, 0, 0, 0)

    /** Verdadeiro quando há uma janela criada (anexada ou temporariamente removida). */
    val isShowing: Boolean get() = host != null

    /** Verdadeiro somente quando a janela está de fato no WindowManager. */
    val isAttached: Boolean get() = attached

    /**
     * Cria a janela e a anexa, a menos que o MainActivity esteja visível. Devolve false se o
     * WindowManager recusar (permissão revogada ou token inválido); nada fica pendurado.
     */
    fun show(content: @Composable () -> Unit): Boolean {
        if (host != null) return attach()
        val lifecycle = OverlayComposeOwner()
        val root = OverlayHostView(appContext, lifecycle, onTouchOutside = ::onClosePetals)
        root.setViewTreeLifecycleOwner(lifecycle)
        root.setViewTreeViewModelStoreOwner(lifecycle)
        root.setViewTreeSavedStateRegistryOwner(lifecycle)
        root.setViewTreeOnBackPressedDispatcherOwner(lifecycle)
        root.addView(
            ComposeView(appContext).apply {
                setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnLifecycleDestroyed(lifecycle))
                setContent(content)
            },
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
        host = root
        owner = lifecycle
        if (!attach()) {
            destroy()
            return false
        }
        return true
    }

    /** Anexa a janela já criada. Respeita [OverlayPanelState.hiddenByApp] e [OverlayPanelState.hiddenByPicker]. */
    fun attach(): Boolean {
        val root = host ?: return false
        if (attached) return true
        if (panelFlow.value.hiddenByApp || panelFlow.value.hiddenByPicker) return true
        refreshLayout()
        val lp = currentParams()
        return try {
            addWindow(root, lp)
            params = lp
            attached = true
            syncLifecycle()
            true
        } catch (denied: SecurityException) {
            Log.w(TAG, "Janela do balão negada pelo sistema", denied)
            false
        } catch (badToken: WindowManager.BadTokenException) {
            Log.w(TAG, "Token inválido ao anexar o balão", badToken)
            false
        }
    }

    /**
     * addView com a janela já registrada (remoção assíncrona anterior) não pode lançar sem tratamento:
     * remove de forma síncrona e tenta uma vez. Se ainda falhar, devolve a falha a [attach].
     */
    private fun addWindow(root: OverlayHostView, lp: WindowManager.LayoutParams) {
        try {
            windowManager.addView(root, lp)
        } catch (alreadyAdded: IllegalStateException) {
            Log.w(TAG, "Janela do balão ainda registrada; remoção síncrona e nova tentativa", alreadyAdded)
            removeNow(root)
            windowManager.addView(root, lp)
        }
    }

    /** Remove a janela do WindowManager sem destruir o estado, para a sessão continuar. Síncrono. */
    fun detach() {
        animator?.cancel()
        animator = null
        val root = host ?: return
        if (attached) removeNow(root)
        attached = false
        syncLifecycle()
    }

    private fun removeNow(root: OverlayHostView) {
        try {
            windowManager.removeViewImmediate(root)
        } catch (gone: IllegalArgumentException) {
            // Já removida pelo sistema: nada a fazer.
        }
    }

    /** Remove a janela e destrói a composição e os donos de lifecycle. Idempotente. */
    fun destroy() {
        detach()
        owner?.destroy()
        owner = null
        host = null
        params = null
    }

    /** Oculta enquanto o MainActivity está visível; mostra de novo quando sair. Estado preservado. */
    fun setHiddenByApp(hidden: Boolean) {
        panelFlow.value = panelFlow.value.withHiddenByApp(hidden)
        if (hidden) detach() else attach()
    }

    /** Oculta enquanto o seletor de documentos está aberto; reexibe o mesmo painel ao fechar. */
    fun setHiddenByPicker(hidden: Boolean) {
        panelFlow.value = panelFlow.value.withHiddenByPicker(hidden)
        if (hidden) detach() else attach()
    }

    /** Para a composição e animações enquanto a tela está apagada; retoma quando acender e a janela estiver anexada. */
    fun setScreenOff(off: Boolean) {
        if (off) {
            animator?.cancel()
            animator = null
        }
        if (screenOff == off) return
        screenOff = off
        syncLifecycle()
    }

    private fun syncLifecycle() {
        val lifecycle = owner ?: return
        if (attached && !screenOff) lifecycle.resume() else lifecycle.stop()
    }

    /** Rotação, recorte e barras: recalcula a área útil e reposiciona a lente ou o painel. */
    fun onConfigurationChanged() {
        density = appContext.resources.displayMetrics.density
        // As pétalas foram abertas para a posição antiga da lente.
        onClosePetals()
        refreshLayout()
        if (!attached) return
        animator?.cancel()
        animator = null
        if (panelFlow.value.expanded) {
            push(expandedParams())
        } else {
            snapTo(OverlayGeometry.lensPosition(anchorFlow.value, usable, lensPx, marginPx), animated = false)
        }
    }

    override fun onLensTap() {
        val next = panelFlow.value.onLensTap()
        if (next == panelFlow.value) return
        animator?.cancel()
        animator = null
        panelFlow.value = next
        push(currentParams())
    }

    override fun onLensHold() {
        val next = panelFlow.value.openPetals()
        if (next == panelFlow.value) return
        animator?.cancel()
        animator = null
        panelFlow.value = next
        push(currentParams())
    }

    override fun onClosePetals() {
        if (!panelFlow.value.petals) return
        panelFlow.value = panelFlow.value.closePetals()
        push(currentParams())
    }

    override fun onPetal(petal: OverlayPetal) {
        when (petal) {
            OverlayPetal.Improve -> expandOn(OverlayTab.Improve)
            OverlayPetal.Agent -> expandOn(OverlayTab.Agent)
            OverlayPetal.OpenApp -> onOpenApp(LensDestination.Inicio.id)
        }
    }

    private fun expandOn(tab: OverlayTab) {
        animator?.cancel()
        animator = null
        panelFlow.value = panelFlow.value.selectTab(tab).expand()
        push(currentParams())
    }

    override fun onLensDragStart() {
        animator?.cancel()
        animator = null
        val lp = params ?: return
        dragOriginX = lp.x
        dragOriginY = lp.y
    }

    override fun onLensDrag(totalDx: Float, totalDy: Float) {
        val lp = params ?: return
        val (x, y) = OverlayGeometry.clampPosition(
            x = dragOriginX + totalDx.roundToInt(),
            y = dragOriginY + totalDy.roundToInt(),
            usable = usable,
            lensPx = lensPx,
        )
        lp.x = x
        lp.y = y
        pushCurrent()
    }

    /** Solta o dedo: encaixa no lado mais próximo, guarda lado e fração e anima até lá. */
    override fun onLensDragEnd() {
        val lp = params ?: return
        val next = OverlayGeometry.anchorFor(lp.x, lp.y, usable, lensPx)
        commitAnchor(next)
        snapTo(OverlayGeometry.lensPosition(next, usable, lensPx, marginPx), animated = true)
    }

    override fun onMove(direction: MoveDirection) {
        onClosePetals()
        val next = OverlayGeometry.moveAnchor(anchorFlow.value, direction)
        commitAnchor(next)
        if (!panelFlow.value.expanded) {
            snapTo(OverlayGeometry.lensPosition(next, usable, lensPx, marginPx), animated = true)
        }
    }

    override fun onCollapse() {
        panelFlow.value = panelFlow.value.collapse()
        push(collapsedParams())
    }

    override fun onSelectTab(tab: OverlayTab) {
        panelFlow.value = panelFlow.value.selectTab(tab)
    }

    override fun onImeChanged(visible: Boolean) {
        panelFlow.value = panelFlow.value.withIme(visible)
    }

    /** Expandir: recolhe o painel e abre o app na rota pedida. Sessão e rascunho ficam no processo. */
    override fun onOpenApp(route: String) {
        panelFlow.value = panelFlow.value.collapse()
        push(collapsedParams())
        openApp(route)
    }

    private fun commitAnchor(next: LensAnchor) {
        anchorFlow.value = next
        prefs.saveAnchor(next)
    }

    private fun currentParams(): WindowManager.LayoutParams = when {
        panelFlow.value.expanded -> expandedParams()
        panelFlow.value.petals -> petalParams()
        else -> collapsedParams()
    }

    private fun collapsedParams(): WindowManager.LayoutParams {
        val (x, y) = OverlayGeometry.lensPosition(anchorFlow.value, usable, lensPx, marginPx)
        return WindowManager.LayoutParams(
            lensPx,
            lensPx,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            this.x = x
            this.y = y
            title = WINDOW_TITLE
        }
    }

    /** Lente e pétalas: a lente continua no mesmo ponto da tela. Toques fora chegam ao app de baixo e fecham. */
    private fun petalParams(): WindowManager.LayoutParams {
        val lens = collapsedParams()
        val window = PetalGeometry.window(
            lensX = lens.x,
            lensY = lens.y,
            side = anchorFlow.value.side,
            usable = usable,
            lensPx = lensPx,
            petalPx = dp(PetalGeometry.PETAL_DP),
            reachPx = dp(PetalGeometry.REACH_DP),
        )
        petalFlow.value = window
        return lens.apply {
            width = window.width
            height = window.height
            x = window.x
            y = window.y
            flags = flags or WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH
        }
    }

    private fun expandedParams(): WindowManager.LayoutParams {
        val width = layoutFlow.value.panelWidthPx.takeIf { it > 0 } ?: WindowManager.LayoutParams.WRAP_CONTENT
        return WindowManager.LayoutParams(
            width,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            // Sem NOT_FOCUSABLE: o painel recebe foco e o IME. NOT_TOUCH_MODAL: toques fora passam ao app de baixo.
            WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            softInputMode = WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
            y = (screen.bottom - usable.bottom) + marginPx
            title = WINDOW_TITLE
        }
    }

    private fun push(lp: WindowManager.LayoutParams) {
        params = lp
        pushCurrent()
    }

    private fun pushCurrent() {
        val root = host ?: return
        val lp = params ?: return
        if (!attached) return
        try {
            windowManager.updateViewLayout(root, lp)
        } catch (gone: IllegalArgumentException) {
            attached = false
            syncLifecycle()
        }
    }

    private fun moving(): Boolean = ValueAnimator.areAnimatorsEnabled() && !reduceMotion()

    private fun snapTo(target: Pair<Int, Int>, animated: Boolean) {
        val lp = params ?: return
        animator?.cancel()
        animator = null
        val (tx, ty) = target
        val arrived = lp.x == tx && lp.y == ty
        if (!animated || arrived || !moving()) {
            lp.x = tx
            lp.y = ty
            pushCurrent()
            return
        }
        val fromX = lp.x
        val fromY = lp.y
        animator = ValueAnimator.ofFloat(0f, 1f).apply {
            duration = SNAP_MS
            // Passa um pouco da borda e volta, como quem encosta.
            interpolator = OvershootInterpolator(SNAP_TENSION)
            addUpdateListener { anim ->
                val f = anim.animatedValue as Float
                lp.x = (fromX + (tx - fromX) * f).roundToInt()
                lp.y = (fromY + (ty - fromY) * f).roundToInt()
                pushCurrent()
            }
            start()
        }
    }

    private fun refreshLayout() {
        val (bounds, safe) = readScreen()
        screen = bounds
        usable = OverlayGeometry.usableArea(bounds, safe)
        val width = OverlayGeometry.panelWidthPx(usable, maxPanelPx, marginPx)
        val maxHeight = (usable.height * PANEL_HEIGHT_FRACTION / density).roundToInt()
        layoutFlow.value = OverlayLayout(panelWidthPx = width, panelMaxHeightDp = maxHeight)
    }

    /** Área da tela e recortes/barras. API 30+ usa métricas da janela; abaixo, dimensões do sistema. */
    @Suppress("DEPRECATION")
    private fun readScreen(): Pair<Area, SafeInsets> {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val metrics = windowManager.currentWindowMetrics
            val b = metrics.bounds
            val insets = metrics.windowInsets.getInsetsIgnoringVisibility(
                WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout(),
            )
            return Area(b.left, b.top, b.right, b.bottom) to
                SafeInsets(insets.left, insets.top, insets.right, insets.bottom)
        }
        val real = DisplayMetrics()
        windowManager.defaultDisplay.getRealMetrics(real)
        val safe = SafeInsets(top = systemDimen("status_bar_height"), bottom = systemDimen("navigation_bar_height"))
        return Area(0, 0, real.widthPixels, real.heightPixels) to safe
    }

    /** Dimensões de barra do sistema, só usadas abaixo da API 30. Nome de recurso do framework, sem alternativa pública. */
    @SuppressLint("DiscouragedApi")
    private fun systemDimen(name: String): Int {
        val id = appContext.resources.getIdentifier(name, "dimen", "android")
        return if (id == 0) 0 else appContext.resources.getDimensionPixelSize(id)
    }

    private fun dp(value: Int): Int = (value * density).roundToInt()

    /** Raiz da janela: Voltar passa pelo OnBackPressedDispatcher quando o balão tem callbacks ativos. */
    private class OverlayHostView(
        context: Context,
        private val lifecycle: OverlayComposeOwner,
        private val onTouchOutside: () -> Unit,
    ) : FrameLayout(context) {
        override fun dispatchTouchEvent(event: MotionEvent): Boolean {
            // Só chega com FLAG_WATCH_OUTSIDE_TOUCH, isto é, com as pétalas abertas.
            if (event.actionMasked == MotionEvent.ACTION_OUTSIDE) {
                onTouchOutside()
                return true
            }
            return super.dispatchTouchEvent(event)
        }

        override fun dispatchKeyEvent(event: KeyEvent): Boolean {
            val dispatcher = lifecycle.onBackPressedDispatcher
            if (event.keyCode == KeyEvent.KEYCODE_BACK && dispatcher.hasEnabledCallbacks()) {
                if (event.action == KeyEvent.ACTION_UP) dispatcher.onBackPressed()
                return true
            }
            return super.dispatchKeyEvent(event)
        }
    }

    companion object {
        /** Título da janela no WindowManager. Usado pelos testes para contar a janela no dumpsys. */
        const val WINDOW_TITLE = "PromptLensBalao"
        private const val TAG = "PromptLensBalao"
        private const val MARGIN_DP = 12
        private const val SNAP_MS = 260L
        private const val SNAP_TENSION = 1.2f
        private const val PANEL_HEIGHT_FRACTION = 0.9f
    }
}
