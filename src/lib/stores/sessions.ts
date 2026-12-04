import { get, writable, type Readable } from 'svelte/store';

import { bounces, readAsk, withAsk, withoutAsk, type CompanyAsk } from '../companyAsk';
import { readLines, type StateLine } from '../companyMap';
import { toSeen, type PendingItem, type SeenRequest } from '../pending';
import { BAD_REQUEST, GONE } from '../pendingList';
import { RESUMING_MS, holds, readPause, takesKeys, type PauseView } from '../pause';
import type { Piece } from '../pieces';
import { DEFAULT_PROFILE, DEFAULT_PROFILES, profileOf, railRows } from '../rail';
import {
	NO_TABS,
	closeTab,
	comeBack,
	openTab,
	showLens,
	showTab,
	tabElsewhere,
	tabSays,
	type ColumnState,
	type Lens,
	type SessionTabs,
	type View
} from '../tabs';
import { decodeBase64, type Reply, type Transport } from '../transport';
import type { DaemonEvent, Group, OutsideView, ProfileView, SessionView } from '../types';
import { provisionalName } from '../groupRail';
import { readVolta, type Volta } from '../volta';
import { readToday, type Today } from '../today';
import { readQueue, type QueueView } from '../queue';
import { readBoard, type BoardView } from '../board';
import { readPage, type Page } from '../oldPages';

/**
 * What the column shows, with its rules in `tabs.ts`: a lens (`reading` is the Pendências of the
 * chosen session, what a session comes back to), or a tab of the chosen session (`document`).
 */
export type { ColumnDocument, Lens, SessionTabs, View } from '../tabs';

export interface SessionsState {
	/** The company of the profile on screen: its map, and the last state line of each row that has one, by key. */
	company: {
		profile: string;
		map: import('../companyRail').CompanyView | null;
		lines: Record<string, StateLine>;
		/** The sectors that are on (`company_power`), by id. */
		on: string[];
	} | null;
	connected: boolean;
	sessions: SessionView[];
	selectedKey: string | null;
	/** The profile the rail shows; the chosen session is always in it. */
	profile: string;
	profiles: ProfileView[];
	/** The groups of every profile (`groups`); none from an argosd before them. */
	groups: Group[];
	/** The background process has no perfis table: no profile, no central (spec perfis §11). */
	noTable: boolean;
	/** The session each profile had chosen when he left it. */
	chosen: Record<string, string | null>;
	view: View;
	/** The lens the column goes back to when the last tab on screen closes. */
	lens: Lens;
	/** A line at the top of the rail about the link to the background process. */
	notice: string | null;
	/** The install line under it: argosd installed, drag the app, or a newer argosd in this package. */
	install: string | null;
	/** Goes up at every `show`: the terminal takes the keyboard, for the session already chosen too. */
	showTick: number;
	/** Goes up at every connection: each terminal attaches again (a new connection has none). */
	attachTick: number;
	/** The session some typed keys never reached; said over its terminal until a key goes again. */
	keysLost: string | null;
	/** The Claude Code sessions alive outside argos, as the last rail listed them. */
	outside: OutsideView[];
	/** The tabs each session has open in the column, by key; none for a session with no tab. */
	tabs: Record<string, SessionTabs>;
	/** The Pendências do Argos are on screen in the column: any other lens, tab or session ends it. */
	argosPending: boolean;
	/** The open requests of each row, as argosd last sent them. */
	pending: Record<string, PendingItem[]>;
	/** Every other row's of its profile, for each row, in the order asked (`Pending::view`). */
	pendingElsewhere: Record<string, PendingItem[]>;
	/** Each row's fold "Saiu porque foi feito", its profile's, newest first; none from an argosd before it. */
	pendingCleared: Record<string, PendingItem[]>;
	/** The page shows the Argos's list with no duck-os (its `argosLens`); the menu's is `argosPending`. */
	pendingShown: boolean;
	/** The background process does not keep requests yet. */
	pendingOld: boolean;
	/** The Volta argosd last sent, with its profile; null before the first. */
	volta: { profile: string; volta: Volta } | null;
	/** The background process does not keep the book of his asks yet. */
	voltaOld: boolean;
	/** The Hoje argosd last sent, with its profile; null before the first. */
	today: { profile: string; today: Today } | null;
	/** The background process does not build the Hoje yet. */
	todayOld: boolean;
	/** The work queue argosd last sent; null before the first. */
	queue: QueueView | null;
	/** The background process does not keep the queue yet. */
	queueOld: boolean;
	/** The board of the fronts argosd last sent, with its profile; null before the first. */
	board: { profile: string; view: BoardView } | null;
	/** The last old page argosd sent (`pages`), for the band over the terminal; null before the first. */
	oldPage: Page | null;
	/** The company action on his screen, waiting for his ok (`confirm`): the first of `asks`. */
	ask: CompanyAsk | null;
	/** Every ask on his screen, oldest first: a session's and the phone's take turns of their own. */
	asks: CompanyAsk[];
	/** The pause of every session as argosd last said it; none from an argosd before the pause. */
	pause: PauseView | null;
}

