package io.github.playertwo1.promptlens.ime

import android.inputmethodservice.InputMethodService
import android.os.Build
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import io.github.playertwo1.promptlens.R
import java.util.concurrent.atomic.AtomicLong

/**
 * Teclado opcional do PromptLens (fatia A2b).
 * Desativado por padrão até o usuário habilitar nas configurações do sistema.
 * Nunca substitui texto automaticamente: exige prévia e confirmação explícita.
 */
class PromptLensImeService : InputMethodService() {

    private val controller = ImeReplacementController()
    private val sessionCounter = AtomicLong(0L)
    private var currentSessionToken: Long = 0L

    override fun onStartInput(attribute: EditorInfo?, restarting: Boolean) {
        super.onStartInput(attribute, restarting)
        currentSessionToken = sessionCounter.incrementAndGet()
        controller.onStartInput(currentSessionToken, attribute?.inputType ?: 0)
    }

    override fun onUpdateSelection(
        oldSelStart: Int,
        oldSelEnd: Int,
        newSelStart: Int,
        newSelEnd: Int,
        candidatesStart: Int,
        candidatesEnd: Int,
    ) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)
        currentSessionToken = sessionCounter.incrementAndGet()
        controller.onSelectionChanged(currentSessionToken)
    }

    override fun onCreateInputView(): View {
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(24, 16, 24, 16)
        }
        val statusText = TextView(this).apply {
            text = if (controller.isFieldBlocked()) {
                getString(R.string.ime_password_blocked)
            } else {
                getString(R.string.ime_ready_hint)
            }
        }
        val switchImeButton = Button(this).apply {
            text = getString(R.string.ime_switch_keyboard)
            setOnClickListener {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    switchToPreviousInputMethod()
                }
            }
        }
        container.addView(statusText)
        container.addView(switchImeButton)
        return container
    }
}
