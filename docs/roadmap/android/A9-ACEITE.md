# A9 — Validação integrada e entrega

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A1a, A2a, A2b, A3–A3c, A4–A4l e A8–A8k. Registrar estado de A5–A7.

## Trabalho em ordem

- [ ] **A9.1** Criar android/README.md com instalação limpa, versões, configuração pública de callbacks, ativação do balão, remoção de conta e diagnóstico sem dados privados. Documentar como reproduzir cada cenário em perfil de teste.

- [ ] **A9.2** Na pasta android executar .\gradlew.bat :app:assembleDebug :app:testDebugUnitTest :app:lintDebug e :app:connectedDebugAndroidTest com emulador disponível. Criar CI independente para build, lint e testes sem contas reais. Testar release com minificação e callbacks próprios antes da distribuição. Preservar CI Windows e Linux. Se alterar Rust seguir AGENTS.md com --locked.

- [ ] **A9.3** Cobrir API mínima, 30, 33, 34 e versão estável mais recente, incluindo aparelho físico com personalização do fabricante. Usar mobile-app-testing e fluxo device_list → device_open → device_screenshot no T3. Perfil descartável, arquivos sintéticos, sem limpar dados pessoais.

- [ ] **A9.4** Cenário de ouro para cada provedor em conta autorizada. Abrir outro app com texto de teste, compartilhar, revisar e melhorar, recolher, reabrir, enviar ao agente, acompanhar resposta, continuar a mesma conversa, cancelar e desconectar. Provar destino e continuidade com marcador aleatório sem dados reais.

- [ ] **A9.5** Cenários adversos incluem modo avião, bateria restrita, processo encerrado, permissão negada e revogada, canal silenciado, troca de tema, fonte grande, TalkBack, teclado externo, split screen, conta expirada, provedor indisponível e resposta parcial. Conferir consumo em repouso, ausência de polling contínuo e liberação de janelas.

- [ ] **A9.6** Registrar em docs/qa/android/ por build SHA, aparelho/API, passos, esperado, obtido, evidência sanitizada e PASS, FAIL, BLOCKED ou NOT_RUN. Separar login, melhoria, conversa, ferramentas e cancelamento por provedor. Comparar capturas com kit e obter aceite do dono para design e ergonomia.

- [ ] **A9.7** Entregar APK de teste com checksum e notas de limitações. Validar atualização preservando preferências e opção de desligar overlay. Não publicar nem assinar com chave de produção sem autorização. Em regressão desativar recurso afetado sem apagar histórico.

- [ ] **A9.8** Com PC desligado, abrir um projeto descartável pelo balão, solicitar correção e teste, revisar diferenças, executar verificação compatível, rejeitar uma ação e conferir ausência de efeitos. Validar envio e PR apenas em repositório autorizado. Reportar separadamente edição, execução e GitHub. Repetir o cenário CPA4a com troca de autonomia pelo balão antes do push e conferir o padrão de uma nova sessão.

- [ ] **A9.9** Validar no balão o destino efetivo para Melhorar e Agente, alteração do modelo por projeto, isolamento de contas, reserva atingida, cota ausente e recusa do fallback. Comparar o simulador de A4c com a decisão efetiva na mesma versão da regra. Registrar por provedor quais recursos foram comprovados em conta real.

- [ ] **A9.10** Repetir o mesmo caso sintético pelo balão, seleção, compartilhamento e teclado. Registrar disponibilidade por aplicativo, se houve retorno editável e se o original foi preservado ao cancelar. Repetir com teclado opcional desativado para os outros três caminhos.

- [ ] **A9.11** No aparelho, capturar duas telas sintéticas e importar uma página de PDF. Ocultar um dado, reordenar, revisar e perguntar sobre o fluxo. Verificar cancelamento, OCR offline e rejeição de imagens por modelo textual. Registrar análise multimodal real por provedor, sem inferir sucesso a partir do OCR.

- [ ] **A9.12** Retomar pelo balão uma sessão salva após reiniciar, conferir a tarefa pendente e revisar o resumo em outro agente. Testar recusa, prazo vencido, modo privado e remoção de documento vinculado sem alterar o original. Verificar busca e favoritos após cada operação.

- [ ] **A9.13** Com PC desligado, seguir uma issue até a PR, revisar o diff, acompanhar uma falha e a correção no CI, invalidar auditoria após novo commit e preparar um changelog. Conferir isolamento entre contas. Separar evidências de autorização, merge, rascunho e publicação. Registrar operações não autorizadas como NOT_RUN.

- [ ] **A9.14** Em projeto descartável e com o PC desligado, iniciar enxame pelo balão, executar implementação e escrita de testes em paralelo, recolher, reabrir e recusar uma ação. Integrar propostas, testar a revisão conjunta e obter auditoria independente. Registrar IDs, horários e revisão final. Fila sequencial, simulação ou autorrevisão não comprovam paralelismo e auditoria reais.

- [ ] **A9.15** Importar skill local e pelo GitHub, comparar revisões, configurar um agente de revisão e acioná-lo pelo balão e pelo enxame. Confirmar que a revisão em uso não muda durante a tarefa, que o perfil não amplia permissões e que scripts importados não rodam automaticamente. Registrar limitações por origem.

- [ ] **A9.16** Importar configuração sem iniciar serviços, conectar um servidor MCP autorizado e testar leitura pelo balão. Negar escrita a um auditor, revogar acesso durante a tarefa e verificar histórico privado. Registrar por servidor versão, autenticação, transporte, descoberta e operação real. Avaliar execução local separadamente com PC desligado.

- [ ] **A9.17** Validar as cinco áreas com dados integrados. Durante uma resposta, expandir do balão, trocar de área, redimensionar e voltar. Confirmar sessão e rascunho preservados, uma única requisição e retorno correto. Repetir com TalkBack, fonte ampliada e ambos os temas.

- [ ] **A9.18** Testar balão com menu radial e lista, gestos personalizados, painel redimensionado e agentes reais quando disponíveis. Verificar foco, contador, aprovação pendente, ocultação temporária, retorno e restauração dos padrões. Distinguir suporte por aplicativo de ocultação manual.

- [ ] **A9.19** Conferir que o aplicativo não solicita RECORD_AUDIO nem oferece captura, comandos de voz ou síntese de respostas. Preservar compatibilidade com TalkBack e entradas de texto do sistema.

- [ ] **A9.20** Configurar prazos diferentes, proteger favoritos, atingir o limite e executar limpeza seletiva. Validar A4l com arquivos sintéticos em aparelho, incluindo cancelamento, originais intactos e modo privado.

- [ ] **A9.21** Comparar as implementações com o [catálogo Android](../../design/android/TELAS.md) e os quatro GIFs da V2 aprovada em D23. Anotar por tela, tema e fluxo as diferenças, testes de acessibilidade e aceite visual humano, sem confundir protótipo com app real.

## Aceite CPA9

Testar com o PC desligado e conexão móvel. Exigir ao menos um agente real funcionando no celular e validar todos os conectores oferecidos. Avaliar os três provedores. Incompatibilidade comprovada e sinalizada na interface é aceita por D3. Teste pendente não prova incompatibilidade. Entrega parcial deve identificar quais requisitos faltam. Simuladores de provedor, login isolado ou captura de tela não comprovam integração.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A9.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
