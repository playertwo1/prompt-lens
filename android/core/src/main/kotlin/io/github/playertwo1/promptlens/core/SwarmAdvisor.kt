package io.github.playertwo1.promptlens.core

// Recomenda o modo de trabalho, inclusive agente único (R2).
// Tudo aqui é puro. São sugestões: nada bloqueia a pessoa.
// Espelho de `swarm/advisor.rs`; os casos estão em `docs/qa/refinamento/modo-casos.json`.

/** Acima disso, avisa que há fatias demais. */
const val MAX_SLICES = 8

/** As partes do trabalho são independentes? */
enum class ModeSplit(val wireName: String) {
    Independent("independent"),
    Coupled("coupled"),
    SideTask("side_task"),
}

/** O trabalho é rotina, difícil ou amplo? */
enum class ModeNature(val wireName: String) {
    Routine("routine"),
    Hard("hard"),
    Broad("broad"),
}

/** Quanto tempo dura. */
enum class ModeHorizon(val wireName: String) {
    Minutes("minutes"),
    Hours("hours"),
    Days("days"),
}

/** O que a pessoa quer obter. */
enum class ModeGoal(val wireName: String) {
    Build("build"),
    Investigate("investigate"),
    FixTests("fix_tests"),
}

data class ModeAnswers(
    val split: ModeSplit,
    val nature: ModeNature,
    val horizon: ModeHorizon,
    val goalKind: ModeGoal,
)

enum class WorkMode(val wireName: String) {
    SingleAgent("single_agent"),
    Subagent("subagent"),
    Boost("boost"),
    SwarmParallelImpl("swarm_parallel_impl"),
    SwarmInvestigation("swarm_investigation"),
    SwarmTestRepair("swarm_test_repair"),
    Teamwork("teamwork"),
}

/** Motivo da recomendação. O código é estável; o texto sai de [text]. */
enum class ModeReason(val wireName: String, private val pt: String, private val en: String) {
    SideTask(
        "side_task",
        "Tarefa lateral e separada: um subagente cuida dela sem parar o agente principal.",
        "A separate side task: a subagent can handle it without stopping the main agent.",
    ),
    LongHorizon(
        "long_horizon",
        "A tarefa dura dias: o Teamwork conduz a entrevista, os marcos e as revisões.",
        "The task spans days: Teamwork runs the interview, milestones and reviews.",
    ),
    HardNotIndependent(
        "hard_not_independent",
        "É um problema difícil com partes ligadas: o Boost resolve em rodadas de desafio e correção.",
        "It is a hard problem with connected parts: Boost works through rounds of challenge and correction.",
    ),
    IndependentBroad(
        "independent_broad",
        "A tarefa é ampla e se divide em partes independentes: um enxame trabalha em paralelo.",
        "The task is broad and splits into independent parts: a swarm works in parallel.",
    ),
    RoutineShort(
        "routine_short",
        "Rotina que cabe em minutos: um agente resolve sem custo extra.",
        "A routine task that fits in minutes: one agent solves it at no extra cost.",
    ),
    NoClearGain(
        "no_clear_gain",
        "Mais agentes não trariam ganho claro: um agente resolve e gasta menos cota.",
        "More agents would not clearly help: one agent solves it and spends less quota.",
    ),
    ;

    /** `lang` igual a "en" dá inglês, o resto dá português. */
    fun text(lang: String): String = if (lang == "en") en else pt
}

/** Aviso de custo e plano. */
enum class ModeWarning(val wireName: String, private val pt: String, private val en: String) {
    MoreQuota(
        "more_quota",
        "Este modo gasta bem mais cota: cada agente consome a sua.",
        "This mode uses much more quota: every agent spends its own.",
    ),
    PaidPlan(
        "paid_plan",
        "Este modo exige um plano pago.",
        "This mode requires a paid plan.",
    ),
    ;

    fun text(lang: String): String = if (lang == "en") en else pt
}

data class ModeAdvice(
    val mode: WorkMode,
    val reason: ModeReason,
    val warnings: List<ModeWarning>,
)

/** Recomenda o modo. As regras valem nesta ordem. */
fun recommendMode(answers: ModeAnswers): ModeAdvice {
    val (mode, reason) = route(answers)
    val warnings = buildList {
        if (mode != WorkMode.SingleAgent && mode != WorkMode.Subagent) add(ModeWarning.MoreQuota)
        if (mode == WorkMode.Boost || mode == WorkMode.Teamwork) add(ModeWarning.PaidPlan)
    }
    return ModeAdvice(mode, reason, warnings)
}

private fun route(a: ModeAnswers): Pair<WorkMode, ModeReason> = when {
    a.split == ModeSplit.SideTask -> WorkMode.Subagent to ModeReason.SideTask
    a.horizon == ModeHorizon.Days -> WorkMode.Teamwork to ModeReason.LongHorizon
    a.nature == ModeNature.Hard && a.split != ModeSplit.Independent ->
        WorkMode.Boost to ModeReason.HardNotIndependent
    a.nature == ModeNature.Broad && a.split == ModeSplit.Independent -> when (a.goalKind) {
        ModeGoal.Build -> WorkMode.SwarmParallelImpl
        ModeGoal.Investigate -> WorkMode.SwarmInvestigation
        ModeGoal.FixTests -> WorkMode.SwarmTestRepair
    } to ModeReason.IndependentBroad
    a.nature == ModeNature.Routine && a.horizon == ModeHorizon.Minutes ->
        WorkMode.SingleAgent to ModeReason.RoutineShort
    else -> WorkMode.SingleAgent to ModeReason.NoClearGain
}

/** Aviso sobre a divisão em fatias. Os índices apontam para a lista recebida. */
sealed interface SliceWarning {
    data class SamePath(val first: Int, val second: Int) : SliceWarning
    data class Nested(val outer: Int, val inner: Int) : SliceWarning
    data class TooMany(val count: Int) : SliceWarning
}

/**
 * Avisa sobre caminhos repetidos ou contidos um no outro e sobre fatias demais.
 * Só compara donos com cara de caminho; texto livre fica de fora.
 */
fun sliceWarnings(owners: List<String>): List<SliceWarning> {
    val keys = owners.map(::pathKey)
    val warnings = mutableListOf<SliceWarning>()
    for (i in keys.indices) {
        val a = keys[i] ?: continue
        for (j in i + 1 until keys.size) {
            val b = keys[j] ?: continue
            when {
                a == b -> warnings += SliceWarning.SamePath(i, j)
                b.startsWith("$a/") -> warnings += SliceWarning.Nested(i, j)
                a.startsWith("$b/") -> warnings += SliceWarning.Nested(j, i)
            }
        }
    }
    if (owners.size > MAX_SLICES) warnings += SliceWarning.TooMany(owners.size)
    return warnings
}

/** Forma comparável de um caminho: `/`, sem `./` nem barra final, minúsculas ASCII. */
private fun pathKey(owner: String): String? {
    val trimmed = owner.rustTrim()
    if (trimmed.any { isRustWhitespace(it.code) }) return null
    if (trimmed.none { it == '/' || it == '\\' || it == '.' }) return null
    var path = trimmed.replace('\\', '/')
    while (path.startsWith("./")) path = path.substring(2)
    val key = path.trimEnd('/').map { if (it in 'A'..'Z') it + 32 else it }.joinToString("")
    return key.takeIf { it.isNotEmpty() && it != "." }
}
