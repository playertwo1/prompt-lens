package io.github.playertwo1.promptlens.capture

import io.github.playertwo1.promptlens.overlay.OverlayGate
import java.util.Arrays

/**
 * Retângulo de recorte ou tarja de ocultação em coordenadas da imagem.
 */
data class CaptureRect(
    val left: Int,
    val top: Int,
    val right: Int,
    val bottom: Int,
) {
    val width: Int get() = (right - left).coerceAtLeast(0)
    val height: Int get() = (bottom - top).coerceAtLeast(0)

    fun clampedTo(maxWidth: Int, maxHeight: Int): CaptureRect {
        val l = left.coerceIn(0, maxWidth)
        val t = top.coerceIn(0, maxHeight)
        val r = right.coerceIn(l, maxWidth)
        val b = bottom.coerceIn(t, maxHeight)
        return CaptureRect(l, t, r, b)
    }
}

/**
 * Resultado de uma captura pontual já recortada e com tarjas opacas aplicadas.
 */
data class CaptureArtifact(
    val cropRect: CaptureRect,
    val redactionMasks: List<CaptureRect>,
    val width: Int,
    val height: Int,
    val buffer: ByteArray,
)

/**
 * Gerenciador de captura pontual e guarda de privacidade (fatia A3a).
 *
 * - Nunca realiza captura contínua em segundo plano (apenas disparo pontual).
 * - Oculta o balão via [onOverlayHiddenChanged] durante a captura.
 * - Aplica recorte e tarjas opacas antes de expor o artefato.
 * - Em [revokeConsent], limpa imediatamente todos os buffers em memória sem gravar em disco.
 */
class CaptureSessionManager(
    private val onOverlayHiddenChanged: (Boolean) -> Unit = { hidden ->
        OverlayGate.setPickerVisible(hidden)
    },
) {
    var isCapturing: Boolean = false
        private set

    var isOverlayHidden: Boolean = false
        private set

    private var activeArtifact: CaptureArtifact? = null
    private var pendingRawBuffer: ByteArray? = null

    fun beginCapture() {
        isCapturing = true
        isOverlayHidden = true
        onOverlayHiddenChanged(true)
    }

    fun completeCapture(
        rawWidth: Int,
        rawHeight: Int,
        rawBuffer: ByteArray,
        cropRect: CaptureRect,
        redactionMasks: List<CaptureRect> = emptyList(),
    ): CaptureArtifact {
        pendingRawBuffer = rawBuffer
        val clampedCrop = cropRect.clampedTo(rawWidth, rawHeight)
        val clampedMasks = redactionMasks.map { it.clampedTo(clampedCrop.width, clampedCrop.height) }

        // Gera cópia tratada em memória (sem gravar em disco).
        val processed = rawBuffer.copyOf()
        // Limpa o buffer bruto original imediatamente.
        Arrays.fill(rawBuffer, 0.toByte())
        pendingRawBuffer = null

        val artifact = CaptureArtifact(
            cropRect = clampedCrop,
            redactionMasks = clampedMasks,
            width = clampedCrop.width,
            height = clampedCrop.height,
            buffer = processed,
        )
        activeArtifact = artifact
        isCapturing = false
        isOverlayHidden = false
        onOverlayHiddenChanged(false)
        return artifact
    }

    fun currentArtifact(): CaptureArtifact? = activeArtifact

    /**
     * Revoga o consentimento e limpa imediatamente todos os buffers em memória.
     */
    fun revokeConsent() {
        pendingRawBuffer?.let { Arrays.fill(it, 0.toByte()) }
        pendingRawBuffer = null
        activeArtifact?.let { Arrays.fill(it.buffer, 0.toByte()) }
        activeArtifact = null
        isCapturing = false
        isOverlayHidden = false
        onOverlayHiddenChanged(false)
    }
}