/** Writes a screen or output into a terminal; resolves once the terminal has written it. */
export type TerminalData = (
	key: string,
	bytes: Uint8Array,
	kind: 'screen' | 'output'
) => void | Promise<void>;

export interface SessionsStore extends Readable<SessionsState> {
	start(): void;
	select(key: string): void;
	/** `key` chosen as an answer lands in it: the Pendências do Argos stay on screen when they were, with the line of the one that left. */
	selectAfterAnswer(key: string): void;
	setProfile(id: string): void;
	/** The next profile, coming round. */
	switchProfile(): void;
	/** A session takes the place right before another, or the end. */
	reorder(key: string, before: string | null): Promise<string | null>;
	/** Chooses the open session holding a conversation; false when none does. */
	showConversation(id: string): boolean;
	/** A lens of the switch. */
	setView(lens: Lens): void;
	/** A file in a tab of the chosen session: the one already showing it, or a new one at the end. */
	openDocument(path: string): void;
	/** What the page in the column says it shows. */
	documentShown(path: string, title: string): void;
	/** The shell will not read the note of `path` for the window: the duck-os page shows it. */
	documentElsewhere(path: string): void;
	/** A tab of the chosen session comes on screen. */
	showTab(id: number): void;
	/** The × of a tab of the chosen session. */
	closeTab(id: number): void;
	/** A new session; with `resume`, born resuming that conversation. */
	/** `folders`: the folders the session works in beyond `cwd`. */
	create(name: string, cwd: string, resume?: string, folders?: string[]): Promise<string | null>;
	/** An outside session's conversation comes here: now, or once the outside one is closed. */
	bring(o: OutsideView, name: string): Promise<string | null>;
	resume(key: string): Promise<string | null>;
	/**
	 * The closed sessions of the open profile the last restart closed that can open (the background
	 * process skips the rest); with `older`, the offer of the note it answers, the others that
	 * note counted too. The reply's `older_left` and `older_offer` say the ones it left out.
	 */
	resumeProfile(older?: string): Promise<Reply>;
	rename(key: string, name: string): Promise<string | null>;
	end(key: string): Promise<string | null>;
	/**
	 * Takes a closed session off the rail. `force` takes it off though its column terminal runs a
	 * command, which argosd otherwise refuses (`RUNNING`): only with his yes.
	 */
	dismiss(key: string, force?: boolean): Promise<Reply>;
	/** His answer to the ask on his screen; its refusal, or null when it went (or the ask had already gone). */
	answerAsk(ask: number, yes: boolean): Promise<string | null>;
	/** Opens the central again: a new one, when the fallen one never had a conversation. */
	openCentral(): Promise<string | null>;
	/** Keys typed into a session (base64); while the link is down they cannot go, and it says so. */
	input(key: string, data: string): void;
	/** A terminal's new size; while the link is down the next attach carries it instead. */
	resize(key: string, cols: number, rows: number): void;
	/** Screens and output of every session, never a shell's; returns how to stop listening. */
	onTerminalData(cb: TerminalData): () => void;
	/** A terminal whose output was let go while the page was behind: it attaches again. */
	onRedraw(cb: (key: string) => void): () => void;
	/** Screens and output of every row's shell (the column terminal), never a session's. */
	onShellData(cb: TerminalData): () => void;
	/**
	 * A row's shell whose output was let go while the page was behind, to redraw. Redrawing is a
	 * new `shellOpen`, and `terminal_open` makes a NEW zsh be born when the row's has exited: so
	 * the component must look at the row's `terminal.open` in the list before it calls `shellOpen`
	 * on a redraw or a reconnect.
	 */
	onShellRedraw(cb: (key: string) => void): () => void;
	/**
	 * The row's shell at this size, born if none lives; its screen comes to `onShellData`. The
	 * refusal's phrase, or null.
	 */
	shellOpen(key: string, cols: number, rows: number): Promise<string | null>;
	/** Keys typed into the row's shell (base64); while the link is down they do not go. */
	shellInput(key: string, data: string): void;
	/** The shell's new size; while the link is down the next open carries it instead. */
	shellResize(key: string, cols: number, rows: number): void;
	/** A command placed at the shell's prompt, never run: the refusal's phrase, or null once placed. */
	shellPlace(key: string, text: string): Promise<string | null>;
	/** A Para você or a Decisão sua drawn in `key`'s terminal, to argosd (`pending_seen`). */
	pendingSeen(key: string, piece: Piece): void;
	/** The Pendências do Argos of the chosen session on screen, its list asked of argosd. */
	showArgosPending(): Promise<void>;
	/** The page shows the Argos's list with no duck-os, or not. */
	setPendingShown(shown: boolean): void;
	/** Asks argosd for a row's open requests, for a lens that shows them; nothing else changes. */
	listPending(key: string): Promise<void>;
	/** He took one off: the refusal's phrase, or null. */
	pendingRemove(id: string): Promise<string | null>;
	pendingSeparate(id: string): Promise<string | null>;
	/** Asks argosd for the Volta of `profile` (the window's alone); it comes as an `asks` event. */
	listVolta(profile: string | null): Promise<void>;
	listToday(profile: string | null): Promise<void>;
	/** Asks argosd for the work queue of the Mac; it comes back as a `queue` message. */
	listQueue(): Promise<void>;
	/** He looked at the Hoje of `profile`, as argosd read it at `at`: the cut of what left moves there. */
	seeToday(profile: string | null, at: number | null): Promise<string | null>;
	/** His undo of an exit on the Hoje: the refusal's phrase, or null. */
	keepToday(id: string): Promise<string | null>;
	/**
	 * Asks argosd for the board of `profile`, with the open requests the window read (null when it
	 * read none); it comes as a `board` event.
	 */
	listBoard(profile: string, open: string[] | null): Promise<string | null>;
	/**
	 * Asks argosd for one old page of row `key` (the window's alone), the newest with `before`
	 * null; it comes as a `pages` event before the reply. The refusal's phrase, or null.
	 */
	listPages(key: string, before: number | null): Promise<string | null>;
	/** "Novo perfil" (slice 3 part D): the `profile_create` line; argosd's refusal, or null. */
	profileCreate(body: object): Promise<string | null>;
	/** "Novo grupo": a folder with a label in `profile` (the window's alone); argosd's refusal, or null. */
	groupCreate(profile: string, label: string, folder: string, folders?: string[]): Promise<string | null>;
	/** "Editar grupo": its label and the folders beyond its own. */
	groupEdit(group: string, label: string, folders: string[]): Promise<string | null>;
	/** Takes the group away; its sessions stay. */
	groupRemove(group: string): Promise<string | null>;
	/** A group's "+": a new session born at once in its folder, working in its other folders too, with the first free name it suggests. It waits for the title Claude Code gives it from the first prompt (`auto_title`). */
	createIn(group: Group, home: string): Promise<string | null>;
	/** He put it back: the refusal's phrase, or null. */
	pendingRestore(id: string): Promise<string | null>;
	/** His "Limpar" on the fold (the window's alone): the refusal's phrase, or null. */
	pendingClear(ids: string[]): Promise<string | null>;
	/** Pauses every session (the window's alone): the refusal's phrase, or null. */
	pause(): Promise<string | null>;
	/** Ends the pause: the refusal's phrase, or null. */
	resumePaused(): Promise<string | null>;
	/** "retomar esta": one row out of the pause. */
	resumeOne(key: string): Promise<string | null>;
}

