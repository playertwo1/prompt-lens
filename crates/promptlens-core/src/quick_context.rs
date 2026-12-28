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
