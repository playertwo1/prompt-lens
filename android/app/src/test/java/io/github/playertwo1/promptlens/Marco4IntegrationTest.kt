package io.github.playertwo1.promptlens

import android.content.Intent
import android.text.InputType
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.capture.CaptureRect
import io.github.playertwo1.promptlens.capture.CaptureSessionManager
import io.github.playertwo1.promptlens.context.MediaContextLimits
import io.github.playertwo1.promptlens.context.MediaContextPipeline
import io.github.playertwo1.promptlens.context.MediaImageInput
import io.github.playertwo1.promptlens.context.MediaPipelineResult
import io.github.playertwo1.promptlens.context.MediaSendMode
import io.github.playertwo1.promptlens.context.OcrEngine
import io.github.playertwo1.promptlens.context.OcrResult
import io.github.playertwo1.promptlens.ime.ImeReplacementController
import io.github.playertwo1.promptlens.integration.ProcessTextCoordinator
import io.github.playertwo1.promptlens.integration.ProcessTextOutcome
import io.github.playertwo1.promptlens.overlay.OverlayAnchorEdge
import io.github.playertwo1.promptlens.overlay.OverlayGestureAction
import io.github.playertwo1.promptlens.overlay.OverlayPreferences
import io.github.playertwo1.promptlens.overlay.OverlayPreferencesStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class Marco4IntegrationTest {

    // --- A2a: ACTION_PROCESS_TEXT ---

    @Test
    fun a2a_processText_editableAllowsReplaceOnlyAfterConfirmation() {
        val req = ProcessTextCoordinator.parseIntent(
            action = Intent.ACTION_PROCESS_TEXT,
            mimeType = "text/plain",
            text = "revisar",
            readOnlyExtra = false,
        )
        assertNotNull(req)
        assertFalse(req!!.readOnly)

        val unconfirmed = ProcessTextCoordinator.confirmReplace(req, "revisar melhorado", confirmedByUser = false)
        assertEquals(ProcessTextOutcome.Cancelled, unconfirmed)

        val confirmed = ProcessTextCoordinator.confirmReplace(req, "revisar melhorado", confirmedByUser = true)
        assertEquals(ProcessTextOutcome.Replace("revisar melhorado"), confirmed)
    }

    @Test
    fun a2a_processText_readOnlyAndMissingExtraBlockReplace() {
        val explicitReadOnly = ProcessTextCoordinator.parseIntent(
            action = Intent.ACTION_PROCESS_TEXT,
            mimeType = "text/plain",
            text = "somente leitura",
            readOnlyExtra = true,
        )
        assertNotNull(explicitReadOnly)
        assertTrue(explicitReadOnly!!.readOnly)
        assertEquals(
            ProcessTextOutcome.Cancelled,
            ProcessTextCoordinator.confirmReplace(explicitReadOnly, "novo", confirmedByUser = true),
        )

        val missingExtra = ProcessTextCoordinator.parseIntent(
            action = Intent.ACTION_PROCESS_TEXT,
            mimeType = "text/plain",
            text = "sem extra",
            readOnlyExtra = null,
        )
        assertNotNull(missingExtra)
        assertTrue(missingExtra!!.readOnly)
    }

    // --- A2b: PromptLensImeService / ImeReplacementController ---

    @Test
    fun a2b_ime_blocksPasswordFields() {
        val controller = ImeReplacementController()
        controller.onStartInput(1L, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        assertTrue(controller.isFieldBlocked())
        assertFalse(controller.preparePreview(1L, "segredo", "melhorado"))

        controller.onStartInput(2L, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)
        assertTrue(controller.isFieldBlocked())
        assertFalse(controller.preparePreview(2L, "segredo", "melhorado"))
    }

    @Test
    fun a2b_ime_commitsOnlyAfterConfirmationAndUndoRestoresOriginal() {
        val controller = ImeReplacementController()
        controller.onStartInput(10L, InputType.TYPE_CLASS_TEXT)
        assertFalse(controller.isFieldBlocked())
        assertTrue(controller.preparePreview(10L, "texto original", "texto melhorado"))

        var committedText: String? = null
        val rejected = controller.confirmReplacement(10L, confirmedByUser = false) {
            committedText = it
            true
        }
        assertTrue(rejected is ImeReplacementController.CommitResult.Rejected)
        assertNull(committedText)

        val committed = controller.confirmReplacement(10L, confirmedByUser = true) {
            committedText = it
            true
        }
        assertEquals(ImeReplacementController.CommitResult.Committed("texto melhorado"), committed)
        assertEquals("texto melhorado", committedText)

        val undone = controller.undoReplacement(10L) {
            committedText = it
            true
        }
        assertEquals(ImeReplacementController.CommitResult.Committed("texto original"), undone)
        assertEquals("texto original", committedText)
    }

    // --- A3a: CaptureSessionManager ---

    @Test
    fun a3a_capture_hidesOverlayAppliesCropAndMasksAndClearsOnRevoke() {
        var overlayHidden = false
        val manager = CaptureSessionManager { hidden -> overlayHidden = hidden }

        manager.beginCapture()
        assertTrue(manager.isCapturing)
        assertTrue(overlayHidden)

        val raw = byteArrayOf(1, 2, 3, 4)
        val artifact = manager.completeCapture(
            rawWidth = 1080,
            rawHeight = 1920,
            rawBuffer = raw,
            cropRect = CaptureRect(10, 20, 510, 520),
            redactionMasks = listOf(CaptureRect(0, 0, 100, 40)),
        )
        assertFalse(manager.isCapturing)
        assertFalse(overlayHidden)
        assertEquals(500, artifact.width)
        assertEquals(500, artifact.height)
        assertEquals(1, artifact.redactionMasks.size)
        assertTrue(raw.all { it == 0.toByte() })

        manager.revokeConsent()
        assertNull(manager.currentArtifact())
        assertTrue(artifact.buffer.all { it == 0.toByte() })
    }

    // --- A3b: MediaContextPipeline ---

    @Test
    fun a3b_mediaPipeline_ocrMasksSecretsEnforcesLimitsAndAttachImageCapability() {
        val fakeOcr = object : OcrEngine {
            override fun extractText(image: MediaImageInput): OcrResult =
                OcrResult("Token: sk-1234567890abcdef1234567890abcdef")
        }
        val pipeline = MediaContextPipeline(
            ocrEngine = fakeOcr,
            limits = MediaContextLimits(maxImages = 2, maxBytesPerImage = 1024, maxDimensionPx = 2000),
        )
        val img = MediaImageInput(id = "img1", width = 800, height = 600, byteSize = 512)

        val blockedNoCap = pipeline.preparePreview(
            images = listOf(img),
            accountCapabilities = setOf(Capability.AttachText),
            sendMode = MediaSendMode.IMAGE_ONLY,
        )
        assertEquals(MediaPipelineResult.Blocked("missing_attach_image_capability"), blockedNoCap)

        val blockedTooMany = pipeline.preparePreview(
            images = listOf(img, img.copy(id = "img2"), img.copy(id = "img3")),
            accountCapabilities = setOf(Capability.AttachImage),
            sendMode = MediaSendMode.TEXT_AND_IMAGE,
        )
        assertEquals(MediaPipelineResult.Blocked("image_count_limit_exceeded"), blockedTooMany)

        val ready = pipeline.preparePreview(
            images = listOf(img),
            accountCapabilities = setOf(Capability.AttachImage, Capability.AttachText),
            sendMode = MediaSendMode.TEXT_AND_IMAGE,
        )
        assertTrue(ready is MediaPipelineResult.PreviewReady)
        val preview = ready as MediaPipelineResult.PreviewReady
        assertTrue(preview.requiresExplicitConfirmation)
        assertTrue(preview.items.single().hadRedactedSecrets)
        assertFalse(preview.items.single().sanitizedText.contains("sk-1234567890abcdef"))
    }

    // --- A3c: OverlayPreferences ---

    @Test
    fun a3c_overlayPreferences_clampsPanelOnRotationAndPersistsDefaults() {
        val store = OverlayPreferencesStore()
        val updated = store.update {
            it.copy(
                bubbleSizeDp = 64,
                opacity = 0.5f,
                anchorEdge = OverlayAnchorEdge.LEFT,
                doubleTapAction = OverlayGestureAction.QUICK_MENU,
                dragToCloseEnabled = false,
                panelWidthDp = 420,
                panelHeightDp = 520,
            )
        }
        assertEquals(64, updated.bubbleSizeDp)
        assertEquals(0.5f, updated.opacity, 0.001f)
        assertEquals(OverlayAnchorEdge.LEFT, updated.anchorEdge)
        assertEquals(OverlayGestureAction.QUICK_MENU, updated.doubleTapAction)
        assertFalse(updated.dragToCloseEnabled)

        val landscapeClamp = updated.clampPanelForScreen(screenWidthDp = 800, screenHeightDp = 360)
        assertEquals(420, landscapeClamp.widthDp)
        assertEquals(328, landscapeClamp.heightDp)

        val reset = store.resetToDefaults()
        assertEquals(OverlayPreferences(), reset)
    }
}
