import { expect, mock, test } from 'claude-code/testing'
import { BOARD, CENTRAL_HAND, CENTRAL_VOCABULARY, GOES_ON, PIECES, STATE_LINE, VOCABULARY } from '../hooks/vocabulary'

const HOME = '/Users/inventado'
const ENGINE = { sections: [{ id: 'intro', text: 'motor', scope: 'shared' as const }] }
const RENDER = { model: 'claude-opus-5-5', promptModel: 'claude-opus-5-5', surfaces: [], tools: [], outputStyle: null, traits: [] }

function world(on: any, env: Record<string, string> = {}) {
  mock.env(on, { HOME, ...env })
  on('prompt.compose', () => ENGINE)
}

test('the vocabulary is the last section, on the session side', async ($, on) => {
  world(on)
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => [s.id, s.scope])).toEqual([
    ['intro', 'shared'],
    ['argos:vocabulary', 'session'],
  ])
  expect(sections.at(-1)?.text).toBe(VOCABULARY)
})

test('the central learns its focus line and never the state line', async ($, on) => {
  world(on, { CLAUDE_CENTRAL: '1' })
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.find((s: any) => s.id === 'argos:vocabulary')?.text).toBe(CENTRAL_VOCABULARY)
  expect(CENTRAL_VOCABULARY).not.toContain('**Estado:**')
})

test('a session learns how the central carries its steps, after what goes on without him; the central does not', () => {
  // as the leitura mod teaches it (its CENTRAL_HAND), so an account whose Pendências are the Argos's loses nothing
  // word for word, as plugins/leitura/hooks/vocabulary.js writes it
  expect(CENTRAL_HAND).toBe(
    `Quando uma central leva os passos a ele (merge, instalar, aplicar), o passo pronto vai na linha de Estado: esperando, com \`espera: central\` e o passo no próximo. Recado à central é só pergunta ou exceção (prazo de hoje, algo quebrado ou sem volta) e começa por \`pergunta:\` ou \`exceção:\`; estado vai na linha, nunca em recado.`,
  )
  expect(VOCABULARY.endsWith(`${GOES_ON}\n\n${CENTRAL_HAND}`)).toBe(true)
  expect(CENTRAL_VOCABULARY).not.toContain(CENTRAL_HAND)
})

test('a bare prompt or a teammate gets none', async ($, on) => {
  world(on)
  for (const trait of ['bare', 'teammate']) {
    const { sections } = await $.prompt.compose({ ...RENDER, traits: [trait] } as never)
    expect(sections.map((s: any) => s.id)).toEqual(['intro'])
  }
})

test('a request is checked with the argos tools, never the duck-os ones', () => {
  expect(PIECES).toContain('argos_pending_check(id, note)')
  expect(PIECES).toContain('`argos_pending`')
  expect(VOCABULARY).not.toContain('duck_')
})

test('the labels are the ones the window draws (src/lib/pieces.ts)', () => {
  for (const label of ['**Para você:**', '**Decisão sua:**', '**Atenção:**', '**Estado:**']) {
    expect(`${PIECES}\n${STATE_LINE}`).toContain(label)
  }
})

test('with the duck-os as the source, no vocabulary section', { options: { pendencias: 'duck-os' } }, async ($, on) => {
  world(on)
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => s.id)).toEqual(['intro'])
})

test('with the duck-os as the source, a central gets no vocabulary, only the board', { options: { pendencias: 'duck-os' } }, async ($, on) => {
  world(on, { CLAUDE_CENTRAL: '1' })
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => s.id)).toEqual(['intro', 'argos:board'])
})

test('a value outside the list is the default, Argos own', { options: { pendencias: 'outro' } }, async ($, on) => {
  world(on)
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.at(-1)?.text).toBe(VOCABULARY)
})

test('a chief learns the board after its vocabulary, and another session does not', async ($, on) => {
  world(on, { ARGOS_CHIEF: 'loja' })
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => [s.id, s.scope])).toEqual([
    ['intro', 'shared'],
    ['argos:vocabulary', 'session'],
    ['argos:board', 'session'],
  ])
  expect(sections.at(-1)?.text).toBe(BOARD)
  expect(BOARD).toContain('argos_front_board')
  expect(BOARD).toContain('o curto (onde está → o que vem')
  expect(VOCABULARY).toContain('argos_remind(at, text, dele: true)')
})

test('the central learns the board too', async ($, on) => {
  world(on, { CLAUDE_CENTRAL: '1' })
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => s.id)).toEqual(['intro', 'argos:vocabulary', 'argos:board'])
})

test('a session that is no chief and no central learns no board', async ($, on) => {
  world(on)
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => s.id)).not.toContain('argos:board')
})

test('with the duck-os as the source, a chief still learns the board alone', { options: { pendencias: 'duck-os' } }, async ($, on) => {
  world(on, { ARGOS_CHIEF: 'loja' })
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => s.id)).toEqual(['intro', 'argos:board'])
})

test('a bare prompt or a teammate of a chief gets no board', async ($, on) => {
  world(on, { ARGOS_CHIEF: 'loja' })
  for (const trait of ['bare', 'teammate']) {
    const { sections } = await $.prompt.compose({ ...RENDER, traits: [trait] } as never)
    expect(sections.map((s: any) => s.id)).toEqual(['intro'])
  }
})

test('a standalone Argos (ARGOS_VOCABULARY=off) teaches a chief no board', async ($, on) => {
  world(on, { ARGOS_CHIEF: 'loja', ARGOS_VOCABULARY: 'off' })
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => s.id)).toEqual(['intro'])
})

test('a standalone Argos (ARGOS_VOCABULARY=off) teaches the central no board', async ($, on) => {
  world(on, { CLAUDE_CENTRAL: '1', ARGOS_VOCABULARY: 'off' })
  const { sections } = await $.prompt.compose(RENDER as never)
  expect(sections.map((s: any) => s.id)).toEqual(['intro'])
})
