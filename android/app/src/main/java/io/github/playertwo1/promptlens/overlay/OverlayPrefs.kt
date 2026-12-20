package io.github.playertwo1.promptlens.overlay

import android.content.Context
import androidx.core.content.edit

/** Posição da lente e se a permissão já foi pedida. Só preferências; nada do rascunho. */
class OverlayPrefs(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    fun readAnchor(): LensAnchor {
        val side = when (prefs.getString(KEY_SIDE, null)) {
            LensSide.Left.name -> LensSide.Left
            LensSide.Right.name -> LensSide.Right
            else -> LensAnchor.Default.side
        }
        val fraction = prefs.getFloat(KEY_FRACTION, LensAnchor.Default.fraction).coerceIn(0f, 1f)
        return LensAnchor(side, fraction)
    }

    fun saveAnchor(anchor: LensAnchor) {
        prefs.edit {
            putString(KEY_SIDE, anchor.side.name)
            putFloat(KEY_FRACTION, anchor.fraction.coerceIn(0f, 1f))
        }
    }

    /** Verdadeiro depois que o usuário pediu a permissão pela primeira vez (para mostrar o estado negado). */
    var overlayAsked: Boolean
        get() = prefs.getBoolean(KEY_ASKED, false)
        set(value) {
            prefs.edit { putBoolean(KEY_ASKED, value) }
        }

    private companion object {
        const val FILE = "promptlens_overlay"
        const val KEY_SIDE = "lens_side"
        const val KEY_FRACTION = "lens_fraction"
        const val KEY_ASKED = "overlay_asked"
    }
}
