package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.versioned
import io.github.playertwo1.promptlens.library.LibraryFile
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.IOException
import java.text.Normalizer

/**
 * Personalização de uma seção autorizada de uma skill por projeto (S16).
 * Guardada em `skill-sections.json` (schema 1), separada de `skills.json`.
 * A skill original nunca é alterada.
 */
data class SkillSectionOverride(
    val base: String,
    val digest: String,
    val anchor: String,
    val original: String,
    val replacement: String,
    val project: String,
) {
    /** Nunca expõe corpo da personalização em logs ou snapshots. */
    override fun toString(): String = "SkillSectionOverride(base=$base, digest=$digest, anchor=$anchor, project=$project)"
}

/** Motivo de recusa de uma declaração ou substituição de seção (S16). */
enum class SectionRejection {
    /** Apenas a skill `planejar` e a âncora `## Saída` aceitam personalização. */
    UnauthorizedTarget,

    /** Chave/id de projeto obrigatória (nunca cai para o nome). */
    MissingProject,

    /** Substituição vazia ou só espaços. */
    EmptyReplacement,

    /** Substituição contém título Markdown do mesmo nível ou acima da âncora, ou cerca de código sem fechar. */
    HeadingNotAllowed,

    /** Substituição tenta tratar de permissões, ferramentas, scripts, comandos ou dispensar aprovações. */
    PermissionsOrToolsNotAllowed,
}

/** Motivo de conflito ao aplicar uma personalização sobre o texto da base (S16). */
sealed interface SectionConflictReason {
    /** A âncora não existe mais como título na base. */
    data object AnchorMissing : SectionConflictReason

    /** A âncora aparece mais de uma vez como título na base. */
    data object AnchorDuplicated : SectionConflictReason

    /** O conteúdo original da seção mudou na base desde que a personalização foi salva. */
    data object SectionModified : SectionConflictReason

    /** A declaração guardada viola uma regra de validação e nunca substitui a base. */
    data class InvalidDeclaration(val rejection: SectionRejection) : SectionConflictReason
}

/** Resultado da aplicação pura de uma personalização de seção sobre uma skill base. */
sealed interface SectionApplyResult {
    /** Nenhuma personalização aplicável para esta base/projeto; usa a base original. */
    data class Unchanged(val text: String) : SectionApplyResult

    /** Personalização aplicada preservando byte a byte tudo fora do trecho. */
    data class Applied(
        val text: String,
        val override: SkillSectionOverride,
        val replacementDigest: String,
    ) : SectionApplyResult

    /** Conflito: a base pura é usada e a personalização permanece guardada, porém inativa. */
    data class Conflict(
        val reason: SectionConflictReason,
        val baseText: String,
        val override: SkillSectionOverride,
    ) : SectionApplyResult
}

/** Resultado da prévia ao vivo na tela de edição, pela mesma regra pura do envio. */
sealed interface SectionPreviewResult {
    data class Ready(
        val baseBody: String,
        val resultText: String,
        val replacementDigest: String,
    ) : SectionPreviewResult

    data class Invalid(val rejection: SectionRejection) : SectionPreviewResult

    data class BaseUnavailable(val reason: SectionConflictReason) : SectionPreviewResult
}

/** Resultado da extração de uma seção delimitada por título Markdown fora de cercas de código. */
sealed interface SectionExtraction {
    data class Found(
        val prefix: String,
        val body: String,
        val suffix: String,
        val eol: String,
        val anchorHasEol: Boolean,
    ) : SectionExtraction

    data object Missing : SectionExtraction
    data object Duplicated : SectionExtraction
}

/** Resultado de gravação ou remoção em [SkillSectionStore]. */
sealed interface SectionSaveOutcome {
    data class Saved(val override: SkillSectionOverride) : SectionSaveOutcome
    data object Removed : SectionSaveOutcome
    data class Rejected(val rejection: SectionRejection) : SectionSaveOutcome
    data class BaseConflict(val reason: SectionConflictReason) : SectionSaveOutcome
    data object NewerVersion : SectionSaveOutcome
    data object ReadFailed : SectionSaveOutcome
    data object SaveFailed : SectionSaveOutcome
}

