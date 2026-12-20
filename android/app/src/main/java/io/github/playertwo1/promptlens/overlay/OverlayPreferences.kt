package io.github.playertwo1.promptlens.overlay

import android.content.SharedPreferences

enum class OverlayAnchorEdge { LEFT, RIGHT }

enum class OverlayGestureAction {
    OPEN_IMPROVE,
    RESUME_CONVERSATION,
    QUICK_MENU,
    EXPAND_PANEL,
    COLLAPSE_TO_EDGE,
    CLOSE_BUBBLE,
}

data class PanelDimensionsDp(
    val widthDp: Int,
    val heightDp: Int,
)

data class OverlayPreferences(
    val bubbleSizeDp: Int = 56,
    val opacity: Float = 0.92f,
    val anchorEdge: OverlayAnchorEdge = OverlayAnchorEdge.RIGHT,
    val doubleTapAction: OverlayGestureAction = OverlayGestureAction.RESUME_CONVERSATION,
    val dragToCloseEnabled: Boolean = true,
    val panelWidthDp: Int = 420,
    val panelHeightDp: Int = 520,
) {
    fun normalized(): OverlayPreferences = copy(
        bubbleSizeDp = bubbleSizeDp.coerceIn(MIN_BUBBLE_DP, MAX_BUBBLE_DP),
        opacity = opacity.coerceIn(MIN_OPACITY, MAX_OPACITY),
        panelWidthDp = panelWidthDp.coerceAtLeast(MIN_PANEL_WIDTH_DP),
        panelHeightDp = panelHeightDp.coerceAtLeast(MIN_PANEL_HEIGHT_DP),
    )

    fun clampPanelForScreen(
        screenWidthDp: Int,
        screenHeightDp: Int,
        marginDp: Int = 16,
    ): PanelDimensionsDp {
        val maxW = (screenWidthDp - marginDp * 2).coerceAtLeast(MIN_PANEL_WIDTH_DP)
        val maxH = (screenHeightDp - marginDp * 2).coerceAtLeast(MIN_PANEL_HEIGHT_DP)
        return PanelDimensionsDp(
            widthDp = panelWidthDp.coerceIn(MIN_PANEL_WIDTH_DP, maxW),
            heightDp = panelHeightDp.coerceIn(MIN_PANEL_HEIGHT_DP, maxH),
        )
    }

    companion object {
        const val MIN_BUBBLE_DP = 48
        const val MAX_BUBBLE_DP = 72
        const val MIN_OPACITY = 0.35f
        const val MAX_OPACITY = 1.0f
        const val MIN_PANEL_WIDTH_DP = 280
        const val MIN_PANEL_HEIGHT_DP = 240
    }
}

/**
 * Persistência e atualização das preferências de personalização do balão (fatia A3c).
 */
class OverlayPreferencesStore(
    private val prefs: SharedPreferences? = null,
) {
    private var current: OverlayPreferences = loadFromPrefs()

    fun get(): OverlayPreferences = current

    fun update(transform: (OverlayPreferences) -> OverlayPreferences): OverlayPreferences {
        val next = transform(current).normalized()
        current = next
        saveToPrefs(next)
        return next
    }

    fun resetToDefaults(): OverlayPreferences {
        current = OverlayPreferences()
        saveToPrefs(current)
        return current
    }

    private fun loadFromPrefs(): OverlayPreferences {
        val p = prefs ?: return OverlayPreferences()
        val edge = runCatching {
            OverlayAnchorEdge.valueOf(p.getString(KEY_ANCHOR_EDGE, OverlayAnchorEdge.RIGHT.name)!!)
        }.getOrDefault(OverlayAnchorEdge.RIGHT)
        val doubleTap = runCatching {
            OverlayGestureAction.valueOf(
                p.getString(KEY_DOUBLE_TAP, OverlayGestureAction.RESUME_CONVERSATION.name)!!,
            )
        }.getOrDefault(OverlayGestureAction.RESUME_CONVERSATION)

        return OverlayPreferences(
            bubbleSizeDp = p.getInt(KEY_BUBBLE_SIZE_DP, 56),
            opacity = p.getFloat(KEY_OPACITY, 0.92f),
            anchorEdge = edge,
            doubleTapAction = doubleTap,
            dragToCloseEnabled = p.getBoolean(KEY_DRAG_TO_CLOSE, true),
            panelWidthDp = p.getInt(KEY_PANEL_WIDTH_DP, 420),
            panelHeightDp = p.getInt(KEY_PANEL_HEIGHT_DP, 520),
        ).normalized()
    }

    private fun saveToPrefs(value: OverlayPreferences) {
        prefs?.edit()
            ?.putInt(KEY_BUBBLE_SIZE_DP, value.bubbleSizeDp)
            ?.putFloat(KEY_OPACITY, value.opacity)
            ?.putString(KEY_ANCHOR_EDGE, value.anchorEdge.name)
            ?.putString(KEY_DOUBLE_TAP, value.doubleTapAction.name)
            ?.putBoolean(KEY_DRAG_TO_CLOSE, value.dragToCloseEnabled)
            ?.putInt(KEY_PANEL_WIDTH_DP, value.panelWidthDp)
            ?.putInt(KEY_PANEL_HEIGHT_DP, value.panelHeightDp)
            ?.apply()
    }

    companion object {
        private const val KEY_BUBBLE_SIZE_DP = "overlay_bubble_size_dp"
        private const val KEY_OPACITY = "overlay_opacity"
        private const val KEY_ANCHOR_EDGE = "overlay_anchor_edge"
        private const val KEY_DOUBLE_TAP = "overlay_double_tap_action"
        private const val KEY_DRAG_TO_CLOSE = "overlay_drag_to_close"
        private const val KEY_PANEL_WIDTH_DP = "overlay_panel_width_dp"
        private const val KEY_PANEL_HEIGHT_DP = "overlay_panel_height_dp"
    }
}
