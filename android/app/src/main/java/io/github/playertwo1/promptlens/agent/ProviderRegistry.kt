package io.github.playertwo1.promptlens.agent

import android.content.Context
import io.github.playertwo1.promptlens.agent.claude.ClaudeAdapter
import io.github.playertwo1.promptlens.agent.claude.KeystoreClaudeVault
import io.github.playertwo1.promptlens.agent.codex.CodexAdapter
import io.github.playertwo1.promptlens.agent.codex.KeystoreCodexVault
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

    fun adapters(context: Context): List<AgentAdapter> = simulatedAdapters() + realAdapters(context)

    /** Provedores listados em Contas sem adaptador nesta versão. O motivo vem de docs/qa/android/compatibilidade.md. */
    val unavailable: List<UnavailableProvider> = listOf(
        UnavailableProvider(
            providerId = "antigravity",
            displayName = "Antigravity",
            reason = "Sem OAuth nem SDK para Android nesta versão.",
        ),
    )

    /** Adaptadores reais, em debug e em release. Codex é experimental: login pelo navegador e conta do usuário. */
    private fun realAdapters(context: Context): List<AgentAdapter> = listOf(
        CodexAdapter(KeystoreCodexVault(context.applicationContext.noBackupFilesDir), http = sharedHttpClient),
        ClaudeAdapter(KeystoreClaudeVault(context.applicationContext.noBackupFilesDir), http = sharedHttpClient),
    )
}
