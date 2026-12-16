# A1a — Interface híbrida adaptativa

[Índice](../V2-ANDROID.md) · [D1, D2 e D17](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A1. Prototipar as rotas com dados sintéticos. Não aguardar contas reais para testar a navegação.

## Mapa das cinco áreas

| Área | Primeira ação | Destinos e estado a preservar |
|---|---|---|
| Início | Escrever e melhorar um prompt | Modo, anexos, seleção, resultado, ações rápidas e Continuar trabalho |
| Agentes | Abrir ou iniciar uma conversa | Conversas, enxames, tarefas, aprovações, sessão ativa e posição de leitura |
| Projetos | Escolher o projeto | Arquivos locais, GitHub, memória do projeto, branch e revisão |
| Biblioteca | Reutilizar um recurso | Prompts, skills, perfis personalizados, MCP, busca, favoritos e memória global |
| Configurações | Gerenciar o aplicativo | Contas, cotas, roteamento, aparência, balão, teclado, armazenamento e privacidade |

## Trabalho em ordem

- [ ] **A1a.1** Na abertura normal mostrar Início com o editor em destaque. Exibir ações rápidas abaixo e uma retomada quando houver sessão elegível. Sem conta, manter edição local e explicar como conectar ao solicitar IA. Não pedir permissões do balão, teclado ou captura na primeira abertura.
- [ ] **A1a.2** Centralizar rotas por ID estável. Agentes abre sessões, Biblioteca edita perfis e Configurações gerencia contas. Projetos → Memória e Biblioteca → Memória usam a mesma fonte de A4d com filtros distintos. Não criar cópias independentes dos mesmos registros.
- [ ] **A1a.3** Proposta de layout por largura útil da janela — abaixo de 600 dp, barra inferior e uma coluna. De 600 a 839 dp, navegação lateral compacta. A partir de 840 dp, lista e detalhe ou editor e resultado lado a lado quando couberem. Com texto ampliado, trocar para lista de destinos acessível se os rótulos não couberem. Recalcular após rotação, tela dividida e dobra.
- [ ] **A1a.4** Preservar a pilha de cada área ao alternar. Voltar fecha primeiro teclado ou painel transitório, depois detalhe e tela de origem. Em telas amplas, destacar o item aberto. Ao estreitar, conservar o detalhe atual. Nunca repetir uma chamada de IA por recriação da interface.
- [ ] **A1a.5** No balão de A3 manter apenas Melhorar e Agente, com indicador de pendência e ação Expandir. Expandir leva ao mesmo rascunho ou sessão na área correta. Retornar ao balão deve preservar revisão, posição de leitura e tarefa. Garantir um único editor ativo e uma única assinatura de eventos por operação.
- [ ] **A1a.6** Encaminhar notificações para a tarefa original após validar conta e projeto. Em item removido ou acesso revogado mostrar recuperação, sem abrir outra conta. Respeitar o retorno ao aplicativo chamador de A2a e ao campo de A2b. Não restaurar conteúdo privado após encerramento do processo.
- [ ] **A1a.7** Aplicar os tokens de A1, ícone original, Inter e JetBrains Mono. Usar tangerina nos controles ativos e no foco. Prever vazio, carregando, sem rede, parcial, erro, permissão negada e texto longo. Alvos mínimos de 48 dp, foco lógico, nomes acessíveis e alternativa visível a gestos. Respeitar redução de movimento.
- [ ] **A1a.8** Montar prévias claro e escuro em 320, 412, 600 e 840 dp, pt-BR e inglês. Exercitar fonte a 200%, TalkBack, paisagem, teclado aberto e redimensionamento durante uma resposta simulada. Anotar decisões visuais que divergirem das referências Stitch.

## Aceite CPA1a

Partir de Início, escrever um rascunho, consultar um projeto e uma skill e retornar sem perder texto. Ensaiar expansão, redimensionamento e retorno com painel simulado e apenas uma solicitação. Repetir no balão real após A3 e A4 em A9.17. Registrar em docs/qa/android/A1a.md capturas comparáveis, aparelho, dimensões, resultados e pendências. Separar revisão de prévias, validação física e aprovação visual do dono.