/** argosd's answer to a confirmation already off his screen (`confirm::GONE`). */
export const ASK_GONE = 'Essa confirmação já saiu da tela.';

/** The state with `asks` on his screen, the first of them shown. */
function queued(s: SessionsState, asks: CompanyAsk[]): SessionsState {
	return asks === s.asks ? s : { ...s, asks, ask: asks[0] ?? null };
}
export const RESTARTED = 'O processo de fundo reiniciou; reconectando…';
export const NOT_RUNNING = 'O processo de fundo não está rodando; tentando de novo…';
/** Over a terminal whose keys were lost, while the link is down… */
export const KEYS_LOST_NOW =
	'A janela está desligada do processo de fundo: o que você digitar agora não chega à sessão.';
/** …and once it is back, until he types again. */
export const KEYS_LOST =
	'Algumas teclas não chegaram à sessão enquanto a janela esteve desligada; confira o que ficou escrito.';
/** Written output is told to the shell once this much (base64 characters) is written… */
export const WRITTEN_BATCH = 64 * 1024;
/** …or this long after the first of a smaller batch. */
export const WRITTEN_DELAY_MS = 50;

/** The state with the column's tabs and view for `key`; a session with no tab left keeps none. */
function withColumn(s: SessionsState, key: string, c: ColumnState): SessionsState {
	const tabs = c.tabs.list.length || c.tabs.back ? { ...s.tabs, [key]: c.tabs } : without(s.tabs, key);
	// Whatever the column shows next, the Pendências do Argos leave it (never remembered, like the Panorama).
	return { ...s, view: c.view, lens: c.lens, tabs, argosPending: false };
}

