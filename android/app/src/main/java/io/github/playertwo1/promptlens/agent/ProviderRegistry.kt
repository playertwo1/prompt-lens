package io.github.playertwo1.promptlens.agent

import android.content.Context
import io.github.playertwo1.promptlens.agent.claude.ClaudeAdapter
import io.github.playertwo1.promptlens.agent.claude.KeystoreClaudeVault
import io.github.playertwo1.promptlens.agent.codex.CodexAdapter
import io.github.playertwo1.promptlens.agent.codex.KeystoreCodexVault
import io.github.playertwo1.promptlens.agent.oauth.AndroidOAuthKmpSessionHost
import io.github.playertwo1.promptlens.agent.oauth.ProviderOAuthFactories
import java.io.File
import okhttp3.OkHttpClient

/**
 * Ponto único de registro de provedores. Para ligar um adaptador real (A6, A7), acrescente-o em
 * [adapters]: a tela de Contas, o SessionStore e o melhorador já o recebem por aqui.
 *
 * O simulado existe só nas variantes debug e de teste (src/debug). No release a lista fica vazia e
 * Melhorar responde "sem provedor", como antes.
 */
object ProviderRegistry {
    const val SIMULATED_PROVIDER_ID = "simulado"

    private val sharedHttpClient: OkHttpClient by lazy { OkHttpClient() }

    fun adapters(
        context: Context,
        oauthHost: AndroidOAuthKmpSessionHost = AndroidOAuthKmpSessionHost.shared(context),
    ): List<AgentAdapter> = simulatedAdapters() + realAdapters(context.applicationContext.noBackupFilesDir, oauthHost)

    /** Provedores listados em Contas sem adaptador nesta versão. O motivo vem de docs/qa/android/compatibilidade.md. */
    val unavailable: List<UnavailableProvider> = listOf(
        UnavailableProvider(
            providerId = "antigravity",
            displayName = "Antigravity",
            reason = "Sem OAuth nem SDK para Android nesta versão.",
        ),
    )

    /** Adaptadores reais, em debug e em release. `oauth-kmp` é primário com fallback automático para loopback. */
    internal fun realAdapters(
        noBackupFilesDir: File,
        oauthHost: AndroidOAuthKmpSessionHost,
    ): List<AgentAdapter> {
        val codexVault = KeystoreCodexVault(noBackupFilesDir)
        val claudeVault = KeystoreClaudeVault(noBackupFilesDir)
        return listOf(
            CodexAdapter(
                vault = codexVault,
                http = sharedHttpClient,
                oauthCoordinator = ProviderOAuthFactories.codexCoordinator(
                    vault = codexVault,
                    platformPKCEFlow = oauthHost,
                    http = sharedHttpClient,
                ),
            ),
            ClaudeAdapter(
                vault = claudeVault,
                http = sharedHttpClient,
                oauthCoordinator = ProviderOAuthFactories.claudeCoordinator(
                    vault = claudeVault,
                    platformPKCEFlow = oauthHost,
                    http = sharedHttpClient,
                ),
            ),
        )
    }
}
