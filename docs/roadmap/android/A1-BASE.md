# A1 — Aplicativo e identidade

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — levantamento inicial de A0. Reutilizar a base do ensaio de A0.4. Provas de hardware ou conta pendentes não impedem preparar a base e as prévias.

[Guia visual Android](../../design/android/README.md) · [Catálogo por tela e tema](../../design/android/TELAS.md). Comparar com o kit original antes de implementar.

## Trabalho em ordem

- [ ] **A1.1** Criar android/ independente do Cargo, com Gradle Wrapper versionado, Kotlin, Compose, módulo :app e variantes debug/release. Registrar versões compatíveis de JDK, SDK, AGP e Kotlin em android/README.md. Proposta inicial minSdk 26, compile/target estáveis vigentes. Validar identificador antes de assinar.

- [ ] **A1.2** Criar ui/theme e ui/components. Mapear DESIGN.md §2 para papéis claro/escuro. Fundo #0B0B0D/#FAFAFA, cartão #17171C/#FFFFFF, acento #FB923C/#9A3412, sobre acento #0B0B0D/#FFFFFF. Preservar Inter e JetBrains Mono com licenças. Desativar cor dinâmica por padrão.

- [ ] **A1.3** Partir de assets/promptlens-icon.png. Preservar proporções e desenho da lente. Gerar primeiro plano, fundo e recursos legados do launcher. Conferir recorte circular, quadrado arredondado, ícone do balão e silhueta monocromática de notificação. Manter .ico intacto.

- [ ] **A1.4** Implementar as referências Android V2 aprovadas em D23 com dados sintéticos. Usar Stitch 1, 2, 3, 8 e 15 para conferir a identidade original. Seguir A1a com Início, Agentes, Projetos, Biblioteca e Configurações. Em largura expandida usar lista e detalhe. Converter atalhos em ações com nome acessível e alvos de 48 dp. Aplicar insets e sp.

- [ ] **A1.5** Extrair LensPanel compartilhado. Pré-visualizar texto vazio, longo, erro e carregamento em 320 e 412 dp, paisagem e fonte 200%. Externalizar pt-BR e en. Testar tema do sistema e troca manual.

## Aceite CPA1

Build debug e lint passam. Anexar comparação lado a lado com o kit, inclusive ícone instalado. Registrar aprovação visual humana separadamente.

## Registro para quem continuar

Anotar SHA, caminhos alterados, comando ou roteiro reproduzível, resultado e pendências em docs/qa/android/A1.md. Vincular a evidência ao item concluído. Atualizar o índice ao fechar o aceite. Preservar dados reais e omitir segredos.
