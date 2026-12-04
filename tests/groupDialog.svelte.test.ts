// "Novo grupo" and "Editar grupo": several folders at once, as the Nova sessão takes them. The first
// picked is the group's own, the others go each on a line with "principal" and "tirar"; an edit
// keeps the group's own folder and changes the others.
import { afterEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

import GroupDialog from '../src/lib/components/GroupDialog.svelte';
import type { Group } from '../src/lib/types';

const picked: string[][] = [];
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: async () => picked.shift() ?? null }));

const dialogs = HTMLDialogElement.prototype as HTMLDialogElement & Record<string, unknown>;
if (typeof dialogs.showModal !== 'function') {
	dialogs.showModal = function (this: HTMLDialogElement) {
		this.setAttribute('open', '');
	};
}
if (typeof dialogs.close !== 'function') {
	dialogs.close = function (this: HTMLDialogElement) {
		this.removeAttribute('open');
		this.dispatchEvent(new Event('close'));
	};
}

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
	if (component) unmount(component);
	component = null;
	picked.length = 0;
	document.body.replaceChildren();
});

async function settle() {
	for (let i = 0; i < 3; i++) {
		flushSync();
		await tick();
	}
}

const field = (id: string) => document.querySelector<HTMLInputElement>(`#${id}`)!;
const lines = () => [...document.querySelectorAll('.more li .path')].map((el) => el.textContent);
const button = (text: string, within: ParentNode = document) =>
	[...within.querySelectorAll('button')].find((b) => b.textContent?.trim() === text)!;
const submit = () => document.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));

function open(props: { group?: Group | null; folder?: string }) {
	const calls = { created: [] as unknown[][], edited: [] as unknown[][] };
	const target = document.createElement('div');
	document.body.append(target);
	component = mount(GroupDialog, {
		target,
		props: {
			home: '/Users/v',
			...props,
			onCreate: async (...args: unknown[]) => (calls.created.push(args), null),
			onEdit: async (...args: unknown[]) => (calls.edited.push(args), null),
			onClose: () => {}
		}
	});
	flushSync();
	return calls;
}

test('several folders at once: the first is the group\'s, the others go with its sessions', async () => {
	const calls = open({ folder: '/Users/v/workspace' });
	picked.push(['/Users/v/loja', '/Users/v/api', '/Users/v/docs']);
	button('Escolher…').click();
	await settle();
	expect(field('group-folder').value).toBe('/Users/v/loja');
	expect(field('group-label').value).toBe('loja');
	expect(lines()).toEqual(['/Users/v/api', '/Users/v/docs']);

	// "principal" swaps it with the group's own; "tirar" takes it out.
	button('principal', document.querySelectorAll('.more li')[0]).click();
	await settle();
	expect(field('group-folder').value).toBe('/Users/v/api');
	expect(lines()).toEqual(['/Users/v/loja', '/Users/v/docs']);
	button('tirar', document.querySelectorAll('.more li')[1]).click();
	await settle();
	expect(lines()).toEqual(['/Users/v/loja']);

	submit();
	await settle();
	expect(calls.created).toEqual([['api', '/Users/v/api', ['/Users/v/loja']]]);
});

test('a ninth folder is refused before argosd is asked', async () => {
	const calls = open({ folder: '/Users/v/loja' });
	picked.push(['/Users/v/loja', ...Array.from({ length: 9 }, (_, n) => `/Users/v/p${n}`)]);
	button('Escolher…').click();
	await settle();
	submit();
	await settle();
	expect(document.querySelector('#group-error')?.textContent).toBe('Um grupo leva até 8 pastas a mais.');
	expect(calls.created).toEqual([]);
});

test('an edit keeps the group\'s own folder and changes the others', async () => {
	const group: Group = { id: 'g1', profile: 'workspace', label: 'Loja', folder: '/Users/v/loja', folders: ['/Users/v/api'] };
	const calls = open({ group });
	expect(field('group-folder').readOnly).toBe(true);
	expect(lines()).toEqual(['/Users/v/api']);
	expect(document.querySelector('.more button[aria-label^="Tornar"]')).toBeNull();
	picked.push(['/Users/v/docs', '/Users/v/loja']);
	button('Escolher…').click();
	await settle();
	expect(lines()).toEqual(['/Users/v/api', '/Users/v/docs']);
	submit();
	await settle();
	expect(calls.edited).toEqual([['Loja', ['/Users/v/api', '/Users/v/docs']]]);
});
