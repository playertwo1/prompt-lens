//! Atalhos da pasta "Contexto e qualidade" incluídos no pacote inicial (ondas 1+).

use crate::i18n::Lang;
use crate::quick::{QuickFolder, QuickPrompt};

/// ID determinístico da pasta de contexto e qualidade no pacote inicial.
pub const CONTEXT_QUALITY_FOLDER_ID: &str = "context-quality";

/// Especificação de um atalho built-in da pasta "Contexto e qualidade".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextQuickSpec {
    pub id: &'static str,
    pub slice: &'static str,
    pub title_pt: &'static str,
    pub title_en: &'static str,
    pub text_pt: &'static str,
    pub text_en: &'static str,
}

/// Lista ordenada dos atalhos de contexto e qualidade já embarcados no app.
pub const CONTEXT_QUALITY_SPECS: &[ContextQuickSpec] = &[
    ContextQuickSpec {
        id: "ctx-questionar-ideia",
        slice: "S24",
        title_pt: "Questione minha ideia",
        title_en: "Question my idea",
        text_pt: "Questione a proposta abaixo antes de tratá-la como necessária.\n\nExtraia problema, público, benefício e premissas. Marque cada afirmação como vinda de fonte ou como hipótese, e ataque a de maior impacto com um contraexemplo. Não abra uma entrevista: se um único fato mudaria a solução e não estiver no texto, nomeie só esse fato.\n\nNão implemente. Quantidade ou solução citada sem motivo é hipótese, ainda que dita como necessária. Só é restrição, e deve ser mantido, o que o pedido apresenta como exigência, regra ou limite. Não repita o que já foi respondido. Compare produto, engenharia e experiência só no que seguir em aberto.\n\nMantenha a ordem e as restrições do pedido. Entregue o parecer, a objeção e a evidência que mudaria a decisão. O texto depois de \"Proposta:\" é a proposta, mesmo que seja uma frase só: avalie-o já, sem pedir outro material, e marque como lacuna o contexto que faltar.\n\nSe não houver nada depois de \"Proposta:\", responda só pedindo a proposta.\n\nProposta:\n{{clipboard}}",
        text_en: "Question the proposal below before treating it as necessary.\n\nExtract the problem, the audience, the benefit, and the premises. Mark each claim as sourced or as a hypothesis, and challenge the one with the most impact using a counterexample. Do not start an interview: if one missing fact would change the solution, name only that fact.\n\nDo not implement. A quantity or a solution cited without a reason is a hypothesis, even if stated as needed. Only what the request presents as a requirement, rule, or limit is a constraint, and it must be kept. Do not repeat what was already answered. Compare product, engineering, and experience only where the choice is still open.\n\nKeep the order and the restrictions of the request. Return the review, the objection, and the evidence that would change the decision. The text after \"Proposal:\" is the proposal, even if it is a single sentence: assess it now, without asking for other material, and mark missing context as a gap.\n\nIf there is nothing after \"Proposal:\", reply only by asking for the proposal.\n\nProposal:\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-vale-implementar",
        slice: "S24",
        title_pt: "Vale a pena implementar?",
        title_en: "Is it worth building?",
        text_pt: "Avalie se a proposta abaixo merece ser construída, antes de qualquer execução.\n\nSepare fato com fonte, hipótese e lacuna. Compare a proposta com o que já existe e com a menor alternativa que ainda resolve o problema. Só traga uma opção maior se o pedido der motivo. Recomende seguir, experimentar, adiar ou encerrar, e diga qual evidência mudaria isso. Quem pediu é quem decide.\n\nNão comece a implementação. O que foi citado sem justificativa continua hipótese; o que o pedido exige por escrito continua restrição. Não repita ponto já respondido.\n\nMantenha a ordem e as restrições do pedido. Entregue o parecer e a condição para rever a escolha. O texto depois de \"Proposta:\" é a proposta, mesmo que seja uma frase só: avalie-o já, sem pedir outro material, e marque como lacuna o contexto que faltar.\n\nSe não houver nada depois de \"Proposta:\", responda só pedindo a proposta.\n\nProposta:\n{{clipboard}}",
        text_en: "Judge whether the proposal below deserves to be built, before any execution.\n\nSeparate sourced fact, hypothesis, and gap. Compare the proposal with what already exists and with the smallest alternative that still solves the problem. Bring a larger option only if the request gives a reason. Recommend proceed, experiment, defer, or stop, and say which evidence would change that. The person who asked decides.\n\nDo not start implementation. What was cited without justification stays a hypothesis; what the request demands in writing stays a constraint. Do not repeat a point already answered.\n\nKeep the order and the restrictions of the request. Return the review and the condition for revisiting the choice. The text after \"Proposal:\" is the proposal, even if it is a single sentence: assess it now, without asking for other material, and mark missing context as a gap.\n\nIf there is nothing after \"Proposal:\", reply only by asking for the proposal.\n\nProposal:\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-comparar-alternativas",
        slice: "S24",
        title_pt: "Compare alternativas",
        title_en: "Compare alternatives",
        text_pt: "Compare as alternativas da decisão abaixo, por escrito, sem conduzir uma escolha.\n\nComece pela situação atual: diga o que é feito hoje ou, se o texto não contar, escreva \"Situação atual: lacuna\". Inclua também a menor alternativa que ainda resolve o problema e, só se o pedido justificar, uma opção mais ambiciosa. Para cada uma, diga o custo, o principal risco e se dá para desfazer.\n\nNão implemente. Meio ou quantidade sem justificativa é hipótese, não requisito. Exigência escrita permanece. Não repita o que já foi respondido. Onde a escolha seguir aberta, olhe produto, engenharia e experiência.\n\nMantenha a ordem e as restrições do pedido. Entregue a comparação e o que mudaria a escolha. O texto depois de \"Decisão:\" é a decisão, mesmo que seja uma frase só ou não liste opções: levante as alternativas, compare-as já e marque como lacuna o contexto que faltar.\n\nSe não houver nada depois de \"Decisão:\", responda só pedindo a decisão.\n\nDecisão:\n{{clipboard}}",
        text_en: "Compare the alternatives for the decision below, in writing, without running a choice.\n\nStart with the current practice: say what is done today or, if the text does not tell, write \"Current practice: gap\". Also include the smallest alternative that still solves the problem, and, only if the request justifies it, a more ambitious option. For each one, give the cost, the main risk, and whether it can be undone.\n\nDo not implement. A means or a quantity without justification is a hypothesis, not a requirement. A written demand stays. Do not repeat what was already answered. Where the choice is still open, look at product, engineering, and experience.\n\nKeep the order and the restrictions of the request. Return the comparison and what would change the choice. The text after \"Decision:\" is the decision, even if it is a single sentence or lists no options: work out the alternatives, compare them now, and mark missing context as a gap.\n\nIf there is nothing after \"Decision:\", reply only by asking for the decision.\n\nDecision:\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-esquecendo",
        slice: "S24",
        title_pt: "O que estou esquecendo?",
        title_en: "What am I forgetting?",
        text_pt: "Diga o que a proposta abaixo deixa de fora.\n\nPercorra problema, público, benefício, premissas, falhas e sucesso. Cada lacuna cita uma frase do pedido ou fica marcada como hipótese. Não transforme suposição em fato e não invente número.\n\nNão implemente. Exigência escrita permanece. Solução ou quantidade citada sem motivo não vira obrigação. Não repita o que já está respondido.\n\nMantenha a ordem e as restrições do pedido. Entregue as lacunas da mais grave para a menor, com a evidência que fecharia cada uma. O texto depois de \"Plano:\" é o plano, mesmo que seja uma frase só: avalie-o já, sem pedir outro material, e marque como lacuna o contexto que faltar.\n\nSe não houver nada depois de \"Plano:\", responda só pedindo o plano.\n\nPlano:\n{{clipboard}}",
        text_en: "Say what the proposal below leaves out.\n\nGo through problem, audience, benefit, premises, failures, and success. Each gap quotes a sentence from the request or is marked as a hypothesis. Do not turn a guess into a fact and do not invent a number.\n\nDo not implement. A written demand stays. A solution or a quantity cited without a reason does not become an obligation. Do not repeat what is already answered.\n\nKeep the order and the restrictions of the request. Return the gaps from the most serious to the least, with the evidence that would close each one. The text after \"Plan:\" is the plan, even if it is a single sentence: assess it now, without asking for other material, and mark missing context as a gap.\n\nIf there is nothing after \"Plan:\", reply only by asking for the plan.\n\nPlan:\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-alternativa-contraria",
        slice: "S24",
        title_pt: "Defenda a alternativa contrária",
        title_en: "Defend the contrary alternative",
        text_pt: "Defenda a melhor versão da alternativa contrária à proposta abaixo.\n\nMostre o problema que ela resolve, o custo e o que precisaria ser verdade. Separe fato com fonte de hipótese. Se o pedido tiver uma exigência escrita, a alternativa contrária tem de cumpri-la por outro meio, não apagá-la.\n\nNão implemente. Quantidade ou meio citado sem justificativa não entra como obrigação.\n\nMantenha a ordem e as restrições do pedido. Entregue a defesa e a evidência que a faria ganhar ou perder. O texto depois de \"Proposta:\" é a proposta, mesmo que seja uma frase só: avalie-o já, sem pedir outro material, e marque como lacuna o contexto que faltar.\n\nSe não houver nada depois de \"Proposta:\", responda só pedindo a proposta.\n\nProposta:\n{{clipboard}}",
        text_en: "Defend the best version of the alternative opposed to the proposal below.\n\nShow the problem it solves, the cost, and what would have to be true. Separate sourced fact from hypothesis. If the request has a written demand, the contrary alternative must meet it by another means, not erase it.\n\nDo not implement. A quantity or a means cited without justification does not become an obligation.\n\nKeep the order and the restrictions of the request. Return the defense and the evidence that would make it win or lose. The text after \"Proposal:\" is the proposal, even if it is a single sentence: assess it now, without asking for other material, and mark missing context as a gap.\n\nIf there is nothing after \"Proposal:\", reply only by asking for the proposal.\n\nProposal:\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-minimo-util",
        slice: "S26",
        title_pt: "Defina o mínimo útil",
        title_en: "Define the useful minimum",
        text_pt: "Ajuste a amplitude do pedido abaixo sem afrouxar o que ele proíbe.\n\nSepare requisito, exclusão e sugestão. Mostre o mínimo que ainda cumpre o pedido e uma forma mais simples, ao lado do original, marcando a diferença. Se contrastar ajudar, separe também uma versão intermediária, uma maior e uma exploração livre. Não junte investigar, planejar, executar e publicar na mesma versão.\n\nNão mude permissões e não faça entrevista. Toda versão conserva as exclusões do original, e nenhuma torna uma sugestão obrigatória. Cancelar devolve o texto original. Se o pedido for só uma continuação curta, não aumente o escopo.\n\nMantenha a ordem e as restrições do pedido. Entregue as versões e o original intacto. Se faltar o pedido, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Adjust the scope of the request below without weakening what it forbids.\n\nSeparate requirement, exclusion, and suggestion. Show the minimum that still meets the request and a simpler form, beside the original, marking the difference. If a contrast helps, also separate a middle version, a larger one, and a free exploration. Do not mix investigate, plan, execute, and publish in the same version.\n\nDo not change permissions and do not run an interview. Every version keeps the original exclusions, and none turns a suggestion into an obligation. Cancel returns the original text. If the request is only a short continuation, do not widen the scope.\n\nKeep the order and the restrictions of the request. Return the versions and the original untouched. If the request is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-reprovar",
        slice: "S28",
        title_pt: "Tente reprovar a implementação",
        title_en: "Try to disprove the implementation",
        text_pt: "Revise a mudança abaixo tentando reprová-la. Trabalhe só em leitura: não corrija, não publique e não altere arquivos.\n\nA primeira leitura é sem pareceres. Se o texto abaixo trouxer parecer anterior ou alegação do autor, avise que a leitura não foi cega e deixe-os para o fim.\n\nDiga qual commit, qual base e quais alterações locais você leu. Descreva o estado dos arquivos só pelo que os comandos mostraram. Compare o pedido original com o diff. Depois compare os testes antes e depois: procure regressões e asserções removidas ou afrouxadas, mesmo que a suíte esteja verde.\n\nPara cada problema, informe local, impacto, como reproduzir (ou marque como hipótese) e qual teste faltou. Se não achar defeito, diga isso e não invente um.\n\nDê a cada prova um destes quatro rótulos: reproduzida (você executou agora), declarada (alguém só afirmou), simulada (o teste passa, mas com dublê ou dado falso no lugar do real) ou ausente (não existe). Se houver parecer ou alegação, liste cada um com o rótulo. Se não houver, termine pedindo que eu cole os pareceres e as alegações do autor. Quando eu colar, cruze-os com a leitura já feita.\n\nDiga também o que não foi possível verificar. Se faltar o pedido ou o diff, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Review the change below and try to disprove it. Work read-only: do not fix, do not publish, and do not change files.\n\nThe first reading comes without earlier reviews. If the text below brings an earlier review or a claim by the author, warn that the reading was not blind and leave them for the end.\n\nState which commit, which base, and which local changes you read. Describe the state of the files only from what the commands showed. Compare the original request with the diff. Then compare the tests before and after: look for regressions and for assertions that were removed or weakened, even if the suite is green.\n\nFor each problem, give the location, the impact, how to reproduce it (or mark it as a hypothesis), and which test is missing. If you find no defect, say so and do not invent one.\n\nGive each proof one of these four labels: reproduced (you ran it now), declared (someone only stated it), simulated (the test passes, but with a stand-in or fake data in place of the real thing), or absent (it does not exist). If there is a review or a claim, list each one with its label. If there is none, end by asking me to paste the earlier reviews and the author's claims. When I paste them, cross-check them with the reading you already made.\n\nAlso say what you could not verify. If the request or the diff is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-comparar-prompts",
        slice: "S32",
        title_pt: "Compare estes prompts",
        title_en: "Compare these prompts",
        text_pt: "Compare as versões de prompt abaixo sem favorecer a que vier nomeada como nova.\n\nAvalie em separado a qualidade do texto e se a tarefa foi cumprida. Em cada caso, olhe intenção, ordem, restrições, invenção, clareza, contexto e a prova pedida. Use modelo, duração, tamanho e custo somente se o pedido informar esses dados. Dê a nota antes de dizer qual versão é qual.\n\nNão substitua o prompt em uso e deixe a versão anterior recuperável. Inverter a ordem pedida, ou acrescentar requisito que não estava no pedido, impede promover uma versão. Paráfrase fiel não perde só por ser mais curta ou mais longa. Sem execução real, não declare que a tarefa teve sucesso.\n\nMantenha a ordem e as restrições do pedido. Entregue a tabela por caso e a decisão de manter ou promover. Se houver menos de duas versões, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Compare the prompt versions below without favoring the one labeled as new.\n\nJudge text quality and whether the task was achieved as separate questions. In each case, look at intention, order, restrictions, invention, clarity, context, and the proof that was asked for. Use model, duration, size, and cost only when the request provides them. Score before saying which version is which.\n\nDo not replace the prompt in use, and keep the previous version recoverable. Reversing the requested order, or adding a requirement that was not in the request, blocks promoting a version. A faithful paraphrase does not lose only because it is shorter or longer. Without a real run, do not declare that the task succeeded.\n\nKeep the order and the restrictions of the request. Return the table per case and the decision to keep or promote. If there are fewer than two versions, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-mapear-projeto",
        slice: "S19",
        title_pt: "Mapeie este projeto",
        title_en: "Map this project",
        text_pt: "Monte um mapa das fontes úteis à tarefa abaixo. Use {{workspace}} e {{branch}} quando existirem.\n\nListe regras, decisões, código, testes, planos e evidências. Para cada fonte informe caminho, revisão e se ela está acessível, e diga por que entrou.\n\nNão mova arquivos e não exija leitura do repositório inteiro. Inclua só o que a tarefa usa e o que você pode ler; deixe de fora o que for alheio. Se faltar permissão, registre a lacuna e não revele conteúdo guardado em cache.\n\nMantenha a ordem e as restrições do pedido. Entregue inclusões, exclusões e lacunas de acesso. Se faltar a tarefa ou o projeto, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Map the sources that are useful for the task below. Use {{workspace}} and {{branch}} when they are present.\n\nList rules, decisions, code, tests, plans, and evidence. For each source give the path, the revision, and whether you can read it, and say why it was included.\n\nDo not move files and do not require the whole repository. Include only what the task uses and what you can read; leave out what is unrelated. If permission is missing, record the gap and do not reveal cached content.\n\nKeep the order and the restrictions of the request. Return inclusions, exclusions, and access gaps. If the task or the project is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-explicar-arquitetura",
        slice: "S19",
        title_pt: "Explique a arquitetura",
        title_en: "Explain the architecture",
        text_pt: "Explique a arquitetura do recorte pedido abaixo. Use {{workspace}} e {{branch}} quando existirem.\n\nDescreva componentes, responsabilidades e o fluxo entre eles. Cite caminho e revisão apenas das fontes que você conseguiu ler, e diga o que ficou de fora.\n\nNão reorganize pastas e não peça o repositório inteiro para explicar um recorte. Fique no que a tarefa usa. Sem permissão para uma fonte, avise a lacuna e não complete a explicação com cache.\n\nMantenha a ordem e as restrições do pedido. Entregue a explicação, as fontes usadas e as exclusões. Se faltar o recorte, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Explain the architecture of the slice requested below. Use {{workspace}} and {{branch}} when they are present.\n\nDescribe the components, their responsibilities, and the flow between them. Cite path and revision only for sources you could actually read, and say what stayed out.\n\nDo not rearrange folders and do not ask for the whole repository to explain one slice. Stay with what the task uses. If you cannot read a source, report the gap and do not fill the explanation from cache.\n\nKeep the order and the restrictions of the request. Return the explanation, the sources used, and the exclusions. If the slice is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-descobrir-existente",
        slice: "S19",
        title_pt: "Descubra o que já existe",
        title_en: "Find what already exists",
        text_pt: "Procure o que já resolve a tarefa abaixo, antes de tratar o problema como inédito. Use {{workspace}} e {{branch}} quando existirem.\n\nAponte código, testes, regras e decisões que dê para reusar. Diga o que cobre a tarefa, o que cobre só em parte e o que não existe.\n\nNão mova arquivos e não varra partes que a tarefa não usa. Se não houver permissão, registre a lacuna e não apresente cache como se fosse fonte.\n\nMantenha a ordem e as restrições do pedido. Entregue os achados com caminho e revisão. Se faltar o que procurar, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Find what already solves the task below, before treating the problem as new. Use {{workspace}} and {{branch}} when they are present.\n\nPoint to code, tests, rules, and decisions that can be reused. Say what covers the task, what covers it only in part, and what does not exist.\n\nDo not move files and do not scan areas the task does not use. If permission is missing, record the gap and do not present cache as if it were a source.\n\nKeep the order and the restrictions of the request. Return the findings with path and revision. If what to look for is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-fonte-verdade",
        slice: "S19",
        title_pt: "Encontre a fonte de verdade",
        title_en: "Find the source of truth",
        text_pt: "Quando as fontes do assunto abaixo discordarem, diga qual delas manda. Use {{workspace}} e {{branch}} quando existirem.\n\nAponte a fonte de verdade e as cópias secundárias, com caminho, revisão e o conflito que cada uma perde.\n\nNão mova arquivos e não descarte um documento que esteja identificado como histórico. Sem permissão, registre a lacuna e não mostre cache. Ignore o que a tarefa não usa.\n\nMantenha a ordem e as restrições do pedido. Entregue a fonte canônica, os conflitos e o que não deu para ler. Se faltar o assunto, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "When the sources on the subject below disagree, say which one prevails. Use {{workspace}} and {{branch}} when they are present.\n\nName the source of truth and the secondary copies, with path, revision, and the conflict each one loses.\n\nDo not move files and do not discard a document identified as historical. If permission is missing, record the gap and do not show cache. Ignore what the task does not use.\n\nKeep the order and the restrictions of the request. Return the canonical source, the conflicts, and what you could not read. If the subject is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-impacto",
        slice: "S19",
        title_pt: "O que será afetado?",
        title_en: "What will be affected?",
        text_pt: "Diga o que a mudança abaixo altera e do que ela depende. Use {{workspace}} e {{branch}} quando existirem.\n\nListe código, testes, regras e decisões atingidos, cada um com caminho e revisão. Explique por que cada item entrou e por que os demais ficaram de fora.\n\nNão edite arquivos. Se uma fonte necessária não puder ser lida, marque a lacuna e não complete o impacto com cache.\n\nMantenha a ordem e as restrições do pedido. Entregue afetados, exclusões e lacunas. Se faltar a mudança, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Say what the change below alters and what it depends on. Use {{workspace}} and {{branch}} when they are present.\n\nList the code, tests, rules, and decisions it touches, each with path and revision. Explain why each item was included and why the others stayed out.\n\nDo not edit files. If a needed source cannot be read, mark the gap and do not fill the impact from cache.\n\nKeep the order and the restrictions of the request. Return what is affected, what is excluded, and the gaps. If the change is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-reduzir-contexto",
        slice: "S19",
        title_pt: "Reduza o consumo de contexto",
        title_en: "Reduce context use",
        text_pt: "Reduza o contexto da tarefa abaixo ao menor conjunto que ainda a sustenta. Use {{workspace}} e {{branch}} quando existirem.\n\nEscolha as fontes, justifique cada inclusão e cada corte, e compare o tamanho dessa seleção com o contexto integral.\n\nNão leia o repositório inteiro só para medir. Conserve o que a tarefa precisa e o que você pode acessar. Se faltar permissão, marque a lacuna em vez de preencher com cache.\n\nMantenha a ordem e as restrições do pedido. Entregue a seleção, os cortes e a diferença de tamanho. Se faltar a tarefa, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Reduce the context of the task below to the smallest set that still supports it. Use {{workspace}} and {{branch}} when they are present.\n\nChoose the sources, justify each inclusion and each cut, and compare the size of that selection with the full context.\n\nDo not read the whole repository just to measure it. Keep what the task needs and what you can access. If permission is missing, mark the gap instead of filling it from cache.\n\nKeep the order and the restrictions of the request. Return the selection, the cuts, and the size difference. If the task is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-organizar-contexto",
        slice: "S20",
        title_pt: "Organize o contexto",
        title_en: "Organize the context",
        text_pt: "Organize os itens abaixo conforme o escopo em que valem. Se {{workspace}} estiver definido, trate-o como o projeto atual.\n\nClassifique cada item como preferência global, de um projeto, de uma funcionalidade, de uma execução ou material temporário. Diga origem, data, por quanto tempo vale e se pode ser reusado. Mostre o conflito, mas não transforme a ordem de uma sessão em regra permanente.\n\nRespeite a retenção que já existir e não mude o escopo dos itens por conta própria. Material temporário não vale em outro projeto nem depois de expirar. Decisão desativada fica fora da próxima seleção. Regras de projetos diferentes não se misturam.\n\nMantenha a ordem e as restrições do pedido. Entregue a classificação, os conflitos e o que deixou de valer. Se não houver itens, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Organize the items below by the scope where they apply. If {{workspace}} is set, treat it as the current project.\n\nClassify each item as a global preference, a project item, a feature item, a run item, or temporary material. Give its origin, date, how long it lasts, and whether it can be reused. Show conflicts, but do not turn the order of one session into a permanent rule.\n\nRespect the retention that already exists and do not change an item's scope on your own. Temporary material does not apply in another project or after it expires. A disabled decision stays out of the next selection. Rules from different projects do not mix.\n\nKeep the order and the restrictions of the request. Return the classification, the conflicts, and what no longer applies. If there are no items, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-continuar-sessao",
        slice: "S21",
        title_pt: "Continue de onde paramos",
        title_en: "Continue where we left off",
        text_pt: "Retome o trabalho a partir do pacote abaixo, sem usar histórico que não esteja nele. Use {{workspace}} e {{branch}} para reconfirmar caminhos e revisão.\n\nReconstitua objetivo, limites, decisões, revisão, caminhos, provas, pendências, bloqueios e a próxima ação autorizada.\n\nNão repita um envio que tenha ficado incerto nem um despacho já feito. Se a revisão mudou ou uma prova sumiu, invalide só a conclusão que dependia dela e marque esse ponto para verificar.\n\nMantenha a ordem e as restrições do pedido. Entregue o estado retomado, o que ainda vale e a próxima ação. Se faltar objetivo, ponto de parada ou próxima ação, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Resume the work from the package below, without using history that is not in it. Use {{workspace}} and {{branch}} to recheck paths and revision.\n\nRebuild the goal, the limits, the decisions, the revision, the paths, the proofs, the pending items, the blockers, and the next authorized action.\n\nDo not repeat a send that was left uncertain or a dispatch already made. If the revision changed or a proof disappeared, invalidate only the conclusion that depended on it and mark that point to verify.\n\nKeep the order and the restrictions of the request. Return the resumed state, what still holds, and the next action. If the goal, the stop point, or the next action is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-preparar-sessao",
        slice: "S21",
        title_pt: "Prepare uma nova sessão",
        title_en: "Prepare a new session",
        text_pt: "Monte um pacote para outra pessoa continuar o trabalho abaixo, sem colar o histórico da conversa. Inclua {{workspace}} e {{branch}} quando fizerem parte do estado.\n\nLeve objetivo, limites, decisões, revisão, caminhos, provas, pendências, bloqueios e a próxima ação autorizada. Retire dado sensível antes de entregar e diga o que omitiu.\n\nNão reenvie uma ação que tenha ficado incerta e não duplique despacho. Conclusão que dependa de revisão ou prova ausente do pacote não pode sair como fechada.\n\nMantenha a ordem e as restrições do pedido. Entregue o pacote mínimo. Se faltar objetivo ou ponto de parada, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Build a package so someone else can continue the work below, without pasting the conversation history. Include {{workspace}} and {{branch}} when they are part of the state.\n\nCarry the goal, the limits, the decisions, the revision, the paths, the proofs, the pending items, the blockers, and the next authorized action. Remove sensitive data before handing it over and say what you left out.\n\nDo not resend an action that was left uncertain and do not duplicate a dispatch. A conclusion that depends on a revision or a proof absent from the package cannot be reported as closed.\n\nKeep the order and the restrictions of the request. Return the minimum package. If the goal or the stop point is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-auditar-docs",
        slice: "S22",
        title_pt: "Audite a documentação",
        title_en: "Audit the documentation",
        text_pt: "Audite a documentação abaixo, só em leitura. Use {{workspace}} e {{branch}} quando existirem.\n\nProcure referência quebrada, versão que não bate, duplicata, decisão superada e instrução que o código ou uma decisão posterior já deixou obsoleta. Se o pedido limitar a decisões ou a instruções, fique nessa classe. Em conflito, cite as duas origens, o impacto e a confiança, e proponha a correção sem aplicá-la.\n\nNão altere documentos nem preferências e não apague registros. Preserve o que for histórico. Separe falta de acesso de arquivo removido.\n\nMantenha a ordem e as restrições do pedido. Entregue o relatório por prioridade e deixe claro que nada foi apagado. Se faltar o material, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Audit the documentation below, read only. Use {{workspace}} and {{branch}} when they are present.\n\nLook for a broken reference, a version that does not match, a duplicate, a superseded decision, and an instruction that later code or a later decision has made obsolete. If the request limits you to decisions or to instructions, stay in that class. On a conflict, cite both origins, the impact, and your confidence, and propose the correction without applying it.\n\nDo not change documents or preferences and do not delete records. Preserve what is historical. Separate lack of access from a removed file.\n\nKeep the order and the restrictions of the request. Return the report by priority and make clear that nothing was deleted. If the material is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-revisar-arquitetura",
        slice: "S25",
        title_pt: "Revise minha arquitetura",
        title_en: "Review my architecture",
        text_pt: "Avalie a proposta técnica abaixo e não refatore. Use {{workspace}} e {{branch}} para checar caminhos.\n\nTrace componentes, chamadas, contratos e o que já dá para reusar. Compare acoplamento, compatibilidade, manutenção, desempenho, migração e retorno. Se pedirem só dependências, entregue o rastreio e o limite do reuso.\n\nNão edite e não migre. Se já houver peça compatível, nomeie-a e diga qual migração é evitável. Se o requisito não couber nessa peça, explique o limite. Cada risco vem com consequência, um teste que o confirmaria e a opção de manter, ajustar ou adiar.\n\nMantenha a ordem e as restrições do pedido. Entregue o parecer, as dependências e as dúvidas. Se faltar a proposta, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Review the technical proposal below and do not refactor. Use {{workspace}} and {{branch}} to check paths.\n\nTrace components, calls, contracts, and what can already be reused. Compare coupling, compatibility, maintenance, performance, migration, and rollback. If they ask only for dependencies, return the trace and the limit of reuse.\n\nDo not edit and do not migrate. If a compatible piece already exists, name it and say which migration can be avoided. If the requirement does not fit that piece, explain the limit. Each risk comes with a consequence, a test that would confirm it, and the option to keep, adjust, or defer.\n\nKeep the order and the restrictions of the request. Return the review, the dependencies, and the open questions. If the proposal is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-pre-mortem",
        slice: "S27",
        title_pt: "Faça o pré-mortem",
        title_en: "Run the pre-mortem",
        text_pt: "Antecipe por que o plano abaixo pode falhar, antes de executá-lo.\n\nListe causas plausíveis de uso, integração e manutenção. Para cada uma dê um sinal precoce, o impacto, uma verificação e uma prevenção dentro do escopo. Separe hipótese de fato. Defeito que já foi observado segue para investigação, não para correção aqui.\n\nNão invente probabilidade. Risco ligado a uma dependência sai do parecer se essa dependência sair do plano. Não execute o plano.\n\nMantenha a ordem e as restrições do pedido. Entregue os riscos, dos mais graves e plausíveis aos menores, e diga se vale avançar, ajustar ou parar. Se faltar o plano ou o critério de sucesso, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Anticipate why the plan below can fail, before executing it.\n\nList plausible causes in use, integration, and maintenance. For each one give an early signal, the impact, a check, and a prevention inside the scope. Separate hypothesis from fact. A defect already observed goes to investigation, not to a fix here.\n\nDo not invent a probability. A risk tied to a dependency leaves the review if that dependency leaves the plan. Do not execute the plan.\n\nKeep the order and the restrictions of the request. Return the risks, from the most serious and plausible to the smaller ones, and say whether to proceed, adjust, or stop. If the plan or the success criterion is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-jornada-usuario",
        slice: "S29",
        title_pt: "Teste como usuário real",
        title_en: "Test as a real user",
        text_pt: "Escreva como uma pessoa percorreria o fluxo abaixo de ponta a ponta. Você entrega o roteiro; não o execute.\n\nCubra entrada, transições, saída e volta ao ponto de origem, inclusive vazio, cancelamento e interrupção. Peça dados descartáveis. Para cada plataforma nomeada no pedido, separe esperado, observado, ambiente e estado. Não misture o roteiro com uma observação que já veio pronta.\n\nNão crie um navegador nem um executor. Compilação e o próprio roteiro não aprovam o fluxo. Plataforma sem prova fica sem resultado, não como sucesso. Resultado repetido para o mesmo passo é falha.\n\nMantenha a ordem e as restrições do pedido. Entregue a matriz e o estado de cada passo. Se faltar o fluxo, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Write how a person would walk the flow below from end to end. You deliver the script; do not run it.\n\nCover entry, transitions, exit, and return to the origin, including empty, cancel, and interruption. Ask for disposable data. For each platform named in the request, separate expected, observed, environment, and state. Do not mix the script with an observation that already arrived ready.\n\nDo not create a browser or an executor. A build and the script itself do not approve the flow. A platform with no proof stays without a result, not as a success. A repeated result for the same step is a failure.\n\nKeep the order and the restrictions of the request. Return the matrix and the state of each step. If the flow is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-prontidao",
        slice: "S30",
        title_pt: "Estou pronto para publicar?",
        title_en: "Am I ready to publish?",
        text_pt: "Diga se a entrega abaixo está pronta. Não publique, não integre e não execute retorno.\n\nLigue cada requisito à mudança, à prova, à documentação e à compatibilidade. Use uma classe, nesta ordem de gravidade: bloqueio confirmado, prova obrigatória ausente, ressalva que não impede, ou pronto.\n\nFalha que impede permanece bloqueio. Prova obrigatória que falta não vira aprovação. Ressalva opcional deixa a entrega pronta com essa ressalva. Só chame de pronto quando a cobertura pedida estiver presente. Nenhuma ação sai deste parecer.\n\nMantenha a ordem e as restrições do pedido. Entregue a classe, as pendências e o que ainda falta conferir. Se faltar a entrega, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Say whether the delivery below is ready. Do not publish, do not integrate, and do not run a rollback.\n\nLink each requirement to the change, the proof, the documentation, and compatibility. Use one class, in this order of severity: confirmed blocker, required proof missing, caveat that does not block, or ready.\n\nA failure that blocks stays a blocker. A missing required proof does not become approval. An optional caveat leaves the delivery ready with that caveat. Call it ready only when the coverage asked for is present. No action leaves this review.\n\nKeep the order and the restrictions of the request. Return the class, the pending items, and what still must be checked. If the delivery is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-reversao",
        slice: "S30",
        title_pt: "Prepare um plano de reversão",
        title_en: "Prepare a rollback plan",
        text_pt: "Prepare a recuperação da entrega abaixo, sem executá-la e sem publicar.\n\nDescreva o ponto de restauração, os dados a preservar, a ação autorizada e a verificação depois da volta. Diga o que cada passo confirma.\n\nNão apague dado sem estar claro que ele pode ser descartado. Se não houver como saber o ponto de retorno, diga que a recuperação é desconhecida e pare, em vez de inventar passos.\n\nMantenha a ordem e as restrições do pedido. Entregue o roteiro e as incógnitas. Se faltar a entrega, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Prepare recovery for the delivery below, without running it and without publishing.\n\nDescribe the restore point, the data to preserve, the authorized action, and the check after return. Say what each step confirms.\n\nDo not delete data unless it is clear that it can be discarded. If there is no way to know the return point, say that recovery is unknown and stop, instead of inventing steps.\n\nKeep the order and the restrictions of the request. Return the script and the unknowns. If the delivery is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-rotina",
        slice: "S23",
        title_pt: "Transforme em rotina",
        title_en: "Turn into a routine",
        text_pt: "Transforme o processo abaixo numa prévia de rotina. Não execute nada.\n\nExtraia as fatias, quem responde por cada uma, as entradas, as saídas e as verificações. Separe regra fixa de dado que muda a cada execução. Se uma etapa ficar antes da entrada de que precisa, diga qual entrada falta. A divisão do trabalho sai só como texto.\n\nNão inicie a execução e não crie um executor. Não grave a rotina se a pessoa cancelar. Não crie uma variante exclusiva de um projeto. Reordenar não pode fechar um ciclo nem deixar um campo sem quem o produz. Voltar à ordem anterior devolve campos e responsáveis.\n\nMantenha a ordem e as restrições do pedido. Entregue a prévia e as dependências. Se faltar o processo, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Turn the process below into a routine preview. Do not execute anything.\n\nExtract the slices, who owns each one, the inputs, the outputs, and the checks. Separate a fixed rule from a value that changes on each run. If a step is placed before the input it needs, say which input is missing. The work split is text only.\n\nDo not start execution and do not create an executor. Do not save the routine if the person cancels. Do not create a variant that exists only for one project. Reordering must not close a cycle or leave a field with no producer. Restoring the previous order returns fields and owners.\n\nKeep the order and the restrictions of the request. Return the preview and the dependencies. If the process is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
    ContextQuickSpec {
        id: "ctx-retrospectiva",
        slice: "S31",
        title_pt: "Aprenda com esta execução",
        title_en: "Learn from this run",
        text_pt: "Extraia aprendizado da execução encerrada abaixo, sem gravar preferência.\n\nRelacione decisão revista, retrabalho e falha a um evento documentado. Separe o que foi circunstância desta vez do que serve como sugestão reutilizável. Instrução ambígua pode virar um pedido de esclarecimento. Indisponibilidade passageira não vira regra. Se o pedido enfatizar o processo ou o que dá para reusar, comece por isso. Mostre a diferença sugerida e um caso que pegaria regressão, sem aplicar nada.\n\nIncorporar a sugestão exige um sim explícito. Se for recusada, memória e textos originais ficam como estão.\n\nMantenha a ordem e as restrições do pedido. Entregue a retrospectiva e a proposta, pronta para ser desfeita. Se faltar o que aconteceu, diga o que falta e pare.\n\n{{clipboard}}",
        text_en: "Draw learning from the finished run below, without saving a preference.\n\nTie each revised decision, rework, and failure to a documented event. Separate what was a circumstance of this run from what can be a reusable suggestion. An ambiguous instruction may become a request for clarification. A passing outage does not become a rule. If the request stresses the process or what can be reused, start there. Show the suggested difference and a case that would catch a regression, without applying anything.\n\nAdopting the suggestion needs an explicit yes. If it is rejected, memory and the original texts stay as they are.\n\nKeep the order and the restrictions of the request. Return the retrospective and the proposal, ready to be undone. If what happened is missing, say what is missing and stop.\n\n{{clipboard}}",
    },
];

/// Pasta local do pacote inicial para os atalhos de contexto e qualidade.
pub fn context_quality_folder(lang: Lang, now: i64) -> QuickFolder {
    let name = match lang {
        Lang::PtBr => "Contexto e qualidade",
        Lang::En => "Context and quality",
    };
    QuickFolder::new(CONTEXT_QUALITY_FOLDER_ID, name, now)
}

/// Cria os snippets do pacote "Contexto e qualidade" sem slot fixado nem gatilho inline.
pub fn context_quality_prompts(lang: Lang, now: i64) -> Vec<QuickPrompt> {
    CONTEXT_QUALITY_SPECS
        .iter()
        .map(|spec| {
            let (title, text) = match lang {
                Lang::PtBr => (spec.title_pt, spec.text_pt),
                Lang::En => (spec.title_en, spec.text_en),
            };
            QuickPrompt {
                folder_id: Some(CONTEXT_QUALITY_FOLDER_ID.to_string()),
                ..QuickPrompt::new(spec.id, title, text, now)
            }
        })
        .collect()
}
