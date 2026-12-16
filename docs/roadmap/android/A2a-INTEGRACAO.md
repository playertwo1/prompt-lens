# A2a — Seleção, compartilhamento e balão

[Índice](../V2-ANDROID.md) · [D5 e D10](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A2. Integrar com A3 quando disponível. Referências do Android para [processamento de texto](https://developer.android.com/reference/android/content/Intent#ACTION_PROCESS_TEXT) e [recebimento de conteúdo](https://developer.android.com/training/sharing/receive).

## Trabalho em ordem

- [ ] **A2a.1** Definir uma entrada comum com origem, identificador de operação, texto e ações de retorno disponíveis. Separar a importação do rascunho em curso. Se já houver edição, oferecer abrir em novo rascunho, inserir ou cancelar. Nunca sobrescrever em silêncio.
- [ ] **A2a.2** Registrar Activity para ACTION_PROCESS_TEXT, CATEGORY_DEFAULT e text/plain. Validar ação, tipo, tamanho e EXTRA_PROCESS_TEXT. Tratar como somente leitura se EXTRA_PROCESS_TEXT_READONLY estiver ausente. Descartar formatação ativa. Não aceitar instruções externas para enviar, escolher conta ou executar ferramentas.
- [ ] **A2a.3** Em seleção editável, abrir painel compacto com original, modo e destino. Após Melhorar, mostrar prévia e oferecer Substituir, Copiar ou Cancelar. Só ao confirmar, retornar RESULT_OK com EXTRA_PROCESS_TEXT. Em cancelamento retornar RESULT_CANCELED. O aplicativo de origem decide se aplica o texto. Em somente leitura, ocultar Substituir.
- [ ] **A2a.4** Reutilizar ACTION_SEND de A2 para receber texto pelo menu Compartilhar. Não pressupor vínculo com um campo editável. Oferecer Copiar ou Compartilhar resultado. Tratar entrada vazia, reabertura e rotação sem duplicar importações ou chamadas.
- [ ] **A2a.5** No balão disponibilizar Colar, Melhorar, Editar, Copiar e Enviar ao agente. Ler a área de transferência apenas ao tocar em Colar, se permitido. Explicar como usar seleção ou teclado quando o usuário quiser substituir. Seleção e compartilhamento funcionam com overlay desligado.
- [ ] **A2a.6** Reutilizar filtros e prévia de A2 e destino de A4b. Não enviar ao abrir. Não anexar automaticamente arquivos do projeto ao texto externo. Não publicar a mensagem no app de origem. Se o retorno expirar, preservar o resultado para cópia por gesto enquanto o painel estiver aberto.

## Aceite CPA2a

Em app de teste criar campo editável, texto somente leitura e origem que ignora o retorno. Selecionar apenas “revisar” em “Antes 👋 revisar depois”. Confirmar que prefixo e sufixo permanecem no campo compatível. Testar cancelamento, conteúdo inválido, abertura com outro rascunho e ausência do menu. Registrar em docs/qa/android/A2a.md o que o app recebeu e o que a origem efetivamente aplicou.
