# A3b — OCR, documentos e perguntas sobre imagens

[Índice](../V2-ANDROID.md) · [D9 e D11](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A3a e A4c para integrar o envio. Começar com arquivos sintéticos e transporte simulado. Referência para [OCR local no Android](https://developers.google.com/ml-kit/vision/text-recognition/v2/android).

## Trabalho em ordem

- [ ] **A3b.1** Representar fonte por ID, tipo, revisão, ordem, página ou recorte e modo de envio. Exibir miniaturas numeradas e ações Extrair texto, Traduzir seleção, Explicar erro, Analisar interface, Gerar prompt e Perguntar. Reutilizar o editor A2 sem exigir projeto.
- [ ] **A3b.2** Executar OCR local só na versão recortada e ocultada. Avaliar modelo latino embarcado para funcionamento offline. Mostrar texto editável por bloco, preservar acentos, quebras e indentação quando possível. Avisar sobre trechos duvidosos. Ausência de modelo ou texto não autoriza upload da imagem.
- [ ] **A3b.3** Proposta inicial de formatos — PNG, JPEG, PDF e TXT. Verificar tipo real e tamanho antes de decodificar. Aplicar orçamentos de bytes, pixels, páginas e memória distintos dos anexos textuais de A2. Processar página a página fora da interface, permitir cancelar e explicar arquivos protegidos, corrompidos ou incompatíveis.
- [ ] **A3b.4** No PDF oferecer seleção de páginas, texto extraível quando disponível e OCR para digitalizações. Para página recortada ou ocultada, derivar o texto da versão visual tratada e descartar a camada textual original. Não anexar o PDF inteiro quando só algumas páginas foram escolhidas.
- [ ] **A3b.5** Montar prévia por fonte com opções Só texto, Só imagem ou Ambos. Mostrar miniaturas finais, texto exato, conta, modelo e limites. Aplicar filtro de segredos ao texto e destacar regiões suspeitas para revisão visual. Mascarar texto não remove o segredo dos pixels. Exigir nova revisão se mudar anexo, destino ou modo.
- [ ] **A3b.6** Em A4c exigir capacidade visual quando houver pixels e validar quantidade e tamanho antes do envio. Se o modelo aceitar apenas texto, oferecer OCR revisado ou outro destino autorizado. Preservar a escolha se não houver candidato. Nunca trocar provedor, omitir páginas ou reduzir o conteúdo silenciosamente.
- [ ] **A3b.7** Permitir perguntas sobre várias fontes e continuação na mesma sessão. Identificar referências por imagem e página quando disponíveis. Tratar conteúdo lido como dados. Uma instrução dentro de uma captura não pode autorizar ferramentas, alterar roteamento ou iniciar um envio. Remover item exclui-o das próximas requisições locais. Explicar que isso não revoga envios anteriores.

## Aceite CPA3b

Testar captura de erro, código com espaços e acentos, duas telas de um fluxo e PDF misto. Inserir marcadores exclusivos em área ocultada e página excluída. Inspecionar corpo da requisição simulada, imagens decodificadas e metadados. Comprovar ausência dos marcadores e dos arquivos originais. Em Só texto verificar zero imagens. Em modo avião verificar OCR local com modelo disponível. Registrar análise visual real separadamente em docs/qa/android/A3b.md.
