package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Só o Markdown que os modelos costumam usar. O que não for reconhecido aparece como foi escrito. */
internal sealed interface MdBlock {
    data class Heading(val level: Int, val text: String) : MdBlock
    data class Paragraph(val text: String) : MdBlock
    data class Item(val marker: String, val depth: Int, val text: String) : MdBlock
    data class Code(val text: String) : MdBlock
    data class Quote(val text: String) : MdBlock
    data class Table(val rows: List<List<String>>) : MdBlock
}

private val HEADING = Regex("^ {0,3}(#{1,6})\\s+(.+?)\\s*#*\\s*$")
private val ITEM = Regex("^(\\s*)([-*+•]|\\d{1,3}[.)])\\s+(.*)$")
private val FENCE = Regex("^\\s*(`{3,}|~{3,}).*$")
private val RULE = Regex("^ {0,3}([-*_])(\\s*\\1){2,}\\s*$")
private val TABLE_SEPARATOR = Regex("^\\s*\\|?\\s*:?-+:?\\s*(\\|\\s*:?-+:?\\s*)+\\|?\\s*$")

internal fun parseMarkdown(text: String): List<MdBlock> {
    val lines = text.replace("\r\n", "\n").split('\n')
    val blocks = mutableListOf<MdBlock>()
    val paragraph = mutableListOf<String>()
    // Recuos dos itens abertos: a posição na pilha é a profundidade.
    val indents = ArrayDeque<Int>()
    fun flush() {
        if (paragraph.isNotEmpty()) blocks += MdBlock.Paragraph(paragraph.joinToString("\n") { it.trim() })
        paragraph.clear()
    }
    var i = 0
    while (i < lines.size) {
        val line = lines[i]
        val fence = FENCE.find(line)?.groupValues?.get(1)
        val heading = HEADING.find(line)
        val item = ITEM.find(line)
        when {
            fence != null -> {
                flush()
                val body = mutableListOf<String>()
                i++
                // Cerca ainda aberta (resposta chegando) vai até o fim do texto.
                while (i < lines.size && lines[i].trim().let { !(it.startsWith(fence) && it.all { c -> c == fence[0] }) }) body += lines[i++]
                blocks += MdBlock.Code(body.joinToString("\n").trimIndent())
            }
            line.isBlank() -> flush()
            RULE.matches(line) -> flush()
            heading != null -> {
                flush()
                indents.clear()
                blocks += MdBlock.Heading(heading.groupValues[1].length, heading.groupValues[2])
            }
            line.contains('|') && i + 1 < lines.size && TABLE_SEPARATOR.matches(lines[i + 1]) -> {
                flush()
                val rows = mutableListOf(tableCells(line))
                i += 2
                while (i < lines.size && lines[i].contains('|') && lines[i].isNotBlank()) rows += tableCells(lines[i++])
                val columns = rows.first().size
                blocks += MdBlock.Table(rows.map { row -> List(columns) { row.getOrElse(it) { "" } } })
                continue
            }
            item != null -> {
                flush()
                val indent = item.groupValues[1].replace("\t", "    ").length
                if (blocks.lastOrNull() !is MdBlock.Item && indent == 0) indents.clear()
                while (indents.isNotEmpty() && indents.last() >= indent) indents.removeLast()
                val depth = indents.size
                indents.addLast(indent)
                val marker = item.groupValues[2].let { if (it[0].isDigit()) it else "•" }
                blocks += MdBlock.Item(marker, depth, item.groupValues[3].trim())
            }
            line.trimStart().startsWith(">") -> {
                flush()
                val quote = line.trimStart().removePrefix(">").trim()
                val last = blocks.lastOrNull()
                if (last is MdBlock.Quote && i > 0 && lines[i - 1].trimStart().startsWith(">")) {
                    blocks[blocks.lastIndex] = MdBlock.Quote(last.text + "\n" + quote)
                } else {
                    blocks += MdBlock.Quote(quote)
                }
            }
            // Linha recuada logo depois de um item continua o texto dele.
            paragraph.isEmpty() && line.startsWith(" ") && i > 0 && lines[i - 1].isNotBlank() && blocks.lastOrNull() is MdBlock.Item -> {
                val last = blocks.last() as MdBlock.Item
                blocks[blocks.lastIndex] = last.copy(text = last.text + " " + line.trim())
            }
            else -> paragraph += line
        }
        i++
    }
    flush()
    return blocks
}

