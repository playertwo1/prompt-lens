# A2 — Melhorar, revisar e entregar

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A1.

## Trabalho em ordem

- [ ] **A2.1** Mapear crates/promptlens-core/src/{prompts,presets,rules,quick,variables,context,attachments}. Criar fixtures sintéticas de entrada e saída com normalização de quebras de linha. Testar núcleo puro com target Android antes de optar por JNI. Se depender de processos ou filesystem indisponível, implementar geração Kotlin contra as mesmas fixtures. Documentar divergências.

- [ ] **A2.2** Modelar Draft(id,revision,text,mode,projectId,level,attachments) e Result(draftId,revision,text,source). Ações Editar, Melhorar, Cancelar, Desfazer, Copiar e Enviar ao agente. Ignorar resposta de revisão antiga. Editar resultado preserva original. Usar gerador simulado identificado apenas em debug até integrar IA.

- [ ] **A2.3** Reproduzir Auto, Bug Fix, Feature Spec e Refactor, seletor de skills e estruturas. Conectar a biblioteca A4f e os atalhos A4h quando disponíveis. Reunir regras globais e por projeto, recentes, fixados e Quick Prompts com slots 1–8 na Biblioteca. Validar variáveis obrigatórias antes de enviar. Testar regras conflitantes contra o desktop.

- [ ] **A2.4** Aceitar ACTION_SEND text/plain, Colar por gesto e seletor de documentos. Tratar URI como não confiável, impor limites de leitura em fluxo, recusar binário e lidar com permissão expirada. Proposta de limites iniciais de 1 MiB por arquivo e 4 MiB por envio antes do orçamento do modelo. Nunca ler outro app em segundo plano.

- [ ] **A2.5** Mapear níveis 1–5 à semântica do core. Listar fontes, tamanho estimado, truncamentos e fontes indisponíveis. Sem projeto deve funcionar. Mascarar segredos antes da prévia e do transporte, permitir remover chips e reinspecionar. Bloquear envio se filtro falhar. Nenhuma coleta automática de tela.

- [ ] **A2.6** Separar rascunho, histórico optativo e preferências conforme A4d. Limpar histórico por item e em lote. Copiar só por gesto, marcar conteúdo sensível quando aplicável. Compartilhar via chooser e voltar ao rascunho se cancelar. Não simular colagem com acessibilidade.

## Aceite CPA2

Teste com texto compartilhado, anexo revogado, segredo sintético e resposta atrasada. Conferir payload sanitizado, restauração do original e zero envio ao abrir. Evidenciar os cinco níveis e oito slots.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A2.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
