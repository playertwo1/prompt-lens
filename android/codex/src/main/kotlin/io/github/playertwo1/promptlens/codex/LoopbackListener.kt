package io.github.playertwo1.promptlens.codex

import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URLDecoder
import java.util.Collections
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withTimeoutOrNull

internal const val CALLBACK_PATH = "/auth/callback"

private const val MAX_REQUEST_LINE_BYTES = 2048
private const val MAX_HEADER_BYTES = 8192
private const val MAX_HEADER_LINES = 64
private const val CONNECTION_TIMEOUT_MS = 3_000

/** Resultado aceito pelo listener. Só existe para um state válido e de uso único. */
internal sealed interface CallbackResult {
    data class Authorized(val code: String, val issuedClientId: String?, val scope: String?) : CallbackResult
    data object Denied : CallbackResult
    data object Failed : CallbackResult
}

/**
 * Servidor de callback somente em 127.0.0.1. Aceita apenas GET /auth/callback.
 * Requisições erradas recebem 4xx e a espera continua. Fecha ao final, inclusive em cancelamento.
 */
internal class LoopbackListener(private val expectedState: String) : AutoCloseable {
    private val server = ServerSocket()
    private val openSockets = Collections.synchronizedSet(mutableSetOf<Socket>())
    private val consumed = AtomicBoolean(false)
    private val result = CompletableDeferred<CallbackResult>()

    val port: Int