private fun tableCells(line: String): List<String> = line.trim().removePrefix("|").removeSuffix("|").split('|').map { it.trim() }

// Código vem primeiro para que `**` dentro dele fique como está. `__nome__` não é negrito: é comum em código.
private val INLINE = Regex(
    "`([^`\\n]+)`" +
        "|\\*\\*(?=\\S)(.+?)(?<=\\S)\\*\\*(?!\\*)" +
        "|(?<![\\w*])\\*(?=[^\\s*])([^*\\n]+?)(?<=\\S)\\*(?![\\w*])" +
        "|(?<!\\w)_(?=[^\\s_])([^_\\n]+?)(?<=\\S)_(?!\\w)" +
        "|\\[([^\\]\\n]+)]\\((https?://[^\\s)]+)\\)",
)

private val BOLD = SpanStyle(fontWeight = FontWeight.Bold)
private val ITALIC = SpanStyle(fontStyle = FontStyle.Italic)

internal fun inlineMarkdown(text: String, code: SpanStyle = SpanStyle()): AnnotatedString = buildAnnotatedString {
    var end = 0
    INLINE.findAll(text).forEach { match ->
        append(text.substring(end, match.range.first))
        end = match.range.last + 1
        val groups = match.groups
        when {
            groups[1] != null -> withStyle(code) { append(groups[1]!!.value) }
            groups[2] != null -> withStyle(BOLD) { append(inlineMarkdown(groups[2]!!.value, code)) }
            groups[3] != null -> withStyle(ITALIC) { append(inlineMarkdown(groups[3]!!.value, code)) }
            groups[4] != null -> withStyle(ITALIC) { append(inlineMarkdown(groups[4]!!.value, code)) }
            // O endereço fica à vista: quem lê decide se abre.
            else -> append("${groups[5]!!.value} (${groups[6]!!.value})")
        }
    }
    append(text.substring(end))
}

/** Destaque aplicado sobre o texto já formatado. [style] só deve mudar cor e fundo, para não mexer nas medidas. */
@Immutable
internal class InlineMarks(private val style: SpanStyle, private val ranges: (String) -> List<IntRange>) {
    fun mark(text: AnnotatedString): AnnotatedString = buildAnnotatedString {
        append(text)
        ranges(text.text).forEach { addStyle(style, it.first, it.last + 1) }
    }
}

internal val LocalInlineMarks = staticCompositionLocalOf<InlineMarks?> { null }

/** Texto sem marcas, para prévias em listas e cartões. */
internal fun plainMarkdown(text: String): String = parseMarkdown(text).joinToString("\n") { block ->
    when (block) {
        is MdBlock.Heading -> inlineMarkdown(block.text).text
        is MdBlock.Paragraph -> inlineMarkdown(block.text).text
        is MdBlock.Item -> "${block.marker} ${inlineMarkdown(block.text).text}"
        is MdBlock.Code -> block.text
        is MdBlock.Quote -> inlineMarkdown(block.text).text
        is MdBlock.Table -> block.rows.joinToString("\n") { row -> row.joinToString(" · ") { inlineMarkdown(it).text } }
    }
}

/** Primeira linha legível, cortada entre palavras e com reticências. */
internal fun previewLine(text: String, max: Int = 80): String {
    val line = plainMarkdown(text).lineSequence().firstOrNull { it.isNotBlank() }?.trim().orEmpty()
    if (line.length <= max) return line
    val cut = line.take(max)
    return cut.substringBeforeLast(' ', cut).trimEnd(' ', ',', ';', ':', '.') + "…"
}

