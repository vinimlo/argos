import { describe, expect, it } from 'vitest';

import { age, bareLine, className, jobRows, numbers, readQueue, slotsLine, waitLines } from '../src/lib/queue';

const classes = [
	{
		class: 'sessao',
		slots: 3,
		held: [],
		waiting: [
			{ id: 1, key: 'estufa', urgency: 'his', secs: 9180, late: true },
			{ id: 2, key: 'feira', urgency: 'his', secs: 9000, late: true }
		],
		why: 'awake'
	},
	{ class: 'fundo', slots: 1, held: [{ id: 3, key: 'derivar.oficina', pid: 40, secs: 240 }], waiting: [] },
	{
		class: 'local',
		slots: 2,
		held: [{ id: 4, key: null, pid: 41, secs: 65, label: 'pytest', who: 'canteiro', profile: 'oficina' }],
		waiting: []
	},
	{
		class: 'leve',
		slots: 0,
		held: [
			{ id: 5, key: null, pid: 42, secs: 3, label: 'ls', who: 'vitrine', profile: 'oficina' },
			{ id: 6, key: null, pid: 43, secs: 480, label: 'python3', who: 'sementes', profile: 'casa' }
		],
		waiting: []
	}
];

describe('the Fila lens', () => {
	it('reads the queue message and drops what is not one', () => {
		const q = readQueue(classes, { count: 2, first: 10, last: 70 });
		expect(q?.classes.map((c) => c.cls)).toEqual(['sessao', 'fundo', 'local', 'leve']);
		expect(q?.classes[0].why).toBe('awake');
		expect(q?.classes[0].waiting[0]).toMatchObject({ his: true, late: true, secs: 9180, key: 'estufa' });
		expect(q?.classes[2].held[0]).toMatchObject({ label: 'pytest', who: 'canteiro', profile: 'oficina', pid: 41 });
		expect(q?.classes[1].held[0]).toMatchObject({ label: null, who: null, profile: null });
		expect(q?.bare).toEqual({ count: 2, first: 10, last: 70 });
		expect(readQueue(classes, undefined)?.bare).toBeNull();
		expect(readQueue('nada', null)).toBeNull();
		// A class this window does not know yet is left out, not a break.
		expect(readQueue([{ class: 'lemnos', slots: 4, held: [], waiting: [] }], null)?.classes).toEqual([]);
	});

	it('counts what runs, what waits and what ran with no queue', () => {
		const q = readQueue(classes, { count: 2, first: 10, last: 70 })!;
		expect(numbers(q)).toEqual({ running: 4, waiting: 2, bare: 2 });
		expect(numbers(readQueue(classes, null)!).bare).toBe(0);
	});

	it('says each class by its slots', () => {
		const q = readQueue(classes, null)!;
		expect(q.classes.map(slotsLine)).toEqual([
			'20 acordadas: só o Retomar todas e os chefes esperam',
			'ocupada',
			'1 de 2 ocupadas',
			'2 rodando, sem teto'
		]);
		const empty = readQueue(
			[
				{ class: 'fundo', slots: 1, held: [], waiting: [] },
				{ class: 'local', slots: 2, held: [], waiting: [] },
				{ class: 'sessao', slots: 3, held: [], waiting: [] }
			],
			null
		)!;
		expect(empty.classes.map(slotsLine)).toEqual(['livre', '2 livres', 'nada abrindo']);
	});

	it('lists the jobs that run, longest first, with program, session and profile', () => {
		const rows = jobRows(readQueue(classes, null)!);
		expect(rows.map((r) => [r.cls, r.program, r.who, r.profile, r.age])).toEqual([
			['leve', 'python3', 'sementes', 'casa', '8 min'],
			// A job with no label shows a word, never its key (a routine's key is its own name).
			['fundo', 'rotina', null, null, '4 min'],
			['local', 'pytest', 'canteiro', 'oficina', '1 min'],
			['leve', 'ls', 'vitrine', 'oficina', '3 s']
		]);
	});

	it('says who waits, the sessions as one line with the oldest', () => {
		expect(waitLines(readQueue(classes, null)!)).toEqual([
			{ head: '2 sessões suas', rest: 'esperam uma vaga de acordada. A mais antiga espera há 2 h 33 min, atrasada.', late: true }
		]);
		const local = readQueue(
			[
				{
					class: 'local',
					slots: 2,
					held: [],
					waiting: [{ id: 9, key: null, urgency: 'normal', secs: 50, late: false, label: 'cargo', who: 'vitrine' }],
					why: 'full'
				}
			],
			null
		)!;
		expect(waitLines(local)).toEqual([{ head: 'cargo · vitrine', rest: 'espera uma vaga local (vagas cheias), há 50 s.', late: false }]);
		expect(waitLines(readQueue([], null)!)).toEqual([]);
		const keyed = readQueue(
			[
				{
					class: 'fundo',
					slots: 1,
					held: [],
					waiting: [{ id: 8, key: 'derivar.oficina', urgency: 'normal', secs: 1900, late: true }],
					why: 'full'
				}
			],
			null
		)!;
		expect(waitLines(keyed)).toEqual([{ head: 'rotina', rest: 'espera uma vaga fundo (vagas cheias), há 31 min, atrasada.', late: true }]);
	});

	it('names each class as he reads it', () => {
		expect((['sessao', 'fundo', 'local', 'leve'] as const).map(className)).toEqual(['sessões', 'fundo', 'local', 'leve']);
	});

	it('says the ages and the commands with no queue as he reads them', () => {
		expect([age(0), age(59), age(60), age(3599), age(3600), age(9180)]).toEqual([
			'0 s',
			'59 s',
			'1 min',
			'59 min',
			'1 h 00 min',
			'2 h 33 min'
		]);
		expect(bareLine(null)).toBe('Nenhum comando rodou sem fila desde a última queda do argosd.');
		expect(bareLine({ count: 1, first: 1, last: 1 })).toBe('1 comando rodou sem fila, com o argosd fora.');
		expect(bareLine({ count: 3, first: 1, last: 9 })).toBe('3 comandos rodaram sem fila, com o argosd fora.');
	});
});
