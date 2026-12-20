# Roteiro de teste do APK (versão experimental)

Status: **NOT_RUN**. Ninguém executou este roteiro ainda.

**Atenção:** esta é uma versão experimental. A OpenAI pode recusar o login ou o uso da sua assinatura a qualquer momento, e nesse caso o app mostra uma mensagem e não funciona. Isso não é erro seu.

**O que anotar se algo falhar:** só o texto da mensagem que apareceu na tela. Nunca anote endereços de internet (URL), códigos ou senhas.

**Antes de começar:** use um aparelho Android com a tela em português. Tenha um navegador instalado e uma conta do ChatGPT à mão.

---

## 1. Instalar o APK

- Abra o arquivo `PromptLens-2.0.0-alpha01-teste.apk` e toque em **Instalar**.
- Se o aparelho pedir permissão para instalar de fonte desconhecida, autorize só para este passo.
- Abra o app pelo ícone **PromptLens**.

**Deve acontecer:** o app abre na tela **Início**, com a caixa de texto para escrever o prompt.
**Se falhar, anote:** a mensagem que apareceu na instalação ou ao abrir.

## 2. Conectar a conta do Codex

- Toque em **Ajustes** (último ícone da barra de baixo).
- Toque em **Contas e modelos**.
- Na seção **Codex (experimental)**, toque em **Conectar**.

**Deve acontecer:** abre o navegador com a página de entrada do ChatGPT, e a tela do app mostra "Aguardando o navegador".
**Se falhar, anote:** a mensagem que aparecer na tela do app.

## 3. Voltar do navegador

- Entre com a sua conta do ChatGPT no navegador e conclua o login.
- Volte ao app (toque em **PromptLens** na lista de apps recentes ou na notificação).

**Deve acontecer:** a conta do Codex aparece como conectada, com um nome e um status pronto.
**Se falhar, anote:** a mensagem da tela, por exemplo "O login não foi concluído" ou "Tempo esgotado".

## 4. Escolher conta e modelo em "Agente"

- Em **Contas e modelos**, no topo, confirme que o botão **Agente** está marcado.
- Toque na conta do Codex e depois toque em um modelo da lista.

**Deve acontecer:** a conta e o modelo ficam marcados.
**Se falhar, anote:** a mensagem da tela ou se a lista de modelos não apareceu.

## 5. Escolher conta e modelo em "Melhorar"

- Em **Contas e modelos**, toque em **Melhorar**.
- Escolha a conta do Codex e um modelo.

**Deve acontecer:** a escolha de **Melhorar** fica marcada, separada da escolha de **Agente**.
**Se falhar, anote:** a mensagem da tela.

## 6. Enviar uma conversa curta

- Toque em **Agentes** na barra de baixo e depois em **Nova conversa**.
- Escreva uma pergunta curta, por exemplo "Quanto é 2 + 2?", e toque em **Enviar**.

**Deve acontecer:** a sua mensagem aparece, depois a resposta do modelo aparece em texto.
**Se falhar, anote:** a mensagem de erro que aparecer embaixo da conversa.

## 7. Segunda mensagem

- Na mesma conversa, escreva "E se somar 3?" e toque em **Enviar**.

**Deve acontecer:** a resposta leva em conta a pergunta anterior.
**Se falhar, anote:** a mensagem da tela.

## 8. Cancelar uma resposta

- Envie outra mensagem, por exemplo "Escreva um texto longo sobre café".
- Enquanto a resposta estiver chegando, toque em **Cancelar resposta**.

**Deve acontecer:** a resposta para de chegar e a conversa mostra "Cancelada".
**Se falhar, anote:** a mensagem da tela.

## 9. Melhorar um prompt

- Volte à tela **Início**.
- Escreva um prompt simples, por exemplo "faça um resumo disto", e toque em **Melhorar prompt**.

**Deve acontecer:** aparece um texto melhorado, com a origem (nome da conta do Codex) embaixo.
**Se falhar, anote:** a mensagem da tela.

## 10. Balão sobre outro app

- Em **Ajustes**, ative o **Balão flutuante** e dê a permissão de sobreposição quando o aparelho pedir.
- Abra outro app, por exemplo o navegador.
- Toque no balão do PromptLens.

**Deve acontecer:** o editor abre sobre o outro app, com o campo para escrever o prompt.
**Se falhar, anote:** a mensagem que aparecer ou se o balão não apareceu.

## 11. Fechar e reabrir (a conta deve continuar)

- Feche o app pelo botão de apps recentes (deslize para cima ou toque no quadrado).
- Abra o PromptLens de novo, vá em **Ajustes** e depois em **Contas e modelos**.

**Deve acontecer:** a conta do Codex continua conectada, sem pedir login de novo.
**Se falhar, anote:** a mensagem que aparecer em **Contas e modelos**.

## 12. Desconectar

- Em **Contas e modelos**, na conta do Codex, toque em **Desconectar**.
- Toque em **Confirmar desconexão**.

**Deve acontecer:** a conta volta para "Desconectada", com o botão **Conectar**. Se o app disser que a revogação no ChatGPT não foi confirmada, isso é esperado.
**Se falhar, anote:** a mensagem da tela.

## 13. Recusar o login

- Toque em **Conectar** no Codex de novo.
- No navegador, feche a página sem entrar, ou toque em voltar.
- Volte ao app.

**Deve acontecer:** o app mostra uma mensagem de login não concluído, e a conta continua desconectada.
**Se falhar, anote:** a mensagem da tela.

## 14. Girar a tela com o login aberto

- Toque em **Conectar** no Codex.
- Com a página do navegador aberta, gire o aparelho para o lado (ou feche e abra o PromptLens de novo sem terminar o login).
- Volte ao app.

**Deve acontecer:** a espera pelo navegador continua, e o login pode ser concluído normalmente.
**Se falhar, anote:** a mensagem da tela.

---

Depois de tudo, anote para cada passo se passou, falhou ou não foi feito, e a mensagem de cada falha (só o texto). Registre o resultado na seção do roteiro em `A5.md`.
