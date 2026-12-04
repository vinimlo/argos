// The page, mounted as the window mounts it: who has the keys between the chosen session's terminal
// and the row's shell in the column, and the question of Tirar do trilho. jsdom draws no canvas, so
// xterm and its addons are stand-ins (as in terminals.svelte.test.ts), and so are the Tauri modules
// of the shell; the store is the page's own, on a transport the test answers for.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

import Page from '../src/routes/+page.svelte';
import { actOf } from '../src/lib/commandView';
import { SESSION_KEY_EVENT } from '../src/lib/keys';
import { takeText } from '../src/lib/shell';
import type { Reply, Transport } from '../src/lib/transport';
import type { PendingItem } from '../src/lib/pending';
import type { DaemonEvent, ProfileView, SessionView, TerminalView } from '../src/lib/types';

// The plan's phrases, as argosd sends them and as the window says them.
const RUNNING = 'O terminal desta sessão está rodando um comando.';
const OCCUPIED = 'O terminal está ocupado.';
const NOT_THE_WINDOW = 'Só a janela do Argos fala com o terminal da coluna.';
const REOPEN = 'Reabra a janela do Argos para usar o terminal.';
const OLD_DAEMON = 'O terminal chega quando o processo de fundo for reiniciado.';
// The window shell's phrase for a request with no answer (`src-tauri/src/client.rs`).
const NO_ANSWER = 'O processo de fundo não respondeu.';
/** Every kind of his own input the window must hear, written out here so the list is pinned, not imported. */
const OWN_KINDS = [
	'keydown',
	'keyup',
	'pointerdown',
	'pointerup',
	'mousedown',
	'mouseup',
	'click',
	'touchend',
	'beforeinput',
	'input',
	'paste',
	'cut',
	'copy',
	'compositionend',
	'contextmenu'
];

/** What the tests read of a stand-in xterm: which terminal it is, how often it took the keyboard or scrolled. */
interface StandIn {
	kind: 'main' | 'shell';
	element: HTMLElement | undefined;
	focused: number;
	scrolled: number;
	disposed: boolean;
	/** What was pasted into it, as a dropped file is. */
	pasted: string[];
}

/** The take a piece layer's terminal's word calls. */
type Take = (text: string) => Promise<string | null>;

const hoisted = vi.hoisted(() => ({
	made: [] as unknown[],
	transport: null as unknown,
	/** Every piece layer made, with its xterm and its take. */
	layers: [] as { term: unknown; take?: (text: string) => Promise<string | null>; ask?: (link: unknown) => void }[],
	/** What the page listens to from the shell (`argos://dropped`, the menu keys), by event. */
	heard: {} as Record<string, (e: { payload: unknown }) => void>,
	/** The items of every native menu the page built, newest last. */
	menus: [] as { id: string; text: string; action: () => void }[][]
}));

vi.mock('@xterm/xterm', () => {
	const disposable = () => ({ dispose() {} });
	class Terminal {
		cols = 100;
		rows = 30;
		element: HTMLElement | undefined;
		kind: 'main' | 'shell' = 'main';
		options: Record<string, unknown> = {};
		unicode = { activeVersion: '6' };
		modes = { bracketedPasteMode: true };
		buffer = { active: { type: 'normal', length: 0, viewportY: 0, baseY: 0, getLine: () => undefined } };
		focused = 0;
		scrolled = 0;
		disposed = false;
		constructor() {
			hoisted.made.push(this);
		}
		loadAddon() {}
		open(host: HTMLElement) {
			this.element = host;
			this.kind = host.closest('section.shell') ? 'shell' : 'main';
		}
		attachCustomKeyEventHandler() {}
		onData = disposable;
		onBinary = disposable;
		onResize = disposable;
		onScroll = disposable;
		write(_data: unknown, done?: () => void) {
			done?.();
		}
		focus() {
			this.focused += 1;
		}
		pasted: string[] = [];
		paste(text: string) {
			this.pasted.push(text);
		}
		scrollToLine() {
			this.scrolled += 1;
		}
		dispose() {
			this.disposed = true;
		}
	}
	return { Terminal };
});
vi.mock('@xterm/addon-fit', () => ({ FitAddon: class { fit() {} } }));
vi.mock('@xterm/addon-unicode11', () => ({ Unicode11Addon: class {} }));
vi.mock('@xterm/addon-webgl', () => ({
	WebglAddon: class {
		onContextLoss() {
			return { dispose() {} };
		}
		dispose() {}
	}
}));
vi.mock('$lib/pieceLayer', () => ({
	createPieceLayer: (
		term: unknown,
		_activity: unknown,
		_overlay: unknown,
		ask?: (link: unknown) => void,
		take?: (text: string) => Promise<string | null>
	) => {
		hoisted.layers.push({ term, take, ask });
		return { scan() {}, painted: () => 0, dispose() {} };
	}
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => undefined }));
vi.mock('@tauri-apps/api/event', () => ({
	listen: async (event: string, on: (e: { payload: unknown }) => void) => {
		hoisted.heard[event] = on;
		return () => {};
	}
}));
vi.mock('@tauri-apps/api/menu', () => ({
	Menu: {
		new: async (options: { items: { id: string; text: string; action: () => void }[] }) => {
			hoisted.menus.push(options.items);
			return { popup: async () => {} };
		}
	}
}));
vi.mock('@tauri-apps/api/path', () => ({ homeDir: async () => '/Users/v' }));
vi.mock('@tauri-apps/api/webview', () => ({
	getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} })
}));
vi.mock('$lib/transport', async (original) => ({
	...(await original<typeof import('../src/lib/transport')>()),
	tauriTransport: () => hoisted.transport
}));

vi.stubGlobal(
	'ResizeObserver',
	class {
		observe() {}
		unobserve() {}
		disconnect() {}
	}
);
/** The frames asked for, run when the test lets time pass. */
const frames: FrameRequestCallback[] = [];
vi.stubGlobal('requestAnimationFrame', (run: FrameRequestCallback) => frames.push(run));
vi.stubGlobal('cancelAnimationFrame', () => {});
// Reduced motion: the arrival of a session draws no animation.
vi.stubGlobal('matchMedia', () => ({ matches: true, addEventListener() {}, removeEventListener() {} }));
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

type Body = { op: string } & Record<string, unknown>;

/** A transport that keeps what was asked and lets the test answer for the background process. */
function fakeTransport() {
	const asked: Body[] = [];
	/** What argosd answers each operation, in turn; none left, it answers with no refusal. */
	const answers: Record<string, (number | string | null | Partial<Reply>)[]> = {};
	/** Requests of an operation whose answer the test gives when it chooses, in turn. */
	const deferred: Record<string, { answer?: (error: string | null) => void }[]> = {};
	/** Operations whose request fails on the way, as a bug of the page or the shell would. */
	const rejects = new Set<string>();
	let listener: ((e: DaemonEvent) => void) | null = null;
	const transport: Transport = {
		async request(body) {
			const b = body as Body;
			asked.push(b);
			if (rejects.has(b.op)) throw new Error(`${b.op} lost on the way`);
			const slot = deferred[b.op]?.shift();
			if (slot) return new Promise<Reply>((done) => (slot.answer = (error) => done({ error, key: null })));
			const answer = answers[b.op]?.shift();
			if (typeof answer === 'number') return { error: null, key: null, mail_left: answer };
			if (answer !== null && typeof answer === 'object') return { error: null, key: null, ...answer };
			return { error: answer ?? null, key: null };
		},
		async send(body) {
			asked.push(body as Body);
		},
		subscribe(on) {
			listener = on;
		},
		written() {},
		duckosUp: async () => true,
		openLink: async () => ({ read: null, error: null }),
		sessionLines: async () => ({})
	};
	const emit = (e: DaemonEvent) => {
		if (!listener) throw new Error('nobody subscribed');
		listener(e);
		flushSync();
	};
	/** The next request of `op` waits; the function returned answers it (a refusal, or none). */
	const defer = (op: string) => {
		const slot: { answer?: (error: string | null) => void } = {};
		(deferred[op] ??= []).push(slot);
		return async (error: string | null = null) => {
			if (!slot.answer) throw new Error(`no ${op} was asked`);
			slot.answer(error);
			await settle();
		};
	};
	return { transport, asked, answers, rejects, emit, defer };
}

/** The row has a terminal, and argosd hosts no shell for it yet. */
const NONE: TerminalView = { open: false, busy: false };
/** A shell lives for the row, and runs a command. */
const BUSY: TerminalView = { open: true, busy: true };

function row(key: string, number: number, open: boolean, terminal: TerminalView = NONE): SessionView {
	return {
		key,
		number,
		name: `bancada-${number}`,
		cwd: `/Users/v/workspace/obra-${number}`,
		central: false,
		open,
		activity: open ? 'idle' : null,
		reason: null,
		claude_session_id: `0c5e9a1d-7b3f-4e2a-9d6c-${String(number).padStart(12, '0')}`,
		closed_at: open ? null : 1_700_000_000,
		reading: 'duckos',
		pid: open ? 4000 + number : null,
		arriving: false,
		profile: 'workspace',
		terminal
	};
}

/** What is on its way lands, the page draws it, and the frames it asked for come. */
async function settle() {
	for (let round = 0; round < 4; round++) {
		for (let i = 0; i < 10; i++) await Promise.resolve();
		flushSync();
		for (const run of frames.splice(0)) run(0);
	}
}

/**
 * What the window reads of a gesture of his (`navigator.userActivation`, which jsdom has not): a
 * test's click in the page sets it, and every test starts with none.
 */
const activation = { isActive: false };
Object.defineProperty(navigator, 'userActivation', { value: activation, configurable: true });

let teardown: (() => void) | null = null;
afterEach(() => {
	activation.isActive = false;
	teardown?.();
	teardown = null;
	hoisted.made.splice(0);
	hoisted.layers.splice(0);
	for (const event of Object.keys(hoisted.heard)) delete hoisted.heard[event];
	frames.splice(0);
	localStorage.clear();
});

