# A8c — Execução local isolada e aprovações

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A4 e A8a. A8b é independente. Aplicar D3, D6 e a política de A4a (D7).

## Trabalho em ordem

- [ ] **A8c.1** Em A0 identificar tarefas compatíveis com Android. Prototipar um executor restrito para uma verificação local reproduzível. Documentar runtime, versões, limites e isolamento demonstrado. Se não houver isolamento suficiente, bloquear a tarefa e explicar a limitação.

- [ ] **A8c.2** Definir TaskSpec com identificador, ferramenta permitida, argumentos tipados, revisão, entradas e limites de tempo, memória e saída. Executar sobre cópia descartável, sem tokens, rede ou acesso geral aos arquivos pessoais. Não repassar texto do modelo a um shell irrestrito.

- [ ] **A8c.3** Mostrar no balão atividade, arquivos envolvidos e ação prevista. Para ação sensível abrir revisão em tela cheia, permitir aprovar uma vez ou recusar. Invalidar autorização ao trocar conta, revisão ou argumentos. Impedir repetição após reabrir o painel.

- [ ] **A8c.4** Exibir progresso e saída sanitizada. Recolher conserva o estado. Cancelar deve interromper o executor e sinalizar o resultado confirmado. Em encerramento inesperado marcar tarefa interrompida e não repetir efeitos automaticamente.

- [ ] **A8c.5** Oferecer diferenças produzidas como proposta A8a. Manter publicação GitHub separada. Registrar duração, ferramenta, resultado e motivo de falha sem conteúdo privado. Remover cópias descartáveis ao encerrar.

## Aceite CPA8c

Provar execução real no aparelho com teste que passa e teste que falha. Verificar cancelamento, tempo excedido, ação negada e ausência de escrita no original. Reportar runtimes incompatíveis separadamente.

Registrar em docs/qa/android/A8c.md o SHA, aparelho, passos, resultado e pendências. Separar testes simulados de evidências reais.
