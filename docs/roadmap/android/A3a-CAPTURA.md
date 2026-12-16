# A3a — Captura pontual, recorte e ocultação

[Índice](../V2-ANDROID.md) · [D5 e D11](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A2 e A3. Conferir [MediaProjection](https://developer.android.com/media/grow/media-projection) e [janelas protegidas](https://developer.android.com/security/fraud-prevention/activities).

## Trabalho em ordem

- [ ] **A3a.1** No balão e na tela cheia oferecer Capturar tela, Escolher imagem e Abrir documento. Permitir importar pelo seletor do sistema mesmo sem permissão de overlay. Mostrar diferença entre capturar e enviar. Não iniciar captura ao abrir a conversa.
- [ ] **A3a.2** Ao tocar em Capturar, preservar rascunho e recolher o painel. Abrir a solicitação oficial em Activity visível. Permitir a escolha de uma janela quando o Android oferecer. Se cancelar, restaurar o painel original sem iniciar serviço nem criar anexo.
- [ ] **A3a.3** Após consentimento iniciar serviço de primeiro plano do tipo mediaProjection com permissões e notificação aplicáveis ao SDK. Registrar MediaProjection.Callback antes de criar o display virtual. Obter um quadro após ocultar as superfícies do PromptLens. Tratar redimensionamento e rotação. Nunca reutilizar token ou display de sessão encerrada.
- [ ] **A3a.4** Encerrar projeção assim que obtiver a imagem, antes da edição. Liberar imagem, leitor, superfície, display e serviço também em timeout, onStop, bloqueio da tela ou falha. Tornar a limpeza idempotente. Cada nova captura solicita novo consentimento. Não manter vídeo ou monitoramento em segundo plano.
- [ ] **A3a.5** Respeitar FLAG_SECURE. Se o resultado vier vazio ou parcial, mostrar prévia e explicar que a origem pode restringir a captura. Não atribuir causa definitiva a uma imagem escura. Oferecer cancelar ou selecionar material que o usuário já possua.
- [ ] **A3a.6** Criar editor com zoom, recorte livre, ocultação opaca, desfazer e confirmação. Aplicar transformações nas coordenadas da imagem original. Gerar cópia achatada sem camadas, EXIF ou miniatura original. Alterar o recorte invalida OCR, prévia e autorização anteriores.
- [ ] **A3a.7** Adicionar somente o resultado confirmado à lista ordenável da sessão. Permitir capturar de novo, reordenar, renomear e remover individualmente. Manter originais temporários privados fora da galeria e do backup. Descartar originais de trabalho após confirmação ou cancelamento. Remover temporários órfãos após interrupção.

## Aceite CPA3a

Capturar três telas sintéticas em sequência, alternar orientação e cancelar a quarta. Conferir ordem, ausência do balão e fim da projeção entre capturas. Testar origem protegida, interrupção pelo sistema e cancelamento com rascunho existente. Verificar que nenhum conteúdo foi enviado ao provedor. Registrar aparelho, SDK e evidências sem dados reais em docs/qa/android/A3a.md.
