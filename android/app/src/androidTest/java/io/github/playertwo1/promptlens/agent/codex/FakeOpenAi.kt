package io.github.playertwo1.promptlens.agent.codex

// Cópia do servidor falso do módulo :codex (src/test). As constantes internas do módulo viram literais aqui.
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexClock
import io.github.playertwo1.promptlens.codex.CodexEndpoints
import io.github.playertwo1.promptlens.codex.CodexTokens
import io.github.playertwo1.promptlens.codex.CodexVault

import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.Signature
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import okhttp3.mockwebserver.SocketPolicy

/** Relógio controlado pelo teste. */
class FakeClock(var now: Long = START) : CodexClock {
    override fun nowMs(): Long = now

    companion object {
        const val START = 1_800_000_000_000L
    }
}

data class Recorded(val method: String, val path: String, val authorization: String?, val body: String)

/**
 * Servidor falso do OpenAI: authorize (302 para o loopback), token (PKCE, client_id, refresh rotacionado),
 * JWKS, revogação, modelos e Responses com roteiro. Credenciais falsas usam prefixos reconhecíveis.
 */
class FakeOpenAi(val clock: FakeClock) {
    enum class Tamper { NONE, NONCE, AUD, SIGNATURE, ALG_NONE, ALG_HS256, EXPIRED, ISS }

    @Volatile var tamper: Tamper = Tamper.NONE
    @Volatile var authorizeDenied = false
    @Volatile var omitClientIdInCallback = false
    @Volatile var subject = "user-test-1"
    @Volatile var refreshBodyDelayMs = 0L
    @Volatile var refreshError: String? = null
    @Volatile var refreshSocketPolicy: SocketPolicy? = null
    @Volatile var revokeStatus = 200
    @Volatile var revokeSocketPolicy: SocketPolicy? = null
    @Volatile var lastAuthorizeUrl: String? = null
    @Volatile var lastVerifier: String? = null
    @Volatile var lastCode: String? = null
    val issuedClientId = "oaiapp_test_client_1"

    val responseScript = ConcurrentLinkedQueue<MockResponse>()
    val requests = CopyOnWriteArrayList<Recorded>()
    val tokenCalls = AtomicInteger()
    val refreshCalls = AtomicInteger()
    val exchangeCalls = AtomicInteger()
    val revokeCalls = AtomicInteger()
    val issuedAccess = CopyOnWriteArrayList<String>()
    val issuedRefresh = CopyOnWriteArrayList<String>()
    val issuedIdTokens = CopyOnWriteArrayList<String>()

    private val codes = ConcurrentHashMap<String, Grant>()
    private val validRefresh = ConcurrentHashMap.newKeySet<String>()
    private val counter = AtomicInteger()

    private data class Grant(val challenge: String, val redirect: String, val clientId: String, val nonce: String)

