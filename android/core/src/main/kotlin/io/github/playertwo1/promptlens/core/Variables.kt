package io.github.playertwo1.promptlens.core

/**
 * Valores das variáveis vivas. `null` = indisponível (o marcador fica como o usuário escreveu).
 * `branch` e `workspace` vêm do projeto; no celular a leitura de `.git` não existe (A2.1 §6).
 */
data class Variables(
    val branch: String? = null,
    val workspace: String? = null,
    val clipboard: String? = null,
    val date: String? = null,
    val time: String? = null,
    val datetime: String? = null,
    val selection: String? = null,
) {
    /** Valor da variável [name] já normalizada (minúsculas), ou null. */
    fun value(name: String): String? = when (name) {
        "branch" -> branch
        "workspace" -> workspace
        "clipboard" -> clipboard
        "date" -> date
        "time" -> time
        "datetime" -> datetime
        "selection" -> selection
        else -> null
    }

    companion object {
        val KNOWN_NAMES: Set<String> =
            setOf("branch", "workspace", "clipboard", "date", "time", "datetime", "selection")
    }
}

private fun asciiLowercase(s: String): String = buildString(s.length) {
    s.forEach { append(if (it in 'A'..'Z') it + 32 else it) }
}

/** Nome do marcador `{{...}}`: aparado e em minúsculas ASCII (espaços internos não são removidos). */
private fun markerName(inner: String): String = asciiLowercase(inner.rustTrim())

/**
 * Expande as variáveis conhecidas em [text]. Uma passada: o valor inserido não é reexpandido.
 * Marcador desconhecido, sem valor ou sem fechamento fica como está.
 */
fun expand(text: String, vars: Variables): String {
    val out = StringBuilder(text.length)
    var rest = text
    while (true) {
        val start = rest.indexOf("{{")
        if (start < 0) break
        out.append(rest, 0, start)
        val after = rest.substring(start + 2)
        val end = after.indexOf("}}")
        if (end < 0) {
            out.append(rest.substring(start))
            rest = ""
            break
        }
        val value = vars.value(markerName(after.substring(0, end)))
        if (value != null) {
            out.append(value)
        } else {
            out.append(rest, start, start + 2 + end + 2)
        }
        rest = after.substring(end + 2)
    }
    out.append(rest)
    return out.toString()
}

/**
 * Remove o primeiro marcador `{{cursor}}` (ignorando caixa e espaços das pontas) e devolve o texto
 * limpo com o offset em **bytes UTF-8** onde ele estava. Sem marcador: `(text, null)`.
 */
fun extractCursor(text: String): Pair<String, Int?> {
    var rest = text
    var prefixLen = 0
    while (true) {
        val start = rest.indexOf("{{")
        if (start < 0) break
        val after = rest.substring(start + 2)
        val end = after.indexOf("}}")
        if (end < 0) break
        if (asciiLowercase(after.substring(0, end).rustTrim()) == "cursor") {
            val offset = prefixLen + start
            val tail = after.substring(end + 2)
            val clean = text.substring(0, offset) + tail
            return Pair(clean, utf8Len(text, 0, offset))
        }
        val advance = start + 2 + end + 2
        prefixLen += advance
        rest = rest.substring(advance)
    }
    return Pair(text, null)
}

/** Expande cada texto de uma lista (regras aplicáveis). */
fun expandAll(texts: List<String>, vars: Variables): List<String> = texts.map { expand(it, vars) }

/** Estrutura com as variáveis expandidas nos cabeçalhos e no rótulo. */
fun expandStructure(structure: Structure, vars: Variables): Structure = Structure(
    id = structure.id,
    label = expand(structure.label, vars),
    sections = structure.sections.map { expand(it, vars) },
)

/** Marcador que [expand] deixaria como está. */
data class MissingVariable(
    /** Marcador completo como aparece no texto, por exemplo `{{clipboard}}`. */
    val marker: String,
    /** Nome normalizado (aparado, minúsculas). */
    val name: String,
    /** `true` = nome desconhecido; `false` = variável conhecida sem valor agora. */
    val unknown: Boolean,
)

/**
 * Função nova (não existe no Rust): lista os marcadores que [expand] NÃO substituiria, para bloquear
 * o envio. Um marcador é "faltando" quando o nome não é conhecido ou quando a variável não tem valor.
 * Sem fechamento `}}` não é marcador. Repetidos aparecem uma vez, na ordem do texto.
 */
fun missingVariables(text: String, vars: Variables): List<MissingVariable> {
    val found = LinkedHashMap<String, MissingVariable>()
    var rest = text
    while (true) {
        val start = rest.indexOf("{{")
        if (start < 0) break
        val after = rest.substring(start + 2)
        val end = after.indexOf("}}")
        if (end < 0) break
        val name = markerName(after.substring(0, end))
        val marker = "{{" + after.substring(0, end) + "}}"
        val known = name in Variables.KNOWN_NAMES
        if (!known || vars.value(name) == null) {
            found.putIfAbsent(marker, MissingVariable(marker, name, unknown = !known))
        }
        rest = after.substring(end + 2)
    }
    return found.values.toList()
}