/** The page on a connected argosd with these rows, none chosen yet; `duckos` false, a duck-os never up. */
async function opened(rows: SessionView[], { duckos = true } = {}) {
	const t = fakeTransport();
	t.transport.duckosUp = async () => duckos;
	hoisted.transport = t.transport;
	// What listens on the window, for his own input as the column's watch hears it.
	const listening = vi.spyOn(window, 'addEventListener');
	const page = mount(Page, { target: document.body });
	await settle();
	t.emit({ kind: 'connected' });
	t.emit({ kind: 'sessions', sessions: rows, outside: [] });
	await settle();
	teardown = () => {
		unmount(page);
		document.body.replaceChildren();
		listening.mockRestore();
	};
	/** The window listeners added in their capture phase, by the kind of event. */
	const captured = (kind: string) =>
		(listening.mock.calls as unknown[][]).filter(([k, , o]) => k === kind && o === true).map(([, l]) => l);
	const terms = () => hoisted.made as StandIn[];
	return {
		...t,
		/** How many times each of the two terminals took the keyboard, all rows together. */
		focus: () => ({
			main: terms().filter((x) => x.kind === 'main').reduce((n, x) => n + x.focused, 0),
			shell: terms().filter((x) => x.kind === 'shell').reduce((n, x) => n + x.focused, 0)
		}),
		/** A key of the window, as the page hears it. */
		async press(init: KeyboardEventInit) {
			window.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));
			await settle();
		},
		/** A lens of the switch on the sheet's header. */
		async lens(label: string) {
			const button = [...document.querySelectorAll<HTMLButtonElement>('nav.views button')].find(
				(b) => b.textContent?.trim() === label
			);
			if (!button) throw new Error(`no lens ${label}`);
			button.click();
			await settle();
		},
		/** An act of the sheet's header for the chosen session, or a button of the open dialog. */
		async click(label: string, within = 'header.sheet-head .actions') {
			const button = [...document.querySelectorAll<HTMLButtonElement>(`${within} button`)].find(
				(b) => b.textContent?.trim() === label
			);
			if (!button) throw new Error(`no ${label} in ${within}`);
			button.click();
			await settle();
		},
		dismisses: () => t.asked.filter((b) => b.op === 'dismiss'),
		dialog: () => document.querySelector<HTMLDialogElement>('dialog[open]'),
		frame: () => document.querySelector('section.column iframe')?.getAttribute('src') ?? null,
		shellOnScreen: () => document.querySelector('section.column .shell-pane.shown') !== null,
		/** The terminal's word shows in the session terminal (`.takes`). */
		takes: () => document.querySelector('section.terminal')?.classList.contains('takes') ?? false,
		/**
		 * What the terminal's word in a session's answer calls: the chosen session's (its terminal is
		 * the one on screen), or, with `chosen` false, another mounted one's.
		 */
		takeOf(chosen = true): Take {
			const shown = document.querySelector('section.terminal .host.shown');
			const layer = hoisted.layers.find((l) => ((l.term as StandIn).element === shown) === chosen);
			if (!layer?.take) throw new Error('no take handed to that terminal');
			return layer.take;
		},
		/** What the second button of a lone code in the chosen session's answer asks the window (a file's, a picture's). */
		ask(link: unknown) {
			const shown = document.querySelector('section.terminal .host.shown');
			const layer = hoisted.layers.find((l) => (l.term as StandIn).element === shown);
			if (!layer?.ask) throw new Error('no ask handed to that terminal');
			layer.ask(link);
		},
		/** A button of the chosen session's answer for a command whose copy is `copy`, as C3 draws it. */
		button(copy: string) {
			const act = actOf({ file: null, open: null, take: takeText(copy) }, undefined, this.takeOf());
			if (!act) throw new Error(`no terminal word for ${copy}`);
			return act;
		},
		/**
		 * The column's page, as a card of its Pendências speaks to the window: after his click there
		 * (the pointer over the frame, a gesture of his, the DOM focus in the frame), each left out by
		 * `pointer`, `active` or `focus` false (`focus` false leaves out all three), and what the
		 * window answers it kept in `said`. `onPost` runs as each answer is posted.
		 */
		card({
			focus = true,
			pointer = focus,
			active = focus,
			onPost
		}: { focus?: boolean; pointer?: boolean; active?: boolean; onPost?: () => void } = {}) {
			const frame = document.querySelector<HTMLIFrameElement>('section.column iframe');
			const page = frame?.contentWindow;
			if (!frame || !page) throw new Error('no page in the column');
			// His click in the page: the pointer comes over the frame, the gesture is his, the frame has the focus.
			if (pointer) frame.dispatchEvent(new MouseEvent('pointerenter'));
			activation.isActive = active;
			if (focus) frame.focus();
			const said: unknown[] = [];
			const poster = page as unknown as { postMessage: (message: unknown, origin: string) => void };
			vi.spyOn(poster, 'postMessage').mockImplementation((message, origin) => {
				said.push([message, origin]);
				onPost?.();
			});
			/** A message of the page, as the window hears one from that frame and the duck-os. */
			async function send(data: unknown) {
				const e = new MessageEvent('message', { data, origin: 'http://localhost:3200' });
				Object.defineProperty(e, 'source', { value: page });
				window.dispatchEvent(e);
				await settle();
			}
			/** What is on its way lands, until the window answered `count` times or had time enough to. */
			async function answered(count: number) {
				await until(() => said.length >= count);
				await settle();
			}
			return {
				frame,
				said,
				answered,
				send,
				/** What the window answered, the message alone. */
				results: () => said.map((s) => ((s as [{ result?: string }, string])[0].result)),
				takes: (command: string) => send({ kind: 'takes', command }),
				take: (id: string | null, command: string) => send({ kind: 'take', id, command })
			};
		},
		/** The name of the chosen session, on the sheet's header. */
		chosen: () => document.querySelector('header.sheet-head h1')?.textContent ?? null,
		/**
		 * The column's watch, as it hears one kind of his own input: of the window listeners added in
		 * their capture phase, the one added for the most of the eight kinds (the links' Cmd watch
		 * takes two of them), and only if it was added for this kind too.
		 */
		watcher(kind: string): (e: unknown) => void {
			const kinds = OWN_KINDS;
			const count = new Map<unknown, number>();
			for (const k of kinds) for (const l of new Set(captured(k))) count.set(l, (count.get(l) ?? 0) + 1);
			const most = Math.max(0, ...count.values());
			const watch = [...count].filter(([, n]) => n === most).map(([l]) => l);
			if (watch.length !== 1) throw new Error(`no one watch on the window (${watch.length} with ${most} kinds)`);
			if (!captured(kind).includes(watch[0])) throw new Error(`the watch does not hear ${kind}`);
			return watch[0] as (e: unknown) => void;
		},
		/**
		 * A key or a click of his in the window, as that kind's listener hears it (jsdom makes no
		 * trusted event), trusted unless said.
		 */
		ownInput(type: string, isTrusted = true) {
			this.watcher(type)({ isTrusted, type });
		},
		/**
		 * A move of his on the window, at a point off the column's frame (jsdom lays every element
		 * out at 0×0 in the corner), as the column's pointermove watch hears it, trusted.
		 */
		moveOn(x = 5, y = 5) {
			for (const l of captured('pointermove')) (l as (e: unknown) => void)({ isTrusted: true, clientX: x, clientY: y });
		},
		/** The window's element that keeps the keys, typing nowhere, while a card's line is on its way. */
		holder: () => document.querySelector<HTMLElement>('section.column .holder'),
		places: () => t.asked.filter((b) => b.op === 'terminal_place'),
		/** Every line over the chosen row's shell, in order. */
		over: () => [...document.querySelectorAll('section.shell .over p')].map((p) => p.textContent),
		/** How many times the sessions' own terminals scrolled. */
		scrolls: () => terms().filter((x) => x.kind === 'main').reduce((n, x) => n + x.scrolled, 0)
	};
}

const pending = (r: SessionView) =>
	`http://localhost:3200/embed/pending?session=${r.claude_session_id}&host=argos&profile=workspace`;

describe('the Pendências do Argos as the lens of a Mac with no duck-os (spec 2026-11-17 §4.3, after slice 1)', () => {
	const request = (key: string): PendingItem => ({
		id: '0123456789abcdef',
		key,
		conversation: null,
		kind: 'task',
		title: 'Rodar o roteiro inventado.',
		body: '',
		commands: ['make teste'],
		state: 'open',
		seen_at: 100,
		removed_at: null,
		note: null
	});
	const lists = (t: { asked: { op: string }[] }) => t.asked.filter((b) => b.op === 'pending_list');

	test('with no duck-os, the column is there and its Pendências are the Argos\'s own', async () => {
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)], { duckos: false });
		await t.press({ key: '1', metaKey: true });
		// Mutation: the column left to the duck-os alone -> on a Mac with no duck-os the terminal
		// takes the width, and his requests are nowhere but in a menu.
		expect(document.querySelector('.column-slot.gone')).toBeNull();
		expect(document.querySelector('section.column section.pending')).not.toBeNull();
		expect(document.querySelector('.sheet-head .switch button.on')?.textContent?.trim()).toBe('Pendências');
		// Mutation: the lens drawn with no list asked -> it says nothing waits while requests do.
		expect(lists(t)).toContainEqual({ op: 'pending_list', key: 'k-a' });
		t.emit({ kind: 'pending', key: 'k-a', items: [request('k-a')] });
		await settle();
		expect(document.querySelector('section.pending')?.textContent).toContain('Rodar o roteiro inventado.');
		// Another session: its own list is asked for.
		await t.press({ key: '2', metaKey: true });
		expect(lists(t)).toContainEqual({ op: 'pending_list', key: 'k-b' });
	});

	test('a closed row\'s request folds under De sessões encerradas, a sleeping row\'s stays in Em outras sessões', async () => {
		// The review of #213: asleep, a row comes back with the same conversation.
		const sleeping = { ...row('k-c', 4, false), asleep: true };
		const t = await opened([row('k-a', 2, true), row('k-b', 3, false), sleeping], { duckos: false });
		await t.press({ key: '1', metaKey: true });
		const closed = { ...request('k-b'), id: 'bbbbbbbbbbbbbbbb', title: 'Ler a fechada.' };
		const asleep = { ...request('k-c'), id: 'cccccccccccccccc', title: 'Ler a que dorme.' };
		t.emit({ kind: 'pending', key: 'k-a', items: [request('k-a')], elsewhere: [closed, asleep] });
		await settle();
		const text = (id: string) => document.querySelector(`#${id}`)?.textContent ?? '';
		// Mutation: no row ended -> the closed one's request among the live ones.
		expect(text('pendencias-encerradas')).toContain('Ler a fechada.');
		expect(text('pendencias-outras')).not.toContain('Ler a fechada.');
		// Mutation: every closed row ended -> the sleeping one's request among the ended.
		expect(text('pendencias-outras')).toContain('Ler a que dorme.');
		expect(text('pendencias-encerradas')).not.toContain('Ler a que dorme.');
	});

	test('another row\'s change asks the shown list again only with the lens on screen', async () => {
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)], { duckos: false });
		await t.press({ key: '1', metaKey: true });
		await settle();
		t.emit({ kind: 'pending', key: 'k-a', items: [request('k-a')] });
		await settle();
		const asked = () => lists(t).filter((b) => (b as { key?: string }).key === 'k-a').length;
		const before = asked();
		t.emit({ kind: 'pending', key: 'k-b', items: [request('k-b')] });
		await settle();
		// Mutation: the page never saying the lens is on screen -> the list goes stale.
		expect(asked()).toBe(before + 1);
		const lens = [...document.querySelectorAll<HTMLButtonElement>('.sheet-head .switch button')].find(
			(b) => b.textContent?.trim() === 'Panorama'
		);
		expect(lens).toBeDefined();
		lens?.click();
		await settle();
		const away = asked();
		t.emit({ kind: 'pending', key: 'k-b', items: [] });
		await settle();
		// Mutation: the page saying it is on screen once and never off -> it asks with the lens away.
		expect(asked()).toBe(away);
	});

	test('with the duck-os up, the Pendências stay the duck-os\'s page, as on his Mac', async () => {
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		// Mutation: the Argos's lens taking over where the duck-os answers -> his Pendências change under him.
		expect(t.frame()).toBe(pending(row('k-a', 2, true)));
		expect(document.querySelector('section.column section.pending')).toBeNull();
		expect(lists(t)).toEqual([]);
	});

	test('the terminal word of a request\'s command places it at the row\'s shell, and never runs it', async () => {
		const t = await opened([row('k-a', 2, true)], { duckos: false });
		await t.press({ key: '1', metaKey: true });
		t.emit({ kind: 'pending', key: 'k-a', items: [request('k-a')] });
		await settle();
		const word = [...document.querySelectorAll<HTMLButtonElement>('section.pending button')].find((b) => b.textContent?.trim() === 'terminal');
		// Mutation: only the copy -> the line has to be pasted by hand.
		expect(word).toBeDefined();
		word?.click();
		await until(() => t.places().length > 0);
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-a', text: 'make teste' }]);
		expect(t.asked.filter((b) => b.op === 'terminal_input' || b.op === 'input')).toEqual([]);
	});

	test('responder pastes his answer into the session, and the lens stays with desfazer', async () => {
		// His Mac: the duck-os up, the Argos list opened from the menu (Cmd+Alt+P).
		const r = row('k-a', 2, true);
		const t = await opened([r]);
		await t.press({ key: '1', metaKey: true });
		hoisted.heard[SESSION_KEY_EVENT]({ payload: 'argos-pending' });
		await settle();
		const head = 'Sobre a decisão: Trocar agora?\nMinha resposta: ';
		const decision = {
			...request('k-a'),
			id: 'dddddddddddddddd',
			kind: 'decision' as const,
			title: 'Trocar agora?',
			commands: [],
			conversation: r.claude_session_id,
			answer: { head, room: 100 }
		};
		t.emit({ kind: 'pending', key: 'k-a', items: [decision] });
		await settle();
		const word = (w: string) =>
			[...document.querySelectorAll<HTMLButtonElement>('section.pending button')].find((b) => b.textContent?.trim() === w);
		// Mutation: the column without the answer's way -> no responder at all.
		word('responder')?.click();
		await settle();
		const box = document.querySelector<HTMLTextAreaElement>('section.pending textarea')!;
		box.value = 'depois';
		box.dispatchEvent(new Event('input', { bubbles: true }));
		await settle();
		word('levar à sessão')?.click();
		await settle();
		const pasted = (hoisted.made as StandIn[]).flatMap((x) => x.pasted);
		expect(pasted).toEqual([head + 'depois']);
		expect(t.asked).toContainEqual({ op: 'pending_remove', item: 'dddddddddddddddd' });
		// Mutation: choosing the session as any answer does -> the lens closes and desfazer is gone.
		expect(document.querySelector('section.pending')?.textContent).toContain('Saiu: Trocar agora?');
		expect(word('desfazer')).toBeDefined();
	});

	test('a command the terminal does not take has only the copy', async () => {
		const t = await opened([row('k-a', 2, true)], { duckos: false });
		await t.press({ key: '1', metaKey: true });
		t.emit({ kind: 'pending', key: 'k-a', items: [{ ...request('k-a'), commands: ['/compact'] }] });
		await settle();
		const words = [...document.querySelectorAll<HTMLButtonElement>('section.pending .command button')].map((b) => b.textContent?.trim());
		// Mutation: the word on every command -> a slash command would go to a shell.
		expect(words).toEqual(['copiar']);
	});
});