    val server: MockWebServer = MockWebServer().apply {
        dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse = route(request)
        }
        start()
    }

    val base: String get() = server.url("/").toString()

    fun endpoints(): CodexEndpoints = CodexEndpoints(
        authorize = base + "api/accounts/authorize",
        token = base + "api/accounts/oauth/token",
        revocation = base + "api/accounts/oauth/revoke",
        jwks = base + ".well-known/jwks.json",
        issuer = ISSUER,
        apiBase = base + "v1",
        allowInsecureForTests = true,
    )

    fun close() = server.shutdown()

    private fun route(request: RecordedRequest): MockResponse {
        val url = request.requestUrl!!
        val path = url.encodedPath
        val body = request.body.readUtf8()
        requests.add(Recorded(request.method ?: "", path, request.getHeader("Authorization"), body))
        return when {
            request.method == "GET" && path == "/api/accounts/authorize" -> authorize(url)
            request.method == "POST" && path == "/api/accounts/oauth/token" -> token(body)
            request.method == "GET" && path == "/.well-known/jwks.json" -> json(200, jwks())
            request.method == "POST" && path == "/api/accounts/oauth/revoke" -> revoke()
            request.method == "GET" && path == "/v1/models" -> json(200, modelsBody())
            request.method == "POST" && path == "/v1/responses" -> responseScript.poll() ?: MockResponse().setResponseCode(500)
            else -> MockResponse().setResponseCode(404)
        }
    }

    private fun authorize(url: HttpUrl): MockResponse {
        lastAuthorizeUrl = url.toString()
        val clientId = url.queryParameter("client_id") ?: return MockResponse().setResponseCode(400)
        val redirect = url.queryParameter("redirect_uri") ?: return MockResponse().setResponseCode(400)
        val state = url.queryParameter("state") ?: return MockResponse().setResponseCode(400)
        val location = redirect.toHttpUrl().newBuilder()
        if (authorizeDenied) {
            location.addQueryParameter("error", "access_denied").addQueryParameter("state", state)
        } else {
            val code = "CODE-SECRET-${counter.incrementAndGet()}"
            val issued = if (clientId == "dynamic_agent_client") issuedClientId else clientId
            codes[code] = Grant(
                challenge = url.queryParameter("code_challenge") ?: "",
                redirect = redirect,
                clientId = issued,
                nonce = url.queryParameter("nonce") ?: "",
            )
            lastCode = code
            location.addQueryParameter("code", code)
                .addQueryParameter("state", state)
                .addQueryParameter("scope", "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct")
            if (!omitClientIdInCallback) location.addQueryParameter("client_id", issued)
        }
        return MockResponse().setResponseCode(302).addHeader("Location", location.build().toString())
    }

    private fun token(body: String): MockResponse {
        tokenCalls.incrementAndGet()
        val form = parseForm(body)
        return when (form["grant_type"]) {
            "authorization_code" -> exchange(form)
            "refresh_token" -> refresh(form)
            else -> oauthError(400, "unsupported_grant_type")
        }
    }

    private fun exchange(form: Map<String, String>): MockResponse {
        exchangeCalls.incrementAndGet()
        lastVerifier = form["code_verifier"]
        val grant = codes.remove(form["code"]) ?: return oauthError(400, "invalid_grant")
        if (form["redirect_uri"] != grant.redirect) return oauthError(400, "invalid_grant")
        if (form["client_id"] != grant.clientId) return oauthError(400, "invalid_client")
        if (form["resource"] != endpoints().apiBase) return oauthError(400, "invalid_target")
        if (s256(form["code_verifier"] ?: "") != grant.challenge) return oauthError(400, "invalid_grant")
        return issueTokens(grant.clientId, grant.nonce)
    }

    private fun refresh(form: Map<String, String>): MockResponse {
        refreshCalls.incrementAndGet()
        refreshSocketPolicy?.let { policy ->
            return MockResponse().setSocketPolicy(policy)
        }
        refreshError?.let { return oauthError(400, it) }
        if (form["client_id"] != issuedClientId) return oauthError(400, "invalid_client")
        val rt = form["refresh_token"] ?: return oauthError(400, "invalid_grant")
        if (!validRefresh.remove(rt)) return oauthError(400, "invalid_grant")
        val access = "AT-SECRET-${counter.incrementAndGet()}"
        val refresh = "RT-SECRET-${counter.incrementAndGet()}"
        validRefresh.add(refresh)
        issuedAccess.add(access)
        issuedRefresh.add(refresh)
        return json(
            200,
            buildJsonObject {
                put("access_token", access)
                put("refresh_token", refresh)
                put("token_type", "Bearer")
                put("expires_in", 3600)
            }.toString(),
        ).apply { if (refreshBodyDelayMs > 0) setBodyDelay(refreshBodyDelayMs, java.util.concurrent.TimeUnit.MILLISECONDS) }
    }

    private fun issueTokens(clientId: String, nonce: String): MockResponse {
        val access = "AT-SECRET-${counter.incrementAndGet()}"
        val refresh = "RT-SECRET-${counter.incrementAndGet()}"
        val idToken = idToken(clientId, nonce)
        validRefresh.add(refresh)
        issuedAccess.add(access)
        issuedRefresh.add(refresh)
        issuedIdTokens.add(idToken)
        return json(
            200,
            buildJsonObject {
                put("access_token", access)
                put("refresh_token", refresh)
                put("id_token", idToken)
                put("token_type", "Bearer")
                put("expires_in", 3600)
                put("scope", "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct")
            }.toString(),
        )
    }

    private fun revoke(): MockResponse {
        revokeCalls.incrementAndGet()
        revokeSocketPolicy?.let { return MockResponse().setSocketPolicy(it) }
        return MockResponse().setResponseCode(revokeStatus)
    }

    private fun idToken(clientId: String, nonce: String): String {
        val now = clock.now / 1000
        val header = if (tamper == Tamper.ALG_NONE) {
            """{"alg":"none"}"""
        } else if (tamper == Tamper.ALG_HS256) {
            """{"alg":"HS256","typ":"JWT"}"""
        } else {
            """{"alg":"RS256","typ":"JWT","kid":"test-key"}"""
        }
        val payload = buildJsonObject {
            put("iss", if (tamper == Tamper.ISS) "https://evil.example" else ISSUER)
            put("aud", if (tamper == Tamper.AUD) "other-client" else clientId)
            put("sub", subject)
            put("iat", now)
            put("exp", if (tamper == Tamper.EXPIRED) now - 3600 else now + 3600)
            put("nonce", if (tamper == Tamper.NONCE) "nonce-forjado" else nonce)
            put("email", "dono@example.test")
            put("name", "Dono Teste")
        }.toString()
        val signingInput = b64(header.toByteArray()) + "." + b64(payload.toByteArray())
        val signature: ByteArray = when (tamper) {
            Tamper.ALG_NONE -> ByteArray(0)
            Tamper.ALG_HS256 -> ByteArray(32) { 7 }
            else -> {
                val sig = Signature.getInstance("SHA256withRSA")
                sig.initSign(KEYS.private)
                sig.update(signingInput.toByteArray(Charsets.US_ASCII))
                val bytes = sig.sign()
                if (tamper == Tamper.SIGNATURE) bytes.also { it[it.size - 1] = (it[it.size - 1].toInt() xor 1).toByte() } else bytes
            }
        }
        return "$signingInput.${b64(signature)}"
    }

    private fun jwks(): String {
        val pub = KEYS.public as java.security.interfaces.RSAPublicKey
        return buildJsonObject {
            put("keys", kotlinx.serialization.json.buildJsonArray {
                add(buildJsonObject {
                    put("kty", "RSA")
                    put("kid", "test-key")
                    put("alg", "RS256")
                    put("use", "sig")
                    put("n", b64(unsigned(pub.modulus)))
                    put("e", b64(unsigned(pub.publicExponent)))
                })
            })
        }.toString()
    }

    private fun modelsBody(): String = buildJsonObject {
        put("models", kotlinx.serialization.json.buildJsonArray {
            add(model("gpt-test-a", "Teste A", "list"))
            add(model("gpt-hidden", "Oculto", "hide"))
            add(model("gpt-test-b", "Teste B", "list"))
        })
    }.toString()

    private fun model(slug: String, name: String, visibility: String): JsonObject = buildJsonObject {
        put("slug", slug)
        put("display_name", name)
        put("visibility", visibility)
    }

    private fun oauthError(status: Int, code: String): MockResponse =
        MockResponse().setResponseCode(status).setBody("""{"error":"$code"}""")

    private fun json(status: Int, body: String): MockResponse =
        MockResponse().setResponseCode(status).addHeader("Content-Type", "application/json").setBody(body)

    companion object {
        const val ISSUER = "https://auth.openai.com"
        val KEYS: KeyPair by lazy {
            KeyPairGenerator.getInstance("RSA").apply { initialize(2048) }.generateKeyPair()
        }

        private fun b64(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

        private fun unsigned(value: java.math.BigInteger): ByteArray {
            val bytes = value.toByteArray()
            return if (bytes.size > 1 && bytes[0] == 0.toByte()) bytes.copyOfRange(1, bytes.size) else bytes
        }

        fun s256(verifier: String): String = b64(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))

        fun parseForm(body: String): Map<String, String> =
            body.split('&').filter { it.isNotEmpty() }.associate { pair ->
                val name = java.net.URLDecoder.decode(pair.substringBefore('='), "UTF-8")
                val value = java.net.URLDecoder.decode(pair.substringAfter('=', ""), "UTF-8")
                name to value
            }

        /** Evento SSE do Responses no formato event:/data: */
        fun event(type: String, data: String): String = "event: $type\ndata: $data\n\n"

        fun sseResponse(vararg events: String): MockResponse = MockResponse()
            .setResponseCode(200)
            .addHeader("Content-Type", "text/event-stream")
            .setBody(events.joinToString(""))
    }
}

