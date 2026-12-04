import { describe, expect, it } from 'vitest';

import {
	exitLine,
	fitting,
	isStale,
	FRONTS_TITLE,
	frontsCount,
	frontsRoom,
	moreFrontsLine,
	headCount,
	leftHead,
	lineKind,
	lineTitle,
	mergeLeft,
	mergeNews,
	NEWS_TITLE,
	newsRoom,
	moreNewsLine,
	newsWhen,
	readToday,
	sinceLine,
	tallyLine,
	whoLine,
	type TodayGroup,
	type TodayLeft
} from '../src/lib/today';

const at = (y: number, mo: number, d: number, h: number, mi: number) => new Date(y, mo - 1, d, h, mi).getTime() / 1000;

const group = (over: Partial<TodayGroup> = {}): TodayGroup => ({
	front: 'a vitrine',
	who: { kind: 'session', name: 'vitrine' },
	hour: null,
	since: at(2026, 12, 1, 5, 21),
	expired: null,
	entries: [
		{ id: 'a', key: 'k1', kind: 'task', title: 'Abrir o PR da vitrine', commands: [], recommendation: null, answer: null, asked_at: 1 }
	],
	...over
});

describe('the Hoje lens', () => {
	it('reads a today message field by field and drops what is not one', () => {
		const t = readToday({
			timed: [],
			untimed: [
				{
					front: 'a horta',
					who: { kind: 'chief', sector: 'horta', at: 10 },
					since: 5,
					entries: [{ id: 'x', key: 'k', kind: 'decision', title: 'Regar?', commands: ['ls'], asked_at: 5 }]
				},
				{ front: 'sem quem', since: 1, entries: [] },
				{ front: 'vazia', who: { kind: 'session', name: 's' }, since: 1, entries: [] }
			],
			tally: { open: 3, waiting: 1, nobody: 2 }
		});
		expect(t?.untimed.map((g) => g.front)).toEqual(['a horta']);
		expect(t?.untimed[0].entries[0].commands).toEqual(['ls']);
		expect(t?.tally).toEqual({ open: 3, waiting: 1, answered: 0, replaced: 0, repeated: 0, nobody: 2 });
		expect(readToday({ untimed: [] })).toBeNull();
	});

	it('reads the cut and what left after it, dropping an exit it does not know', () => {
		const entry = { id: 'x', key: 'k', kind: 'task', title: 'Regar', commands: [], asked_at: 5 };
		const t = readToday({ timed: [], untimed: [], tally: {} }, 90, [
			{ entry, exit: { by: 'answered', at: 100 } },
			{ entry: { ...entry, id: 'y' }, exit: { by: 'replaced', at: 95, name: 'estufa' } },
			{ entry: { ...entry, id: 'z' }, exit: { by: 'other', at: 95 } }
		]);
		expect(t?.since).toBe(90);
		expect(t?.left.map((l) => l.entry.id)).toEqual(['x', 'y']);
		const bare = readToday({ timed: [], untimed: [], tally: {} });
		expect([bare?.since, bare?.left]).toEqual([null, []]);
	});

	it('says why each one left, with its proof, and how many left since his look', () => {
		const now = at(2026, 12, 1, 14, 10);
		expect(exitLine({ by: 'answered', at: at(2026, 12, 1, 9, 5) }, now)).toBe('você respondeu às 09:05');
		expect(exitLine({ by: 'replaced', at: at(2026, 11, 30, 9, 5), name: 'estufa' }, now)).toBe(
			'a estufa disse que acabou, em 30/11'
		);
		expect(exitLine({ by: 'repeated', of: 'b', at: at(2026, 12, 1, 9, 5) }, now)).toBe('era o mesmo pedido de outra linha');
		// His reminder with no proof by the end of its day.
		expect(exitLine({ by: 'expired', at: at(2026, 12, 1, 0, 0), due: at(2026, 11, 30, 22, 0) }, now)).toBe(
			'venceu ontem às 22:00'
		);
		expect(exitLine({ by: 'expired', at: at(2026, 11, 29, 0, 0), due: at(2026, 11, 28, 9, 30) }, now)).toBe(
			'venceu em 28/11 às 09:30'
		);
		expect(leftHead(1, at(2026, 12, 1, 8, 0), now)).toBe('1 saiu desde que você olhou, às 08:00');
		expect(leftHead(3, at(2026, 11, 30, 8, 0), now)).toBe('3 saíram desde que você olhou, em 30/11');
		expect(leftHead(2, null, now)).toBe('2 saíram');
	});

	it('reads what happened since his look and drops a line it does not know', () => {
		const t = readToday({ timed: [], untimed: [], tally: {} }, 90, [], null, [
			{ front: 'a estufa', text: 'A lona chegou.', at: 100, by: { kind: 'answer', key: 'k1' } },
			{ front: 'Regador', text: 'Sensor ligado.', at: 95, by: { kind: 'board', sector: 'horta' } },
			{ front: 'sem origem', text: 'x', at: 95, by: { kind: 'other' } },
			{ front: 'sem texto', at: 95, by: { kind: 'board', sector: 'horta' } }
		]);
		expect(t?.news.map((n) => n.front)).toEqual(['a estufa', 'Regador']);
		expect(readToday({ timed: [], untimed: [], tally: {} })?.news).toEqual([]);
	});

	it('titles what happened since his look, and keeps on screen what he reads, one per front', () => {
		const now = at(2026, 12, 1, 14, 10);
		expect(NEWS_TITLE).toBe('Desde que você olhou');
		expect(newsWhen(at(2026, 12, 1, 8, 0), now)).toBe('às 08:00');
		expect(newsWhen(at(2026, 11, 30, 8, 0), now)).toBe('em 30/11');
		expect(newsWhen(null, now)).toBe('');
		const one = (front: string, t: number) => ({ front, text: `${front} ${t}`, at: t, by: { kind: 'board' as const, sector: 's' } });
		expect(mergeNews([one('a', 10)], [one('b', 20)]).map((n) => n.front)).toEqual(['b', 'a']);
		expect(mergeNews([one('a', 10)], [one('a', 30)]).map((n) => n.text)).toEqual(['a 30']);
		expect(mergeNews([], [1, 2, 3, 4, 5, 6].map((n) => one(`f${n}`, n))).length).toBe(5);
	});

	it('reads the fronts moving without him, and drops a line that does not read', () => {
		const t = readToday({ timed: [], untimed: [], tally: {} }, null, [], 1, [], {
			moving: [
				{ sector_id: 'loja', id: 'vitrine', sector: 'A loja', front: 'A vitrine', short: 'fotos no ar → o ok dele', key: 'k1' },
				{ sector_id: 'loja', id: 'muda', sector: 'A loja', front: 'Sem frase' },
				// No id: it could not be told from another front of its title.
				{ sector: 'A loja', front: 'Sem id', short: 'nada' },
				{ sector_id: 'feira', id: 'planilha', sector: 'A feira', front: 'A planilha', short: 'somar as notas' }
			],
			stopped: 12,
			closed: 2
		});
		expect(t?.fronts).toEqual({
			moving: [
				{ sector_id: 'loja', id: 'vitrine', sector: 'A loja', front: 'A vitrine', short: 'fotos no ar → o ok dele', key: 'k1' },
				{ sector_id: 'feira', id: 'planilha', sector: 'A feira', front: 'A planilha', short: 'somar as notas', key: null }
			],
			stopped: 12,
			closed: 2
		});
		// From an argosd before the block: nothing, never an error.
		expect(readToday({ timed: [], untimed: [], tally: {} })?.fronts).toEqual({ moving: [], stopped: 0, closed: 0 });
	});

	it('says the fronts not on screen in words, and keeps them out of a short column first', () => {
		expect(FRONTS_TITLE).toBe('Frentes andando sem você');
		expect(moreFrontsLine(2)).toBe('mais 2 andando');
		expect(frontsCount(12, 2)).toBe('12 paradas · 2 fecharam hoje');
		expect(frontsCount(1, 1)).toBe('1 parada · 1 fechou hoje');
		expect(frontsCount(3, 0)).toBe('3 paradas');
		expect(frontsCount(0, 0)).toBe('');
		expect(frontsRoom(861)).toBe(0);
		expect(frontsRoom(1356)).toBe(3);
	});

	it('gives what happened what is left of a short column: what is his comes first', () => {
		expect(newsRoom(861)).toBe(2);
		expect(newsRoom(1356)).toBe(5);
		expect(moreNewsLine(3)).toBe('mais 3 desde que você olhou');
	});

	it('keeps on screen what it showed while he looks, newest proof first', () => {
		const one = (id: string, t: number): TodayLeft => ({
			entry: { id, key: 'k', kind: 'task', title: id, commands: [], recommendation: null, answer: null, asked_at: 1 },
			exit: { by: 'answered', at: t }
		});
		const shown = [one('a', 10)];
		expect(mergeLeft(shown, [one('b', 20)]).map((l) => l.entry.id)).toEqual(['b', 'a']);
		expect(mergeLeft(shown, [one('a', 30)]).map((l) => [l.entry.id, l.exit.at])).toEqual([['a', 30]]);
	});

	it('reads his reminder and the hour it expired, and an age of three days or more is stale', () => {
		const t = readToday({
			timed: [
				{
					front: 'oficina',
					who: { kind: 'reminder', due: 1000 },
					hour: '10:00',
					since: 900,
					expired: '10:00',
					entries: [{ id: 'r1', key: 'k1', kind: 'task', title: 'Mandar a proposta', commands: [], asked_at: 900 }]
				}
			],
			untimed: [],
			tally: {}
		}, 1, [{ entry: { id: 'r0', key: 'k1', kind: 'task', title: 'Ligar', commands: [], asked_at: 1 }, exit: { by: 'expired', at: 50, due: 20 } }]);
		expect(t?.timed[0].who).toEqual({ kind: 'reminder', due: 1000 });
		expect(t?.timed[0].expired).toBe('10:00');
		expect(t?.left[0].exit).toEqual({ by: 'expired', at: 50, due: 20 });
		const now = at(2026, 12, 1, 14, 10);
		expect(isStale(at(2026, 11, 28, 14, 10), now)).toBe(true);
		expect(isStale(at(2026, 11, 28, 14, 11), now)).toBe(false);
	});

	it('says since when by the day, or by the hour for today', () => {
		const now = at(2026, 12, 1, 14, 10);
		expect(sinceLine(at(2026, 12, 1, 5, 21), now)).toBe('desde 05:21');
		expect(sinceLine(at(2026, 11, 29, 22, 55), now)).toBe('desde 29/11');
	});

	it('names who still waits: the row, the central that carries it, or the chief', () => {
		const now = at(2026, 12, 1, 14, 10);
		expect(whoLine({ kind: 'session', name: 'vitrine' }, now)).toBe('a vitrine espera');
		expect(whoLine({ kind: 'reminder', due: at(2026, 12, 1, 22, 0) }, now)).toBe('lembrete seu');
		expect(whoLine({ kind: 'central', name: 'feira' }, now)).toBe('a central leva, pela feira');
		expect(whoLine({ kind: 'chief', sector: 'horta', at: at(2026, 12, 1, 13, 26) }, now)).toBe(
			'o chefe de horta ainda pede, no quadro das 13:26'
		);
		expect(whoLine({ kind: 'chief', sector: 'horta', at: at(2026, 11, 30, 9, 0) }, now)).toBe(
			'o chefe de horta ainda pede, no quadro de 30/11'
		);
		expect(whoLine({ kind: 'unread', name: 'vitrine', closed: false }, now)).toBe('a vitrine ainda não falou desde o reinício');
		expect(whoLine({ kind: 'unread', name: 'vitrine', closed: true }, now)).toBe('a vitrine está fechada, sem Estado lido');
	});

	it('names his own keep: the day, or the hour for today', () => {
		const now = at(2026, 12, 1, 14, 10);
		expect(whoLine({ kind: 'kept', at: at(2026, 12, 1, 9, 5) }, now)).toBe('você trouxe de volta às 09:05');
		expect(whoLine({ kind: 'kept', at: at(2026, 11, 30, 9, 5) }, now)).toBe('você trouxe de volta em 30/11');
	});

	it('titles a line by its oldest request and counts the rest; a decision in it decides', () => {
		const g = group();
		expect(lineTitle(g)).toBe('Abrir o PR da vitrine');
		expect(lineKind(g)).toBe('Fazer');
		const two = group({
			entries: [...g.entries, { ...g.entries[0], id: 'b', kind: 'decision', title: 'Ver a amostra?' }]
		});
		expect(lineTitle(two)).toBe('Abrir o PR da vitrine (+1)');
		expect(lineKind(two)).toBe('Decisão');
	});

	it('counts the fronts and the hours, and where the rest went', () => {
		const t = { timed: [group({ hour: '17:30' })], untimed: [group(), group({ front: 'b' })], tally: { open: 10, waiting: 3, answered: 4, replaced: 0, repeated: 1, nobody: 2 } };
		expect(headCount(t)).toBe('1 com hora · 3 frentes esperando você');
		expect(tallyLine(t.tally)).toBe('10 abertos nas Pendências: 3 esperam você, acima. Dos outros, 4 você respondeu, 1 repetidos, 2 ninguém espera mais.');
		expect(tallyLine({ ...t.tally, answered: 0, repeated: 0, nobody: 0 })).toBe('10 abertos nas Pendências: 3 esperam você, acima.');
	});

	it('fits the oldest lines first, and leaves room for "mais N" once one is out', () => {
		expect(fitting(200, [50, 50, 50], 34)).toBe(3);
		// 150 needed, 140 of room: "mais N" takes 34, so two fit (34 + 100 = 134).
		expect(fitting(140, [50, 50, 50], 34)).toBe(2);
		expect(fitting(60, [50, 50], 34)).toBe(0);
		expect(fitting(0, [], 34)).toBe(0);
	});
});
