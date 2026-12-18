package io.github.playertwo1.promptlens.context

import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.core.redactSecretsDetailed

enum class MediaSendMode {
    TEXT_ONLY,
    IMAGE_ONLY,
    TEXT_AND_IMAGE,
}

data class MediaImageInput(
    val id: String,
    val width: Int,
    val height: Int,
    val byteSize: Int,
    val mimeType: String = "image/png",
    val rawBytes: ByteArray = ByteArray(0),
)

data class OcrResult(
    val rawText: String,
    val uncertainSpans: List<IntRange> = emptyList(),
)

interface OcrEngine {
    fun extractText(image: MediaImageInput): OcrResult
}

/**
 * Implementação local offline padrão (sem envio de rede).
 */
class LocalFallbackOcrEngine : OcrEngine {
    override fun extractText(image: MediaImageInput): OcrResult {
        return OcrResult(rawText = "")
    }
}

data class MediaContextLimits(
    val maxImages: Int = 4,
    val maxBytesPerImage: Int = 5 * 1024 * 1024,
    val maxDimensionPx: Int = 4096,
)

data class PreparedMediaItem(
    val id: String,
    val sanitizedText: String,
    val hadRedactedSecrets: Boolean,
    val includePixels: Boolean,
)

sealed interface MediaPipelineResult {
    data class PreviewReady(
        val items: List<PreparedMediaItem>,
        val requiresExplicitConfirmation: Boolean = true,
    ) : MediaPipelineResult

    data class Blocked(val reason: String) : MediaPipelineResult
}

/**
 * Pipeline de contexto visual e OCR local (fatia A3b).
 *
 * - Respeita limites de quantidade, bytes e resolução.
 * - Exige [Capability.AttachImage] quando o modo inclui pixels.
 * - Sanitiza segredos no texto extraído antes de montar a prévia obrigatória.
 */
class MediaContextPipeline(
    private val ocrEngine: OcrEngine = LocalFallbackOcrEngine(),
    private val limits: MediaContextLimits = MediaContextLimits(),
) {
    fun preparePreview(
        images: List<MediaImageInput>,
        accountCapabilities: Set<Capability>,
        sendMode: MediaSendMode,
    ): MediaPipelineResult {
        if (images.isEmpty()) {
            return MediaPipelineResult.Blocked("no_images")
        }
        val includesPixels = sendMode == MediaSendMode.IMAGE_ONLY || sendMode == MediaSendMode.TEXT_AND_IMAGE
        if (includesPixels && Capability.AttachImage !in accountCapabilities) {
            return MediaPipelineResult.Blocked("missing_attach_image_capability")
        }
        if (sendMode == MediaSendMode.TEXT_ONLY && Capability.AttachText !in accountCapabilities) {
            return MediaPipelineResult.Blocked("missing_attach_text_capability")
        }
        if (images.size > limits.maxImages) {
            return MediaPipelineResult.Blocked("image_count_limit_exceeded")
        }
        for (image in images) {
            if (image.byteSize > limits.maxBytesPerImage) {
                return MediaPipelineResult.Blocked("image_size_limit_exceeded")
            }
            if (image.width > limits.maxDimensionPx || image.height > limits.maxDimensionPx) {
                return MediaPipelineResult.Blocked("image_resolution_limit_exceeded")
            }
        }

        val prepared = images.map { image ->
            val ocr = ocrEngine.extractText(image)
            val redacted = redactSecretsDetailed(ocr.rawText)
            PreparedMediaItem(
                id = image.id,
                sanitizedText = redacted.text,
                hadRedactedSecrets = redacted.entries.isNotEmpty(),
                includePixels = includesPixels,
            )
        }
        return MediaPipelineResult.PreviewReady(
            items = prepared,
            requiresExplicitConfirmation = true,
        )
    }
}
