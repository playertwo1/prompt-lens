# PromptLens Android · Guia visual para implementação

**Proposta para revisão do dono · D21 · 15/12/2026**. Os dados de Atlas, pessoas, cotas, permissões, testes e integrações são fictícios. Nenhuma imagem representa uma função já disponível no aparelho.

Abra a [galeria interativa](index.html) localmente no navegador, mantendo a pasta e o [ícone original](../../../../assets/promptlens-icon.png) nas posições do repositório. Escolha uma tela, alterne o tema ou selecione um fluxo e use Reproduzir fluxo. A galeria não precisa de servidor. Para comparar sem dependência de fontes instaladas, abra o [índice dos 122 PNGs](TELAS.md). Os GIFs mostram [editor](editor.gif), [balão](balao.gif) e [enxame](enxame.gif).

## Como usar em cada entrega

1. Leia o [índice Android](../../../roadmap/V2-ANDROID.md), a fatia em execução e as decisões aplicáveis. Localize abaixo os números do [catálogo](TELAS.md). Use o tema correspondente para comparar a hierarquia, o estado e a ação principal.
2. Implemente componentes em Compose com os tokens da seção seguinte. Use a mesma fonte de estado em tela cheia e na janela flutuante. Não incorpore o HTML em WebView nem use PNG como plano de fundo da interface.
3. A especificação da fatia rege comportamento, autorizações, falhas e aceite. Os atalhos da galeria ilustram navegação e alguns pulam operações intermediárias. O [kit de origem](../../stitch/stitch_promptlens_desktop_ui_kit/promptlens_design_system.md) e o [design do projeto](../../../../DESIGN.md) regem a identidade. Registrar qualquer divergência antes de alterar a referência.
4. Produza capturas Android com dados sintéticos equivalentes. Guarde em docs/qa/android/ a identificação da tela, build, dispositivo, tema, largura útil, escala de fonte e divergências. Separar comparação visual de funcionamento real. Não classificar estas propostas como aprovadas sem retorno do dono.

| Fatias | Referências | O que comparar |
|---|---|---|
| A1 e A1a | 01, 05, 13, 20, 25, 48, 50, 60–61 | Cinco áreas, ícone, tema, primeira abertura, janela ampla e texto maior |
| A2–A2b | 01–04, 21, 33–34, 51, 57 | Texto original, resultado, seleção, teclado e compartilhamento |
| A3 e A3c | 28, 35–42, 52–56 | Lente, menu, painel, gestos, estados e recusa de permissão |
| A3a e A3b | 31–32 | Recorte, ocultação e prévia do conteúdo selecionado |
| A4–A4c e A5–A7 | 05–07, 26–27, 43, 58–59 | Conta, roteamento, autonomia, falha e mudança de destino |
| A4d, A4e e A4l | 12, 19, 29–30, 49, 58 | Sessão privada, resumo, armazenamento e limpeza |
| A4f–A4k | 20–24, 46–47 | Biblioteca, perfis, versões e permissões MCP |
| A8–A8g | 13–18, 44–45 | Arquivos, GitHub, revisão, CI, branches e release |
| A8h–A8k | 08–11, 38–42 | Planejamento, progresso, intervenção e auditoria |

## Sistema visual Android

| Papel | Escuro | Claro | Uso |
|---|---|---|---|
| Fundo | #0B0B0D | #FAFAFA | Tela e painel |
| Navegação | #111114 | #F4F4F5 | Barra, trilho e bloco de código |
| Superfície | #17171C | #FFFFFF | Campo e resultado |
| Divisória | #27272F | #E4E4E7 | Separar linhas |
| Controle | #63636E | #76767F | Limite de entrada interativa sem foco |
| Texto | #F4F4F5 | #18181B | Leitura primária |
| Texto secundário | #A1A1AA | #52525B | Origem, horário e legenda |
| Ação / sobre ação | #FB923C / #0B0B0D | #9A3412 / #FFFFFF | Botão principal e seleção |
| Concluído | #34D399 | #065F46 | Visto e estado |
| Aprovação | #FBBF24 | #92400E | Exclamação e ação pendente |
| Erro | #F87171 | #B91C1C | Falha e remoção no diff |
| Atividade proposta | #70B9FF | #205CAD | Contador ativo do balão |

**Tipografia.** Usar Inter para interface e JetBrains Mono para código, versões e medidas. Proposta de escala em sp com tamanho/entrelinha — título 26/32 semibold, cabeçalho 19/26 semibold, editor 17/26 regular, corpo 14/21 regular, ação 14/20 semibold, legenda e código 12/18. Preservar redimensionamento do sistema. A galeria usa as fontes locais quando disponíveis.

**Geometria.** Proposta de grade de 4 dp, margens de 16–20 dp, intervalos de 8–12 dp, seções de 20–24 dp, cantos de campos de 16 dp e painel de 24 dp. Alvo mínimo de toque de 48 dp, inclusive quando o desenho for menor. A lente parte de 56 dp. Reservar a tangerina para indicar foco, destino ativo e ação principal. Não alterar o desenho da marca. O fundo em papel representa um aplicativo externo fictício.

**Composição.** Abaixo de 600 dp usar uma coluna. De 600 a 839 dp mover destinos para o trilho lateral. A partir de 840 dp avaliar dois painéis. A tela 60 compara editor e resultado. Quando faltar espaço, priorizar conteúdo e oferecer a outra área pela navegação. Os PNGs de 390 × 830 e 960 × 710 são referências de proporção. O rótulo curto Ajustes aponta para Configurações. A tela 61 é um estudo de hierarquia, não uma medição de escala Android.

## Componentes e movimento

| Componente | Referência | Comportamento proposto |
|---|---|---|
| Editor e chips | 01–04 | Contorno de foco, anexos removíveis, contador e uma ação primária |
| Cartão de revisão | 10, 16, 44 | Identificar destino e revisão antes de confirmar. Mudança de revisão invalida a confirmação |
| Indicador de trabalho | 09, 39, 51 | Barra determinada só com progresso observável. Pulso de 1,6 s e contador para agentes ativos |
| Menu radial | 36, 53 | Abrir para dentro em 250 ms. Trocar por lista com TalkBack ou pouco espaço |
| Painel flutuante | 37–38, 54 | Entrada em 280 ms e mudança de área em 300 ms. Preservar foco, seleção e sessão |
| Encaixe e fechamento | 55–56 | Seguir o dedo no produto. O GIF e a galeria ilustram posições. Cancelar o gesto não desliga o serviço |

As durações são propostas de referência. Aceitar interrupção e respeitar redução de movimento, substituindo animações por mudança direta com texto e símbolo. Os GIFs usam tempo condensado. Na galeria o clique na lente abre o menu para demonstração. Em produção aplicar o mapeamento de [A3c](../../../roadmap/android/A3c-PERSONALIZACAO.md), com toque simples para o editor e pressão longa para o menu.

## Conferência final

- [ ] Comparar tema claro e escuro, PT-BR e inglês, teclado aberto e fechado, navegação por gestos e recortes do aparelho.
- [ ] Validar 320 e 412 dp, paisagem, janela redimensionada, fonte a 200%, TalkBack e redução de movimento. Confirmar que a área tocável não coincide apenas com o ícone.
- [ ] Validar navegação, foco e retorno da tela externa sem perda do rascunho. O protótipo não implementa permissões, teclado real, inferência, acesso a arquivos nem autenticação.
- [ ] Anotar pedido de ajuste por número de tela e tema. Manter as versões candidatas até a decisão visual do dono.
