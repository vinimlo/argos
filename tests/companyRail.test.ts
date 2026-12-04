import { describe, expect, test } from 'vitest';

import { assignmentOptions, centralRail, railGroups, type CompanyView } from '../src/lib/companyRail';
import type { SessionView } from '../src/lib/types';

// Every name here is invented. The review of #100 asked for these: with `assignmentOptions`
// answering nothing, the whole suite passed.
const row = (key: string, more: Partial<SessionView> = {}) =>
	({ key, name: key, open: true, central: false, ...more }) as SessionView;
const post = (name: string, holder: string | null, tasks: string[] = []) => ({ name, label: name, role: 'codigo', holder, tasks });
const company: CompanyView = {
	sectors: [{ id: 'horta', label: 'A horta', sessions: 2, waiting: 0, stuck: 0, to_hire: 1, posts: [post('horta-codigo', 'k-holder', ['k-task']), post('horta-loja', null)] }],
	services: [post('balcao-inventado', 'k-desk')],
	bench: ['k-loose'],
	waiting: [],
	stuck: [],
	done: []
};

describe('where a session may go, by its row menu', () => {
	test('a bench session may go to any post, the services included', () => {
		expect(assignmentOptions(company, row('k-loose'))).toEqual([
			{ post: 'horta-codigo', text: 'Passar para horta-codigo' },
			{ post: 'horta-loja', text: 'Passar para horta-loja' },
			{ post: 'balcao-inventado', text: 'Passar para balcao-inventado' }
		]);
	});

	test('a task only goes back to the bench', () => {
		expect(assignmentOptions(company, row('k-task'))).toEqual([{ post: null, text: 'Voltar para a bancada' }]);
	});

	test('the occupant of a post keeps it', () => {
		// Mutation: a holder offered the bench -> a fixed post is emptied from a row menu.
		expect(assignmentOptions(company, row('k-holder'))).toEqual([]);
		expect(assignmentOptions(company, row('k-desk'))).toEqual([]);
	});

	test('the central, a closed session and one the map does not know go nowhere', () => {
		expect(assignmentOptions(company, row('k-loose', { central: true }))).toEqual([]);
		expect(assignmentOptions(company, row('k-loose', { open: false }))).toEqual([]);
		expect(assignmentOptions(company, row('k-new'))).toEqual([]);
	});
});

describe('the Central rail with a company (his yes of 24/11: "podemos adotar essa regra para o trilho central sim")', () => {
	const names = (rows: SessionView[]) => rows.map((r) => r.key);
	const rail = [
		row('k-central', { central: true }),
		row('k-holder'),
		row('k-task'),
		row('k-desk'),
		row('k-loose'),
		row('k-shut', { open: false })
	];

	test('a task of a post lives in the Empresa view and the map, and leaves the Central rail', () => {
		// Mutation: nothing hidden -> the Central rail stays the whole rail, as before his yes.
		expect(names(centralRail(rail, company, null))).toEqual(['k-holder', 'k-desk', 'k-loose', 'k-shut']);
	});

	test('the central, the occupants, the bench and the closed rows stay', () => {
		const kept = names(centralRail(rail, company, null));
		// The central has its plate, outside the list.
		expect(kept).not.toContain('k-central');
		// Mutation: an occupant read as a task -> the fixed staff leaves the rail.
		expect(kept).toEqual(expect.arrayContaining(['k-holder', 'k-desk']));
		// Mutation: the bench hidden too -> what is not filed yet is nowhere on the rail.
		expect(kept).toContain('k-loose');
		expect(kept).toContain('k-shut');
	});

	test('a task that waits on him stays, by its state line or by a question in its screen', () => {
		expect(names(centralRail(rail, { ...company, waiting: ['k-task'] }, null))).toContain('k-task');
		// A question or a permission waits on him whatever the line says.
		const asking = rail.map((r) => (r.key === 'k-task' ? { ...r, activity: 'waiting' as const } : r));
		expect(names(centralRail(asking, company, null))).toContain('k-task');
	});

	test('a stuck task does not come back: he approved the rule without that clause', () => {
		// The review of #106: the text he answered at 01:12 named no stuck session, and a task goes
		// stuck when its line is 2 h old with the session stopped, so every task parked overnight
		// would come back. Mutation: stuck kept -> the Central rail fills again by morning.
		expect(names(centralRail(rail, { ...company, stuck: ['k-task'] }, null))).not.toContain('k-task');
	});

	test('the session on screen stays, so the rail always shows where he is', () => {
		// Chosen from the map or the Empresa view, then back to the Central view.
		expect(names(centralRail(rail, company, 'k-task'))).toContain('k-task');
	});

	test('with no company the Central rail is the whole rail', () => {
		expect(names(centralRail(rail, null, null))).toEqual(['k-holder', 'k-task', 'k-desk', 'k-loose', 'k-shut']);
	});

	test('the order is the rail\'s own', () => {
		const turned = [rail[0], rail[4], rail[1], rail[2], rail[3]];
		expect(names(centralRail(turned, company, null))).toEqual(['k-loose', 'k-holder', 'k-desk']);
	});
});

describe('the Empresa view groups', () => {
	const groups = (rows: SessionView[]) => railGroups(rows, company).map((g) => [g.label, g.rows.map((r) => r.key)]);

	test('a session asleep and on no post is asleep, not closed', () => {
		// An asleep row is not open, but it was never closed: it comes back by itself on a message.
		// Mutation: grouping by `open` alone -> the sleeping rows fall under "Fechadas".
		const rail = [
			row('k-central', { central: true }),
			row('k-holder'),
			row('k-loose'),
			row('k-nap', { open: false, asleep: true }),
			row('k-shut', { open: false })
		];
		expect(groups(rail)).toEqual([
			['A horta', ['k-holder']],
			['Serviços', []],
			['Dormindo', ['k-nap']],
			['Fechadas', ['k-shut']],
			['Bancada', ['k-loose']]
		]);
	});

	test('with none asleep there is no Dormindo group', () => {
		const rail = [row('k-holder'), row('k-shut', { open: false })];
		expect(groups(rail).map(([label]) => label)).toEqual(['A horta', 'Serviços', 'Fechadas', 'Bancada']);
	});

	test('an asleep session hung on a post stays under its sector', () => {
		const rail = [row('k-holder', { open: false, asleep: true }), row('k-task', { open: false, asleep: true })];
		expect(groups(rail)[0]).toEqual(['A horta', ['k-holder', 'k-task']]);
	});
});