describe('who has the keys, on the page', () => {
	test('the Terminal chosen gives them to the shell, once it is on screen', async () => {
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		const before = t.focus();
		await t.lens('Terminal');
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus()).toEqual({ main: before.main, shell: before.shell + 1 });
	});

	test('Cmd+Option+↓, the divider moved, a show and a Cmd+1 of the session already chosen leave them with the shell', async () => {
		// Review of B6: each one gave the keys to the main terminal, and the shell command he went on
		// typing reached Claude Code as a prompt. Mutation: these acts give the keys back (for the
		// last one, `select()` read as a session chosen).
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		let at = t.focus();
		await t.press({ key: 'ArrowDown', metaKey: true, altKey: true });
		expect(t.asked.some((b) => b.op === 'reorder')).toBe(true);
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
		at = t.focus();
		document.querySelector('.spine')?.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
		await settle();
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
		at = t.focus();
		t.emit({ kind: 'show', key: 'k-a' });
		await settle();
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
		at = t.focus();
		// The rail's own key for the row already chosen, through `select()`, as a press on its row.
		await t.press({ key: '1', metaKey: true });
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
	});

	test('another session chosen gives them to its terminal, and coming back to the Terminal takes none by itself', async () => {
		// Item 14 of the design: choosing a session gives the keys back, as before the shell.
		// Mutation: a session chosen read as an act -> from one shell straight into the next row's.
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)]);
		// k-b's last lens is its Terminal too.
		await t.press({ key: '2', metaKey: true });
		await t.lens('Terminal');
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		let at = t.focus();
		await t.press({ key: '2', metaKey: true });
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus().main).toBeGreaterThan(at.main);
		expect(t.focus().shell).toBe(at.shell);
		at = t.focus();
		// k-a comes back to its Terminal, which he chose before: the keys stay with its session.
		await t.press({ key: '1', metaKey: true });
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus().main).toBeGreaterThan(at.main);
		expect(t.focus().shell).toBe(at.shell);
	});

	test('another lens while the shell has them gives them to the session terminal', async () => {
		// Review of B6: the hidden shell kept the keys (a tab opened from it, another lens chosen).
		// Mutation: the owner changed and no focus moved -> his keys go to a shell he cannot see.
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		const at = t.focus();
		await t.lens('Pendências');
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual({ main: at.main + 1, shell: at.shell });
	});

	test('the chosen row taken off by argosd leaves the next one at its Pendências, with the keys in its terminal', async () => {
		// Plan review item 4, and the review of B6: the next one's last lens was its Terminal, and
		// nobody had the keys. Mutation: the next row comes back to its Terminal.
		const a = row('k-a', 2, true);
		const b = row('k-b', 3, true);
		const t = await opened([a, b]);
		await t.press({ key: '2', metaKey: true });
		await t.lens('Terminal');
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		const at = t.focus();
		t.emit({ kind: 'sessions', sessions: [b], outside: [] });
		await settle();
		expect(t.shellOnScreen()).toBe(false);
		expect(t.frame()).toBe(pending(b));
		expect(t.focus().main).toBeGreaterThan(at.main);
		expect(t.focus().shell).toBe(at.shell);
	});

	test('taken off by the window, the same', async () => {
		const a = row('k-a', 2, false);
		const b = row('k-b', 3, true);
		const t = await opened([a, b]);
		await t.press({ key: '2', metaKey: true });
		await t.lens('Terminal');
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		const at = t.focus();
		await t.click('Tirar do trilho');
		expect(t.dismisses()).toEqual([{ op: 'dismiss', key: 'k-a' }]);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.frame()).toBe(pending(b));
		expect(t.focus().main).toBeGreaterThan(at.main);
		expect(t.focus().shell).toBe(at.shell);
	});
});

/** A row from an argosd older than the column terminal: no `terminal` in its line. */
function old(key: string, number: number): SessionView {
	const { terminal: _none, ...rest } = row(key, number, true);
	return rest;
}

/** Until `done` holds, or what is on its way had time enough to land. */
async function until(done: () => boolean) {
	for (let i = 0; i < 20 && !done(); i++) await settle();
}

describe('the profile keys, on the page', () => {
	// Ctrl+Cmd+1…9 shows the profile at that place of the title's menu, from the page or from the
	// app's menu (#59's review: the page's branch had no test of its own).
	const PROFILES: ProfileView[] = [
		{ id: 'workspace', root: '/Users/v/workspace', label: 'Pessoal' },
		{ id: 'oficina', root: '/Users/v/oficina', label: 'Oficina' }
	];

	/** One row in each profile, the first one chosen, its terminal with the keys. */
	async function twoProfiles() {
		const a = row('k-a', 2, true);
		const b = { ...row('k-b', 3, true), profile: 'oficina' };
		const t = await opened([a, b]);
		t.emit({ kind: 'sessions', sessions: [a, b], outside: [], profiles: PROFILES });
		await settle();
		await t.press({ key: '1', metaKey: true });
		return t;
	}

	const digit = (n: number) => ({ key: String(n), code: `Digit${n}`, metaKey: true, ctrlKey: true });
	/** Shift+Cmd and a digit (his request of 13/11), as a US keyboard gives it: the character is the shifted one. */
	const shifted = (n: number) => ({ key: '!@#$%^&*('[n - 1], code: `Digit${n}`, metaKey: true, shiftKey: true });

	test('Shift+Cmd+2 shows the second profile\'s session, and Shift+Cmd+1 the first again', async () => {
		// Mutation: the page reading Shift+Cmd only for P -> nothing changes.
		const t = await twoProfiles();
		const at = t.focus();
		await t.press(shifted(2));
		expect(t.chosen()).toBe('bancada-3');
		expect(t.focus().main).toBeGreaterThan(at.main);
		await t.press(shifted(1));
		expect(t.chosen()).toBe('bancada-2');
	});

	test('Ctrl+Cmd+2 shows the second profile\'s session, and the keys go to its terminal', async () => {
		// Mutation: the position read from 0.
		const t = await twoProfiles();
		expect(t.chosen()).toBe('bancada-2');
		const at = t.focus();
		await t.press(digit(2));
		expect(t.chosen()).toBe('bancada-3');
		expect(t.focus().main).toBeGreaterThan(at.main);
		expect(t.focus().shell).toBe(at.shell);
		await t.press(digit(1));
		expect(t.chosen()).toBe('bancada-2');
	});

	test('from a shell with the keys, the other profile\'s session gets them, its Terminal on screen', async () => {
		// Item 14 of the design: another profile is another session chosen, so the keys leave the
		// shell even when the row shown comes back to its Terminal. Mutation: no keysAfter after the move.
		const t = await twoProfiles();
		await t.press(digit(2));
		await t.lens('Terminal');
		await t.press(digit(1));
		await t.lens('Terminal');
		const at = t.focus();
		await t.press(digit(2));
		expect(t.chosen()).toBe('bancada-3');
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus().main).toBeGreaterThan(at.main);
		expect(t.focus().shell).toBe(at.shell);
	});

	test('a place with no profile changes nothing, and moves no keys', async () => {
		const t = await twoProfiles();
		const at = t.focus();
		await t.press(digit(7));
		expect(t.chosen()).toBe('bancada-2');
		expect(t.focus()).toEqual(at);
	});

	test('the shown profile out of the table with the menu open: its session shows in another, with the keys', async () => {
		// #60's review, on the page's own store: argosd gives the session another profile, the store
		// shows it, and the menu closed with the focus on the body and no terminal given the keys.
		for (const extra of [[], [{ id: 'terceiro', root: '/Users/v/terceiro', label: 'Terceiro' }]]) {
			const all = [...PROFILES, ...extra];
			const a = row('k-a', 2, true);
			const b = { ...row('k-b', 3, true), profile: 'oficina' };
			const t = await opened([a, b]);
			t.emit({ kind: 'sessions', sessions: [a, b], outside: [], profiles: all });
			await settle();
			await t.press(digit(2));
			expect(t.chosen()).toBe('bancada-3');
			document
				.querySelector('.profiles .title')
				?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1 }));
			await settle();
			expect(document.activeElement?.getAttribute('role')).toBe('menuitemradio');
			const at = t.focus();
			t.emit({
				kind: 'sessions',
				sessions: [a, { ...b, profile: 'workspace' }],
				outside: [],
				profiles: all.filter((p) => p.id !== 'oficina')
			});
			await settle();
			expect(document.querySelector('[role="menu"]')).toBeNull();
			expect(t.chosen()).toBe('bancada-3');
			expect(t.focus().main).toBeGreaterThan(at.main);
			teardown?.();
			teardown = null;
		}
	});

	test('from the app\'s menu, the same', async () => {
		const t = await twoProfiles();
		const at = t.focus();
		hoisted.heard[SESSION_KEY_EVENT]({ payload: 'profile-2' });
		await settle();
		expect(t.chosen()).toBe('bancada-3');
		expect(t.focus().main).toBeGreaterThan(at.main);
	});
});

describe('Novo perfil, on the page (slice 3, part D)', () => {
	test('the Perfis menu opens the dialog, which asks argosd, and its yes gives the keys back to the terminal', async () => {
		// Mutation: no dialog of its own -> the menu item does nothing.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		hoisted.heard[SESSION_KEY_EVENT]({ payload: 'new-profile' });
		await settle();
		expect(t.dialog()?.querySelector('h2')?.textContent).toBe('Novo perfil');
		const at = t.focus();
		for (const [id, value] of [
			['#new-profile-name', 'estudio'],
			['#new-profile-folder', '/Users/v/estudio']
		]) {
			const field = document.querySelector<HTMLInputElement>(id)!;
			field.value = value;
			field.dispatchEvent(new Event('input', { bubbles: true }));
		}
		flushSync();
		document.querySelector<HTMLFormElement>('dialog[open] form')!.requestSubmit();
		await settle();
		expect(t.asked.filter((b) => b.op === 'profile_create')).toEqual([
			{ op: 'profile_create', profile: 'estudio', pastas: ['/Users/v/estudio'] }
		]);
		expect(t.dialog()).toBeNull();
		expect(t.focus().main).toBeGreaterThan(at.main);
	});
});