/**
 * Núcleo puro de validação, extração e resolução de seções personalizadas (S16).
 *
 * Regras:
 * - Somente a skill [ALLOWED_BASE] (`planejar`) e a âncora [ALLOWED_ANCHOR] (`## Saída`) são autorizadas.
 * - Uma seção vai da linha do título âncora até o próximo título ATX do mesmo nível ou acima (fora de cercas
 *   de código `` ``` `` ou `~~~`), ou até o fim do documento.
 * - Fora do trecho substituído, o texto resultante é byte a byte idêntico à base (LF, CRLF, espaços e Unicode).
 * - Atualização da base fora da seção reaplica automaticamente se a seção original continuar idêntica a `original`.
 * - Âncora ausente, duplicada, seção modificada ou declaração inválida geram conflito e retornam a base pura.
 * - Substituição vazia, com título de nível igual ou acima da âncora (fora de cerca de código), com cerca de
 *   código aberta sem fechamento, ou que mencione permissões/ferramentas/scripts/comandos/autonomia é recusada.
 */
object SkillSections {
    const val ALLOWED_BASE: String = BuiltInSkills.PLAN
    const val ALLOWED_ANCHOR: String = "## Saída"
    const val ORIGIN_ID: String = "planejar#saida"

    /**
     * Regra simples e determinística para bloquear alterações de permissões e ferramentas (PT e EN):
     * normaliza acentos (NFD) e caixa para detectar termos de permissões, ferramentas, MCP, shell/terminal,
     * execução de comandos/scripts, acesso a arquivos/rede e dispensa de aprovação/restrições.
     */
    private val PERMISSIONS_OR_TOOLS_REGEX = Regex(
        """(?:\b(?:permiss(?:ao|oes|ion|ions)|ferramentas?|tools?|mcp(?:-?servers?)?|shell|bash|powershell|pwsh|terminal|sudo|chmod|bypass)\b|allowed-tools|(?m)^\s*hooks\s*:|\b(?:executar|rodar|execute|run)\s+(?:comandos?|scripts?|commands?)\b|\b(?:acesso\s+a\s+(?:arquivos?|rede|sistema)|(?:file|network|system)\s+access)\b|\b(?:sem\s+aprovacao|without\s+approval|autonomia\s+total|full\s+autonomy|ignorar\s+restricoes|ignore\s+restrictions)\b)""",
    )

    private val SCRIPT_REF_REGEX = Regex(
        """(^|[\s`(/])[\w./-]*(scripts/[\w./-]+|\w[\w-]*\.(py|sh|bash|ps1|js|mjs|ts|rb|exe|bat|cmd|pl|php|lua|zsh|fish|psm1|vbs|kts|jar|awk))\b""",
    )

    private val SHELL_COMMAND_REGEX = Regex(
        """(?m)(^\s*(\$\s+)?|`(\$\s+)?)(python3?|perl|ruby|php|node|deno|bun|npx|npm|pnpm|yarn|pip3?|uvx?|bash|sh|zsh|pwsh|powershell|curl|wget|docker|git|gh)\s+[\w./@-]+""",
    )

    fun isAllowedTarget(base: String, anchor: String): Boolean = base == ALLOWED_BASE && anchor == ALLOWED_ANCHOR

    /** Valida a substituição de uma âncora. Retorna `null` se válida, ou o motivo exato da recusa. */
    fun validateReplacement(anchor: String, replacement: String): SectionRejection? {
        if (replacement.isBlank()) return SectionRejection.EmptyReplacement
        val targetHeading = parseAtxHeading(anchor) ?: return SectionRejection.UnauthorizedTarget
        if (containsDisallowedHeadingOrOpenFence(replacement, targetHeading.level)) {
            return SectionRejection.HeadingNotAllowed
        }
        if (mentionsPermissionsOrTools(replacement)) {
            return SectionRejection.PermissionsOrToolsNotAllowed
        }
        return null
    }

    /** Valida uma declaração completa (alvo autorizado, projeto por id/chave e substituição). */
    fun validateOverride(override: SkillSectionOverride): SectionRejection? {
        if (!isAllowedTarget(override.base, override.anchor)) return SectionRejection.UnauthorizedTarget
        if (override.project.isBlank()) return SectionRejection.MissingProject
        return validateReplacement(override.anchor, override.replacement)
    }

