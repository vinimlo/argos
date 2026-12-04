// The Hoje lens's cut: what left since his look is read only from the answer to the lens's own ask,
// never from a `today` a showing before left in the store; and his look marks the time of the data
// on his screen. Every text is invented.
import { afterEach, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

import ColumnToday from '../src/lib/components/ColumnToday.svelte';
import type { Today, TodayLeft } from '../src/lib/today';

// jsdom has no ResizeObserver, which the lens's ceiling uses.
globalThis.ResizeObserver ??= class {
	observe() {}
	unobserve() {}
	disconnect() {}
} as unknown as typeof ResizeObserver;

const gone = (id: string, at: number): TodayLeft => ({
	entry: { id, key: 'k1', kind: 'task', title: `Pedido inventado ${id}`, commands: [], recommendation: null, answer: null, asked_at: 1 },
	exit: { by: 'answered', at }
});

const day = (since: number | null, left: TodayLeft[], at: number): Today => ({
	timed: [],
	untimed: [],
	tally: { open: 0, waiting: 0, answered: 0, replaced: 0, repeated: 0, nobody: 0 },
	since,
	left,
	at,
	news: [],
	fronts: { moving: [], stopped: 0, closed: 0 }
});

let shown: ReturnType<typeof mount> | null = null;
afterEach(() => {
	if (shown) unmount(shown);
	shown = null;
	document.body.innerHTML = '';
});

const second = () => Math.floor(Date.now() / 1000);

test('a showing never draws the cut a showing before left in the store', async () => {
	// The store still holds what the last showing read, a while ago: one exit, cut at 100.
	const before = second() - 600;
	const state = $state({ today: day(100, [gone('a', 150)], before) as Today | null });
	let answer: () => void = () => {};
	shown = mount(ColumnToday, {
		target: document.body,
		props: {
			get today() {
				return state.today;
			},
			// The ask of this showing: argosd answers with the cut his look moved, and nothing left.
			ask: () =>
				new Promise<void>((resolve) => {
					answer = () => {
						state.today = day(170, [], second());
						resolve();
					};
				}),
			onSelect: () => {}
		}
	});
	flushSync();
	expect(document.body.textContent).not.toContain('saiu');
	answer();
	await tick();
	await tick();
	flushSync();
	expect(document.body.textContent).not.toContain('saiu');
	expect(document.body.textContent).not.toContain('Pedido inventado a');
});

test('the reply to its ask may come before the message: the old today is still not drawn', async () => {
	// The reply and the `today` message come by different ways: when the reply comes first, what the
	// store holds is still the showing before's.
	const state = $state({ today: day(100, [gone('a', 150)], second() - 600) as Today | null });
	shown = mount(ColumnToday, {
		target: document.body,
		props: {
			get today() {
				return state.today;
			},
			ask: async () => {
				setTimeout(() => {
					state.today = day(170, [], second());
				}, 20);
			},
			onSelect: () => {}
		}
	});
	await tick();
	await tick();
	flushSync();
	expect(document.body.textContent).not.toContain('saiu');
	await new Promise((r) => setTimeout(r, 60));
	flushSync();
	expect(document.body.textContent).not.toContain('saiu');
	expect(document.body.textContent).toContain('Hoje');
});

test('his look sends back the time of the data on his screen', async () => {
	const state = $state({ today: null as Today | null });
	const looks: (number | null)[] = [];
	const fresh = second() + 1;
	shown = mount(ColumnToday, {
		target: document.body,
		props: {
			get today() {
				return state.today;
			},
			ask: async () => {
				state.today = day(100, [], fresh);
			},
			see: (at: number | null) => {
				looks.push(at);
			},
			onSelect: () => {}
		}
	});
	await tick();
	await tick();
	flushSync();
	const focus = document.hasFocus;
	document.hasFocus = () => true;
	try {
		await new Promise((r) => setTimeout(r, 3_200));
	} finally {
		document.hasFocus = focus;
	}
	expect(looks).toEqual([fresh]);
}, 10_000);

test('two fronts of one title in a sector are two lines, never a crash of the lens', async () => {
	const now = second();
	const line = (id: string, short: string) => ({ sector_id: 'loja', id, sector: 'A loja', front: 'A vitrine', short, key: null });
	const state = $state({ today: null as Today | null });
	shown = mount(ColumnToday, {
		target: document.body,
		props: {
			get today() {
				return state.today;
			},
			ask: async () => {
				state.today = {
					...day(null, [], now),
					fronts: { moving: [line('vitrine-1', 'as fotos'), line('vitrine-2', 'a placa')], stopped: 0, closed: 0 }
				};
			},
			onSelect: () => {}
		}
	});
	await tick();
	await tick();
	flushSync();
	// A column with no height (jsdom) fits none: "mais N andando" draws them all.
	const more = [...document.querySelectorAll('section.fronts button.word')].find((b) => b.textContent?.includes('andando'));
	(more as HTMLButtonElement).click();
	flushSync();
	const lines = [...document.querySelectorAll('section.fronts li')].map((n) => n.textContent?.replace(/\s+/g, ' ').trim());
	expect(lines).toEqual(['A loja A vitrine · as fotos', 'A vitrine · a placa']);
});

test('an age of three days or more waiting on him goes in terracotta', async () => {
	const now = second();
	const group = (id: string, since: number) => ({
		front: `frente ${id}`,
		who: { kind: 'session' as const, name: `linha-${id}` },
		hour: null,
		since,
		expired: null,
		entries: [{ id, key: 'k1', kind: 'task' as const, title: `Pedido inventado ${id}`, commands: [], recommendation: null, answer: null, asked_at: since }]
	});
	const state = $state({ today: null as Today | null });
	shown = mount(ColumnToday, {
		target: document.body,
		props: {
			get today() {
				return state.today;
			},
			ask: async () => {
				state.today = { ...day(null, [], now + 1), untimed: [group('velho', now - 4 * 86_400), group('novo', now - 3_600)] };
			},
			onSelect: () => {}
		}
	});
	await tick();
	await tick();
	flushSync();
	const ages = [...document.querySelectorAll('li.untimed .when')].map((n) => [n.textContent?.trim(), n.classList.contains('stale')]);
	expect(ages.map(([, stale]) => stale)).toEqual([true, false]);
});

test('his reminder on the front of another of his lines is a line of its own, never a crash of the lens', async () => {
	const now = second();
	const group = (id: string, who: Today['timed'][number]['who'], hour: string) => ({
		front: 'a estufa',
		who,
		hour,
		since: now - 600,
		expired: null,
		entries: [{ id, key: 'k1', kind: 'task' as const, title: `Pedido inventado ${id}`, commands: [], recommendation: null, answer: null, asked_at: now - 600 }]
	});
	const state = $state({ today: null as Today | null });
	shown = mount(ColumnToday, {
		target: document.body,
		props: {
			get today() {
				return state.today;
			},
			ask: async () => {
				state.today = {
					...day(null, [], now + 1),
					timed: [group('r1', { kind: 'reminder', due: now + 3_600 }, '11:00'), group('t1', { kind: 'session', name: 'estufa' }, '15:30')]
				};
			},
			onSelect: () => {}
		}
	});
	await tick();
	await tick();
	flushSync();
	const hours = [...document.querySelectorAll('li.timed .when')].map((n) => n.textContent?.trim());
	expect(hours).toEqual(['11:00', '15:30']);
});

