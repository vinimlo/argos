// The groups of folders on the mounted rail: each group is a header with its label and a "+" that
// opens a session in its folder; a right click on the header asks for its menu; "Novo grupo" sits
// under the list; and with sections a row does not move by dragging.
import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

import Rail from '../src/lib/components/Rail.svelte';
import { groupSections } from '../src/lib/groupRail';
import type { Group, SessionView } from '../src/lib/types';

const LOJA: Group = { id: 'g1', profile: 'workspace', label: 'Loja', folder: '/h/w/loja' };
const CAIXA: Group = { id: 'g2', profile: 'workspace', label: 'Caixa', folder: '/h/w/caixa' };

function session(over: Partial<SessionView> = {}): SessionView {
	return {
		key: `k${over.number ?? 2}`,
		number: 2,
		name: `s${over.number ?? 2}`,
		cwd: '/h/w',
		central: false,
		open: true,
		activity: 'idle',
		reason: null,
		claude_session_id: null,
		closed_at: null,
		reading: 'duckos',
		pid: 4242,
		arriving: false,
		profile: 'workspace',
		...over
	};
}

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
	if (component) unmount(component);
	component = null;
	document.body.replaceChildren();
});

function rail(sessions: SessionView[], groups: Group[]) {
	const calls = { added: [] as string[], menus: [] as string[], newGroup: 0, moved: 0 };
	const target = document.createElement('div');
	document.body.append(target);
	component = mount(Rail, {
		target,
		props: {
			groups: groupSections(sessions, groups, 'workspace'),
			sessions,
			outside: [],
			selectedKey: null,
			profile: 'workspace',
			profiles: [{ id: 'workspace', root: '/h/w', label: 'Pessoal' }],
			notice: null,
			error: null,
			onSelect: () => {},
			onProfile: () => {},
			onDismiss: () => {},
			onMove: () => (calls.moved += 1),
			onDragEnd: () => {},
			onNew: () => {},
			onOverview: () => {},
			onResume: () => {},
			onResumeAll: () => {},
			onOpenCentral: () => {},
			onMenu: () => {},
			onBring: () => {},
			onGroupNew: (g: Group) => calls.added.push(g.id),
			onGroupMenu: (g: Group) => calls.menus.push(g.id),
			onNewGroup: () => (calls.newGroup += 1)
		}
	});
	flushSync();
	return calls;
}

const headers = () => [...document.querySelectorAll<HTMLElement>('h2.company-group')];

describe('the groups of folders on the rail', () => {
	test('each group is a header with its label, then "Sem grupo"', () => {
		rail([session({ number: 2, group: 'g1' }), session({ number: 3 })], [LOJA, CAIXA]);
		expect(headers().map((h) => h.textContent?.trim())).toEqual(['Loja', 'Caixa', 'Sem grupo']);
		expect(headers()[0].title).toBe('/h/w/loja');
	});

	test('the "+" of a group opens a session in that group', () => {
		const calls = rail([], [LOJA, CAIXA]);
		headers()[1].querySelector<HTMLButtonElement>('button.add')?.click();
		expect(calls.added).toEqual(['g2']);
		expect(headers()[1].querySelector('button.add')?.getAttribute('aria-label')).toBe('Nova sessão em Caixa');
	});

	test('a right click on the header asks for the group\'s menu', () => {
		const calls = rail([], [LOJA]);
		headers()[0].dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
		expect(calls.menus).toEqual(['g1']);
	});

	test('"Novo grupo" sits under the list, with or without groups', () => {
		const calls = rail([session()], []);
		const button = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Novo grupo');
		button?.click();
		expect(calls.newGroup).toBe(1);
		// No group: the one plain list, with no header.
		expect(headers()).toEqual([]);
	});
});