    /** Extrai a seção correspondente à [anchor] preservando exatamente prefixo, corpo e sufixo da base. */
    fun extractSection(baseInstructions: String, anchor: String): SectionExtraction {
        val target = parseAtxHeading(anchor) ?: return SectionExtraction.Missing
        val lines = splitLinesWithEol(baseInstructions)
        val headings = scanHeadings(lines)
        val matches = headings.filter { it.heading.level == target.level && it.heading.title == target.title }
        if (matches.isEmpty()) return SectionExtraction.Missing
        if (matches.size > 1) return SectionExtraction.Duplicated

        val anchorLineIndex = matches.single().lineIndex
        val nextHeadingLineIndex = headings
            .firstOrNull { it.lineIndex > anchorLineIndex && it.heading.level <= target.level }
            ?.lineIndex
            ?: lines.size

        val anchorSpan = lines[anchorLineIndex]
        val prefixEnd = anchorSpan.end
        val rawEnd = if (nextHeadingLineIndex < lines.size) lines[nextHeadingLineIndex].start else baseInstructions.length
        var bodyEnd = rawEnd
        while (bodyEnd > prefixEnd && (baseInstructions[bodyEnd - 1] == '\n' || baseInstructions[bodyEnd - 1] == '\r')) {
            bodyEnd--
        }
        val eol = anchorSpan.eol.ifEmpty { detectEol(baseInstructions) }
        return SectionExtraction.Found(
            prefix = baseInstructions.substring(0, prefixEnd),
            body = baseInstructions.substring(prefixEnd, bodyEnd),
            suffix = baseInstructions.substring(bodyEnd),
            eol = eol,
            anchorHasEol = anchorSpan.eol.isNotEmpty(),
        )
    }

    /**
     * Função pura de resolução (S16): recebe base, id do projeto e personalização (se houver) e devolve
     * o texto final ou um conflito (sempre retornando a base pura em conflito ou quando não aplicável).
     */
    fun apply(
        baseId: String,
        baseInstructions: String,
        projectId: String?,
        override: SkillSectionOverride?,
    ): SectionApplyResult {
        if (override == null || projectId.isNullOrBlank()) {
            return SectionApplyResult.Unchanged(baseInstructions)
        }
        if (override.project != projectId || override.base != baseId) {
            return SectionApplyResult.Unchanged(baseInstructions)
        }
        validateOverride(override)?.let { rejection ->
            return SectionApplyResult.Conflict(
                reason = SectionConflictReason.InvalidDeclaration(rejection),
                baseText = baseInstructions,
                override = override,
            )
        }
        val extracted = when (val result = extractSection(baseInstructions, override.anchor)) {
            SectionExtraction.Missing -> return SectionApplyResult.Conflict(
                reason = SectionConflictReason.AnchorMissing,
                baseText = baseInstructions,
                override = override,
            )
            SectionExtraction.Duplicated -> return SectionApplyResult.Conflict(
                reason = SectionConflictReason.AnchorDuplicated,
                baseText = baseInstructions,
                override = override,
            )
            is SectionExtraction.Found -> result
        }
        if (normalizeEol(extracted.body) != normalizeEol(override.original)) {
            return SectionApplyResult.Conflict(
                reason = SectionConflictReason.SectionModified,
                baseText = baseInstructions,
                override = override,
            )
        }
        val stitched = stitch(extracted, override.replacement)
        return SectionApplyResult.Applied(
            text = stitched,
            override = override,
            replacementDigest = skillDigest(override.replacement),
        )
    }

