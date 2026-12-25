package io.github.playertwo1.promptlens.agent

import android.content.Context
import io.github.playertwo1.promptlens.agent.anthropic.AnthropicApiAdapter
import io.github.playertwo1.promptlens.agent.anthropic.KeystoreAnthropicKeyVault
import io.github.playertwo1.promptlens.agent.codex.CodexAdapter
import io.github.playertwo1.promptlens.agent.codex.KeystoreCodexVault
import io.github.playertwo1.promptlens.agent.gemini.GeminiApiAdapter
import io.github.playertwo1.promptlens.agent.gemini.KeystoreGeminiKeyVault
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

    fun adapters(context: Context): List<AgentAdapter> =
        simulatedAdapters() + realAdapters(context.applicationContext.noBackupFilesDir)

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
            reason = "Sem OAuth nem SDK para Android nesta versão. Use Gemini (API) com a sua chave.",
        ),
    )

    /**
     * Adaptadores reais, em debug e em release. O Codex entra direto pelo fluxo documentado da OpenAI: ela recusa
     * o pedido montado pelo `oauth-kmp` ("Invalid authorize request"), e o login ficava preso nele até o tempo acabar.
     */
    internal fun realAdapters(noBackupFilesDir: File): List<AgentAdapter> {
        // Credencial da assinatura Claude, de versões anteriores: não serve mais e não deve ficar no aparelho.
        File(noBackupFilesDir, LEGACY_CLAUDE_VAULT).delete()
        return listOf(
            CodexAdapter(vault = KeystoreCodexVault(noBackupFilesDir), http = sharedHttpClient),
            AnthropicApiAdapter(
                vault = KeystoreAnthropicKeyVault(noBackupFilesDir),
                catalogDir = File(noBackupFilesDir, "anthropic_catalog"),
                http = sharedHttpClient,
            ),
            GeminiApiAdapter(
                vault = KeystoreGeminiKeyVault(noBackupFilesDir),
                catalogDir = File(noBackupFilesDir, "gemini_catalog"),
                http = sharedHttpClient,
            ),
        )
    }
}