describe('the terminal\'s word of a command, on the page', () => {
	test('it shows with the column there and a row whose argosd hosts a shell, and only then', async () => {
		// Plan's test. Mutation: `takes` on whatever the row -> the word over a row from an older
		// argosd, where a click finds no shell.
		const t = await opened([row('k-a', 2, true), old('k-b', 3)]);
		await t.press({ key: '1', metaKey: true });
		expect(t.takes()).toBe(true);
		await t.press({ key: '2', metaKey: true });
		expect(t.takes()).toBe(false);
	});

	test('with no duck-os, the column is there for the Pendências do Argos, and the word shows', async () => {
		// Until the step of §4.3 after slice 1, a Mac with no duck-os had no column and no word. Now
		// the Argos's own Pendências are a source of the column, so its Terminal is there to take
		// the line. Mutation: `takes` deaf to the column -> the word never shows on such a Mac.
		const t = await opened([row('k-a', 2, true)], { duckos: false });
		await t.press({ key: '1', metaKey: true });
		expect(document.querySelector('.column-slot.gone')).toBeNull();
		expect(t.takes()).toBe(true);
	});

	test('a click shows the row\'s Terminal, places the button\'s text once and nothing more, and the keys go to the shell', async () => {
		// Plan's test. Mutation: the copy sent instead of the take, an Enter after it, the lens left as
		// it was, or the keys left with the session -> his next keys go on to Claude Code.
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		expect(t.frame()).toBe(pending(row('k-a', 2, true)));
		const at = t.focus();
		const scrolled = t.scrolls();
		await t.button('! make -C ~/obra-2 test').run();
		await settle();
		expect(t.shellOnScreen()).toBe(true);
		expect(document.querySelector('.sheet-head .switch button.on')?.textContent?.trim()).toBe('Terminal');
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-a', text: 'make -C ~/obra-2 test' }]);
		// Nothing runs: no key of any kind went to the shell or the session.
		expect(t.asked.filter((b) => b.op === 'terminal_input' || b.op === 'input')).toEqual([]);
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
		expect(t.over()).toEqual([]);
		// The session's terminal stayed where he had scrolled it.
		expect(t.scrolls()).toBe(scrolled);
	});

	test('a BUSY refusal is one line over the shell, the Terminal stays, and the keys keep their owner', async () => {
		// Plan's test. Mutation: the keys given to the shell on a refusal -> he types into a shell
		// that is running something; or the refusal said nowhere.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const at = t.focus();
		t.answers.terminal_place = [OCCUPIED];
		await t.button('make test').run();
		await settle();
		expect(t.shellOnScreen()).toBe(true);
		expect(t.over()).toEqual([OCCUPIED]);
		// Final review, M-1: the owner, the session's terminal, takes them again; the shell none.
		const after = t.focus();
		expect(after).toEqual({ main: at.main + 1, shell: at.shell });
		// Still the session's: another lens moves nothing (with the shell's, they would go back).
		await t.lens('Panorama');
		expect(t.focus()).toEqual(after);
	});

	test('with the keys in the shell, a refusal leaves them there', async () => {
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		const at = t.focus();
		t.answers.terminal_place = [OCCUPIED];
		await t.button('make test').run();
		await settle();
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
		// Still the shell's: another lens hands them to the session terminal.
		await t.lens('Pendências');
		expect(t.focus()).toEqual({ main: at.main + 1, shell: at.shell + 1 });
	});

	test('with the keys in the column\'s page, a refusal gives them to their owner, the session\'s terminal', async () => {
		// C5 review, M-1. Mutation: no move on a refusal -> the frame that had the focus leaves the
		// page for the shell's pane, and his keys go nowhere until he clicks.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const frame = document.querySelector<HTMLIFrameElement>('section.column iframe');
		frame?.focus();
		expect(document.activeElement).toBe(frame);
		const at = t.focus();
		t.answers.terminal_place = [OCCUPIED];
		expect(await t.takeOf()('make test')).toBe(OCCUPIED);
		await settle();
		expect(document.querySelector('section.column iframe')).toBeNull();
		expect(t.focus()).toEqual({ main: at.main + 1, shell: at.shell });
	});

	test('his typing in the session while the line is on its way keeps the keys there when it lands', async () => {
		// Re-review C-3. Mutation: typing not counted -> the landing moves the keys under the sentence
		// he is typing to Claude Code, and his Enter runs the line with his words after it at zsh.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		const at = t.focus();
		document
			.querySelector('section.terminal .host.shown')
			?.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true, cancelable: true }));
		await answer(null);
		await run;
		await settle();
		expect(t.places()).toHaveLength(1);
		expect(t.focus()).toEqual(at);
	});

	test('a key outside the session terminal while the line is on its way does not keep the keys from the shell', async () => {
		// The other side of C-3: only his keys in the session count. Mutation: any keydown counted ->
		// a key he pressed elsewhere leaves the shell without the keys after the line lands.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		const at = t.focus();
		window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true, cancelable: true }));
		await answer(null);
		await run;
		await settle();
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
	});

	test('a refusal after he chose Pendências on its way takes no focus from the page he went to', async () => {
		// Re-review B-1. Mutation: the session and lens check on the landing only -> one frame after a
		// late refusal his keys leave the duck-os page for Claude Code's input.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		await t.lens('Pendências');
		const frame = document.querySelector<HTMLIFrameElement>('section.column iframe');
		frame?.focus();
		const at = t.focus();
		await answer(OCCUPIED);
		await run;
		await settle();
		expect(t.focus()).toEqual(at);
		expect(document.activeElement).toBe(frame);
	});

	test('a landing after he chose Pendências on its way leaves the keys as they were', async () => {
		// Re-review B-1, the landing's own check, which had no test. Mutation: no lens check -> the
		// owner becomes a shell he cannot see, and a frame later the session's terminal takes the focus.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		await t.lens('Pendências');
		const frame = document.querySelector<HTMLIFrameElement>('section.column iframe');
		frame?.focus();
		const at = t.focus();
		await answer(null);
		await run;
		await settle();
		expect(t.places()).toHaveLength(1);
		expect(t.focus()).toEqual(at);
		expect(document.activeElement).toBe(frame);
	});

	test('a move of the keys while the line is on its way holds: a press in the session terminal, then the line lands', async () => {
		// C5 review, I-1. Mutation: the landing reads only the session and the lens -> the keys jump to
		// the shell while he types to Claude Code, and his Enter runs the line with his words after it.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		document.querySelector('section.terminal .host.shown')?.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
		await settle();
		const at = t.focus();
		await answer(null);
		await run;
		await settle();
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-a', text: 'make test' }]);
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus()).toEqual(at);
	});

	test('a file pasted into the session while the line is on its way keeps the keys there when it lands', async () => {
		// C5 review, I-1, the same with a drop.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		const before = t.focus();
		hoisted.heard['argos://dropped']({ payload: ['/tmp/horta/foto.png'] });
		await settle();
		const at = t.focus();
		expect(at.main).toBeGreaterThan(before.main);
		await answer(null);
		await run;
		await settle();
		expect(t.focus()).toEqual(at);
	});

	test('a refusal after a move of the keys on the way moves nothing more', async () => {
		// The same guard holds for the refusal's move (C5 review, M-1 under I-1).
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		document.querySelector('section.terminal .host.shown')?.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
		await settle();
		const at = t.focus();
		await answer(OCCUPIED);
		await run;
		await settle();
		expect(t.over()).toEqual([OCCUPIED]);
		expect(t.focus()).toEqual(at);
	});

	test('a refusal the pane already says is said once', async () => {
		// Mutation: every refusal said again -> "Reabra a janela" twice over the shell.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		t.answers.terminal_open = [NOT_THE_WINDOW];
		expect(await t.takeOf()('make test')).toBe(REOPEN);
		await settle();
		expect(t.over()).toEqual([REOPEN]);
		expect(t.places()).toEqual([]);
	});

	test('a row from an older argosd, a stale key and an inert window ask nothing and change nothing', async () => {
		// Mutation: any of them shows the Terminal or asks argosd -> a lens or a shell he did not ask for.
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true), old('k-c', 4)]);
		// k-b chosen once, so its live terminal stays mounted behind the chosen one.
		await t.press({ key: '2', metaKey: true });
		await t.press({ key: '1', metaKey: true });
		const at = t.focus();
		const frame = t.frame();
		const before = t.asked.length;
		// k-b's terminal is mounted behind the chosen one: a call of its word is a stale one.
		expect(await t.takeOf(false)('make test')).toBe(OCCUPIED);
		document.querySelector('.window')?.setAttribute('inert', '');
		expect(await t.takeOf()('make test')).toBe(OCCUPIED);
		document.querySelector('.window')?.removeAttribute('inert');
		await t.press({ key: '3', metaKey: true });
		const c = t.asked.length;
		expect(await t.takeOf()('make test')).toBe(OLD_DAEMON);
		await settle();
		expect(t.asked.slice(c)).toEqual([]);
		expect(t.asked.slice(before, c).filter((b) => b.op.startsWith('terminal_'))).toEqual([]);
		await t.press({ key: '1', metaKey: true });
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus().shell).toBe(at.shell);
		expect(t.over()).toEqual([]);
	});

	test('two clicks in a row on one button: one line lands, and the second click says nothing', async () => {
		// Plan review item 1. Mutation: no guard on the button -> the line twice at the prompt.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const button = t.button('make test');
		await Promise.all([button.run(), button.run()]);
		await settle();
		expect(t.places()).toHaveLength(1);
		expect(t.over()).toEqual([]);
	});

	test('two buttons of one row, or a button drawn again, before the first answer: one line lands, and the second says BUSY', async () => {
		// Plan review item 1 and the review of C3, addition 3: a repaint builds a button with a fresh
		// guard. Mutation: no guard per row -> two lines at the prompt.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const take = t.takeOf();
		const at = t.focus();
		const first = take('make test');
		const second = take('make test');
		expect(await second).toBe(OCCUPIED);
		expect(await first).toBeNull();
		await settle();
		expect(t.places()).toHaveLength(1);
		expect(t.over()).toEqual([OCCUPIED]);
		// The second's refusal is no move of his: the first's landing still gives the keys to the shell
		// (the refusal's own focus call, read at its frame, goes to the shell too).
		const now = t.focus();
		expect(now.main).toBe(at.main);
		expect(now.shell).toBeGreaterThan(at.shell);

		// Two different buttons, through C3's acts.
		const [one, two] = [t.button('git log'), t.button('git status')];
		await Promise.all([one.run(), two.run()]);
		await settle();
		expect(t.places().map((b) => b.text)).toEqual(['make test', 'git log']);
		expect(t.over()).toEqual([OCCUPIED]);
	});

	test('a take that fails on its way resolves with a phrase, says it, and leaves the keys with their owner', async () => {
		// Review of C3, addition 1. Mutation: the failure passed on -> C3's button drops it unseen,
		// and his click shows nothing on screen.
		const lost: unknown[] = [];
		const heard = (e: unknown) => lost.push(e);
		// Node's own process, which jsdom leaves in place (this project has no Node types).
		type Hears = (event: 'unhandledRejection', on: (e: unknown) => void) => void;
		const { process } = globalThis as unknown as { process: { on: Hears; off: Hears } };
		process.on('unhandledRejection', heard);
		try {
			const t = await opened([row('k-a', 2, true)]);
			await t.press({ key: '1', metaKey: true });
			const at = t.focus();
			t.rejects.add('terminal_place');
			await expect(t.takeOf()('make test')).resolves.toBe(NO_ANSWER);
			await settle();
			expect(t.over()).toEqual([NO_ANSWER]);
			// As any refusal: the owner, the session's terminal, takes the keys again, and the shell none.
			expect(t.focus()).toEqual({ main: at.main + 1, shell: at.shell });
			await new Promise((done) => setTimeout(done, 0));
			expect(lost).toEqual([]);
		} finally {
			process.off('unhandledRejection', heard);
		}
	});

	test('a session chosen while the line was on its way keeps the keys where that put them', async () => {
		// Mutation: the keys follow a late placement -> they jump into the next row's shell.
		const t = await opened([row('k-a', 2, true), row('k-b', 3, true)]);
		// k-b comes back to its Terminal.
		await t.press({ key: '2', metaKey: true });
		await t.lens('Terminal');
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const run = t.button('make test').run();
		await settle();
		await t.press({ key: '2', metaKey: true });
		expect(t.shellOnScreen()).toBe(true);
		const at = t.focus();
		await answer(null);
		await run;
		await settle();
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-a', text: 'make test' }]);
		expect(t.focus()).toEqual(at);
	});

	test('a press on the word takes the keys from nobody; a press elsewhere in the session terminal gives them to it', async () => {
		// Mutation: the word's press read as a press in the session terminal -> the keys leave the
		// shell before the answer, and a refusal leaves them with Claude Code.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		await t.lens('Terminal');
		const at = t.focus();
		const host = document.querySelector('section.terminal .host.shown') as HTMLElement;
		const word = document.createElement('button');
		word.className = 'copy act take';
		host.append(word);
		word.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
		await settle();
		expect(t.focus()).toEqual(at);
		host.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
		await settle();
		expect(t.focus()).toEqual({ main: at.main + 1, shell: at.shell });
	});
});