/** A step of the tabs (`tabs.ts`) for the chosen session; with none chosen, nothing changes. */
function onColumn(s: SessionsState, step: (c: ColumnState) => ColumnState): SessionsState {
	if (!s.selectedKey) return s;
	return withColumn(s, s.selectedKey, step({ view: s.view, lens: s.lens, tabs: s.tabs[s.selectedKey] ?? NO_TABS }));
}

/** The state with `session` chosen in its profile, which the rail opens. */
function inProfile(s: SessionsState, session: SessionView): SessionsState {
	const profile = profileOf(session);
	return { ...s, profile, chosen: { ...s.chosen, [profile]: session.key } };
}

/** The state with `key` on screen: its profile, and what it shows in the column. */
function showing(s: SessionsState, key: string | null): SessionsState {
	const session = s.sessions.find((v) => v.key === key);
	const base = { ...(session ? inProfile(s, session) : s), selectedKey: key };
	if (!key) return { ...base, view: 'reading', lens: 'reading' };
	return withColumn(base, key, comeBack(s.tabs[key] ?? NO_TABS));
}

/**
 * The chosen row gone (taken off by him, by `argos_end` or `argosd end`, or by the 7 days): the
 * next one comes on screen at its Pendências, whatever it showed last, so no shell of a row he did
 * not choose is on screen (plan review item 4).
 */
function afterGone(s: SessionsState, key: string | null): SessionsState {
	return onColumn(showing(s, key), (c) => showLens(c, 'reading'));
}

function without<T>(record: Record<string, T>, key: string): Record<string, T> {
	const { [key]: _gone, ...rest } = record;
	return rest;
}

