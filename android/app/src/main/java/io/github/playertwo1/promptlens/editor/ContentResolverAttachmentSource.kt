package io.github.playertwo1.promptlens.editor

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import java.io.FileNotFoundException
import java.io.InputStream

/** Implementação Android de [AttachmentSource] sobre o ContentResolver do aplicativo. */
class ContentResolverAttachmentSource(private val resolver: ContentResolver) : AttachmentSource {
    override fun open(uri: String): InputStream =
        resolver.openInputStream(Uri.parse(uri)) ?: throw FileNotFoundException("Sem fluxo para o anexo")

    override fun displayName(uri: String): String? =
        resolver.query(Uri.parse(uri), arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }
}