describe('the terminal\'s button of a card of the column, on the page', () => {
	const DUCKOS = 'http://localhost:3200';
	/** The one lens of the switch that is on. */
	const lensOn = () => document.querySelector('.sheet-head .switch button.on')?.textContent?.trim() ?? null;
	/** His key in the chosen session's terminal, as he types to Claude Code. */
	const typeInSession = () =>
		document
			.querySelector('section.terminal .host.shown')
			?.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true, cancelable: true }));

	test('the page asks whether a command goes, and hears the text that would go, or none for one the word never takes', async () => {
		// Mutation: `takes` deaf to the rule -> the card draws a button for `/clear`.
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		const before = t.asked.length;
		// It changes nothing, so it needs no focus.
		const page = t.card({ focus: false });
		await page.takes('! make -C ~/obra-2 test');
		await page.takes('/clear');
		expect(page.said).toEqual([
			[{ kind: 'takes-result', command: '! make -C ~/obra-2 test', text: 'make -C ~/obra-2 test' }, DUCKOS],
			[{ kind: 'takes-result', command: '/clear', text: null }, DUCKOS]
		]);
		expect(t.asked.slice(before).filter((b) => b.op.startsWith('terminal_'))).toEqual([]);
	});

	test('with the chosen row on an argosd that hosts no shell, the page hears no text', async () => {
		// Mutation: `takes` deaf to the shell -> the card draws a button that can place nothing.
		const t = await opened([old('k-c', 2)]);
		await t.press({ key: '1', metaKey: true });
		const page = t.card({ focus: false });
		await page.takes('make test');
		expect(page.said).toEqual([[{ kind: 'takes-result', command: 'make test', text: null }, DUCKOS]]);
	});

	test('a card of a closed row not chosen: its text goes to that row\'s shell, the page is told first, then that row\'s Terminal shows with the keys', async () => {
		// Plan's tests (a closed row's conversation is found; the answer before the switch). Mutation:
		// the switch first -> the answer goes to a page already gone; the chosen row's shell instead ->
		// the line at another folder's prompt; no keys -> his next key goes on to Claude Code.
		const a = row('k-a', 2, true);
		const b = row('k-b', 3, false);
		const t = await opened([a, b]);
		await t.press({ key: '1', metaKey: true });
		const at = t.focus();
		let chosenWhenTold: string | null = null;
		const page = t.card({
			onPost: () => {
				flushSync();
				chosenWhenTold = t.chosen();
			}
		});
		await page.take(b.claude_session_id, '! make -C ~/obra-3 test');
		await page.answered(1);
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-b', text: 'make -C ~/obra-3 test' }]);
		// Nothing runs: no key of any kind went to the shell or the session.
		expect(t.asked.filter((x) => x.op === 'terminal_input' || x.op === 'input')).toEqual([]);
		expect(page.said).toEqual([
			[{ kind: 'take-result', id: b.claude_session_id, command: '! make -C ~/obra-3 test', result: 'placed' }, DUCKOS]
		]);
		expect(chosenWhenTold).toBe('bancada-2');
		expect(t.chosen()).toBe('bancada-3');
		expect(t.shellOnScreen()).toBe(true);
		expect(lensOn()).toBe('Terminal');
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
		expect(t.over()).toEqual([]);
	});

	test('the card of the chosen session: the line lands, its Terminal shows and the keys go to its shell', async () => {
		const a = row('k-a', 2, true);
		const t = await opened([a, row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		const at = t.focus();
		const page = t.card();
		await page.take(a.claude_session_id, 'make test');
		await page.answered(1);
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-a', text: 'make test' }]);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
	});

	test('busy changes nothing in the window, and the card\'s refusal is no line over the shell', async () => {
		// Plan's test. Mutation: busy read as placed -> the Terminal of a shell that runs something
		// takes his keys; the refusal said over the shell too -> said twice, on the card and there.
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		const at = t.focus();
		const frame = t.frame();
		t.answers.terminal_place = [OCCUPIED];
		const page = t.card();
		await page.take(a.claude_session_id, 'make test');
		await page.answered(1);
		expect(t.places()).toHaveLength(1);
		expect(page.said).toEqual([[{ kind: 'take-result', id: a.claude_session_id, command: 'make test', result: 'busy' }, DUCKOS]]);
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
		expect(document.activeElement).toBe(page.frame);
		expect(t.over()).toEqual([]);
		await t.lens('Terminal');
		expect(t.over()).toEqual([]);
	});

	test('a conversation off the rail, or of another profile, is closed, and nothing is asked', async () => {
		// Plan's test. Mutation: any row, or the chosen one -> the line at the prompt of a row the card is not about.
		const far = { ...row('k-z', 9, true), profile: 'outro' };
		const t = await opened([row('k-a', 2, true), far]);
		await t.press({ key: '1', metaKey: true });
		const before = t.asked.length;
		const page = t.card();
		await page.take('7d2a0c4e-9b1f-4e3a-8c6d-5f0e2b9a1c38', 'make test');
		await page.take(far.claude_session_id, 'make test');
		await page.answered(2);
		expect(page.results()).toEqual(['closed', 'closed']);
		expect(t.asked.slice(before)).toEqual([]);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.shellOnScreen()).toBe(false);
	});

	test('a command the word never takes, a row from an older argosd and an inert window are refused, and nothing is asked', async () => {
		// Mutation: the command's own text to the column -> `/clear` or a history mark at his prompt;
		// no inert check -> a line at a prompt behind Ver todas.
		const a = row('k-a', 2, true);
		const c = old('k-c', 3);
		const t = await opened([a, c]);
		await t.press({ key: '1', metaKey: true });
		const before = t.asked.length;
		const page = t.card();
		for (const command of ['/clear', 'open /w/a.pdf', 'Rua das Flores, 12', 'echo !!', 'make test\nmake lint']) {
			await page.take(a.claude_session_id, command);
		}
		await page.take(c.claude_session_id, 'make test');
		document.querySelector('.window')?.setAttribute('inert', '');
		await page.take(a.claude_session_id, 'make test');
		await page.answered(7);
		document.querySelector('.window')?.removeAttribute('inert');
		expect(page.results()).toEqual(Array(7).fill('refused'));
		expect(t.asked.slice(before)).toEqual([]);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.shellOnScreen()).toBe(false);
		expect(t.over()).toEqual([]);
	});

	test('with no click of his in the page, a take is refused at once: nothing is asked, nothing moves', async () => {
		// Plan's test, and final review I-1. Mutation: no check -> a page that sends it by itself
		// places a line, and the keys go to it under his next Enter.
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		const before = t.asked.length;
		const page = t.card({ focus: false });
		expect(document.activeElement).not.toBe(page.frame);
		await page.take(a.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.said).toEqual([[{ kind: 'take-result', id: a.claude_session_id, command: 'make test', result: 'refused' }, DUCKOS]]);
		expect(t.asked.slice(before)).toEqual([]);
		expect(document.activeElement).not.toBe(t.holder());
	});

	test('a page that focused itself by script, with no gesture of his, is refused, and the focus stays where it was', async () => {
		// Final review I-1, as measured in WebKit and Chromium: a script in the frame can make the
		// frame the window's focused element. Mutation: no gesture check -> it holds, places and lands.
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		const before = t.asked.length;
		const page = t.card({ active: false });
		expect(document.activeElement).toBe(page.frame);
		await page.take(a.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.results()).toEqual(['refused']);
		expect(t.asked.slice(before)).toEqual([]);
		expect(document.activeElement).toBe(page.frame);
		expect(t.shellOnScreen()).toBe(false);
	});

	test('his pointer gone from the page: a take is refused, and nothing is asked', async () => {
		// Final review I-1. Mutation: the flag never cleared -> a page focused by script while his
		// pointer rests over the session's terminal passes for his click.
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		const before = t.asked.length;
		const page = t.card();
		page.frame.dispatchEvent(new MouseEvent('pointerleave'));
		await page.take(a.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.results()).toEqual(['refused']);
		expect(t.asked.slice(before)).toEqual([]);
		// Back over it, his click is heard again.
		page.frame.dispatchEvent(new MouseEvent('pointerenter'));
		await page.take(a.claude_session_id, 'make test');
		await page.answered(2);
		expect(page.results()).toEqual(['refused', 'placed']);
	});

	test('a frame mounted anew has had no pointer over it, whatever the one before had', async () => {
		// Final review I-1. Mutation: one flag for the column -> a new page passes on the old one's pointer.
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		const first = t.card();
		await t.lens('Terminal');
		await t.lens('Pendências');
		const page = t.card({ pointer: false });
		expect(page.frame).not.toBe(first.frame);
		const before = t.asked.length;
		await page.take(a.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.results()).toEqual(['refused']);
		expect(t.asked.slice(before)).toEqual([]);
	});

	test('his key in the session\'s terminal on the way: the line lands, the page hears placed, and the window changes nothing', async () => {
		// Mutation: the landing deaf to his keys -> the window jumps to another row under the sentence
		// he is typing to Claude Code, and the keys with it.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const frame = t.frame();
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		typeInSession();
		await settle();
		const at = t.focus();
		await answer(null);
		await page.answered(1);
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-b', text: 'make test' }]);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
	});

	test('the page losing the focus on the way: the line lands, the page hears placed, and the window changes nothing', async () => {
		// Mutation: the landing deaf to the focus -> a click of his elsewhere on the way, and the window
		// still switches under it.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const frame = t.frame();
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		// His click elsewhere in the window takes the focus from the window's holder.
		document.querySelector<HTMLButtonElement>('nav.views button')?.focus();
		await settle();
		expect(document.activeElement).not.toBe(t.holder());
		const at = t.focus();
		await answer(null);
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
	});

	test('two cards of one row before the first answer: one line lands, and the second hears busy', async () => {
		// One take at a time per row. Mutation: no guard -> two lines at one prompt.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'git log');
		await until(() => t.places().length > 0);
		// His click on the second card gives the page the focus again.
		page.frame.focus();
		await page.take(b.claude_session_id, 'git status');
		await page.answered(1);
		await answer(null);
		await page.answered(2);
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-b', text: 'git log' }]);
		expect(page.results()).toEqual(['busy', 'placed']);
		// That click was his, in the page, on the first one's way: the window stays, the page keeps the keys.
		expect(t.chosen()).toBe('bancada-2');
		expect(document.activeElement).toBe(page.frame);
	});

	test('a take heard takes the keys out of the page, to the window\'s holder, before the column is asked', async () => {
		// Review I-2. Mutation: the focus left in the frame -> what he types in the page on the way is
		// invisible to the window, and the landing moves his keys in the middle of it.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const holder = t.holder();
		expect(holder).not.toBeNull();
		expect(holder?.tabIndex).toBe(-1);
		const asked: (Element | null)[] = [];
		const request = t.transport.request;
		t.transport.request = (body) => {
			if ((body as Body).op.startsWith('terminal_')) asked.push(document.activeElement);
			return request(body);
		};
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await page.answered(1);
		expect(asked.length).toBeGreaterThan(0);
		expect(asked[0]).toBe(holder);
		expect(page.results()).toEqual(['placed']);
	});

	test('a key while the window holds them goes nowhere, and the line lands with nothing else changed', async () => {
		// Mutation: his key on the holder not counted -> the window switches under what he typed;
		// a listener acting on it -> his key reaches a terminal he does not see.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const frame = t.frame();
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		expect(document.activeElement).toBe(t.holder());
		const before = t.asked.length;
		for (const key of ['a', 'Enter']) {
			t.holder()?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
		}
		await settle();
		expect(t.asked.slice(before)).toEqual([]);
		const at = t.focus();
		await answer(null);
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.asked.filter((x) => x.op === 'terminal_input' || x.op === 'input')).toEqual([]);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
		// The holder still had them: back to the page.
		expect(document.activeElement).toBe(page.frame);
	});

	test('his click in the page on the way: the page hears placed, and nothing changes', async () => {
		// Mutation: the landing deaf to the frame focused again -> the window switches while he is
		// typing in the page, and the rest of what he types lands after the card's line.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const frame = t.frame();
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		page.frame.focus();
		const at = t.focus();
		await answer(null);
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
		expect(document.activeElement).toBe(page.frame);
	});

	test('another session chosen through the page on the way stays chosen, and no Terminal shows', async () => {
		// Review I-1. Mutation: no look at what is on screen -> the window jumps back from the session
		// he just chose to the card's row, with the keys in its shell.
		const b = row('k-b', 3, false);
		const c = row('k-c', 4, true);
		const t = await opened([row('k-a', 2, true), b, c]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		await page.send({ kind: 'session', id: c.claude_session_id });
		expect(t.chosen()).toBe('bancada-4');
		const at = t.focus();
		await answer(null);
		await page.answered(2);
		expect(page.said.map((s) => (s as [{ kind: string }])[0].kind)).toEqual(['session-result', 'take-result']);
		expect(page.results()).toEqual([undefined, 'placed']);
		expect(t.chosen()).toBe('bancada-4');
		expect(t.frame()).toBe(pending(c));
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
	});

	test('a document opened from the page on the way stays on screen, and no Terminal shows', async () => {
		// Review I-1. Mutation: no look at the lens or the tab -> the window leaves the tab he just opened.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		t.transport.openLink = async () => ({ read: '/w/notas/plano.md', error: null });
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		await page.send({ kind: 'path', path: '/w/notas/plano.md', line: null });
		const reader = t.frame();
		expect(reader).toContain('/embed/wiki/open?path=');
		const at = t.focus();
		await answer(null);
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.frame()).toBe(reader);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
	});

	test('busy: once the page is told, it has the keys again', async () => {
		// Mutation: the holder kept -> his next key, meant for the page, goes nowhere.
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(a.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		expect(document.activeElement).toBe(t.holder());
		await answer(OCCUPIED);
		await page.answered(1);
		expect(page.results()).toEqual(['busy']);
		expect(document.activeElement).toBe(page.frame);
		expect(t.shellOnScreen()).toBe(false);
	});

	test('with the Argos window not in front, a take is refused, though the frame is the focused element', async () => {
		// Review I-3. Mutation: the frame alone -> a page posting while he is in another app takes the
		// keys of a window he comes back to.
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		const before = t.asked.length;
		const page = t.card();
		expect(document.activeElement).toBe(page.frame);
		const away = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
		try {
			await page.take(a.claude_session_id, 'make test');
			await page.answered(1);
		} finally {
			away.mockRestore();
		}
		expect(page.results()).toEqual(['refused']);
		expect(t.asked.slice(before)).toEqual([]);
		expect(document.activeElement).toBe(page.frame);
	});

	test('the Argos window leaving the front on the way: the page hears placed, and nothing switches', async () => {
		// Fix1 review m-1. Mutation: the landing deaf to the window in front -> it switches behind his
		// back, and the keys he types on his return go after the line.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const frame = t.frame();
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		const at = t.focus();
		const away = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
		try {
			await answer(null);
			await page.answered(1);
		} finally {
			away.mockRestore();
		}
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(t.focus()).toEqual(at);
		// The hold still had the keys: back to the page.
		expect(document.activeElement).toBe(page.frame);
	});

	test('one key while the window holds them gives the page its keys back at once', async () => {
		// Fix1 review m-2. Mutation: no give-back on his key -> every key goes nowhere until the answer.
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		expect(document.activeElement).toBe(t.holder());
		t.holder()?.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true, cancelable: true }));
		expect(document.activeElement).toBe(page.frame);
		// His next key is the page's: none reaches a terminal.
		page.frame.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', bubbles: true, cancelable: true }));
		await answer(null);
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.asked.filter((x) => x.op === 'terminal_input' || x.op === 'input')).toEqual([]);
		expect(t.chosen()).toBe('bancada-2');
		expect(document.activeElement).toBe(page.frame);
	});

	test('the duck-os falling on the way takes the page; then busy gives the keys to their owner', async () => {
		// Fix1 review m-4. Mutation: no owner when the page is gone -> the keys stay on the holder,
		// typing nowhere, until his next click.
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
		try {
			const a = row('k-a', 2, true);
			const t = await opened([a]);
			await t.press({ key: '1', metaKey: true });
			const answer = t.defer('terminal_place');
			const page = t.card();
			await page.take(a.claude_session_id, 'make test');
			await until(() => t.places().length > 0);
			expect(document.activeElement).toBe(t.holder());
			t.transport.duckosUp = async () => false;
			vi.advanceTimersByTime(10_000);
			await settle();
			expect(t.frame()).toBeNull();
			const at = t.focus();
			await answer(OCCUPIED);
			await page.answered(1);
			expect(page.results()).toEqual(['busy']);
			expect(t.focus()).toEqual({ main: at.main + 1, shell: at.shell });
		} finally {
			vi.useRealTimers();
		}
	});

	test('two cards of two rows, one after the other: both hear placed, and the window shows the one his last click asked for', async () => {
		// Review M-5. His click on the second card is a click in the page on the first one's way, so the
		// first never lands, even when its answer comes first; the second lands, once. Mutation: the
		// holder alone, with no mark of whose hold it is -> the first lands on the second's hold.
		const b = row('k-b', 3, false);
		const c = row('k-c', 4, false);
		const t = await opened([row('k-a', 2, true), b, c]);
		await t.press({ key: '1', metaKey: true });
		const at = t.focus();
		const first = t.defer('terminal_place');
		const second = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'git log');
		await until(() => t.places().length > 0);
		page.frame.focus();
		await page.take(c.claude_session_id, 'git status');
		await until(() => t.places().length > 1);
		await first(null);
		await page.answered(1);
		expect(t.chosen()).toBe('bancada-2');
		await second(null);
		await page.answered(2);
		expect(t.places().map((p) => p.key)).toEqual(['k-b', 'k-c']);
		expect(page.results()).toEqual(['placed', 'placed']);
		expect(t.chosen()).toBe('bancada-4');
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
	});
});