export function createSessionsStore(t: Transport): SessionsStore {
	const state = writable<SessionsState>({
		connected: false,
		company: null,
		sessions: [],
		selectedKey: null,
		profile: DEFAULT_PROFILE,
		profiles: DEFAULT_PROFILES,
		groups: [],
		noTable: false,
		chosen: {},
		view: 'reading',
		lens: 'reading',
		notice: null,
		install: null,
		showTick: 0,
		attachTick: 0,
		keysLost: null,
		outside: [],
		tabs: {},
		argosPending: false,
		pending: {},
		pendingElsewhere: {},
		pendingCleared: {},
		pendingShown: false,
		pendingOld: false,
		volta: null,
		voltaOld: false,
		today: null,
		todayOld: false,
		queue: null,
		queueOld: false,
		board: null,
		oldPage: null,
		ask: null,
		asks: [],
		pause: null
	});
	const listeners = new Set<TerminalData>();
	const redraws = new Set<(key: string) => void>();
	// The rows' shells: a stream of their own, so no byte of one lands in a session's terminal.
	const shellListeners = new Set<TerminalData>();
	const shellRedraws = new Set<(key: string) => void>();
	let everConnected = false;

	// Output the terminals wrote, not yet told to the shell.
	let unreported = 0;
	let timer: ReturnType<typeof setTimeout> | null = null;
	function report() {
		if (timer) clearTimeout(timer);
		timer = null;
		if (unreported > 0) t.written(unreported);
		unreported = 0;
	}
	function wrote(chars: number) {
		unreported += chars;
		if (unreported >= WRITTEN_BATCH) report();
		else timer ??= setTimeout(report, WRITTEN_DELAY_MS);
	}

	/** Bytes to the terminals of one stream; output is told written once they all wrote it. */
	function hand(to: Set<TerminalData>, key: string, data: string, kind: 'screen' | 'output') {
		const bytes = decodeBase64(data);
		const writes = [...to].map((cb) => cb(key, bytes, kind));
		if (kind === 'output') void Promise.all(writes).then(() => wrote(data.length));
	}

	function apply(e: DaemonEvent) {
		switch (e.kind) {
			case 'connected': {
				everConnected = true;
				state.update((s) => ({ ...s, connected: true, notice: null, attachTick: s.attachTick + 1 }));
				const again = unsent;
				unsent = [];
				for (const seen of again) reportSeen(seen);
				break;
			}
			case 'disconnected':
				state.update((s) => ({
					...s,
					connected: false,
					company: null,
					ask: null,
					asks: [],
					// The next connection's hello says the pause anew; an argosd without one says none.
					pause: null,
					notice: e.error ?? (everConnected ? RESTARTED : NOT_RUNNING)
				}));
				break;
			case 'install':
				state.update((s) => ({ ...s, install: typeof e.text === 'string' ? e.text : null }));
				break;
			case 'sessions':
				// The rail stays as it was when the link drops; a new list replaces it whole.
				state.update((s) => {
					const next = {
						...s,
						sessions: e.sessions,
						outside: e.outside ?? [],
						profiles: e.profiles?.length ? e.profiles : DEFAULT_PROFILES,
						groups: e.groups ?? [],
						// None from an older process; none listed from one with no table.
						noTable: Array.isArray(e.profiles) && e.profiles.length === 0
					};
					const held = e.sessions.find((v) => v.key === s.selectedKey);
					if (held) return held.profile === s.profile ? next : inProfile(next, held);
					// A session gone leaves the first of its profile; at the start only the central is his.
					const rows = railRows(e.sessions, s.profile);
					if (s.selectedKey) return afterGone(next, rows[0]?.key ?? null);
					const key = rows.find((r) => r.central)?.key ?? null;
					return key === s.selectedKey ? next : showing(next, key);
				});
				break;
			case 'company':
				state.update(s => s.profile === e.profile ? { ...s, company: { profile: e.profile, map: e.company, lines: readLines(e.lines), on: Array.isArray(e.on) ? e.on.filter((x) => typeof x === 'string') : [] } } : s);
				break;
			case 'pending': {
				state.update((s) => ({
					...s,
					pending: { ...s.pending, [e.key]: e.items },
					pendingElsewhere: { ...s.pendingElsewhere, [e.key]: e.elsewhere ?? [] },
					pendingCleared: { ...s.pendingCleared, [e.key]: e.cleared ?? [] }
				}));
				// Another row's change is in the shown row's elsewhere: its list again, once, while a
				// lens of the Argos's list is on screen.
				const now = get(state);
				const shown = now.selectedKey;
				const onScreen = now.argosPending || now.pendingShown;
				if (onScreen && shown && shown !== e.key && now.pending[shown] !== undefined) {
					void ask({ op: 'pending_list', key: shown });
				}
				break;
			}
			case 'pages': {
				const page = readPage(e);
				if (page) state.update((s) => ({ ...s, oldPage: page }));
				break;
			}
			case 'board': {
				const board = readBoard(e);
				if (board) state.update((s) => ({ ...s, board }));
				break;
			}
			case 'today': {
				const today = readToday(e.mine, e.since, e.left, e.at, e.news, e.fronts);
				if (today && typeof e.profile === 'string') state.update((s) => ({ ...s, today: { profile: e.profile, today } }));
				break;
			}
			case 'queue': {
				const queue = readQueue(e.classes, e.bare);
				if (queue) state.update((s) => ({ ...s, queue }));
				break;
			}
			case 'asks': {
				const volta = readVolta(e.volta);
				if (volta && typeof e.profile === 'string') state.update((s) => ({ ...s, volta: { profile: e.profile, volta } }));
				break;
			}
			case 'confirm': {
				const ask = readAsk(e);
				if (!ask) break;
				// With the window behind another app the dialog is up where he does not look: the Dock
				// bounces once (plan §2), and not again when a new connection brings the same ask.
				const bounce = bounces(ask.ask, lastAsk, typeof document !== 'undefined' && document.hasFocus());
				lastAsk = ask.ask;
				if (bounce) void t.attention?.();
				state.update((s) => queued(s, withAsk(s.asks, ask)));
				break;
			}
			case 'confirm_gone':
				state.update((s) => queued(s, withoutAsk(s.asks, e.ask)));
				break;
			case 'pause': {
				const pause = readPause(e);
				if (!pause) break;
				const heard = ++pauseHeard;
				state.update((s) => ({ ...s, pause }));
				// The resume's line stays a while, then the band goes; a newer word of argosd stays.
				if (pause.said && !holds(pause)) {
					setTimeout(() => {
						if (heard === pauseHeard) state.update((s) => (s.pause ? { ...s, pause: { ...s.pause, said: null } } : s));
					}, RESUMING_MS);
				}
				break;
			}
			case 'show':
				select(e.key);
				state.update((s) => ({ ...s, showTick: s.showTick + 1 }));
				break;
			case 'screen':
			case 'output':
				hand(listeners, e.key, e.data, e.kind);
				break;
			// The shell's output is counted with the sessions': one measure of how far behind the page is.
			case 'terminal_screen':
				hand(shellListeners, e.key, e.data, 'screen');
				break;
			case 'terminal_output':
				hand(shellListeners, e.key, e.data, 'output');
				break;
			case 'redraw':
				for (const key of e.keys) for (const cb of redraws) cb(key);
				for (const key of e.terminals) for (const cb of shellRedraws) cb(key);
				break;
		}
	}

	function select(key: string) {
		state.update((s) => showing(s, key));
	}

	function selectAfterAnswer(key: string) {
		const kept = get(state).argosPending;
		const moved = get(state).selectedKey !== key;
		state.update((s) => ({ ...showing(s, key), argosPending: kept }));
		if (kept && moved) void ask({ op: 'pending_list', key });
	}

	/** Moves to the profile and the session a list of rows leaves on screen. */
	function toProfile(id: string) {
		state.update((s) => {
			if (id === s.profile) return s;
			const rows = railRows(s.sessions, id);
			const kept = rows.find((r) => r.key === s.chosen[id]) ?? rows[0];
			const left = { ...s, profile: id, chosen: { ...s.chosen, [s.profile]: s.selectedKey } };
			return showing(left, kept?.key ?? null);
		});
	}

	function lose(key: string) {
		state.update((s) => ({ ...s, keysLost: key }));
	}

	async function create(
		name: string,
		cwd: string,
		resume?: string,
		folders: string[] = [],
		autoTitle = false
	): Promise<string | null> {
		// Each field goes only when it says something: the line without them is the one of before.
		const reply = await t.request({
			op: 'create',
			name,
			cwd,
			...(resume ? { resume } : {}),
			...(folders.length ? { folders } : {}),
			...(autoTitle ? { auto_title: true } : {})
		});
		if (!reply.error && reply.key) select(reply.key);
		return reply.error;
	}

	async function ask(body: object): Promise<string | null> {
		return (await t.request(body)).error;
	}


	/**
	 * The requests the window drew that argosd has not taken: with the link down, refused by an
	 * argosd before them, or lost on the way. The piece layer reports each once, so they go again at
	 * the next connection (after the `restart-daemon` that brings the requests, say).
	 */
	let unsent: SeenRequest[] = [];
	/** The last ask for his ok this page heard, for one bounce of the Dock each. */
	let lastAsk: number | null = null;
	/** How many pause messages this page heard: the resume's timer clears only the line it came with. */
	let pauseHeard = 0;
	function reportSeen(seen: SeenRequest) {
		if (!get(state).connected) {
			unsent.push(seen);
			return;
		}
		void ask({ op: 'pending_seen', seen }).then((error) => {
			// A refusal of the row itself (gone from the rail) is final; anything else goes again.
			if (error && error !== GONE) unsent.push(seen);
		});
	}

	return {
		subscribe: state.subscribe,
		start() {
			t.subscribe(apply);
		},
		select,
		selectAfterAnswer,
		setProfile: toProfile,
		switchProfile() {
			const { profiles, profile } = get(state);
			const at = profiles.findIndex((p) => p.id === profile);
			toProfile(profiles[(at + 1) % profiles.length].id);
		},
		reorder: (key, before) => ask({ op: 'reorder', key, before }),
		showConversation(id) {
			const held = get(state).sessions.find((s) => s.open && s.claude_session_id === id);
			if (held) select(held.key);
			return !!held;
		},
		setView(lens) {
			// With nothing chosen there are no tabs, and the Panorama still shows.
			state.update((s) => (s.selectedKey ? onColumn(s, (c) => showLens(c, lens)) : { ...s, view: lens, lens, argosPending: false }));
		},
		openDocument(path) {
			state.update((s) => onColumn(s, (c) => openTab(c, path)));
		},
		documentShown(path, title) {
			state.update((s) => onColumn(s, (c) => tabSays(c, path, title)));
		},
		documentElsewhere(path) {
			state.update((s) => onColumn(s, (c) => tabElsewhere(c, path)));
		},
		showTab(id) {
			state.update((s) => onColumn(s, (c) => showTab(c, id)));
		},
		closeTab(id) {
			state.update((s) => onColumn(s, (c) => closeTab(c, id)));
		},
		create,
		bring: (o, name) => create(name, o.cwd, o.claude_session_id),
		// The central's notice and row say "retomar"; a central that never had a conversation has
		// none to resume, so it opens again (spec §8.10: never closed without a way back).
		resume(key) {
			const s = get(state).sessions.find((v) => v.key === key);
			if (s?.central && !s.claude_session_id) return ask({ op: 'open_central', profile: profileOf(s) });
			return ask({ op: 'resume', key });
		},
		resumeProfile: (older) => t.request({ op: 'resume_profile', profile: get(state).profile, ...(older ? { older } : {}) }),
		rename: (key, name) => ask({ op: 'rename', key, name }),
		// `/exit` stops at Claude Code's question while a command runs behind: it has to be on screen.
		end(key) {
			if (get(state).sessions.find((v) => v.key === key)?.activity === 'background') select(key);
			return ask({ op: 'end', key });
		},
		async answerAsk(item, yes) {
			const error = await ask({ op: 'confirm_answer', ask: item, yes });
			if (!error || error === ASK_GONE) state.update((s) => queued(s, withoutAsk(s.asks, item)));
			return error === ASK_GONE ? null : error;
		},
		async dismiss(key, force = false) {
			const reply = await t.request(force ? { op: 'dismiss', key, force: true } : { op: 'dismiss', key });
			if (reply.error) return reply;
			state.update((s) => {
				const left = { ...s, tabs: without(s.tabs, key), sessions: s.sessions.filter((v) => v.key !== key) };
				if (s.selectedKey !== key) return left;
				return afterGone(left, railRows(left.sessions, s.profile)[0]?.key ?? null);
			});
			return reply;
		},
		openCentral: () => ask({ op: 'open_central', profile: get(state).profile }),
		pendingSeen(key, piece) {
			const conversation = get(state).sessions.find((v) => v.key === key)?.claude_session_id ?? null;
			const seen = toSeen(piece, key, conversation);
			if (seen) reportSeen(seen);
		},
		setPendingShown(shown: boolean) {
			// A writable notifies on every object it is set to, the same one too: only a change writes.
			if (get(state).pendingShown === shown) return;
			state.update((s) => ({ ...s, pendingShown: shown }));
		},
		async showArgosPending() {
			const key = get(state).selectedKey;
			state.update((s) => ({ ...s, argosPending: true }));
			if (!key) return;
			const error = await ask({ op: 'pending_list', key });
			state.update((s) => ({ ...s, pendingOld: error === BAD_REQUEST }));
		},
		async listPending(key) {
			const error = await ask({ op: 'pending_list', key });
			state.update((s) => ({ ...s, pendingOld: error === BAD_REQUEST }));
		},
		pendingRemove: (id) => ask({ op: 'pending_remove', item: id }),
		pendingSeparate: (id) => ask({ op: 'pending_separate', item: id }),
		async listToday(profile) {
			const error = await ask(profile ? { op: 'today', profile } : { op: 'today' });
			state.update((s) => ({ ...s, todayOld: error === BAD_REQUEST }));
		},
		seeToday: (profile, at) => ask({ op: 'today_seen', ...(profile ? { profile } : {}), ...(at === null ? {} : { at }) }),
		keepToday: (id) => ask({ op: 'today_keep', item: id }),
		async listQueue() {
			const error = await ask({ op: 'queue' });
			state.update((s) => ({ ...s, queueOld: error === BAD_REQUEST }));
		},
		async listVolta(profile) {
			const error = await ask(profile ? { op: 'asks', profile } : { op: 'asks' });
			state.update((s) => ({ ...s, voltaOld: error === BAD_REQUEST }));
		},
		listBoard: (profile, open) => ask(open === null ? { op: 'board', profile } : { op: 'board', profile, open }),
		listPages: (key, before) => ask(before === null ? { op: 'pages', key } : { op: 'pages', key, before }),
		profileCreate: (body) => ask(body),
		groupCreate: (profile, label, folder, folders = []) =>
			ask({ op: 'group_create', profile, label, folder, ...(folders.length ? { folders } : {}) }),
		groupEdit: (group, label, folders) => ask({ op: 'group_edit', group, label, folders }),
		groupRemove: (group) => ask({ op: 'group_remove', group }),
		// Born with no name: Claude Code titles it from the first prompt, and the row takes that title.
		createIn: (group, home) =>
			create(provisionalName(group, get(state).sessions, home), group.folder, undefined, group.folders ?? [], true),
		pendingRestore: (id) => ask({ op: 'pending_restore', item: id }),
		pendingClear: (ids) => ask({ op: 'pending_clear', items: ids }),
		// The window's socket client puts in its connection's nonce, as for the column terminal.
		pause: () => ask({ op: 'pause' }),
		resumePaused: () => ask({ op: 'pause_resume' }),
		resumeOne: (key) => ask({ op: 'pause_resume_one', key }),
		input(key, data) {
			// A frozen row's tree is stopped: what he types there never leaves the page.
			const row = get(state).sessions.find((v) => v.key === key);
			if (row && !takesKeys(row)) return;
			if (!get(state).connected) return lose(key);
			if (get(state).keysLost) state.update((s) => ({ ...s, keysLost: null }));
			t.send({ op: 'input', key, data }).catch(() => lose(key));
		},
		resize(key, cols, rows) {
			if (!get(state).connected) return;
			t.send({ op: 'resize', key, cols, rows }).catch(() => {});
		},
		onTerminalData(cb) {
			listeners.add(cb);
			return () => listeners.delete(cb);
		},
		onRedraw(cb) {
			redraws.add(cb);
			return () => redraws.delete(cb);
		},
		onShellData(cb) {
			shellListeners.add(cb);
			return () => shellListeners.delete(cb);
		},
		onShellRedraw(cb) {
			shellRedraws.add(cb);
			return () => shellRedraws.delete(cb);
		},
		// The window's socket client (src-tauri) puts in its connection's nonce: the page never holds it.
		shellOpen: (key, cols, rows) => ask({ op: 'terminal_open', key, cols, rows }),
		shellInput(key, data) {
			if (!get(state).connected) return;
			t.send({ op: 'terminal_input', key, data }).catch(() => {});
		},
		shellResize(key, cols, rows) {
			if (!get(state).connected) return;
			t.send({ op: 'terminal_resize', key, cols, rows }).catch(() => {});
		},
		shellPlace: (key, text) => ask({ op: 'terminal_place', key, text })
	};
}