/** Resposta de modelo com títulos, listas, código e tabelas formatados. */
@Composable
fun LensMarkdown(text: String, modifier: Modifier = Modifier, color: Color = LensTheme.colors.text) {
    val blocks = remember(text) { parseMarkdown(text) }
    MarkdownBlocks(blocks, modifier, color)
}

@Composable
internal fun MarkdownBlocks(blocks: List<MdBlock>, modifier: Modifier = Modifier, color: Color = LensTheme.colors.text) {
    Column(modifier = modifier.fillMaxWidth()) {
        blocks.forEachIndexed { index, block ->
            val tight = block is MdBlock.Item && blocks.getOrNull(index - 1) is MdBlock.Item
            Box(
                Modifier.padding(
                    top = if (index == 0) {
                        0.dp
                    } else if (tight) {
                        4.dp
                    } else {
                        10.dp
                    },
                ),
            ) { Block(block, color) }
        }
    }
}

@Composable
private fun Block(block: MdBlock, color: Color) {
    val colors = LensTheme.colors
    val body = LensTheme.type.body
    when (block) {
        is MdBlock.Heading -> InlineText(
            text = block.text,
            style = if (block.level <= 2) LensTheme.type.appName else LensTheme.type.action,
            color = colors.text,
            modifier = Modifier.semantics { heading() },
        )
        is MdBlock.Paragraph -> InlineText(block.text, body, color)
        is MdBlock.Item -> Row(
            modifier = Modifier.padding(start = (16 * block.depth.coerceAtMost(MAX_DEPTH)).dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            // Largura mínima alinha "1." com "2." nas listas numeradas.
            Text(block.marker, Modifier.widthIn(min = if (block.marker.length > 1) 18.dp else 0.dp), colors.textSecondary, style = body)
            InlineText(block.text, body, color, Modifier.weight(1f))
        }
        is MdBlock.Code -> Box(
            Modifier
                .fillMaxWidth()
                .background(colors.navigation, LensTheme.shapes.control)
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 14.dp, vertical = 10.dp),
        ) {
            Text(text = block.text, style = LensTheme.type.code, color = colors.text, softWrap = false)
        }
        is MdBlock.Quote -> InlineText(block.text, body, colors.textSecondary, Modifier.padding(start = 14.dp))
        is MdBlock.Table -> TableBlock(block, color)
    }
}

@Composable
private fun TableBlock(table: MdBlock.Table, color: Color) {
    val wide = table.rows.first().size > MAX_FITTING_COLUMNS
    val scroll = if (wide) Modifier.horizontalScroll(rememberScrollState()) else Modifier.fillMaxWidth()
    Column(scroll) {
        table.rows.forEachIndexed { index, row ->
            if (index > 0) {
                HorizontalDivider(
                    modifier = if (wide) Modifier.width(WideCell * row.size) else Modifier,
                    color = LensTheme.colors.divider,
                )
            }
            Row(Modifier.defaultMinSize(minHeight = 36.dp).padding(vertical = 8.dp)) {
                row.forEach { cell ->
                    InlineText(
                        text = cell,
                        style = if (index == 0) LensTheme.type.caption.copy(fontWeight = FontWeight.SemiBold) else LensTheme.type.caption,
                        color = color,
                        modifier = (if (wide) Modifier.width(WideCell) else Modifier.weight(1f)).padding(end = 10.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun InlineText(text: String, style: TextStyle, color: Color, modifier: Modifier = Modifier) {
    val code = SpanStyle(fontFamily = LensTheme.type.code.fontFamily, background = LensTheme.colors.navigation)
    val marks = LocalInlineMarks.current
    val inline = remember(text, code, marks) { inlineMarkdown(text, code).let { marks?.mark(it) ?: it } }
    Text(text = inline, style = style, color = color, modifier = modifier)
}

private const val MAX_DEPTH = 4
private const val MAX_FITTING_COLUMNS = 3
private val WideCell = 132.dp
