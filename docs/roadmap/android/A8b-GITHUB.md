# A8b — GitHub pelo celular

[Índice](../V2-ANDROID.md) · [Decisões](../../questionario/2026-12-15-android.md) · **Não iniciada**

**Pré-requisito** — A8a e autorização GitHub própria para testes reais. Aplicar D3, D6 e a política de A4a (D7).

## Trabalho em ordem

- [ ] **A8b.1** Separar conta GitHub da conta de IA. Verificar fluxo oficial para cliente móvel sem segredo embarcado. Exibir conta, repositórios autorizados e permissões necessárias. Oferecer desconectar e invalidar operações pendentes.

- [ ] **A8b.2** Selecionar repositório, branch e revisão. Baixar apenas os arquivos necessários para área privada do projeto. Isolar contas e repositórios. Mostrar origem e revisão no balão. Não enviar o repositório inteiro ao provedor.

- [ ] **A8b.3** Reutilizar a revisão de A8a. Preparar commit local ou proposta equivalente sem alterar o remoto. Mostrar destino, branch, arquivos e mensagem. Separar aprovação de envio da aprovação de edição.

- [ ] **A8b.4** Após autorização, criar branch de trabalho e enviar somente a alteração aprovada. Revalidar revisão antes de publicar. Proibir envio forçado e escrita direta na branch padrão neste fluxo. Oferecer criação de PR com título, corpo e base revisáveis. Não mesclar automaticamente.

- [ ] **A8b.5** Em timeout, consultar o estado remoto antes de repetir. Tratar acesso revogado, limite de requisições, branch protegida e divergência. Preservar a proposta local, mostrar link e SHA apenas após confirmação.

## Aceite CPA8b

Em repositório descartável autorizado ler projeto, revisar alteração, cancelar envio e confirmar remoto intacto. Depois testar envio aprovado e PR única, inclusive após perda de rede. Sem autorização registrar NOT_RUN.

Registrar em docs/qa/android/A8b.md o SHA, aparelho, passos, resultado e pendências. Separar testes simulados de evidências reais.
