package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.overlay.OverlayNotifications
import org.junit.Assert.assertEquals
import org.junit.Test

class NotificationIdsTest {
    /** Dois serviços com o mesmo número disputam uma só notificação: a de um apaga a do outro. */
    @Test
    fun loginBalloonAndWorkNeverShareANotification() {
        val ids = listOf(
            LoginKeepAliveService.NOTIFICATION_ID,
            LoginKeepAliveService.NOTIFICATION_ID + 1,
            WorkKeepAliveService.NOTIFICATION_ID,
            OverlayNotifications.SERVICE_NOTIFICATION_ID,
            OverlayNotifications.NOTICE_NOTIFICATION_ID,
        )
        assertEquals(ids.size, ids.toSet().size)
    }
}
