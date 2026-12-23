package io.github.playertwo1.promptlens.ui.navigation

import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PendingRouteTest {

    @Test
    fun modesRouteResolvesToInicioWithModesDetail() {
        assertEquals(
            PendingRouteTarget(LensDestination.Inicio, LensRoutes.MODES),
            resolvePendingRoute(LensRoutes.MODES),
        )
    }

    @Test
    fun contasRouteResolvesToConfiguracoesWithContasDetail() {
        assertEquals(
            PendingRouteTarget(LensDestination.Configuracoes, LensRoutes.CONTAS),
            resolvePendingRoute(LensRoutes.CONTAS),
        )
    }

    @Test
    fun resultAndConversationRoutesResolveToExpectedAreas() {
        assertEquals(
            PendingRouteTarget(LensDestination.Inicio, LensRoutes.RESULT),
            resolvePendingRoute(LensRoutes.RESULT),
        )
        val conversationRoute = LensRoutes.conversaRoute("sess-42")
        assertEquals(
            PendingRouteTarget(LensDestination.Agentes, conversationRoute),
            resolvePendingRoute(conversationRoute),
        )
    }

    @Test
    fun topLevelAreaAndUnknownRoutesResolveSafely() {
        assertEquals(
            PendingRouteTarget(LensDestination.Projetos, null),
            resolvePendingRoute(LensDestination.Projetos.id),
        )
        assertNull(resolvePendingRoute("rota/inexistente"))
    }
}