    /** Prévia ao vivo para a tela de personalização usando exatamente a mesma validação e montagem de [apply]. */
    fun preview(
        baseSkill: Skill,
        projectId: String?,
        replacement: String,
        anchor: String = ALLOWED_ANCHOR,
    ): SectionPreviewResult {
        if (!isAllowedTarget(baseSkill.id, anchor)) {
            return SectionPreviewResult.Invalid(SectionRejection.UnauthorizedTarget)
        }
        if (projectId.isNullOrBlank()) {
            return SectionPreviewResult.Invalid(SectionRejection.MissingProject)
        }
        val extracted = when (val res = extractSection(baseSkill.instructions, anchor)) {
            SectionExtraction.Missing -> return SectionPreviewResult.BaseUnavailable(SectionConflictReason.AnchorMissing)
            SectionExtraction.Duplicated -> return SectionPreviewResult.BaseUnavailable(SectionConflictReason.AnchorDuplicated)
            is SectionExtraction.Found -> res
        }
        validateReplacement(anchor, replacement)?.let { return SectionPreviewResult.Invalid(it) }
        val cleaned = cleanReplacement(replacement)
        val candidate = SkillSectionOverride(
            base = baseSkill.id,
            digest = baseSkill.digest,
            anchor = anchor,
            original = extracted.body,
            replacement = cleaned,
            project = projectId,
        )
        return when (val applied = apply(baseSkill.id, baseSkill.instructions, projectId, candidate)) {
            is SectionApplyResult.Applied -> SectionPreviewResult.Ready(
                baseBody = extracted.body,
                resultText = applied.text,
                replacementDigest = applied.replacementDigest,
            )
            is SectionApplyResult.Conflict -> when (val reason = applied.reason) {
                is SectionConflictReason.InvalidDeclaration -> SectionPreviewResult.Invalid(reason.rejection)
                else -> SectionPreviewResult.BaseUnavailable(reason)
            }
            is SectionApplyResult.Unchanged -> SectionPreviewResult.Invalid(SectionRejection.MissingProject)
        }
    }

    internal fun cleanReplacement(replacement: String): String = replacement.trimEnd('\r', '\n')

    private fun stitch(extracted: SectionExtraction.Found, replacement: String): String {
        val cleaned = cleanReplacement(replacement)
        val replacementWithEol = normalizeEol(cleaned).replace("\n", extracted.eol)
        return buildString(extracted.prefix.length + replacementWithEol.length + extracted.suffix.length + 4) {
            append(extracted.prefix)
            if (!extracted.anchorHasEol) {
                append(extracted.eol)
            }
            append(replacementWithEol)
            if (extracted.suffix.isNotEmpty() && !extracted.suffix.startsWith('\n') && !extracted.suffix.startsWith('\r')) {
                append(extracted.eol)
            }
            append(extracted.suffix)
        }
    }

    private fun normalizeEol(text: String): String = text.replace("\r\n", "\n").replace('\r', '\n')

    private fun detectEol(text: String): String = if (text.contains("\r\n")) "\r\n" else "\n"

    private fun mentionsPermissionsOrTools(text: String): Boolean {
        if (SCRIPT_REF_REGEX.containsMatchIn(text) || SHELL_COMMAND_REGEX.containsMatchIn(text)) {
            return true
        }
        val folded = Normalizer.normalize(text, Normalizer.Form.NFD)
            .replace(Regex("\\p{Mn}+"), "")
            .lowercase()
        return PERMISSIONS_OR_TOOLS_REGEX.containsMatchIn(folded)
    }

    private fun containsDisallowedHeadingOrOpenFence(text: String, maxForbiddenLevel: Int): Boolean {
        val lines = splitLinesWithEol(text)
        var fence: Fence? = null
        for (line in lines) {
            val currentFence = fence
            if (currentFence != null) {
                if (isClosingFence(line.content, currentFence)) {
                    fence = null
                }
                continue
            }
            val opened = parseOpeningFence(line.content)
            if (opened != null) {
                fence = opened
                continue
            }
            val heading = parseAtxHeading(line.content)
            if (heading != null && heading.level <= maxForbiddenLevel) {
                return true
            }
        }
        // Cerca de código deixada aberta quebraria o documento base depois da seção.
        return fence != null
    }

    private data class LineSpan(
        val start: Int,
        val end: Int,
        val content: String,
        val eol: String,
    )

    private data class Fence(val char: Char, val length: Int)

    private data class AtxHeading(val level: Int, val title: String)

    private data class IndexedHeading(val lineIndex: Int, val heading: AtxHeading)

    private fun splitLinesWithEol(text: String): List<LineSpan> {
        if (text.isEmpty()) return emptyList()
        val result = ArrayList<LineSpan>()
        var i = 0
        while (i < text.length) {
            val start = i
            while (i < text.length && text[i] != '\n' && text[i] != '\r') {
                i++
            }
            val contentEnd = i
            val eol = when {
                i < text.length && text[i] == '\r' && i + 1 < text.length && text[i + 1] == '\n' -> {
                    i += 2
                    "\r\n"
                }
                i < text.length && (text[i] == '\n' || text[i] == '\r') -> {
                    val ch = text[i].toString()
                    i += 1
                    ch
                }
                else -> ""
            }
            result += LineSpan(start = start, end = i, content = text.substring(start, contentEnd), eol = eol)
        }
        return result
    }

