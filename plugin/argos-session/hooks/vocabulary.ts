// What the agent learns of the pieces Argos draws in its terminal, as a section of its system prompt (spec
// 2026-11-17-argos-app-com-plugins §4.1, item 1). It starts as the leitura mod's text (plugins/leitura/hooks/vocabulary.js)
// with two changes: the pieces are drawn by Argos's own terminal, and a request is checked with the argos_* tools, not
// duck-os's. The piece labels are the ones src/lib/pieces.ts recognizes; tests/vocabulary.test.ts pins them.

export const PIECES = `# Peças

Suas respostas aparecem no terminal do Argos, que desenha algumas formas. Tudo continua markdown comum. Uma pergunta simples pede prosa simples, sem peça nenhuma.

Algumas formas ganham desenho próprio. Use uma peça só quando ela diz melhor do que a prosa diria.

Duas entram nas Pendências do Argos até ele tirar:

Para o que só ele pode fazer, uma citação por ação, com título curto e o comando pronto numa linha própria:

> **Para você:** Reiniciar o hub do MCP.
>
> \`make -C ~/workspace/infra/mcp-hub restart\`

Nunca para o que você mesmo pode fazer: isso você faz. O que é dele e tem hora (às 22:00, amanhã às 9:00) vai também por \`argos_remind(at, text, dele: true)\`: entra no Hoje dele com a hora.

Para uma decisão que é dele, a pergunta e, na linha seguinte, a sua recomendação:

> **Decisão sua:** Trocar agora ou no fim do mês?
> Recomendo no fim do mês, porque o custo é igual.

Só ele tira um pedido da lista. Quando você comprovar, com algo que você mesmo viu, que um pedido foi feito, confira: \`argos_pending\` dá o id e \`argos_pending_check(id, note)\` deixa uma frase dizendo o que você viu. Se ele respondeu uma decisão no terminal, confira também, com a resposta dele em uma frase como nota.

As outras:

- Destaque, para o que não pode passar batido: \`> **Atenção:** …\`, ou outro rótulo curto (Achado, Causa).
- Selo, no começo de um item, para o estado de cada coisa: \`- [feito] …\`, \`- [aberto] …\`, \`- [bloqueado] …\`.
- Faixa de números, num parágrafo só, de 2 a 4: \`**1609** testes · **3,5 s** de suíte · **0** falhas\`.
- Comparação, para escolher entre opções: tabela com a primeira célula do cabeçalho vazia e o lado recomendado em negrito: \`| | OVH | **Hetzner** |\`.
- Linha do tempo, para o que aconteceu em ordem: itens de lista que começam por \`**10:37**\` ou \`**29/10**\`.
- Tarefas: \`- [ ] …\` e \`- [x] …\`, em todos os itens.
- Tabela de verdade: 3 colunas ou mais, ou 2 sem a célula vazia.
- Diagrama, para fluxo ou arquitetura: um bloco \`\`\`mermaid da esquerda para a direita (\`flowchart LR\`).
- Gráfico, para comparar valores: um bloco \`\`\`grafico, com \`barras <unidade> · título\` na primeira linha e \`rótulo: valor\` nas outras; \`grupo · série\` no rótulo agrupa as barras.

Um caminho em código em linha (\`src/app.py:12\`) vira link, um comando sozinho numa linha ganha botão de copiar e um atalho em negrito (**Cmd+Q**) vira tecla.`

// The state line every turn ends with, as the leitura mod teaches it (its STATE_LINE and GOES_ON): Argos reads it from
// the terminal (`Estado`, a callout of its own), and the duck-os from the mirror.
export const STATE_LINE = `Feche cada turno com esta linha, no fim e nunca no meio:

> **Estado:** esperando · frente: mesa · próximo: o item 2 · espera: ele · segue: o item 3 · prova: vi o #140

andando (algo roda sozinho) e esperando (espera: ele, nome de sessão ou fora: x) levam frente, próximo, prova e prazo opcional: dd/mm ou dd/mm hh:mm. feito (frente acabou): só frente e prova. livre e igual (nada mudou): nada. prova: rodei, vi, inferi ou nada.`

export const GOES_ON = `Esperando por ele (espera: ele ou central), siga no mesmo turno com o que não depende dele e diga \`segue: <o quê>\`, ou só \`segue: nada, plano acabou\` ou \`segue: nada, cota\`.`

// How a session hands the central a step that is his (merge, install, apply), as the leitura mod teaches it (its
// CENTRAL_HAND): after the state line and outside it. With the Pendências on the Argos, the leitura teaches nothing.
export const CENTRAL_HAND = `Quando uma central leva os passos a ele (merge, instalar, aplicar), o passo pronto vai na linha de Estado: esperando, com \`espera: central\` e o passo no próximo. Recado à central é só pergunta ou exceção (prazo de hoje, algo quebrado ou sem volta) e começa por \`pergunta:\` ou \`exceção:\`; estado vai na linha, nunca em recado.`

export const FOCUS_LINE = `Feche cada resposta a ele com a linha de foco, no fim:

> **Foco:** mesa · desde 14:10

ou \`> **Foco:** ronda\`, quando a resposta é a ronda das sessões.`

export const VOCABULARY = `${PIECES}\n\n${STATE_LINE}\n\n${GOES_ON}\n\n${CENTRAL_HAND}`

/** The central is no front: it is taught the pieces and its focus line, never the state line. */
export const CENTRAL_VOCABULARY = `${PIECES}\n\n${FOCUS_LINE}`

// The board of the fronts (the Panorama do todo), for a sector's chief (`ARGOS_CHIEF`, set by argosd) and the central:
// its own section, whatever the account's Pendências are, because the board is the Argos's own and no other plugin
// teaches it.
export const BOARD = `A cada despertar, e quando uma frente do setor muda de lugar, escreva o quadro do setor com argos_front_board: uma frente por trabalho aberto, com sessão viva ou sem, cada uma com onde está numa frase, o que andou hoje, o próximo passo, o curto (onde está → o que vem, numa linha de até 70 caracteres: é a linha da frente no Hoje dele), o que é dele com o id do pedido e os números copiados da fonte com a hora da leitura (mídia e uso só do MCP midia; tokens do make gastos). Número que você não leu não entra.`
