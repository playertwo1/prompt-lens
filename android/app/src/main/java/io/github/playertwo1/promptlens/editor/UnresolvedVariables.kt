package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.MissingVariable
import io.github.playertwo1.promptlens.core.Variables
import io.github.playertwo1.promptlens.core.missingVariables
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

/**
 * Variáveis vivas que o celular consegue resolver: data e hora. Branch, workspace, área de
 * transferência e seleção não existem aqui, então ficam indisponíveis.
 */
fun phoneVariables(now: LocalDateTime): Variables = Variables(
    date = now.format(DATE),
    time = now.format(TIME),
    datetime = now.format(DATE_TIME),
)

/** Marcadores que o envio não consegue resolver. Melhorar fica bloqueado enquanto houver algum. */
fun unresolvedVariables(text: String, now: LocalDateTime): List<MissingVariable> =
    missingVariables(text, phoneVariables(now))

private val DATE: DateTimeFormatter = DateTimeFormatter.ISO_LOCAL_DATE
private val TIME: DateTimeFormatter = DateTimeFormatter.ofPattern("HH:mm")
private val DATE_TIME: DateTimeFormatter = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm")
