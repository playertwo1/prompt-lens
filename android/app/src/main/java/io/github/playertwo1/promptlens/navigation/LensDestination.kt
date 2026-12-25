package io.github.playertwo1.promptlens.navigation

import android.net.Uri
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import io.github.playertwo1.promptlens.R

/**
 * As cinco áreas do app. [id] é estável e usado como rota e em deep links internos
 * (Intent extra [EXTRA_ROUTE]). [graphRoute] é o grafo empilhado de cada área, com pilha própria.
 */
enum class LensDestination(
    val id: String,
    val graphRoute: String,
    @param:StringRes val labelRes: Int,
    @param:DrawableRes val iconRes: Int,
) {
    Inicio("inicio", "grafo/inicio", R.string.area_inicio, R.drawable.ic_nav_home),
    Agentes("agentes", "grafo/agentes", R.string.area_agentes, R.drawable.ic_nav_chat),
    Projetos("projetos", "grafo/projetos", R.string.area_projetos, R.drawable.ic_nav_folder),
    Biblioteca("biblioteca", "grafo/biblioteca", R.string.area_biblioteca, R.drawable.ic_nav_book),
    Configuracoes("configuracoes", "grafo/configuracoes", R.string.area_configuracoes, R.drawable.ic_nav_settings);

    companion object {
        const val EXTRA_ROUTE = "io.github.playertwo1.promptlens.extra.ROUTE"

        fun fromId(id: String?): LensDestination? = entries.firstOrNull { it.id == id }
    }
}

/** Rotas internas empilhadas dentro de uma área. */
object LensRoutes {
    const val RESULT = "inicio/resultado"
    const val CONTEXT = "inicio/contexto"
    const val MODES = "inicio/modos"
    const val APPEARANCE = "configuracoes/aparencia"

    /** Prompts rápidos: slots 1..8 e demais prompts salvos (tela 21). */
    const val BIBLIOTECA_PROMPTS = "biblioteca/prompts"

    /** Editor de um prompt. `id` é [NEW_PROMPT_ID] para criar; `slot` 0 significa sem slot. */
    const val BIBLIOTECA_PROMPT = "biblioteca/prompt/{id}/{slot}"
    /** Catálogo de skills e uma skill (A03). */
    const val BIBLIOTECA_SKILLS = "biblioteca/skills"
    const val BIBLIOTECA_SKILL = "biblioteca/skill/{id}"

    fun skillRoute(id: String): String = "biblioteca/skill/$id"

    const val BIBLIOTECA_REGRAS = "biblioteca/regras"
    const val NEW_PROMPT_ID = "novo"

    fun promptRoute(id: String, slot: Int?): String = "biblioteca/prompt/$id/${slot ?: 0}"

    /** Conversa de um agente (tela 06). O id da sessão é um argumento da rota. */
    const val CONVERSA = "agentes/conversa/{id}"
    const val CONVERSA_PREFIX = "agentes/conversa/"

    /** Contas e modelos (tela 26), dentro de Configurações. */
    const val CONTAS = "configuracoes/contas"

    /** Catálogo de modelos de uma conta (A13). */
    const val CONTAS_CATALOG = "configuracoes/contas/catalogo/{provider}/{account}"

    fun catalogRoute(providerId: String, accountId: String): String =
        "configuracoes/contas/catalogo/${Uri.encode(providerId)}/${Uri.encode(accountId)}"

    /** Fontes de um projeto (A08) e prévia de uma fonte (A10). O id do projeto pode ser uma URI: vai codificado. */
    const val PROJETO_FONTES = "projetos/fontes/{project}"
    const val PROJETO_FONTE = "projetos/fontes/{project}/{source}"

    fun projectSourcesRoute(projectId: String): String = "projetos/fontes/${Uri.encode(projectId)}"

    fun projectSourceRoute(projectId: String, sourceId: String): String =
        "${projectSourcesRoute(projectId)}/${Uri.encode(sourceId)}"
    /** Integração GitHub (conta separada), dentro de Configurações. */
    const val GITHUB = "configuracoes/github"

    fun conversaRoute(sessionId: String): String = CONVERSA_PREFIX + sessionId

    /** Enxame: escolha do modo (A14), plano, execução (A15 a A18) e uma versão de entrega. */
    const val ENXAME_MODO = "agentes/enxame/modo"
    const val ENXAME_PLANO = "agentes/enxame/plano"
    const val ENXAME = "agentes/enxame/{id}"
    const val ENXAME_ARTEFATO = "agentes/enxame/{id}/{artefato}/{versao}"

    fun swarmRunRoute(runId: String): String = "agentes/enxame/${Uri.encode(runId)}"

    fun swarmArtifactRoute(runId: String, artifactId: String, version: Int): String =
        "${swarmRunRoute(runId)}/${Uri.encode(artifactId)}/$version"
}