describe('a card\'s line and his own input in the window', () => {
	const DUCKOS = 'http://localhost:3200';
	/** The kinds of his own input the window hears: the presses, their releases, and text with no key. */
	const KINDS = OWN_KINDS;
	/** The one lens of the switch that is on. */
	const lensOnSwitch = () => document.querySelector('.sheet-head .switch button.on')?.textContent?.trim() ?? null;
	/** The window's clock, in ms, which the test moves. */
	let clock = 0;
	let now: { mockRestore(): void } | null = null;
	afterEach(() => {
		now?.mockRestore();
		now = null;
	});
	function onClock() {
		clock = 100_000;
		now = vi.spyOn(performance, 'now').mockImplementation(() => clock);
	}

	/** The window on two rows, the first chosen, with a card of the second (closed) to take. */
	async function twoRows() {
		const b = row('k-b', 3, false);
		const t = await opened([row('k-a', 2, true), b]);
		await t.press({ key: '1', metaKey: true });
		return { t, b };
	}

	/** The line placed, the page told `placed`, and nothing switched: the page has the keys again. */
	function stayed(t: Awaited<ReturnType<typeof opened>>, page: ReturnType<Awaited<ReturnType<typeof opened>>['card']>, frame: string | null, id: string | null) {
		expect(t.places()).toEqual([{ op: 'terminal_place', key: 'k-b', text: 'make test' }]);
		expect(page.said).toEqual([[{ kind: 'take-result', id, command: 'make test', result: 'placed' }, DUCKOS]]);
		expect(t.chosen()).toBe('bancada-2');
		expect(t.frame()).toBe(frame);
		expect(t.shellOnScreen()).toBe(false);
		expect(document.activeElement).toBe(page.frame);
	}

	for (const kind of KINDS) {
		test(`his own ${kind} in the window 1 s before, his pointer already on the page: the line is at the prompt, the page hears placed, and nothing switches`, async () => {
			// Addendum 2, item 8, and the re-review's points 1 and 3: each kind is heard by its own
			// listener on the window, in its capture phase. Mutation: that kind not heard -> within
			// 5 s of it, a page that focuses itself moves his keys to a shell.
			onClock();
			const { t, b } = await twoRows();
			const frame = t.frame();
			// His pointer crossed onto the page, then, 300 ms later, his input: the order is what fails it.
			t.moveOn();
			const page = t.card();
			const at = t.focus();
			clock += 300;
			t.ownInput(kind);
			clock += 700;
			await page.take(b.claude_session_id, 'make test');
			await page.answered(1);
			stayed(t, page, frame, b.claude_session_id);
			expect(t.focus()).toEqual(at);
		});
	}

	test('an input the window did not get from him counts for nothing: the window comes to the row\'s Terminal', async () => {
		// The re-review, point 3. Mutation: any event counted -> the window's own synthetic events
		// keep his click from ever moving the keys.
		onClock();
		const { t, b } = await twoRows();
		for (const kind of KINDS) t.ownInput(kind, false);
		clock += 1000;
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-3');
		expect(t.shellOnScreen()).toBe(true);
	});

	test('his own input on the line\'s way: the line is at the prompt, the page hears placed, and nothing switches', async () => {
		// The re-review, point 2. Mutation: his input read when the take was heard -> a click of his
		// in the window on its way, which the hold may not see, lets the keys move.
		onClock();
		const { t, b } = await twoRows();
		const frame = t.frame();
		const answer = t.defer('terminal_place');
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await until(() => t.places().length > 0);
		clock += 500;
		t.ownInput('pointerup');
		await answer(null);
		await page.answered(1);
		stayed(t, page, frame, b.claude_session_id);
	});

	test('his click on the window 1 s before, then his pointer onto the page: the window comes to the row\'s Terminal with the keys', async () => {
		// His bug of 12/11: a click on the Pendências, then the card's "terminal", left the line at
		// the prompt and the window where it was. His choice of 13/11 (option A): his pointer crossing
		// onto the page after that click makes the take his. Mutation: the entry not counted -> the
		// window stays on the Pendências.
		onClock();
		const { t, b } = await twoRows();
		t.ownInput('click');
		clock += 200;
		t.moveOn();
		clock += 200;
		const page = t.card();
		const at = t.focus();
		clock += 600;
		await page.take(b.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-3');
		expect(t.shellOnScreen()).toBe(true);
		expect(lensOnSwitch()).toBe('Terminal');
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
	});

	for (const before of [false, true]) {
		test(`a frame that comes under his still pointer after his click on the window${before ? ', his last move before the click' : ''}: the line is at the prompt, and nothing switches`, async () => {
			// #62's review, F1: a frame mounted or slid under a pointer that never moved gets a trusted
			// entry. Mutations: any entry counted -> the take lands; his move before the click counted ->
			// the pointer resting on the page while he typed lets it land.
			onClock();
			const { t, b } = await twoRows();
			const frame = t.frame();
			if (before) t.moveOn();
			clock += 100;
			t.ownInput('click');
			clock += 400;
			const page = t.card();
			clock += 500;
			await page.take(b.claude_session_id, 'make test');
			await page.answered(1);
			stayed(t, page, frame, b.claude_session_id);
		});
	}

	test('his own input 7 s before: the window comes to the row\'s Terminal with the keys', async () => {
		onClock();
		const { t, b } = await twoRows();
		t.ownInput('click');
		clock += 7000;
		const page = t.card();
		const at = t.focus();
		await page.take(b.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-3');
		expect(t.shellOnScreen()).toBe(true);
		expect(t.focus()).toEqual({ main: at.main, shell: at.shell + 1 });
	});

	test('no own input of his ever: the window comes to the row\'s Terminal with the keys', async () => {
		onClock();
		const { t, b } = await twoRows();
		const page = t.card();
		await page.take(b.claude_session_id, 'make test');
		await page.answered(1);
		expect(page.results()).toEqual(['placed']);
		expect(t.chosen()).toBe('bancada-3');
		expect(t.shellOnScreen()).toBe(true);
	});
});

describe('Tirar do trilho with a command running in the row terminal', () => {
	test.each([0, 1, 2])('after dismissing a row with %i messages the rail reports only what went back', async (count) => {
		const t = await opened([row('k-a', 2, false), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		t.answers.dismiss = [count];
		await t.click('Tirar do trilho');
		expect(document.querySelector('.rail [data-key="k-a"]')).toBeNull();
		const note = document.querySelector('.rail .list [role="status"]');
		expect(note?.textContent ?? null).toBe([null, '1 recado que esperava por ela foi devolvido.', '2 recados que esperavam por ela foram devolvidos.'][count]);
		if (count) expect(note?.nextElementSibling?.getAttribute('data-key')).toBe('k-b');
	});

	test('the rail says the messages nobody took back, with who sent them, after the ones that went back', async () => {
		// Review of #286: the page passing only `mail_left` to the note kept every test green, and
		// Tirar do trilho said nothing of the messages that left with no way back.
		const t = await opened([row('k-a', 2, false), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		t.answers.dismiss = [{ mail_left: 1, mail_lost: ['obra', 'horta'] }];
		await t.click('Tirar do trilho');
		expect(document.querySelector('.rail [data-key="k-a"]')).toBeNull();
		const note = document.querySelector('.rail .list [role="status"]');
		expect(note?.textContent ?? null).toBe(
			'1 recado que esperava por ela foi devolvido. 2 recados de obra e horta saíram sem volta: ninguém no trilho os recebe.'
		);
	});

	test('argosd refuses with RUNNING: he is asked, and his yes asks again with force', async () => {
		// Mutations: another phrase compared -> no question; the yes without force -> the same refusal for good.
		const t = await opened([row('k-a', 2, false, BUSY), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		t.answers.dismiss = [RUNNING, 2];
		await t.click('Tirar do trilho');
		expect(t.dialog()?.querySelector('h2')?.textContent).toBe('Tirar bancada-2 do trilho?');
		expect(t.dialog()?.querySelector('.message')?.textContent).toBe(RUNNING);
		expect(t.dismisses()).toEqual([{ op: 'dismiss', key: 'k-a' }]);
		await t.click('Tirar do trilho', 'dialog[open]');
		expect(t.dismisses()).toEqual([
			{ op: 'dismiss', key: 'k-a' },
			{ op: 'dismiss', key: 'k-a', force: true }
		]);
		expect(t.dialog()).toBeNull();
		expect(document.querySelector('.rail [role="status"]')?.textContent).toBe('2 recados que esperavam por ela foram devolvidos.');
		expect(document.querySelector('header.sheet-head h1')?.textContent).toBe('bancada-3');
	});

	test('his no changes nothing, and the keys go back to the session terminal', async () => {
		const t = await opened([row('k-a', 2, false, BUSY), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		t.answers.dismiss = [RUNNING];
		await t.click('Tirar do trilho');
		const at = t.focus();
		await t.click('Cancelar', 'dialog[open]');
		expect(t.dialog()).toBeNull();
		expect(t.dismisses()).toEqual([{ op: 'dismiss', key: 'k-a' }]);
		expect(document.querySelector('header.sheet-head h1')?.textContent).toBe('bancada-2');
		expect(t.focus().main).toBeGreaterThan(at.main);
	});

	test('any other refusal is said under the row, with no question', async () => {
		const t = await opened([row('k-a', 2, false), row('k-b', 3, true)]);
		await t.press({ key: '1', metaKey: true });
		t.answers.dismiss = ['A sessão está aberta.'];
		await t.click('Tirar do trilho');
		expect(t.dialog()).toBeNull();
		expect([...document.querySelectorAll('[role="alert"]')].map((p) => p.textContent)).toContain('A sessão está aberta.');
	});
});

describe('a picture an answer names (his idea of 23/11)', () => {
	const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
	const drawn = () => document.querySelector('section.column img')?.getAttribute('src') ?? null;

	test('its "ver" opens it in a tab the window draws, with no duck-os, from the session\'s folders', async () => {
		// Mutation: the column deaf to a picture on screen -> on a Mac with no duck-os the tab opens
		// where he cannot see it. Mutation: the folders left behind -> a picture in a folder the
		// session was given beyond its own is refused.
		const a = { ...row('k-a', 2, true), folders: ['/Users/v/outra'] };
		const t = await opened([a], { duckos: false });
		await t.press({ key: '1', metaKey: true });
		const links: unknown[] = [];
		t.transport.openLink = async (link, cwd, folders) => {
			links.push([link, cwd, folders]);
			return { read: `${a.cwd}/tela.png`, error: null };
		};
		const pictures: unknown[] = [];
		t.transport.picture = async (...args) => {
			pictures.push(args);
			return { bytes: PNG.buffer, error: null };
		};
		t.ask({ kind: 'picture', path: 'tela.png' });
		await until(() => drawn() !== null);
		expect(links).toEqual([[{ kind: 'picture', path: 'tela.png' }, a.cwd, ['/Users/v/outra']]]);
		expect(pictures).toEqual([[`${a.cwd}/tela.png`, a.cwd, ['/Users/v/outra']]]);
		expect(drawn()).toBe('data:image/png;base64,iVBORw==');
		expect(document.querySelector('.column-slot.gone')).toBeNull();
		expect(t.frame()).toBeNull();
		expect(document.querySelector('section.column nav.tabs')?.textContent).toContain('tela.png');
	});

	test('a refusal of the "ver" stays over the terminal, and no tab opens', async () => {
		const t = await opened([row('k-a', 2, true)]);
		await t.press({ key: '1', metaKey: true });
		t.transport.openLink = async () => ({ read: null, error: 'A imagem está fora das pastas desta sessão.' });
		const at = t.frame();
		t.ask({ kind: 'picture', path: '~/Pictures/tela.png' });
		await until(() => document.body.textContent?.includes('A imagem está fora das pastas desta sessão.') ?? false);
		expect(t.frame()).toBe(at);
		expect(drawn()).toBeNull();
	});

	test('a picture the column\'s page links to takes the place of the frame, and a document after it is the reader\'s', async () => {
		const a = row('k-a', 2, true);
		const t = await opened([a]);
		await t.press({ key: '1', metaKey: true });
		t.transport.picture = async () => ({ bytes: PNG.buffer, error: null });
		t.transport.openLink = async () => ({ read: '/tmp/claude-501/amostra.png', error: null });
		await t.card().send({ kind: 'path', path: '/tmp/claude-501/amostra.png', line: null });
		await until(() => drawn() !== null);
		// Mutation: the column with no drawing for a picture -> the frame goes and nothing comes.
		expect(drawn()).toBe('data:image/png;base64,iVBORw==');
		expect(t.frame()).toBeNull();
		// Mutation: a picture's tab kept as the frame's address -> the duck-os is asked for a file it cannot read.
		t.transport.openLink = async () => ({ read: '/w/notas/plano.md', error: null });
		t.ask({ kind: 'path', path: '/w/notas/plano.md', line: null });
		await until(() => t.frame() !== null);
		expect(t.frame()).toContain('/embed/wiki/open?path=');
		expect(drawn()).toBeNull();
	});
});

test('company rail is local to the window and absent without a structure', async () => {
	const rows = [row('loose', 1, true), row('task', 2, true), row('holder', 3, true)];
	const p = await opened(rows);
	const order = () => Array.from(document.querySelectorAll<HTMLElement>('.rail .row[data-key]'), r => r.dataset.key);
	const chosen = () => document.querySelector('.rail .chosen')?.getAttribute('data-key');
	expect(p.asked).toContainEqual({ op: 'company', profile: 'workspace' });
	p.emit({ kind: 'company', profile: 'workspace', company: null, lines: {} });
	expect(document.querySelector('.company-switch')).toBeNull();
	expect(order()).toEqual(['loose', 'task', 'holder']);
	p.emit({ kind: 'show', key: 'task' });
	await settle();
	p.emit({ kind: 'company', profile: 'workspace', lines: {}, company: {
		sectors: [{ id: 'shop', label: 'Loja', sessions: 2, waiting: 1, stuck: 0, to_hire: 0,
			posts: [{ name: 'shop-head', label: 'Chefe', role: 'chefe', holder: 'holder', tasks: ['task'] }] }],
		services: [], bench: ['loose'], waiting: ['task'], stuck: [], done: []
	} });
	const terms = [...hoisted.made] as StandIn[];
	expect(terms.length).toBeGreaterThan(0);
	const start = p.asked.length;
	await p.click('Empresa', '.company-switch');
	expect(order()).toEqual(['task', 'holder', 'loose']);
	expect(document.querySelector('.company-group')?.textContent).toMatch(/Loja.*2 sessões.*1 esperando/s);
	expect(chosen()).toBe('task');
	await p.click('Central', '.company-switch');
	expect(order()).toEqual(['loose', 'task', 'holder']);
	expect(p.asked.slice(start)).toEqual([]);
	expect(hoisted.made).toHaveLength(terms.length);
	terms.forEach((t, i) => { expect(hoisted.made[i]).toBe(t); expect(t.disposed).toBe(false); });
	await p.click('Empresa', '.company-switch');
	await p.press({ key: '2', code: 'Digit2', metaKey: true });
	expect(chosen()).toBe('holder');
	p.emit({ kind: 'company', profile: 'workspace', company: null, lines: {} });
	expect(document.querySelector('.company-switch')).toBeNull();
	expect(order()).toEqual(['loose', 'task', 'holder']);
	expect(chosen()).toBe('holder');
});

test.each(['keyboard', 'menu'] as const)('%s reorders only in Central, not behind the grouped rail', async (source) => {
	const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true)]);
	p.emit({ kind: 'show', key: 'task' });
	p.emit({ kind: 'company', profile: 'workspace', lines: {}, company: {
		sectors: [{ id: 'shop', label: 'Loja', sessions: 2, waiting: 0, stuck: 0, to_hire: 0,
			posts: [{ name: 'shop-head', label: 'Chefe', role: 'chefe', holder: 'holder', tasks: ['task'] }] }],
		services: [], bench: ['loose'], waiting: [], stuck: [], done: []
	} });
	const up = async () => {
		if (source === 'keyboard') await p.press({ key: 'ArrowUp', altKey: true, metaKey: true });
		else { hoisted.heard[SESSION_KEY_EVENT]({ payload: 'move-up' }); await settle(); }
	};
	const reorders = () => p.asked.filter(b => b.op === 'reorder');
	await p.click('Empresa', '.company-switch');
	await up();
	expect(reorders()).toEqual([]);
	await p.click('Central', '.company-switch');
	await up();
	expect(reorders()).toEqual([{ op: 'reorder', key: 'task', before: 'loose' }]);
});

describe('passing a session to a post (slice 3.5, part C; the review of #100)', () => {
	const company = {
		sectors: [{ id: 'shop', label: 'Loja', sessions: 2, waiting: 0, stuck: 0, to_hire: 0,
			posts: [{ name: 'bancada-3', label: 'código', role: 'codigo', holder: 'holder', tasks: ['task'] }] }],
		services: [], bench: ['loose'], waiting: [], stuck: [], done: []
	};
	/** The menu of a row, as his right click on it builds it. */
	async function menuOf(key: string) {
		hoisted.menus.length = 0;
		document.querySelector(`.rail .row[data-key="${key}"] .pick`)?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
		await settle();
		return hoisted.menus.at(-1) ?? [];
	}

	test('in the company view, a bench session goes to a post and a task comes back, by the row\'s menu', async () => {
		const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true)]);
		p.emit({ kind: 'company', profile: 'workspace', company, lines: {} });
		await settle();
		// Mutation: the items offered in the Central view too -> a rail that shows no post moves sessions between posts.
		expect((await menuOf('loose')).some((i) => i.id.startsWith('post-'))).toBe(false);
		await p.click('Empresa', '.company-switch');
		const to = (await menuOf('loose')).find((i) => i.id === 'post-bancada-3');
		// Mutation: the block that adds the items left out -> he has no way to pass a session to a post.
		expect(to?.text).toBe('Passar para bancada-3');
		const start = p.asked.length;
		to?.action();
		await settle();
		expect(p.asked.slice(start)).toContainEqual({ op: 'company_assign', key: 'loose', post: 'bancada-3' });
		const back = (await menuOf('task')).find((i) => i.id === 'post-bench');
		expect(back?.text).toBe('Voltar para a bancada');
		const again = p.asked.length;
		back?.action();
		await settle();
		expect(p.asked.slice(again)).toContainEqual({ op: 'company_assign', key: 'task', post: null });
		// The occupant of a post keeps it: the menu offers it no move.
		expect((await menuOf('holder')).some((i) => i.id.startsWith('post-'))).toBe(false);
	});

	// His yes of 24/11, 01:12: "podemos adotar essa regra para o trilho central sim".
	const onRail = () => [...document.querySelectorAll('.rail .list .row[data-key]')].map((r) => r.getAttribute('data-key'));

	test('the Central rail leaves out a task of a post; the Empresa view still has it', async () => {
		const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true)]);
		p.emit({ kind: 'show', key: 'loose' });
		await settle();
		expect(onRail()).toEqual(['loose', 'task', 'holder']);
		p.emit({ kind: 'company', profile: 'workspace', company, lines: {} });
		await settle();
		// Mutation: the rule left out of the page -> the Central rail is the whole rail.
		expect(onRail()).toEqual(['loose', 'holder']);
		await p.click('Empresa', '.company-switch');
		expect(onRail()).toEqual(expect.arrayContaining(['loose', 'task', 'holder']));
		await p.click('Central', '.company-switch');
		expect(onRail()).toEqual(['loose', 'holder']);
	});

	test('Cmd and a digit follow the rows the Central rail shows', async () => {
		const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true)]);
		p.emit({ kind: 'company', profile: 'workspace', company, lines: {} });
		p.emit({ kind: 'show', key: 'loose' });
		await settle();
		await p.press({ key: '2', code: 'Digit2', metaKey: true });
		// Mutation: the digits read from the whole rail -> ⌘2 chooses a session the rail does not show.
		expect(document.querySelector('.rail .chosen')?.getAttribute('data-key')).toBe('holder');
		expect(document.querySelector('.rail .row[data-key="holder"] kbd')?.textContent).toContain('2');
	});

	test('a task that comes to wait on him comes back to the Central rail', async () => {
		const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true)]);
		p.emit({ kind: 'company', profile: 'workspace', company, lines: {} });
		p.emit({ kind: 'show', key: 'loose' });
		await settle();
		expect(onRail()).not.toContain('task');
		p.emit({ kind: 'company', profile: 'workspace', company: { ...company, waiting: ['task'] }, lines: {} });
		await settle();
		expect(onRail()).toContain('task');
	});

	test('Ver todas still shows every session, the tasks the Central rail leaves out included', async () => {
		// jsdom flies nothing: the two calls the flight makes on an element stand in, for this row alone.
		const proto = Element.prototype as unknown as Record<string, unknown>;
		const had = { animate: proto.animate, scrollIntoView: proto.scrollIntoView };
		proto.animate = () => ({ pause() {}, cancel() {}, currentTime: 0 });
		proto.scrollIntoView = () => {};
		try {
			const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true)]);
			p.emit({ kind: 'company', profile: 'workspace', company, lines: {} });
			p.emit({ kind: 'show', key: 'loose' });
			await settle();
			expect(onRail()).not.toContain('task');
			await p.press({ key: 'Escape', metaKey: true });
			const cards = [...document.querySelectorAll('.overview .card[data-key]')].map((c) => c.getAttribute('data-key'));
			// Mutation: Ver todas fed the Central rail's rows -> a task is nowhere but in the Empresa view.
			expect(cards).toEqual(expect.arrayContaining(['loose', 'task', 'holder']));
		} finally {
			Object.assign(proto, had);
		}
	});

	test('Opt+Cmd+Up on the Central rail moves past the row he sees, not a hidden task', async () => {
		const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true)]);
		p.emit({ kind: 'company', profile: 'workspace', company, lines: {} });
		p.emit({ kind: 'show', key: 'holder' });
		await settle();
		expect(onRail()).toEqual(['loose', 'holder']);
		await p.press({ key: 'ArrowUp', altKey: true, metaKey: true });
		// Mutation: the move counted on the whole rail -> the row lands before a task he does not see, and does not move on screen.
		expect(p.asked.filter((b) => b.op === 'reorder').at(-1)).toMatchObject({ key: 'holder', before: 'loose' });
	});

	test('a drag on the Central rail moves before the row he sees', async () => {
		const p = await opened([row('loose', 1, true), row('task', 2, true), row('holder', 3, true), row('last', 4, true)]);
		p.emit({ kind: 'company', profile: 'workspace', company, lines: {} });
		p.emit({ kind: 'show', key: 'loose' });
		await settle();
		expect(onRail()).toEqual(['loose', 'holder', 'last']);
		// Drag "last" between "loose" and "holder"; the hidden task stands between them on the whole rail.
		const rows = [...document.querySelectorAll<HTMLElement>('.rail .list .row[data-key]')];
		rows.forEach((r, i) => {
			r.getBoundingClientRect = () => ({ top: i * 40, bottom: i * 40 + 40, left: 0, right: 200, width: 200, height: 40, x: 0, y: i * 40, toJSON() {} }) as DOMRect;
		});
		const pick = rows[2].querySelector<HTMLElement>('.pick')!;
		pick.setPointerCapture = () => {};
		pick.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, clientY: 100, pointerId: 1 }));
		pick.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientY: 42, pointerId: 1 }));
		pick.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, clientY: 42, pointerId: 1 }));
		await settle();
		// Mutation: the index read against the whole rail -> the row lands before the hidden task.
		expect(p.asked.filter((b) => b.op === 'reorder').at(-1)).toMatchObject({ key: 'last', before: 'holder' });
	});
});

