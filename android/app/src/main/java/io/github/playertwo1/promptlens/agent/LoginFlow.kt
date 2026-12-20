package io.github.playertwo1.promptlens.agent

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri

/** Login por navegador do sistema: regras de URL e a ligação com o Android. */
object LoginFlow {
    /** Só https. Qualquer outro esquema é recusado e o login não começa. */
    fun isAllowedLoginUrl(url: String): Boolean = url.trim().startsWith("https://", ignoreCase = true)

    /** Abre a URL no navegador com ACTION_VIEW. Falso se for recusada ou se não houver navegador. */
    fun openBrowser(context: Context, url: String): Boolean {
        if (!isAllowedLoginUrl(url)) return false
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
            .addCategory(Intent.CATEGORY_BROWSABLE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(intent)
            true
        } catch (missing: ActivityNotFoundException) {
            false
        }
    }

    /** Ambiente Android do login: navegador, serviço de manutenção e notificação de conclusão. */
    fun androidEnvironment(context: Context): LoginEnvironment = object : LoginEnvironment {
        private val app = context.applicationContext

        override fun openBrowser(url: String): Boolean = LoginFlow.openBrowser(app, url)

        override fun keepAliveStart(onTimeout: () -> Unit) = LoginKeepAliveService.start(app, onTimeout)

        override fun keepAliveStop() = LoginKeepAliveService.stop(app)

        override fun notifyFinished(success: Boolean) = LoginKeepAliveService.notifyFinished(app, success)
    }
}
