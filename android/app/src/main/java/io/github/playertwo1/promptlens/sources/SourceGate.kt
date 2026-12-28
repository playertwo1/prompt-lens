package io.github.playertwo1.promptlens.sources

/** O que a origem respondeu sobre os trechos de fontes prestes a sair do aparelho. */
enum class SourceCheck {
    Ok,

    /** A permissão acabou, o item sumiu ou foi desvinculado: o trecho não pode ser enviado. */
    Blocked,

    /** Não deu para confirmar agora. Nada é enviado; a pessoa pode tentar de novo ou escolher a cópia. */
    Unconfirmed,
}

/** Conferido antes de todo envio que leva trechos de fontes, no editor e nas conversas. */
fun interface SourceGate {
    suspend fun check(attachmentIds: List<String>): SourceCheck

    companion object {
        val Open = SourceGate { SourceCheck.Ok }
    }
}

/**
 * Identificador de um anexo que nasceu de uma fonte: guarda o vínculo e se a pessoa aceitou usar uma cópia
 * antiga sem rede. Anexos comuns não casam com o formato.
 */
data class SourceAttachmentId(val sourceId: String, val staleAccepted: Boolean, val nonce: String) {
    fun encode(): String = "$PREFIX${if (staleAccepted) "copia" else "atual"}:$sourceId:$nonce"

    companion object {
        const val PREFIX = "fonte:"

        fun isSourceAttachment(id: String): Boolean = id.startsWith(PREFIX)

        fun parse(id: String): SourceAttachmentId? {
            if (!id.startsWith(PREFIX)) return null
            val parts = id.removePrefix(PREFIX).split(':')
            if (parts.size != 3) return null
            val staleAccepted = when (parts[0]) {
                "copia" -> true
                "atual" -> false
                else -> return null
            }
            if (parts[1].isEmpty() || parts[2].isEmpty()) return null
            return SourceAttachmentId(parts[1], staleAccepted, parts[2])
        }
    }
}