    private fun scanHeadings(lines: List<LineSpan>): List<IndexedHeading> {
        val headings = mutableListOf<IndexedHeading>()
        var fence: Fence? = null
        for ((index, line) in lines.withIndex()) {
            val currentFence = fence
            if (currentFence != null) {
                if (isClosingFence(line.content, currentFence)) {
                    fence = null
                }
                continue
            }
            val opened = parseOpeningFence(line.content)
            if (opened != null) {
                fence = opened
                continue
            }
            parseAtxHeading(line.content)?.let { headings += IndexedHeading(index, it) }
        }
        return headings
    }

    private fun leadingSpacesUpToThree(line: String): Int {
        var count = 0
        while (count < line.length && line[count] == ' ') {
            count++
            if (count > 3) return -1
        }
        return count
    }

    private fun parseOpeningFence(line: String): Fence? {
        val spaces = leadingSpacesUpToThree(line)
        if (spaces < 0 || spaces >= line.length) return null
        val ch = line[spaces]
        if (ch != '`' && ch != '~') return null
        var len = 0
        while (spaces + len < line.length && line[spaces + len] == ch) {
            len++
        }
        if (len < 3) return null
        if (ch == '`' && line.indexOf('`', spaces + len) >= 0) return null
        return Fence(ch, len)
    }

    private fun isClosingFence(line: String, fence: Fence): Boolean {
        val spaces = leadingSpacesUpToThree(line)
        if (spaces < 0 || spaces >= line.length) return false
        if (line[spaces] != fence.char) return false
        var len = 0
        while (spaces + len < line.length && line[spaces + len] == fence.char) {
            len++
        }
        if (len < fence.length) return false
        for (i in (spaces + len) until line.length) {
            if (line[i] != ' ' && line[i] != '\t') return false
        }
        return true
    }

    private fun parseAtxHeading(line: String): AtxHeading? {
        val spaces = leadingSpacesUpToThree(line)
        if (spaces < 0 || spaces >= line.length) return null
        var hashes = 0
        while (spaces + hashes < line.length && line[spaces + hashes] == '#') {
            hashes++
        }
        if (hashes !in 1..6) return null
        val afterHashes = spaces + hashes
        if (afterHashes < line.length && line[afterHashes] != ' ' && line[afterHashes] != '\t') {
            return null
        }
        var title = line.substring(afterHashes).trim { it == ' ' || it == '\t' }
        if (title.endsWith('#')) {
            var end = title.length
            while (end > 0 && title[end - 1] == '#') end--
            if (end == 0 || title[end - 1] == ' ' || title[end - 1] == '\t') {
                title = title.substring(0, end).trimEnd { it == ' ' || it == '\t' }
            }
        }
        return AtxHeading(level = hashes, title = title)
    }
}

enum class SkillSectionStoreStatus { Loading, Ready, NewerVersion, ReadFailed, SaveFailed }

data class SkillSectionStoreState(
    val sections: List<SkillSectionOverride> = emptyList(),
    val status: SkillSectionStoreStatus = SkillSectionStoreStatus.Loading,
    /** Incrementado em alterações de sessão privada (só em memória) para recompor a tela coerentemente. */
    val privateRevision: Long = 0L,
) {
    /**
     * Arquivos ilegíveis ou de versão mais nova nunca são sobrescritos: só [Ready] e [SaveFailed] aceitam escrita.
     */
    val writable: Boolean
        get() = status == SkillSectionStoreStatus.Ready || status == SkillSectionStoreStatus.SaveFailed
}

/**
 * Armazenamento de `skill-sections.json` (schema 1), separado de `skills.json`.
 * - No máximo uma personalização por `(base, anchor, project)`.
 * - Arquivo ilegível ou de versão mais nova fica intacto e recusa qualquer gravação.
 * - Modo privado mantém personalizações apenas em memória, por sessão, sem tocar no disco.
 */
