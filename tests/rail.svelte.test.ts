// The rail's profile title and its menu, on the mounted component (his pick B, 12/11): the word of
// the profile shown is the rail's title, a click opens the list of the profiles, and while the list is
// open it has the keys, so nothing he types there reaches a session. Closed with no profile chosen,
// the keys go back to whoever had them (`onDismiss`), or to the title when the keys opened it.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

import Rail from '../src/lib/components/Rail.svelte';
import type { ProfileView, SessionView } from '../src/lib/types';
import type { Glass } from '../src/lib/layout';

const PROFILES: ProfileView[] = [
	{ id: 'workspace', root: '/h/w', label: 'Pessoal' },
	{ id: 'oficina', root: '/h/o', label: 'Oficina' },
	{ id: 'loja', root: null, label: 'Loja', prepared: true }
];

function session(over: Partial<SessionView> = {}): SessionView {
	return {
		key: `k${over.number ?? 2}`,
		number: 2,
		name: `s${over.number ?? 2}`,
		cwd: '/Users/v/workspace',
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

/** The rail mounted, with a field outside it that stands for the session's terminal and has the keys. */
function rail(over: { profiles?: ProfileView[]; sessions?: SessionView[]; profile?: string; glass?: Glass } = {}) {
	const calls = { profile: [] as string[], dismissed: 0, newProfile: 0 };
	const terminal = document.createElement('textarea');
	const target = document.createElement('div');
	document.body.append(terminal, target);
	terminal.focus();
	// Reactive, so a test can change the profile shown as the window does after a key.
	const props = $state({
		sessions: over.sessions ?? [session()],
		outside: [],
		selectedKey: null,
		profile: over.profile ?? 'workspace',
		profiles: over.profiles ?? PROFILES,
		notice: null,
		error: null,
		glass: over.glass,
		onSelect: () => {},
		onProfile: (id: string) => calls.profile.push(id),
		onDismiss: () => (calls.dismissed += 1),
		onMove: () => {},
		onDragEnd: () => {},
		onNew: () => {},
		onOverview: () => {},
		onResume: () => {},
		onResumeAll: () => {},
		onOpenCentral: () => {},
		onMenu: () => {},
		onBring: () => {},
		onNewProfile: () => (calls.newProfile += 1)
	});
	component = mount(Rail, { target, props });
	flushSync();
	return { calls, terminal, props };
}

const title = () => document.querySelector<HTMLButtonElement>('.profiles .title');
const menu = () => document.querySelector<HTMLElement>('[role="menu"]');
const items = () => [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')];
const label = (el: Element | null) => el?.querySelector('.label')?.textContent?.trim();

async function settle() {
	flushSync();
	await tick();
	flushSync();
}

/** A click as the mouse makes it (`detail` 1), or as Enter and Space make it on a button (`detail` 0). */
async function click(el: Element | null, by: 'mouse' | 'keys' = 'mouse') {
	el?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: by === 'mouse' ? 1 : 0 }));
	await settle();
}

async function key(code: string, at: Element | null = document.activeElement) {
	const e = new KeyboardEvent('keydown', { key: code, bubbles: true, cancelable: true });
	at?.dispatchEvent(e);
	await settle();
	return e;
}

describe('the profile title', () => {
	test('with one profile there is no title and no menu', () => {
		rail({ profiles: [PROFILES[0]] });
		expect(document.querySelector('.profiles')).toBeNull();
	});

	test("it is the shown profile's word, a button whose menu starts closed", () => {
		rail({ profile: 'oficina' });
		expect(title()?.textContent?.trim()).toBe('Oficina');
		expect(title()?.getAttribute('aria-haspopup')).toBe('menu');
		expect(title()?.getAttribute('aria-expanded')).toBe('false');
		expect(menu()).toBeNull();
		// The old switch is gone: no row of buttons pressed or not.
		expect(document.querySelector('.profiles [aria-pressed]')).toBeNull();
		// The window's `.word` is a small underlined word button (`app.scss`), which drew the title so.
		expect(title()?.querySelector('.word')).toBeNull();
	});

	test('its mark says something waits for him in another profile, and only then', () => {
		const waiting = session({ key: 'o3', number: 3, profile: 'oficina', activity: 'waiting' });
		rail({ sessions: [session(), waiting] });
		expect(title()?.querySelector('.mark')).not.toBeNull();
		unmount(component!);
		component = null;
		document.body.replaceChildren();
		rail({ sessions: [session(), waiting], profile: 'oficina' });
		expect(title()?.querySelector('.mark')).toBeNull();
	});
});

