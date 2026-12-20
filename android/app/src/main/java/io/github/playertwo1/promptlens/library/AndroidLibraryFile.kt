package io.github.playertwo1.promptlens.library

import android.util.AtomicFile
import java.io.File
import java.io.IOException

/** Arquivo da biblioteca em filesDir, com escrita atômica via [AtomicFile]. */
class AndroidLibraryFile(private val file: File) : LibraryFile {
    private val atomic = AtomicFile(file)

    override fun read(): ByteArray? = if (!file.exists()) null else atomic.readFully()

    override fun write(bytes: ByteArray) {
        val out = atomic.startWrite()
        try {
            out.write(bytes)
            atomic.finishWrite(out)
        } catch (failed: IOException) {
            atomic.failWrite(out)
            throw failed
        }
    }

    override fun quarantine(): Boolean {
        var target = File(file.parentFile, "${file.name}.corrupt")
        var n = 2
        while (target.exists()) {
            target = File(file.parentFile, "${file.name}.corrupt.$n")
            n++
        }
        return file.renameTo(target)
    }

    companion object {
        /** Nome do arquivo em filesDir. */
        const val FILE_NAME = "biblioteca.json"
    }
}