class SkillSectionStore(
    private val file: LibraryFile,
    private val mask: (String) -> String = { it },
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    private data class SectionKey(val base: String, val anchor: String, val project: String)

    private sealed interface PrivateEntry {
        data class Set(val override: SkillSectionOverride) : PrivateEntry
        data object Cleared : PrivateEntry
    }

    private val writes = Mutex()
    private val privateLock = Any()
    private val privateEntries = HashMap<Pair<String, SectionKey>, PrivateEntry>()
    private val _state = MutableStateFlow(SkillSectionStoreState())
    val state: StateFlow<SkillSectionStoreState> = _state.asStateFlow()

    suspend fun load() = writes.withLock {
        if (_state.value.status != SkillSectionStoreStatus.Loading) return@withLock
        _state.value = withContext(ioDispatcher) { read() }
    }

    private fun read(): SkillSectionStoreState {
        val bytes = try {
            file.read()
        } catch (failed: IOException) {
            return SkillSectionStoreState(status = SkillSectionStoreStatus.ReadFailed)
        } ?: return SkillSectionStoreState(status = SkillSectionStoreStatus.Ready)
        val root = try {
            Json.parseToJsonElement(bytes.toString(Charsets.UTF_8)) as? JsonObject
        } catch (invalid: Exception) {
            null
        }
        return when (val decoded = root?.let(SkillSectionCodec::decode) ?: Decoded.Invalid) {
            is Decoded.Ok -> SkillSectionStoreState(decoded.value, SkillSectionStoreStatus.Ready)
            is Decoded.Future -> SkillSectionStoreState(status = SkillSectionStoreStatus.NewerVersion)
            Decoded.Invalid -> SkillSectionStoreState(status = SkillSectionStoreStatus.ReadFailed)
        }
    }

    /** Busca a personalização guardada para a sessão. Nunca usa nome de projeto: exige [projectId] não vazio. */
    fun findForSession(
        sessionId: String,
        isPrivate: Boolean,
        base: String,
        anchor: String,
        projectId: String?,
    ): SkillSectionOverride? {
        val project = projectId?.takeIf { it.isNotBlank() } ?: return null
        val key = SectionKey(base, anchor, project)
        if (isPrivate) {
            val entry = synchronized(privateLock) { privateEntries[sessionId to key] }
            when (entry) {
                is PrivateEntry.Set -> return entry.override
                PrivateEntry.Cleared -> return null
                null -> Unit
            }
        }
        return _state.value.sections.firstOrNull {
            it.base == base && it.anchor == anchor && it.project == project
        }
    }

    /**
     * Valida, aplica máscara e grava a personalização da seção.
     * Em modo privado, guarda só em memória para [sessionId] sem tocar no disco.
     */
    suspend fun saveForSession(
        sessionId: String,
        isPrivate: Boolean,
        baseSkill: Skill,
        anchor: String,
        projectId: String?,
        replacement: String,
    ): SectionSaveOutcome {
        if (!SkillSections.isAllowedTarget(baseSkill.id, anchor)) {
            return SectionSaveOutcome.Rejected(SectionRejection.UnauthorizedTarget)
        }
        val project = projectId?.takeIf { it.isNotBlank() }
            ?: return SectionSaveOutcome.Rejected(SectionRejection.MissingProject)
        if (replacement.isBlank()) {
            return SectionSaveOutcome.Rejected(SectionRejection.EmptyReplacement)
        }
        val masked = try {
            mask(replacement)
        } catch (failed: RuntimeException) {
            return SectionSaveOutcome.SaveFailed
        }
        SkillSections.validateReplacement(anchor, masked)?.let {
            return SectionSaveOutcome.Rejected(it)
        }
        val extracted = when (val res = SkillSections.extractSection(baseSkill.instructions, anchor)) {
            SectionExtraction.Missing -> return SectionSaveOutcome.BaseConflict(SectionConflictReason.AnchorMissing)
            SectionExtraction.Duplicated -> return SectionSaveOutcome.BaseConflict(SectionConflictReason.AnchorDuplicated)
            is SectionExtraction.Found -> res
        }
        val override = SkillSectionOverride(
            base = baseSkill.id,
            digest = baseSkill.digest,
            anchor = anchor,
            original = extracted.body,
            replacement = SkillSections.cleanReplacement(masked),
            project = project,
        )
        if (isPrivate) {
            val key = SectionKey(baseSkill.id, anchor, project)
            synchronized(privateLock) {
                privateEntries[sessionId to key] = PrivateEntry.Set(override)
            }
            _state.value = _state.value.copy(privateRevision = _state.value.privateRevision + 1)
            return SectionSaveOutcome.Saved(override)
        }
        return persistChange { sections ->
            sections.filterNot { it.base == override.base && it.anchor == override.anchor && it.project == override.project } + override
        } ?: SectionSaveOutcome.Saved(override)
    }

    /**
     * Remove/descarta a personalização da seção.
     * Em modo privado, limpa apenas na sessão atual sem alterar o arquivo em disco.
     */
    suspend fun removeForSession(
        sessionId: String,
        isPrivate: Boolean,
        base: String,
        anchor: String,
        projectId: String?,
    ): SectionSaveOutcome {
        val project = projectId?.takeIf { it.isNotBlank() }
            ?: return SectionSaveOutcome.Rejected(SectionRejection.MissingProject)
        if (isPrivate) {
            val key = SectionKey(base, anchor, project)
            synchronized(privateLock) {
                privateEntries[sessionId to key] = PrivateEntry.Cleared
            }
            _state.value = _state.value.copy(privateRevision = _state.value.privateRevision + 1)
            return SectionSaveOutcome.Removed
        }
        return persistChange { sections ->
            sections.filterNot { it.base == base && it.anchor == anchor && it.project == project }
        } ?: SectionSaveOutcome.Removed
    }

    /** Persiste a nova lista; retorna `null` em sucesso ou o motivo de erro sem alterar a lista atual. */
    private suspend fun persistChange(
        transform: (List<SkillSectionOverride>) -> List<SkillSectionOverride>,
    ): SectionSaveOutcome? = writes.withLock {
        if (_state.value.status == SkillSectionStoreStatus.Loading) {
            _state.value = withContext(ioDispatcher) { read() }
        }
        val current = _state.value
        if (!current.writable) {
            return@withLock when (current.status) {
                SkillSectionStoreStatus.NewerVersion -> SectionSaveOutcome.NewerVersion
                else -> SectionSaveOutcome.ReadFailed
            }
        }
        val next = transform(current.sections)
        val saved = withContext(ioDispatcher) {
            try {
                file.write(SkillSectionCodec.encode(next).toString().toByteArray(Charsets.UTF_8))
                true
            } catch (failed: IOException) {
                false
            }
        }
        if (saved) {
            _state.value = current.copy(sections = next, status = SkillSectionStoreStatus.Ready)
            null
        } else {
            _state.value = current.copy(status = SkillSectionStoreStatus.SaveFailed)
            SectionSaveOutcome.SaveFailed
        }
    }

    companion object {
        const val FILE_NAME: String = "skill-sections.json"

        fun inMemory(mask: (String) -> String = { it }): SkillSectionStore = SkillSectionStore(
            file = object : LibraryFile {
                private var bytes: ByteArray? = null
                override fun read(): ByteArray? = bytes
                override fun write(bytes: ByteArray) {
                    this.bytes = bytes
                }
                override fun quarantine(): Boolean = false
            },
            mask = mask,
        )
    }
}