/** Relógio, vault e host usados pelos testes. */
class MemoryVault(private val host: String = "urn:uuid:6f1b8c2e-3d4a-4b5c-9e8f-0a1b2c3d4e5f") : CodexVault {
    val accountMap = ConcurrentHashMap<String, CodexAccount>()
    val tokenMap = ConcurrentHashMap<String, CodexTokens>()

    override suspend fun load(accountId: String): CodexTokens? = tokenMap[accountId]
    fun tokensOf(accountId: String): CodexTokens? = tokenMap[accountId]
    override suspend fun save(account: CodexAccount, tokens: CodexTokens) {
        accountMap[account.id] = account
        tokenMap[account.id] = tokens
    }
    override suspend fun clearTokens(accountId: String) {
        tokenMap.remove(accountId)
    }
    override suspend fun remove(accountId: String) {
        tokenMap.remove(accountId)
        accountMap.remove(accountId)
    }
    override suspend fun accounts(): List<CodexAccount> = accountMap.values.toList()
    override suspend fun hostId(): String = host
}

/** Navegador de teste: faz GET no authorize, segue o 302 para o loopback e devolve os status. */
object Browser {
    private fun visit(url: String): Pair<Int, String?> {
        val conn = java.net.URL(url).openConnection() as java.net.HttpURLConnection
        conn.instanceFollowRedirects = false
        conn.connectTimeout = 5_000
        conn.readTimeout = 5_000
        return try {
            val status = conn.responseCode
            status to conn.getHeaderField("Location")
        } catch (e: java.io.IOException) {
            -1 to null
        } finally {
            conn.disconnect()
        }
    }

    /** Autoriza e entrega o callback ao loopback. Retorna o status do callback. */
    fun completeLogin(authorizeUrl: String): Int {
        val (_, location) = visit(authorizeUrl)
        return visit(location ?: return -1).first
    }

    fun visitRaw(url: String): Int = visit(url).first

    fun location(url: String): String? = visit(url).second

    fun withState(callbackUrl: String, state: String): String =
        callbackUrl.toHttpUrl().newBuilder().setQueryParameter("state", state).build().toString()
}
