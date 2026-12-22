# E3 — Projetos e Google Drive no Android

**Estado** · Código pronto, aceite real BLOCKED ([evidências](../../qa/evolucao-v1/E3.md)) · **Checkpoint** CPE3 · [Índice](../EVOLUCAO-V1.md) · [Decisões e fontes](BASE.md)

**Resultado esperado** — Vincular documentos autorizados a um projeto.

**Pré-requisito** — CPE2 aprovado com evidência.

**Onde trabalhar** — ProjectRepository, ProjectStore, SafProjectTreeBackend, ProjectComponents e PayloadBuilder. Manter a pasta local utilizável sem conta Google. [Arquivos](../../design/android/escuro/14.png).

## Fatias em ordem

- [ ] **E3.1 · Conta e consentimento** — Registrar cliente Android por applicationId e certificado. Usar autorização Google incremental e seleção oficial de arquivos com drive.file quando suportado. Validar o seletor e o escopo no aparelho antes de expandir acesso. SAF continua como importação manual separada.

- [ ] **E3.2 · Vínculo** — Persistir projeto, conta opaca, fileId, tipo, nome, revisão e última leitura. Permitir múltiplas fontes, trocar e desvincular sem apagar originais. Usar tokens de curta duração pelo SDK, nunca em dados do projeto.

- [ ] **E3.3 · Leitura verificável** — Baixar texto e exportar Docs para texto quando permitido. Marcar tipo incompatível, arquivo removido, item compartilhado sem acesso, limites e truncamento. Comparar revisão antes de reutilizar cache isolado e protegido.

- [ ] **E3.4 · Contexto** — Mostrar origem, data, seleção de trechos, mascaramento e orçamento no editor, conversa e plano do enxame. Conteúdo externo é dado sem autoridade para conceder ferramentas. Confirmar envio por destino.

- [ ] **E3.5 · Recuperação** — Sem rede indicar idade da cópia e pedir escolha para usá-la. Em 401 renovar uma única vez. Em revogação bloquear cache para envio e oferecer reconectar ou desvincular. Preservar conversa e pasta.

## Telas de referência

<a href="telas/escuro/A08.png"><img src="telas/escuro/A08.png" width="310" alt="Fontes do projeto · escuro"></a> <a href="telas/claro/A08.png"><img src="telas/claro/A08.png" width="310" alt="Fontes do projeto · claro"></a>

[Comparar temas](TELAS.html#A08) · [Galeria completa](GALERIA.md) · [Diagrama do fluxo](referencias/E3.svg)

| Tela proposta | Tema escuro | Tema claro |
|---|---|---|
| Fontes do projeto | [Abrir](telas/escuro/A08.png) | [Abrir](telas/claro/A08.png) |
| Seleção no Drive | [Abrir](telas/escuro/A09.png) | [Abrir](telas/claro/A09.png) |
| Prévia de contexto | [Abrir](telas/escuro/A10.png) | [Abrir](telas/claro/A10.png) |

## Aceite CPE3

- [ ] Vincular um Doc de teste ao Atlas, reiniciar, editar na origem e verificar a nova revisão no contexto aprovado.
- [ ] Boreal não enxerga o vínculo. Revogar permissão e constatar zero envio de cópia revogada.
- [ ] Validar consentimento real com conta de teste e registrar escopos sem token.

Registrar em `docs/qa/evolucao-v1/E3.md` o SHA, plataforma, perfil descartável, comando ou roteiro, esperado, observado e evidência por fatia. Separar PASS, FAIL e NOT_RUN. Falha obrigatória ou teste real ausente mantém CPE3 aberto. Ocultar identificadores e segredos. Para recuar, desativar a nova entrada, conservar dados e confirmar a leitura do formato anterior.
