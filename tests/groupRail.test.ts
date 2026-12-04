import { describe, expect, it } from 'vitest';

import { NO_GROUP, groupLabel, groupSections, provisionalName } from '../src/lib/groupRail';
import type { Group, SessionView } from '../src/lib/types';

const row = (key: string, extra: Partial<SessionView> = {}): SessionView => ({
	key,
	number: 2,
	name: key,
	cwd: '/w',
	central: false,
	open: true,
	activity: 'idle',
	reason: null,
	claude_session_id: null,
	closed_at: null,
	reading: 'duckos',
	pid: null,
	arriving: false,
	profile: 'obra',
	...extra
});

const loja: Group = { id: 'g1', profile: 'obra', label: 'Loja', folder: '/w/loja' };
const caixa: Group = { id: 'g2', profile: 'obra', label: 'Caixa', folder: '/w/caixa' };
const outro: Group = { id: 'g3', profile: 'pessoal', label: 'Casa', folder: '/c' };

describe('groupSections', () => {
	it('keeps one plain list when the profile has no group', () => {
		const rows = [row('central', { central: true }), row('a')];
		expect(groupSections(rows, [outro], 'obra')).toEqual([{ label: '', count: '', rows: [rows[1]] }]);
	});

	it('gives each group its rows, in the order the groups were made, then the rest', () => {
		const a = row('a', { group: 'g2' });
		const b = row('b', { group: 'g1' });
		const c = row('c');
		const gone = row('d', { group: 'sumiu' });
		const sections = groupSections([row('central', { central: true }), a, b, c, gone], [loja, caixa, outro], 'obra');
		expect(sections.map((s) => s.label)).toEqual(['Loja', 'Caixa', NO_GROUP]);
		expect(sections[0].rows).toEqual([b]);
		expect(sections[0].group).toEqual(loja);
		expect(sections[1].rows).toEqual([a]);
		expect(sections[2].rows).toEqual([c, gone]);
	});

	it('shows an empty group, for its "+", and leaves out an empty "Sem grupo"', () => {
		const sections = groupSections([row('a', { group: 'g1' })], [loja, caixa], 'obra');
		expect(sections.map((s) => [s.label, s.rows.length])).toEqual([
			['Loja', 1],
			['Caixa', 0]
		]);
	});
});

describe('provisionalName', () => {
	it('starts from the folder and takes the first free number', () => {
		expect(provisionalName(loja, [], '/Users/v')).toBe('loja');
		expect(provisionalName(loja, [row('loja'), row('loja-2')], '/Users/v')).toBe('loja-3');
	});

	it('never takes the central nor an empty name', () => {
		const home: Group = { ...loja, folder: '/Users/v' };
		expect(provisionalName(home, [], '/Users/v')).toBe('sessao');
		const central: Group = { ...loja, folder: '/w/central' };
		expect(provisionalName(central, [], '/Users/v')).toBe('central-2');
	});
});

describe('groupLabel', () => {
	it('is the folder name', () => {
		expect(groupLabel('/w/obra/vitrine-core/')).toBe('vitrine-core');
	});
});

describe('shownName', () => {
	it('is the title Claude Code gave the conversation, or the name', async () => {
		const { shownName } = await import('../src/lib/rail');
		expect(shownName(row('loja', { title: 'Login no Safari' }))).toBe('Login no Safari');
		expect(shownName(row('loja'))).toBe('loja');
		expect(shownName(row('loja', { title: null }))).toBe('loja');
	});
});
