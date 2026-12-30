package io.github.playertwo1.promptlens.settings

import android.content.Context
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Preferências do aplicativo em SharedPreferences. Nada do rascunho passa por aqui. */
class SettingsStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)
    private val _themeMode = MutableStateFlow(readTheme())
    val themeMode: StateFlow<ThemeMode> = _themeMode.asStateFlow()

    fun setThemeMode(mode: ThemeMode) {
        prefs.edit().putString(KEY_THEME, mode.name).apply()
        _themeMode.value = mode
    }

    private val _tokenEncoding = MutableStateFlow(readTokenEncoding())
    val tokenEncoding: StateFlow<TokenEncoding> = _tokenEncoding.asStateFlow()

    fun setTokenEncoding(encoding: TokenEncoding) {
        prefs.edit().putString(KEY_TOKEN_ENCODING, encoding.wireName).apply()
        _tokenEncoding.value = encoding
    }

    private val _optimizationTarget = MutableStateFlow(readOptimizationTarget())
    val optimizationTarget: StateFlow<OptimizationTarget> = _optimizationTarget.asStateFlow()

    fun setOptimizationTarget(target: OptimizationTarget) {
        prefs.edit().putString(KEY_OPTIMIZATION_TARGET, target.id).apply()
        _optimizationTarget.value = target
    }

    private val _historyRetentionDays = MutableStateFlow(prefs.getInt(KEY_RETENTION, 0))

    /** Prazo das conversas paradas, em dias. 0 = guardar até apagar. Favoritas nunca vencem. */
    val historyRetentionDays: StateFlow<Int> = _historyRetentionDays.asStateFlow()

    fun setHistoryRetentionDays(days: Int) {
        prefs.edit().putInt(KEY_RETENTION, days).apply()
        _historyRetentionDays.value = days
    }

    private val _reduceMotion = MutableStateFlow(prefs.getBoolean(KEY_REDUCE_MOTION, false))

    /** Troca as animações por mudanças diretas, mesmo que o aparelho não peça. */
    val reduceMotion: StateFlow<Boolean> = _reduceMotion.asStateFlow()

    fun setReduceMotion(reduce: Boolean) {
        prefs.edit().putBoolean(KEY_REDUCE_MOTION, reduce).apply()
        _reduceMotion.value = reduce
    }

    /** Verdadeiro depois do primeiro texto escrito: o Início deixa de mostrar as boas-vindas. */
    val welcomed: Boolean get() = prefs.getBoolean(KEY_WELCOMED, false)

    fun markWelcomed() = prefs.edit().putBoolean(KEY_WELCOMED, true).apply()

    private fun readTheme(): ThemeMode {
        val stored = prefs.getString(KEY_THEME, null) ?: return ThemeMode.System
        return ThemeMode.entries.firstOrNull { it.name == stored } ?: ThemeMode.System
    }

    private fun readTokenEncoding(): TokenEncoding = TokenEncoding.fromWireName(prefs.getString(KEY_TOKEN_ENCODING, null))

    private fun readOptimizationTarget(): OptimizationTarget = OptimizationTarget.fromWireName(prefs.getString(KEY_OPTIMIZATION_TARGET, null))

    private companion object {
        const val FILE = "promptlens_settings"
        const val KEY_THEME = "theme_mode"
        const val KEY_TOKEN_ENCODING = "bpe_encoding"
        const val KEY_OPTIMIZATION_TARGET = "optimization_target"
        const val KEY_RETENTION = "history_retention_days"
        const val KEY_REDUCE_MOTION = "reduce_motion"
        const val KEY_WELCOMED = "welcomed"
    }
}
