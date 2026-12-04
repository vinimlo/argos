// The Fila lens draws what argosd sent: the numbers, the slots of each class, what runs with its
// program and session, who waits, and the commands that ran with no argosd. It asks when it shows.
// Every text is invented.
import { afterEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

import ColumnQueue from '../src/lib/components/ColumnQueue.svelte';
import { readQueue, type QueueView } from '../src/lib/queue';

let shown: ReturnType<typeof mount> | null = null;
afterEach(() => {
	if (shown) unmount(shown);
	shown = null;
	document.body.innerHTML = '';
});

const view = readQueue(
	[
		{
			class: 'sessao',
			slots: 3,
			held: [],
			waiting: [{ id: 1, key: 'estufa', urgency: 'his', secs: 9180, late: true }],
			why: 'awake'
		},
		{ class: 'fundo', slots: 1, held: [], waiting: [] },
		{
			class: 'local',
			slots: 2,
			held: [{ id: 4, key: null, pid: 41, secs: 65, label: 'pytest', who: 'canteiro', profile: 'oficina' }],
			waiting: []
		},
		{
			class: 'leve',
			slots: 0,
			held: [{ id: 5, key: null, pid: 42, secs: 3, label: 'ls', who: 'vitrine', profile: 'casa' }],
			waiting: []
		}
	],
	{ count: 3, first: 1, last: 9 }
) as QueueView;

const text = () => document.body.textContent?.replace(/\s+/g, ' ') ?? '';

test('it asks when it shows, and says it reads until the answer comes', () => {
	let asked = 0;
	shown = mount(ColumnQueue, { target: document.body, props: { queue: null, ask: () => void asked++ } });
	flushSync();
	expect(asked).toBe(1);
	expect(text()).toContain('Lendo a fila');
});

test('it draws the numbers, the slots, what runs and who waits', () => {
	shown = mount(ColumnQueue, { target: document.body, props: { queue: view, ask: () => {} } });
	flushSync();
	const t = text();
	expect(t).toContain('2 rodando');
	expect(t).toContain('1 esperando a vez');
	expect(t).toContain('3 sem fila');
	expect(t).toContain('local 1 de 2 ocupadas');
	expect(t).toContain('fundo livre');
	expect(t).toContain('leve 1 rodando, sem teto');
	expect(t).toContain('1 sessão sua espera uma vaga de acordada. Espera há 2 h 33 min, atrasada.');
	expect(t).toContain('sessões 20 acordadas: só o Retomar todas e os chefes esperam');
	const rows = [...document.querySelectorAll('tbody tr')].map((r) =>
		[...r.querySelectorAll('td')].map((td) => td.textContent?.replace(/\s+/g, ' ').trim()).join(' ')
	);
	expect(rows).toEqual(['canteiro oficina pytest local 1 min', 'vitrine casa ls leve 3 s']);
	expect(t).toContain('3 comandos rodaram sem fila, com o argosd fora.');
});

test('with the page hidden nothing is asked, and it asks again once it shows', () => {
	vi.useFakeTimers();
	let state: DocumentVisibilityState = 'hidden';
	Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => state });
	try {
		let asked = 0;
		shown = mount(ColumnQueue, { target: document.body, props: { queue: null, ask: () => void asked++ } });
		flushSync();
		vi.advanceTimersByTime(10_000);
		expect(asked).toBe(0);
		state = 'visible';
		document.dispatchEvent(new Event('visibilitychange'));
		expect(asked).toBe(1);
		vi.advanceTimersByTime(2_000);
		expect(asked).toBe(2);
	} finally {
		vi.useRealTimers();
		Reflect.deleteProperty(document, 'visibilityState');
	}
});

test('with nothing running it says so, and an argosd without the queue says that', () => {
	const empty = readQueue([{ class: 'leve', slots: 0, held: [], waiting: [] }], null) as QueueView;
	shown = mount(ColumnQueue, { target: document.body, props: { queue: empty, ask: () => {} } });
	flushSync();
	expect(text()).toContain('Nada rodando agora.');
	unmount(shown);
	document.body.innerHTML = '';
	shown = mount(ColumnQueue, { target: document.body, props: { queue: null, old: true, ask: () => {} } });
	flushSync();
	expect(text()).toContain('O processo de fundo de pé ainda não tem a fila.');
});