    init {
        server.bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), 0), 8)
        port = server.localPort
    }

    val redirectUri: String get() = "http://127.0.0.1:$port$CALLBACK_PATH"

    /** Espera o callback. Retorna null se [timeoutMs] expirar. */
    suspend fun await(timeoutMs: Long): CallbackResult? = coroutineScope {
        val acceptJob = launch(Dispatchers.IO) {
            while (isActive) {
                val socket = try {
                    server.accept()
                } catch (e: IOException) {
                    break
                }
                openSockets.add(socket)
                launch(Dispatchers.IO) { handle(socket) }
            }
        }
        try {
            withTimeoutOrNull(timeoutMs) { result.await() }
        } finally {
            acceptJob.cancel()
            close()
        }
    }

    override fun close() {
        runCatching { server.close() }
        synchronized(openSockets) { openSockets.toList() }.forEach { runCatching { it.close() } }
    }

    private fun handle(socket: Socket) {
        socket.use { s ->
            try {
                s.soTimeout = CONNECTION_TIMEOUT_MS
                val input = BufferedInputStream(s.getInputStream())
                val output = s.getOutputStream()
                handleRequest(input, output)
            } catch (e: IOException) {
                // Conexão muda, lenta ou inválida: descarta sem encerrar a espera.
            } finally {
                openSockets.remove(s)
            }
        }
    }

    private fun handleRequest(input: InputStream, output: OutputStream) {
        val requestLine = readLine(input, MAX_REQUEST_LINE_BYTES) ?: return
        val parts = requestLine.split(' ')
        if (parts.size != 3 || parts[0] != "GET") {
            writeStatus(output, "405 Method Not Allowed", null)
            return
        }
        var acceptsPortuguese = false
        var headerBytes = 0
        var headerLines = 0
        while (true) {
            val header = readLine(input, MAX_HEADER_BYTES - headerBytes) ?: return
            if (header.isEmpty()) break
            headerBytes += header.length
            headerLines++
            if (headerLines > MAX_HEADER_LINES) {
                writeStatus(output, "431 Request Header Fields Too Large", null)
                return
            }
            if (header.regionMatches(0, "Accept-Language:", 0, 16, ignoreCase = true)) {
                acceptsPortuguese = header.substring(16).trim().lowercase().startsWith("pt")
            }
        }
        val target = parts[1]
        val path = target.substringBefore('?')
        if (path != CALLBACK_PATH) {
            writeStatus(output, "404 Not Found", null)
            return
        }
        val query = parseQuery(target.substringAfter('?', ""))
        if (query == null) {
            writeStatus(output, "400 Bad Request", null)
            return
        }
        val state = query["state"]
        if (state == null || !Crypto.equalsConstantTime(state, expectedState)) {
            writeStatus(output, "400 Bad Request", null)
            return
        }
        val error = query["error"]
        if (error != null) {
            if (error == "access_denied" && consumed.compareAndSet(false, true)) {
                writePage(output, pageDenied(acceptsPortuguese))
                result.complete(CallbackResult.Denied)
            } else if (consumed.compareAndSet(false, true)) {
                writePage(output, pageError(acceptsPortuguese))
                result.complete(CallbackResult.Failed)
            } else {
                writeStatus(output, "409 Conflict", null)
            }
            return
        }
        val code = query["code"]
        if (code.isNullOrEmpty()) {
            writeStatus(output, "400 Bad Request", null)
            return
        }
        if (!consumed.compareAndSet(false, true)) {
            writeStatus(output, "409 Conflict", null)
            return
        }
        writePage(output, pageSuccess(acceptsPortuguese))
        result.complete(CallbackResult.Authorized(code, query["client_id"], query["scope"]))
    }

    /** Lê uma linha terminada em LF (CR opcional). Retorna null em EOF; lança IOException acima do limite. */
    private fun readLine(input: InputStream, maxBytes: Int): String? {
        val buffer = ByteArrayOutputStream()
        while (true) {
            val b = input.read()
            if (b < 0) return if (buffer.size() == 0) null else throw IOException("linha incompleta")
            if (b == '\n'.code) break
            if (buffer.size() >= maxBytes) throw IOException("linha acima do limite")
            buffer.write(b)
        }
        val bytes = buffer.toByteArray()
        val end = if (bytes.isNotEmpty() && bytes.last() == '\r'.code.toByte()) bytes.size - 1 else bytes.size
        return String(bytes, 0, end, Charsets.ISO_8859_1)
    }

    /** Lê a query; retorna null se houver nome repetido ou codificação inválida. */
    private fun parseQuery(raw: String): Map<String, String>? {
        if (raw.isEmpty()) return emptyMap()
        val map = mutableMapOf<String, String>()
        for (pair in raw.split('&')) {
            if (pair.isEmpty()) continue
            val name = pair.substringBefore('=')
            val value = pair.substringAfter('=', "")
            val decodedName = try {
                URLDecoder.decode(name, "UTF-8")
            } catch (e: IllegalArgumentException) {
                return null
            }
            val decodedValue = try {
                URLDecoder.decode(value, "UTF-8")
            } catch (e: IllegalArgumentException) {
                return null
            }
            if (map.containsKey(decodedName)) return null
            map[decodedName] = decodedValue
        }
        return map
    }

    private fun writeStatus(output: OutputStream, status: String, body: String?) {
        writeResponse(output, status, body?.toByteArray(Charsets.UTF_8) ?: ByteArray(0))
    }

    private fun writePage(output: OutputStream, html: String) {
        writeResponse(output, "200 OK", html.toByteArray(Charsets.UTF_8))
    }

    private fun writeResponse(output: OutputStream, status: String, body: ByteArray) {
        val head = "HTTP/1.1 $status\r\n" +
            "Content-Type: text/html; charset=utf-8\r\n" +
            "Content-Length: ${body.size}\r\n" +
            "Cache-Control: no-store\r\n" +
            "Referrer-Policy: no-referrer\r\n" +
            "Connection: close\r\n\r\n"
        output.write(head.toByteArray(Charsets.US_ASCII))
        output.write(body)
        output.flush()
    }

    // A troca do código ainda não ocorreu quando esta página aparece: não dizer que a conta está conectada.
    private fun pageSuccess(pt: Boolean): String = page(
        pt,
        "Autorização recebida",
        "Autorização recebida. Pode voltar ao PromptLens para concluir a conexão.",
        "Authorization received",
        "Authorization received. You can return to PromptLens to finish connecting.",
    )

    private fun pageDenied(pt: Boolean): String = page(
        pt,
        "Login cancelado",
        "Login cancelado. Pode fechar esta janela.",
        "Sign-in cancelled",
        "Sign-in was cancelled. You can close this window.",
    )

    private fun pageError(pt: Boolean): String = page(
        pt,
        "Não foi possível concluir",
        "Não foi possível concluir o login. Tente novamente no PromptLens.",
        "Sign-in could not be completed",
        "Sign-in could not be completed. Try again in PromptLens.",
    )

    private fun page(pt: Boolean, titlePt: String, bodyPt: String, titleEn: String, bodyEn: String): String {
        val (lang, title, body) = if (pt) Triple("pt-BR", titlePt, bodyPt) else Triple("en", titleEn, bodyEn)
        return "<!doctype html><html lang=\"$lang\"><head><meta charset=\"utf-8\">" +
            "<meta name=\"referrer\" content=\"no-referrer\"><title>PromptLens</title></head>" +
            "<body><h1>$title</h1><p>$body</p></body></html>"
    }
}