describe('the menu of the profiles', () => {
	test('a click opens it with every profile, the one shown checked, and it takes the keys', async () => {
		const { terminal } = rail();
		await click(title());
		expect(title()?.getAttribute('aria-expanded')).toBe('true');
		expect(items().map(label)).toEqual(['Pessoal', 'Oficina', 'Loja']);
		expect(items().map((i) => i.getAttribute('aria-checked'))).toEqual(['true', 'false', 'false']);
		expect(items().map((i) => i.querySelector('.count')?.textContent?.trim())).toEqual([
			'1 sessão',
			'nenhuma sessão',
			'preparado'
		]);
		// Mutation: no focus moved on opening -> his next key, Esc included, goes to the session.
		expect(document.activeElement).toBe(items()[0]);
		expect(document.activeElement).not.toBe(terminal);
	});

	test('each profile shows the key that picks it, and the menu says the one that goes to the next', async () => {
		rail();
		// Mutation: no key in the item -> nothing says Shift+Cmd and a digit picks a profile.
		await click(title());
		expect(items().map((i) => i.querySelector('kbd')?.textContent?.trim())).toEqual(['⇧⌘1', '⇧⌘2', '⇧⌘3']);
		const next = menu()?.querySelector('.next');
		expect(next?.textContent?.trim()).toBe('⇧⌘P passa ao próximo');
		// Not an item: the arrows go through the profiles only.
		expect(next?.getAttribute('role')).toBe('none');
		expect(title()?.title).toBe('Trocar de perfil (⇧⌘1…9 escolhe, ⇧⌘P passa ao próximo)');
	});

	test('the profile changing by a key closes an open menu', async () => {
		const { props } = rail();
		await click(title());
		// Mutation: no close on a change from outside -> the menu stays over the new profile's rail.
		props.profile = 'oficina';
		await settle();
		expect(menu()).toBeNull();
		expect(title()?.getAttribute('aria-expanded')).toBe('false');
		expect(title()?.textContent?.trim()).toBe('Oficina');
	});

	test('argosd dropping the profile the focus stood on keeps the keys in the open menu', async () => {
		// #59's review: the focused item left the list, the focus fell to the body, and no key of his
		// reached the menu or a session until a click.
		const { props } = rail();
		await click(title());
		expect(document.activeElement?.getAttribute('aria-checked')).toBe('true');
		props.profiles = PROFILES.filter((p) => p.id !== 'workspace');
		await settle();
		expect(menu()).not.toBeNull();
		expect(document.activeElement).toBe(items()[0]);
		await key('ArrowDown');
		expect(document.activeElement).toBe(items()[1]);
	});

	test('the focusout Chromium says for that item, as it leaves, closes nothing', async () => {
		// WebKit says none; Chromium says one from the item on its way out, with the window's focus
		// still in it, as a focus gone into the column's frame. Mutation: the close not put off.
		const { calls, props } = rail();
		await click(title());
		const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
		document.activeElement?.dispatchEvent(new FocusEvent('focusout', { bubbles: true, relatedTarget: null }));
		props.profiles = PROFILES.filter((p) => p.id !== 'workspace');
		flushSync();
		hasFocus.mockRestore();
		await settle();
		expect(menu()).not.toBeNull();
		expect(document.activeElement).toBe(items()[0]);
		expect(calls.dismissed).toBe(0);
	});

	test('argosd dropping all but one profile with the menu open gives the keys back', async () => {
		// The title goes with the menu: by a click or by the keys, the keys go to whoever had them.
		for (const by of ['mouse', 'keys'] as const) {
			const { calls, props } = rail();
			if (by === 'keys') {
				title()?.focus();
				await key('ArrowDown');
			} else await click(title());
			expect(menu()).not.toBeNull();
			props.profiles = [PROFILES[0]];
			await settle();
			expect(document.querySelector('.profiles')).toBeNull();
			expect(calls.dismissed).toBe(1);
			if (component) unmount(component);
			component = null;
			document.body.replaceChildren();
		}
	});

	test('argosd taking the shown profile out moves its session to another: the menu closes and the keys go back', async () => {
		// #60's review: argosd gives the session of a profile out of the table to another one (by its
		// folder), the store shows that one, and the menu closed with the focus on the body.
		// Mutation: no onDismiss when the profile changes under the menu.
		for (const [by, profiles] of [
			['mouse', PROFILES],
			['keys', PROFILES],
			['mouse', PROFILES.slice(0, 2)],
			['keys', PROFILES.slice(0, 2)]
		] as const) {
			const moved = session({ key: 'o3', number: 3, profile: 'oficina' });
			const { calls, props } = rail({ profiles: [...profiles], profile: 'oficina', sessions: [moved] });
			if (by === 'keys') {
				title()?.focus();
				await key('ArrowDown');
			} else await click(title());
			expect(label(document.activeElement)).toBe('Oficina');
			props.profiles = profiles.filter((p) => p.id !== 'oficina');
			props.sessions = [{ ...moved, profile: 'workspace' }];
			props.profile = 'workspace';
			await settle();
			expect(menu()).toBeNull();
			expect(calls.dismissed).toBe(1);
			if (component) unmount(component);
			component = null;
			document.body.replaceChildren();
		}
	});

	test('a new order of the same profiles keeps the keys in the open menu', async () => {
		// A keyed move of the focused item drops its focus, though its profile is still in the list.
		// Mutation: a fallen focus put back only for an item gone.
		const { props } = rail();
		await click(title());
		expect(label(document.activeElement)).toBe('Pessoal');
		props.profiles = [PROFILES[1], PROFILES[2], PROFILES[0]];
		await settle();
		expect(menu()).not.toBeNull();
		expect(label(document.activeElement)).toBe('Pessoal');
	});

	test('a key that shows another profile with the menu open gives the keys back once, for the window to move them', async () => {
		const { calls, props } = rail();
		await click(title());
		props.profile = 'oficina';
		await settle();
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(1);
	});

	test('choosing another profile shows it and closes the menu', async () => {
		const { calls } = rail();
		await click(title());
		await click(items()[1]);
		expect(calls.profile).toEqual(['oficina']);
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(0);
	});

	test('choosing the profile shown only closes the menu, and the keys go back', async () => {
		const { calls } = rail();
		await click(title());
		await click(items()[0]);
		expect(calls.profile).toEqual([]);
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(1);
	});

	test('Esc closes a menu the mouse opened and gives the keys back, and never reaches the session', async () => {
		const { calls } = rail();
		const heard = vi.fn();
		window.addEventListener('keydown', heard);
		await click(title());
		const esc = await key('Escape');
		window.removeEventListener('keydown', heard);
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(1);
		// Mutation: no stopPropagation -> the window's own Esc (a dialog, Ver todas) hears it too.
		expect(heard).not.toHaveBeenCalled();
		expect(esc.defaultPrevented).toBe(true);
	});

	test('Esc closes a menu the keys opened and gives the focus to the title', async () => {
		const { calls } = rail();
		title()?.focus();
		await click(title(), 'keys');
		expect(document.activeElement).toBe(items()[0]);
		await key('Escape');
		expect(menu()).toBeNull();
		expect(document.activeElement).toBe(title());
		expect(calls.dismissed).toBe(0);
	});

	test('its last profile line is Novo perfil…, which closes it and leaves the keys to the dialog', async () => {
		const { calls } = rail();
		await click(title());
		const line = menu()?.querySelector<HTMLElement>('.new');
		expect(line?.textContent?.trim()).toBe('Novo perfil…');
		expect(line?.getAttribute('role')).toBe('menuitem');
		await click(line!);
		// Mutation: no call -> the line does nothing; the keys given back -> the dialog opens without them.
		expect(calls.newProfile).toBe(1);
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(0);
	});

	test('the arrow down on the title opens it by the keys', async () => {
		rail({ profile: 'oficina' });
		title()?.focus();
		await key('ArrowDown', title());
		expect(menu()).not.toBeNull();
		expect(document.activeElement).toBe(items()[1]);
	});

	test('the arrows, Home and End go through the profiles, coming round', async () => {
		rail();
		await click(title());
		await key('ArrowDown');
		expect(label(document.activeElement)).toBe('Oficina');
		await key('ArrowDown');
		await key('ArrowDown');
		expect(label(document.activeElement)).toBe('Pessoal');
		await key('ArrowUp');
		expect(label(document.activeElement)).toBe('Loja');
		await key('Home');
		expect(label(document.activeElement)).toBe('Pessoal');
		await key('End');
		expect(label(document.activeElement)).toBe('Loja');
		expect(menu()).not.toBeNull();
	});

	test('a press outside closes it and gives the keys back', async () => {
		const { calls } = rail();
		await click(title());
		document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
		await settle();
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(1);
	});

	test('a press on the menu or the title keeps the focus where it is', async () => {
		// The window's WebKit moves no focus to a pressed button, and drops it from the one that had it:
		// the menu would close under the press before its click came.
		rail();
		await click(title());
		for (const at of [items()[1], title()]) {
			const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
			at?.dispatchEvent(down);
			expect(down.defaultPrevented).toBe(true);
		}
		document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
	});

	test('a click on the title of an open menu closes it, and the keys go back', async () => {
		const { calls } = rail();
		await click(title());
		await click(title());
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(1);
	});

	test('Tab closes it and lets the focus go on its way', async () => {
		const { calls } = rail();
		await click(title());
		await key('Tab');
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(0);
	});

	test('the window going to the back closes it and gives the keys back, there when it returns', async () => {
		// Cmd+Tab with the menu open: the focus leaves for no one. Closed with no one given the keys,
		// his first key back in the window would go nowhere (argos-pr-28's note on #52).
		const { calls } = rail();
		await click(title());
		const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
		items()[0].dispatchEvent(new FocusEvent('focusout', { bubbles: true, relatedTarget: null }));
		hasFocus.mockRestore();
		await settle();
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(1);
	});

	test('the focus going into the column page closes it and stays there', async () => {
		// A press in the column's frame never reaches the window; its focus leaves for no element of
		// the window, which still has the focus.
		const { calls } = rail();
		await click(title());
		const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
		// WebKit and Chromium leave the focus on the body until after the close is looked at; the frame
		// gets it only later (#60's second review). Mutation: a focus on the body read as one that fell.
		const active = vi.spyOn(document, 'activeElement', 'get').mockReturnValue(document.body);
		items()[0].dispatchEvent(new FocusEvent('focusout', { bubbles: true, relatedTarget: null }));
		await settle();
		active.mockRestore();
		hasFocus.mockRestore();
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(0);
	});

	test('the focusout Chromium says for an item argosd moves closes nothing', async () => {
		// The item moved is still in the page, and the list's effect gave it the focus back.
		// Mutation: the close that waits checks only that the item is still there.
		const { calls, props } = rail();
		await click(title());
		const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
		document.activeElement?.dispatchEvent(new FocusEvent('focusout', { bubbles: true, relatedTarget: null }));
		props.profiles = [PROFILES[1], PROFILES[2], PROFILES[0]];
		flushSync();
		hasFocus.mockRestore();
		await settle();
		expect(menu()).not.toBeNull();
		expect(label(document.activeElement)).toBe('Pessoal');
		expect(calls.dismissed).toBe(0);
	});

	test('the focus going out of it closes it', async () => {
		const { calls, terminal } = rail();
		await click(title());
		terminal.focus();
		await settle();
		expect(menu()).toBeNull();
		expect(calls.dismissed).toBe(0);
	});
});

describe("the rail's glass", () => {
	const nav = () => document.querySelector<HTMLElement>('nav.rail');

	test('with no choice the rail is the glass of today', () => {
		rail();
		expect(nav()?.dataset.glass).toBe('blur');
	});

	test('each choice is drawn, and a new one at once', () => {
		const { props } = rail({ glass: 'clear' });
		expect(nav()?.dataset.glass).toBe('clear');
		props.glass = 'none';
		flushSync();
		expect(nav()?.dataset.glass).toBe('none');
	});
});
