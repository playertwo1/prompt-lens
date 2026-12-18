package io.github.playertwo1.promptlens.agent

/** Debug e testes: o simulado vem conectado, para os testes atuais de Melhorar seguirem válidos. */
internal fun simulatedAdapters(): List<AgentAdapter> = listOf(FakeAgent())
