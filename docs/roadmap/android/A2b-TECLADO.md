# A2b — Teclado opcional e substituição segura

[Índice](../V2-ANDROID.md) · [D5 e D10](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A2a. Consultar [criação de IME](https://developer.android.com/develop/ui/views/touch-and-input/creating-input-method) e [InputConnection](https://developer.android.com/reference/android/view/inputmethod/InputConnection).

## Trabalho em ordem

- [ ] **A2b.1** Implementar InputMethodService com BIND_INPUT_METHOD e metadados próprios. Em Configurações explicar o acesso do teclado, como habilitar, selecionar, trocar e desativar. Oferecer acesso ao seletor do sistema. Nenhum outro fluxo pode exigir sua ativação.
- [ ] **A2b.2** Usar ícone e tokens de A1. Exibir ações Melhorar seleção, modo, destino e voltar ao teclado habitual. Apresentar original e prévia no próprio teclado, com rolagem, Cancelar e Substituir. Não abrir janela que roube o foco do editor durante a substituição.
- [ ] **A2b.3** Checar EditorInfo antes de ler. Bloquear ações de IA em senhas textuais, numéricas, visíveis e web e campos identificados como sensíveis. Respeitar restrições de aprendizado personalizado. Não registrar teclas, sugestões, texto circundante ou conteúdo em logs. Desativar histórico do teclado por padrão.
- [ ] **A2b.4** Somente após gesto explícito, obter a seleção pela conexão atual. Se vazia ou indisponível, orientar a selecionar o trecho ou usar o compartilhamento. Não importar o campo inteiro por conveniência. Exibir trecho sanitizado e destino antes do pedido. Aplicar D9 e impedir envio duplicado por toque repetido.
- [ ] **A2b.5** Associar a resposta à sessão de entrada, campo, revisão, seleção e operação. Invalidar ao reiniciar o editor, mudar de campo, alterar seleção ou encerrar a entrada. Ignorar respostas tardias. Não guardar uma conexão antiga para escrever depois.
- [ ] **A2b.6** Em Substituir, conferir novamente conexão, seleção e conteúdo. Se ainda corresponderem, aplicar commitText uma única vez. Não apagar o trecho antes da operação. Se o editor recusar ou o resultado for incerto, não repetir automaticamente. Oferecer cópia explícita quando seguro. Nunca disparar a ação de envio do campo.
- [ ] **A2b.7** Testar em editor nativo, Compose e WebView com texto multilinha, acentos e emojis. Simular resposta lenta, troca de aplicativo, processo interrompido, seleção alterada, campo protegido e conexão nula. Verificar com transporte simulado que digitação comum e campos bloqueados geram zero pedidos.

## Aceite CPA2b

Com o balão desligado, substituir só a seleção em campo compatível e voltar ao teclado habitual. Com ambos ligados, comprovar que uma ação gera um único pedido. Alterar a seleção durante a espera e demonstrar que a resposta antiga não modifica o campo. Registrar em docs/qa/android/A2b.md aparelho, editor, passos, chamadas e resultados usando dados sintéticos.