describe('the company map (slice 3.5, part D)', () => {
	// Invented: a shop with a chief to hire, a held post with a task that waits on him, and a bench.
	const company = {
		sectors: [
			{
				id: 'shop',
				label: 'Loja',
				sessions: 2,
				waiting: 1,
				stuck: 0,
				to_hire: 1,
				posts: [
					{ name: 'loja-chefe', label: 'chefe', role: 'chefe', holder: null, tasks: [] },
					{ name: 'bancada-3', label: 'código', role: 'codigo', holder: 'holder', tasks: ['task'] }
				]
			}
		],
		services: [],
		bench: ['loose'],
		waiting: ['task'],
		stuck: [],
		done: []
	};
	const lines = () => ({
		task: { word: 'esperando', front: 'vitrine nova', next: 'a resposta dele sobre a cor', wait: 'ele', at: Math.floor(Date.now() / 1000) - 300 }
	});
	const KEY = { key: 'M', code: 'KeyM', metaKey: true, shiftKey: true };
	const mapOn = () => document.querySelector<HTMLElement>('.company-map');
	const inert = () => document.querySelector('.window')?.hasAttribute('inert') ?? false;
	const chosen = () => document.querySelector('.rail .chosen')?.getAttribute('data-key');

	async function withCompany() {
		const p = await opened([row('loose', 1, true), row('task', 2, true), { ...row('holder', 3, true), pending: 2 }]);
		p.emit({ kind: 'company', profile: 'workspace', company, lines: lines() });
		p.emit({ kind: 'show', key: 'task' });
		await settle();
		return p;
	}

	test('Shift+Cmd+M puts the map over an inert window, and Esc comes back to the session of before', async () => {
		const p = await withCompany();
		const terms = [...hoisted.made] as StandIn[];
		expect(terms.length).toBeGreaterThan(0);
		const start = p.asked.length;
		await p.press(KEY);
		expect(mapOn()).not.toBeNull();
		// Mutation: the window left live under the map -> a key in the air reaches a session.
		expect(inert()).toBe(true);
		const text = mapOn()?.textContent ?? '';
		for (const part of ['Loja', 'loja-chefe', 'desligado', 'Ligar', 'esperando você', 'vitrine nova', 'a resposta dele sobre a cor', 'há 5 min', 'bancada']) {
			expect(text).toContain(part);
		}
		expect(mapOn()?.querySelector('[data-key="task"]')?.classList.contains('you')).toBe(true);
		// A bench session is no task of a post, and its row does not say it is: the count on top says
		// "tarefas abertas" for the tasks of the posts alone (seen in the first capture with his rail).
		expect(mapOn()?.querySelector('[data-key="task"]')?.textContent).toContain('tarefa');
		expect(mapOn()?.querySelector('[data-key="loose"]')?.textContent).not.toContain('tarefa');
		// His open requests are a number on the row, not gold (his answer of 23/11).
		expect(mapOn()?.querySelector('[data-key="holder"]')?.textContent).toContain('2 pedidos');
		expect(mapOn()?.querySelector('[data-key="holder"]')?.classList.contains('you')).toBe(false);
		expect(mapOn()?.querySelector('[data-key="loose"]')?.textContent).not.toContain('pedido');
		const focused = p.focus().main;
		await p.press({ key: 'Escape' });
		expect(mapOn()).toBeNull();
		expect(inert()).toBe(false);
		expect(chosen()).toBe('task');
		// The keys are the terminal's again.
		expect(p.focus().main).toBeGreaterThan(focused);
		// Mutation: the map mounted in the terminal's place -> every xterm is unmade and made again,
		// and each session is told a new size. Nothing is asked, and no terminal comes or goes.
		expect(p.asked.slice(start)).toEqual([]);
		expect(hoisted.made).toHaveLength(terms.length);
		terms.forEach((t, i) => {
			expect(hoisted.made[i]).toBe(t);
			expect(t.disposed).toBe(false);
		});
	});

	test('a click on a session chooses it and goes back to its terminal', async () => {
		const p = await withCompany();
		await p.press(KEY);
		mapOn()?.querySelector<HTMLElement>('[data-key="holder"]')?.click();
		await settle();
		expect(mapOn()).toBeNull();
		expect(inert()).toBe(false);
		expect(chosen()).toBe('holder');
	});

	test('Cmd and a digit with the map open chooses that session and closes it', async () => {
		const p = await withCompany();
		await p.press(KEY);
		expect(mapOn()).not.toBeNull();
		await p.press({ key: '1', code: 'Digit1', metaKey: true });
		expect(mapOn()).toBeNull();
		expect(chosen()).toBe('loose');
	});

	test('the key twice closes it, and the rail has its button only with a structure', async () => {
		const p = await withCompany();
		const button = () =>
			[...document.querySelectorAll<HTMLButtonElement>('.rail .company-switch button')].find((b) => b.textContent?.trim() === 'Mapa');
		expect(button()).toBeDefined();
		button()?.click();
		await settle();
		expect(mapOn()).not.toBeNull();
		await new Promise((r) => setTimeout(r, 250));
		await p.press(KEY);
		expect(mapOn()).toBeNull();
		expect(chosen()).toBe('task');
		// Mutation: a map kept open for a profile with no company -> the window stays inert with nothing to show.
		button()?.click();
		await settle();
		expect(mapOn()).not.toBeNull();
		p.emit({ kind: 'company', profile: 'workspace', company: null, lines: {} });
		await settle();
		expect(mapOn()).toBeNull();
		expect(inert()).toBe(false);
		expect(button()).toBeUndefined();
		await new Promise((r) => setTimeout(r, 250));
		await p.press(KEY);
		expect(mapOn()).toBeNull();
		expect(inert()).toBe(false);
	});

	test('a post to hire opens the new session with its name', async () => {
		const p = await withCompany();
		// On, a chief's seat with no one in it is a post to hire, like any other.
		p.emit({ kind: 'company', profile: 'workspace', company, lines: lines(), on: ['shop'] });
		await settle();
		await p.press(KEY);
		mapOn()?.querySelector<HTMLElement>('[data-hire="loja-chefe"]')?.click();
		await settle();
		expect(mapOn()).toBeNull();
		expect(p.dialog()?.querySelector<HTMLInputElement>('#new-session-name')?.value).toBe('loja-chefe');
	});

	// Part E, his yes of 24/11 to the per-sector switch: "Ligar" on each sector opens its chief.
	const power = () => mapOn()?.querySelector<HTMLButtonElement>('.chief .power');

	test('each sector has Ligar, which turns it on, and on it says Desligar', async () => {
		const p = await withCompany();
		await p.press(KEY);
		expect(power()?.textContent?.trim()).toBe('Ligar');
		// Off, the chief's seat says so, and is no post to hire: the switch opens it.
		expect(mapOn()?.querySelector('[data-hire="loja-chefe"]')).toBeNull();
		expect(mapOn()?.querySelector('.chief .seat')?.textContent).toContain('desligado');
		const start = p.asked.length;
		power()?.click();
		await settle();
		expect(p.asked.slice(start)).toEqual([{ op: 'company_power', profile: 'workspace', sector: 'shop', on: true }]);
		// The map stays: the chief appears in it as it opens.
		expect(mapOn()).not.toBeNull();
		p.emit({ kind: 'company', profile: 'workspace', company, lines: lines(), on: ['shop'] });
		await settle();
		expect(power()?.textContent?.trim()).toBe('Desligar');
		power()?.click();
		await settle();
		expect(p.asked.at(-1)).toEqual({ op: 'company_power', profile: 'workspace', sector: 'shop', on: false });
	});

	test('a refused switch says why under its sector, and the next click clears it', async () => {
		const p = await withCompany();
		await p.press(KEY);
		p.answers.company_power = ['A pasta não existe: /r/loja'];
		power()?.click();
		await settle();
		expect(mapOn()?.querySelector('.chief .refused')?.textContent).toBe('A pasta não existe: /r/loja');
		power()?.click();
		await settle();
		expect(mapOn()?.querySelector('.chief .refused')).toBeNull();
	});

	// The review of #105: with the map open a pinch opened Ver todas under it, the two wrote the same
	// `inert` on the window, and a key typed afterwards reached a session he did not see.
	const cards = () => document.querySelectorAll('.overview .card').length;
	const overviewAt = () => document.querySelector('.overview')?.getAttribute('data-view');
	const fingers = (kind: string, scale: number) => {
		const e = new Event(kind, { cancelable: true });
		Object.defineProperty(e, 'scale', { value: scale });
		window.dispatchEvent(e);
		return e;
	};
	/** Under the map nothing moved: no card, the map on top, the window still out of reach. */
	const still = () => ({ at: overviewAt(), cards: cards(), map: mapOn() !== null, inert: inert() });
	const STILL = { at: 'work', cards: 0, map: true, inert: true };

	test('a pinch on the window with the map open opens no card under it: the wheel with Ctrl', async () => {
		const p = await withCompany();
		await p.press(KEY);
		expect(still()).toEqual(STILL);
		// Chromium: a pinch is a wheel with Ctrl.
		const wheel = new WheelEvent('wheel', { ctrlKey: true, deltaY: 80, cancelable: true });
		window.dispatchEvent(wheel);
		await settle();
		expect(still()).toEqual(STILL);
		// The page still does not zoom under his fingers.
		expect(wheel.defaultPrevented).toBe(true);
		// Mutation: the pinch that turns back lets the window go -> the keys are the terminal's under the map.
		await new Promise((r) => setTimeout(r, 200));
		await settle();
		expect(still()).toEqual(STILL);
		// And the map leaves as it always did.
		await p.press({ key: 'Escape' });
		expect(mapOn()).toBeNull();
		expect(inert()).toBe(false);
		expect(overviewAt()).toBe('work');
	});

	test('a pinch on the window with the map open opens no card under it: the gesture events', async () => {
		const p = await withCompany();
		await p.press(KEY);
		// WebKit, the window's own engine.
		fingers('gesturestart', 1);
		fingers('gesturechange', 0.3);
		await settle();
		expect(still()).toEqual(STILL);
		expect(fingers('gestureend', 0.3).defaultPrevented).toBe(true);
		await settle();
		expect(still()).toEqual(STILL);
	});

	test('a pinch the reading page passes on with the map open opens no card either', async () => {
		const p = await withCompany();
		const page = p.card({ focus: false });
		await p.press(KEY);
		await page.send({ kind: 'gesture', phase: 'start', scale: 1 });
		await page.send({ kind: 'gesture', phase: 'change', scale: 0.3 });
		expect(still()).toEqual(STILL);
		await page.send({ kind: 'gesture', phase: 'end', scale: 0.3 });
		expect(still()).toEqual(STILL);
		await page.send({ kind: 'pinch-wheel', deltaY: 80 });
		expect(still()).toEqual(STILL);
	});

	test('Cmd+Esc with the map open closes the map and opens no card', async () => {
		const p = await withCompany();
		await p.press(KEY);
		await new Promise((r) => setTimeout(r, 250));
		await p.press({ key: 'Escape', metaKey: true });
		// Mutation: the key always toggling Ver todas -> the cards fly under a map that stays.
		expect(mapOn()).toBeNull();
		expect(overviewAt()).toBe('work');
		expect(cards()).toBe(0);
		expect(inert()).toBe(false);
	});

	test('the map does not open over Ver todas', async () => {
		// jsdom flies nothing: the two calls the flight makes on an element stand in, for this row alone.
		const proto = Element.prototype as unknown as Record<string, unknown>;
		const had = { animate: proto.animate, scrollIntoView: proto.scrollIntoView };
		proto.animate = () => ({ pause() {}, cancel() {}, currentTime: 0 });
		proto.scrollIntoView = () => {};
		try {
			const p = await withCompany();
			// His fingers on the pad, still down: Ver todas holds the window.
			fingers('gesturestart', 1);
			await settle();
			expect(overviewAt()).toBe('scrub');
			await p.press(KEY);
			// Mutation: the map opened over the cards -> two layers hold the same window.
			expect(mapOn()).toBeNull();
		} finally {
			Object.assign(proto, had);
		}
	});

	test('a session shown from outside takes the map away', async () => {
		const p = await withCompany();
		await p.press(KEY);
		p.emit({ kind: 'show', key: 'holder' });
		await settle();
		// Mutation: the map kept over a session something asked to show -> he looks at the map, not at it.
		expect(mapOn()).toBeNull();
		expect(inert()).toBe(false);
		expect(chosen()).toBe('holder');
	});

	test('Cmd+N with the map open closes it and opens the new session', async () => {
		const p = await withCompany();
		await p.press(KEY);
		await p.press({ key: 'n', metaKey: true });
		expect(mapOn()).toBeNull();
		expect(p.dialog()?.querySelector('#new-session-name')).not.toBeNull();
	});

	test('a file dropped with the map open is pasted into no session', async () => {
		const p = await withCompany();
		await p.press(KEY);
		const pasted = () => (hoisted.made as StandIn[]).flatMap((t) => t.pasted);
		hoisted.heard['argos://dropped']({ payload: ['/tmp/horta/foto.png'] });
		await settle();
		// Mutation: the drop not held by the map -> the path is typed into a session he does not see.
		expect(pasted()).toEqual([]);
		expect(mapOn()).not.toBeNull();
		// Not a vacuous row: the same drop, with the map gone, is pasted.
		await p.press({ key: 'Escape' });
		hoisted.heard['argos://dropped']({ payload: ['/tmp/horta/foto.png'] });
		await settle();
		expect(pasted()).toHaveLength(1);
		expect(pasted()[0]).toContain('/tmp/horta/foto.png');
	});

	test('the rail\'s Ver todas, asked with the map open, opens no card', async () => {
		// The window is inert under the map and no click of his reaches the rail; whatever asks
		// Ver todas to open then (a script, a key not thought of) is refused where it would start.
		const p = await withCompany();
		await p.press(KEY);
		const all = document.querySelector<HTMLButtonElement>('.rail button[title^="Ver todas"]');
		expect(all).not.toBeNull();
		all?.click();
		await settle();
		expect(still()).toEqual(STILL);
	});

	test('a map closed because the company went away does not come back by itself', async () => {
		const p = await withCompany();
		await p.press(KEY);
		p.emit({ kind: 'company', profile: 'workspace', company: null, lines: {} });
		await settle();
		expect(mapOn()).toBeNull();
		p.emit({ kind: 'company', profile: 'workspace', company, lines: lines() });
		await settle();
		// Mutation: the wish to see it kept -> the map jumps over his terminal when the structure returns.
		expect(mapOn()).toBeNull();
		expect(inert()).toBe(false);
	});

	test('the map follows the rail while it is open', async () => {
		const p = await withCompany();
		await p.press(KEY);
		expect(mapOn()?.querySelector('[data-key="holder"]')?.classList.contains('stuck')).toBe(false);
		p.emit({ kind: 'company', profile: 'workspace', company: { ...company, stuck: ['holder'] }, lines: lines() });
		await settle();
		expect(mapOn()?.querySelector('[data-key="holder"]')?.classList.contains('stuck')).toBe(true);
		expect(mapOn()?.querySelector('[data-key="holder"]')?.textContent).toContain('sem linha de Estado');
	});
});
