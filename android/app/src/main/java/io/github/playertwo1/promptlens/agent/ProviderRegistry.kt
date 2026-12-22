package io.github.playertwo1.promptlens.agent

import android.content.Context
import io.github.playertwo1.promptlens.agent.anthropic.AnthropicApiAdapter
import io.github.playertwo1.promptlens.agent.anthropic.KeystoreAnthropicKeyVault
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

    /** Provedor das conversas criadas com a assinatura Claude. Elas continuam legíveis e podem trocar de conta. */
    const val LEGACY_CLAUDE_ID = "claude"
    private const val LEGACY_CLAUDE_VAULT = "claude_vault.bin"

    private val sharedHttpClient: OkHttpClient by lazy { OkHttpClient() }

    fun adapters(
        context: Context,
        oauthHost: AndroidOAuthKmpSessionHost = AndroidOAuthKmpSessionHost.shared(context),
    ): List<AgentAdapter> = simulatedAdapters() + realAdapters(context.applicationContext.noBackupFilesDir, oauthHost)

    /** Provedores listados em Contas sem adaptador nesta versão. O motivo vem de docs/qa/android/compatibilidade.md. */
    val unavailable: List<UnavailableProvider> = listOf(
        UnavailableProvider(
            providerId = LEGACY_CLAUDE_ID,
            displayName = "Claude (assinatura)",
            reason = "A Anthropic não autoriza a assinatura em outros aplicativos. Use a API com a sua chave.",
        ),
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
        // Credencial da assinatura Claude, de versões anteriores: não serve mais e não deve ficar no aparelho.
        File(noBackupFilesDir, LEGACY_CLAUDE_VAULT).delete()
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
            AnthropicApiAdapter(
                vault = KeystoreAnthropicKeyVault(noBackupFilesDir),
                catalogDir = File(noBackupFilesDir, "anthropic_catalog"),
                http = sharedHttpClient,
            ),
        )
    }
}