internal object SkillSectionCodec {
    private const val SCHEMA = 1

    fun encode(sections: List<SkillSectionOverride>): JsonObject = buildJsonObject {
        put("schema", SCHEMA)
        put("sections", buildJsonArray { sections.forEach { add(encodeOne(it)) } })
    }

    fun encodeOne(item: SkillSectionOverride): JsonObject = buildJsonObject {
        put("base", item.base)
        put("digest", item.digest)
        put("anchor", item.anchor)
        put("original", item.original)
        put("replacement", item.replacement)
        put("project", item.project)
    }

    fun decode(root: JsonObject): Decoded<List<SkillSectionOverride>> = versioned(root, SCHEMA) { obj ->
        val raw = (obj.getValue("sections") as JsonArray).map { decodeOne(it as JsonObject) }
        val unique = LinkedHashMap<Triple<String, String, String>, SkillSectionOverride>()
        raw.forEach { item ->
            unique[Triple(item.base, item.anchor, item.project)] = item
        }
        unique.values.toList()
    }

    fun decodeOne(obj: JsonObject): SkillSectionOverride = SkillSectionOverride(
        base = obj.str("base"),
        digest = obj.str("digest"),
        anchor = obj.str("anchor"),
        original = obj.str("original"),
        replacement = obj.str("replacement"),
        project = obj.str("project"),
    )
}
