package io.github.playertwo1.promptlens.agent

/**
 * Respostas simuladas no formato das skills, só para debug e testes. A rodada depende do que já está no
 * registro que o app envia, então a mesma sequência se repete depois de reabrir o processo.
 */
internal object SimulatedSkills {
    fun reply(request: AgentRequest): String? {
        val system = request.system ?: return null
        val record = system.substringAfter("<<<REGISTRO_", "").ifEmpty { return null }
        val asks = "\"next\":" in system.substringBefore("<<<REGISTRO_")
        if (!asks) return DOCUMENT
        val rounds = when {
            "testa as premissas" in system -> GRILL
            "explora caminhos" in system -> BRAINSTORM
            else -> QUESTIONS
        }
        val pending = rounds.firstOrNull { (id, _) ->
            val entry = record.substringAfter("\n[$id] ", "").substringBefore("\n\n[")
            entry.isEmpty() || "Ainda sem resposta" in entry || "Em revisão" in entry
        }
        return pending?.second ?: """{"next":null,"done":true,"summary":"[Simulado] As decisões cobrem o pedido."}"""
    }

    private val BRAINSTORM = listOf(
        "caminho" to """{"next":{"id":"caminho","question":"Como organizar a triagem?","context":"[Simulado] As três cabem no prazo.","recommendation":"Fila com prazo curto","why":"Equilibra custo e resposta.","options":[{"title":"Alerta imediato","detail":"Custo alto. Risco de interromper a equipe. Fácil de desfazer."},{"title":"Fila com prazo curto","detail":"Custo médio. Risco de acúmulo no fim do dia. Fácil de desfazer."},{"title":"Resumo diário","detail":"Custo baixo. Risco de atrasar casos graves. Fácil de desfazer."}]},"done":false}""",
    )

    private val GRILL = listOf(
        "ausencia" to """{"next":{"id":"ausencia","question":"Quem recebe o caso quando o plantão não responde?","context":"[Simulado] Um caso grave chega às 18h55 e a pessoa do plantão já saiu.","recommendation":"Passar para a coordenação após 10 minutos","why":"Evita depender de uma pessoa só.","options":[{"title":"Passar para a coordenação após 10 minutos","detail":"Exige um contato reserva."},{"title":"Esperar o próximo plantão","detail":"Aceita o atraso."}],"dependsOn":["caminho"]},"done":false}""",
        "duplicados" to """{"next":{"id":"duplicados","question":"O que fazer com dois avisos sobre o mesmo caso?","context":"[Simulado] Duas pessoas relatam a mesma falha com nomes diferentes.","recommendation":"Unir e manter os dois relatos","why":"Preserva a informação.","options":[{"title":"Unir e manter os dois relatos"},{"title":"Fechar o mais novo"}],"dependsOn":["caminho"]},"done":false}""",
    )

    private val QUESTIONS = listOf(
        "acumulo" to """{"gaps":[{"id":"registro","question":"Onde o resultado da triagem fica registrado?"}],"next":{"id":"acumulo","question":"O que acontece se a fila acumular?","context":"[Simulado] Sem uma regra, o prazo curto deixa de valer.","recommendation":"Avisar a equipe e priorizar por gravidade","why":"Mantém os casos graves no prazo.","options":[{"title":"Avisar a equipe e priorizar por gravidade"},{"title":"Aumentar o prazo automaticamente"},{"title":"Parar de receber novos casos"}]},"done":false}""",
        "registro" to """{"next":{"id":"registro","question":"Onde o resultado da triagem fica registrado?","context":"[Simulado] Outra pessoa pode precisar continuar o caso.","recommendation":"No próprio caso","options":[{"title":"No próprio caso"},{"title":"Em uma planilha"}]},"done":false}""",
    )

    private const val DOCUMENT = """[Simulado] Plano da triagem

## Objetivo
Triar cada caso dentro do prazo combinado.

## Entregas
1. Criar a fila com prazo e responsável. Teste: um caso novo recebe prazo.
2. Avisar quando o prazo estiver perto do fim. Teste: o aviso chega à equipe.

## Fora do escopo
Responder ao cliente automaticamente."""
}
