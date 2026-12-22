package io.github.playertwo1.promptlens.sources

/** Metadados de um item remoto, na forma comum às origens. */
data class RemoteItem(
    val id: String,
    val name: String,
    val mimeType: String,
    val version: String? = null,
    val headRevisionId: String? = null,
    val modifiedTime: String? = null,
    val md5Checksum: String? = null,
    val size: Long? = null,
    val trashed: Boolean = false,
    val canDownload: Boolean = true,
    /** Onde o item está, quando a origem tem esse conceito. No GitHub, o nome atual do repositório. */
    val container: String? = null,
    /** Identidade do conteúdo já localizado, para [RemoteReader.text] não procurar de novo. */
    val contentId: String? = null,
) {
    /** Identificador estável de revisão para detecção de alterações remotas. */
    val effectiveRevision: String
        get() = listOfNotNull(
            headRevisionId?.takeIf { it.isNotBlank() },
            md5Checksum?.takeIf { it.isNotBlank() },
            version?.takeIf { it.isNotBlank() },
            modifiedTime?.takeIf { it.isNotBlank() },
        ).firstOrNull().orEmpty()
}

/** Conteúdo textual lido da origem, com marcação de truncamento e aviso opcional. */
data class RemoteText(
    val text: String,
    val truncated: Boolean = false,
    val warning: String? = null,
) {
    /** Não expõe o conteúdo do documento em logs ou diagnósticos. */
    override fun toString(): String =
        "RemoteText(truncated=$truncated, warning=$warning, chars=${text.length})"
}

/** Resultado tipado de uma operação na origem remota. */
sealed interface RemoteResult<out T> {
    data class Ok<T>(val value: T) : RemoteResult<T>
    data class Failure(val state: SourceState) : RemoteResult<Nothing>
}

/** Origem remota de um vínculo. Uma implementação por tipo de fonte. */
interface RemoteReader {
    suspend fun item(source: SourceRef): RemoteResult<RemoteItem>

    suspend fun text(source: SourceRef, item: RemoteItem): RemoteResult<RemoteText>
}
