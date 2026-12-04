// What the reading column shows (spec §8.6): the duck-os pages embedded for argos, the Pendências
// of the chosen session by default (slice 5: only what waits for him), or one line when there is
// nothing to read there. With no perfis table nothing goes to the duck-os, so the reading stays in
// the terminal; the Panorama carries no session and shows for every one (Hoje and Quadro left the switch
// on 24/11, his call), and since 25/11 the window draws it itself (`ColumnPanorama`). A link to any other page of the duck-os opens it in a tab, at its embedded address. A tab is the duck-os's
// reader at a file the shell let through (`argos_core::link`; the tabs are `tabs.ts`). Each page
// knows by `host=argos` that a link to the reader comes back here instead of leaving the window.
// The Conversa (`/embed/terminal`) left the switch on 06/11, at his call: no page of the column
// tells its turns now, so the spine's ticks and the joint scroll (`spine.ts`, `sync.ts`) stay idle.

import { SEND_NOW } from './keys';
import type { Link } from './links';
import { isNote } from './note';
import { pictureMime } from './picture';
import { profileOf, railRows } from './rail';
import { opensAs, openTarget, takeText, TERMINAL_BUSY, TERMINAL_STARTING } from './shell';
import type { ColumnDocument, Lens, View } from './tabs';
import type { ProfileView, SessionView } from './types';

export const DUCKOS = 'http://localhost:3200';

export type ColumnContent =
	| { kind: 'frame'; url: string }
	| { kind: 'line'; text: string }
	| { kind: 'shell' }
	| { kind: 'pending' }
	/** The Panorama, drawn by the window from the day the shell builds (`ColumnPanorama`). */
	| { kind: 'panorama'; profile: string | null }
	/** The Volta, drawn by the window from what argosd keeps of his asks (`ColumnVolta`): the rail's profile. */
	| { kind: 'volta'; profile: string | null }
	/** The Hoje, drawn by the window from what argosd builds of his day (`ColumnToday`): the rail's profile. */
	| { kind: 'today'; profile: string | null }
	/** The Fila, drawn by the window from argosd's work queue (`ColumnQueue`): the whole Mac. */
	| { kind: 'queue' }
	/** A picture in a tab, drawn by the window from the bytes the shell reads (`ColumnPicture`). */
	| { kind: 'picture'; path: string }
	/** A note in a tab, read by the shell and drawn by the window (`ColumnNote`), with no frame. */
	| { kind: 'note'; path: string };

export const DUCKOS_DOWN = 'O duck-os está fora do ar; a leitura volta quando ele subir.';
export const DOCUMENT_DOWN = 'O duck-os está fora do ar; o documento volta quando ele subir.';
export const NO_SESSION = 'Escolha uma sessão no trilho.';
export const NO_TABLE_READING = 'Sem a tabela de perfis, a leitura fica só no terminal.';
/** A background process older than the terminal sends no `terminal` on its rows. */
export const OLD_DAEMON = 'O terminal chega quando o processo de fundo for reiniciado.';
export const NOT_YET = 'A leitura aparece quando a sessão responder pela primeira vez.';

const line = (text: string): ColumnContent => ({ kind: 'line', text });

/** The lenses of the switch on the sheet's header, in their order; the tabs are a row under it. */
export const LENSES: { view: Lens; label: string }[] = [
	{ view: 'today', label: 'Hoje' },
	{ view: 'panorama', label: 'Panorama' },
	{ view: 'volta', label: 'Volta' },
	{ view: 'reading', label: 'Pendências' },
	{ view: 'queue', label: 'Fila' },
	{ view: 'terminal', label: 'Terminal' }
];

/**
 * Whether the column takes its width. The Pendências do Argos on screen keep it, duck-os or not,
 * and so does a picture (`pendingShown`: what the window itself draws). On a Mac with no duck-os
 * the Argos's Pendências are the lens of the switch, so the page passes that as on screen too
 * (spec 2026-11-17 §4.3, after slice 1): the column never leaves for want of the duck-os alone. `up` is the duck-os's last answer (null before the first) and
 * `everUp` whether it ever answered in this window. Until it answered once, a down answer gives the
 * width to the terminal: a Mac with no duck-os. Once it answered, a fall keeps the column and says
 * so in place, so a duck-os that restarts never makes the terminal jump.
 */
/**
 * The Pendências lens is the Argos's own: on a Mac with no duck-os (it never answered since the
 * window opened), and for a profile whose account takes his Pendências from the Argos
 * (`pending: 'argos'`, which the argosd reads from the account's settings). With no field, from an
 * argosd before it, the duck-os's stays.
 */
export const argosLensOf = (everUp: boolean, up: boolean | null, profiles: ProfileView[], profile: string): boolean =>
	(!everUp && up === false) || profiles.some((p) => p.id === profile && p.pending === 'argos');

/**
 * The row the Panorama of a profile on the Argos asks the argosd's list by: its central, else any
 * row of it, since a row's list brings every other row's of the profile; none for a profile on the
 * duck-os, whose Panorama reads the duck-os.
 */
export function argosRowOf(rows: SessionView[], profiles: ProfileView[], profile: string): string | null {
	if (!profiles.some((p) => p.id === profile && p.pending === 'argos')) return null;
	const mine = rows.filter((r) => profileOf(r) === profile);
	return (mine.find((r) => r.central) ?? mine[0])?.key ?? null;
}

export const columnShown = (everUp: boolean, up: boolean | null, pendingShown = false): boolean =>
	pendingShown || everUp || up !== false;
/** A duck-os page for argos, with the profile it shows (spec perfis §11): the chosen session's. */
const frame = (path: string, profile: string | null): ColumnContent => {
	const hash = path.indexOf('#');
	const [at, tail] = hash < 0 ? [path, ''] : [path.slice(0, hash), path.slice(hash)];
	const ours = `host=argos${profile ? `&profile=${encodeURIComponent(profile)}` : ''}`;
	return { kind: 'frame', url: `${DUCKOS}${at}${at.includes('?') ? '&' : '?'}${ours}${tail}` };
};

export function columnContent(
	view: View,
	session: SessionView | null,
	duckosUp: boolean,
	document: ColumnDocument | null = null,
	/** The profile the rail shows, for the pages that need no session (the Panorama). */
	shown: string | null = null,
	/** The shell reads notes for the window (`document`); one of before has no such command. */
	native = false
): ColumnContent {
	// The shell is the background process's, not the duck-os's: no duck-os answer decides it.
	if (view === 'terminal') return session && !session.terminal ? line(OLD_DAEMON) : { kind: 'shell' };
	// Nor is a picture: the window draws it from the bytes the shell reads, duck-os or not.
	if (pictureOnScreen(view, document)) return { kind: 'picture', path: (document as ColumnDocument).path };
	// Nor is a note the shell reads: the duck-os page only for one the shell said is out of reach.
	if (noteOnScreen(view, document, native)) return { kind: 'note', path: (document as ColumnDocument).path };
	// The Fila is argosd's own and the whole Mac's: one queue for every profile, no session.
	if (view === 'queue') return { kind: 'queue' };
	const profile = session ? profileOf(session) : shown;
	// The Panorama is the window's own (plan 2026-11-25): it says the duck-os down in its place.
	if (view === 'panorama') return { kind: 'panorama', profile };
	// The Volta is argosd's own, as the Terminal: no duck-os answer decides it, and no session.
	if (view === 'volta') return { kind: 'volta', profile: shown ?? profile };
	// The Hoje took the Pendências' place in the switch (his "aprovado" of 01/12): argosd's own, as
	// the Volta, for the rail's profile. The Pendências stay what a session falls back to, and one
	// menu away (Cmd+Alt+P), until the Hoje holds the fronts too.
	if (view === 'today') return { kind: 'today', profile: shown ?? profile };
	if (!duckosUp) return line(view === 'document' ? DOCUMENT_DOWN : DUCKOS_DOWN);
	if (view === 'document' && document && document.path.startsWith(`${DUCKOS}/`)) {
		// A page of the duck-os (`argos_core::link` gave its embedded address): framed as it is.
		const page = document.path.slice(DUCKOS.length);
		const hash = page.indexOf('#');
		const [at, tail] = hash < 0 ? [page, ''] : [page.slice(0, hash), page.slice(hash)];
		const visit = document.visit ? `${at.includes('?') ? '&' : '?'}visit=${document.visit}` : '';
		return frame(`${at}${visit}${tail}`, profile);
	}
	if (view === 'document' && document) {
		const visit = document.visit ? `&visit=${document.visit}` : '';
		return frame(`/embed/wiki/open?path=${encodeURIComponent(document.path)}${visit}`, profile);
	}
	if (!session) return line(NO_SESSION);
	if (session.reading === 'unknown') return line(NO_TABLE_READING);
	if (!session.claude_session_id) return line(NOT_YET);
	return frame(`/embed/pending?session=${encodeURIComponent(session.claude_session_id)}`, profile);
}

/**
 * Whether the column shows a note now, which the window draws with no duck-os: a `.md` on disk, with
 * a shell that reads it, and not one the shell sent back to the duck-os page (`native: false`).
 */
export const noteOnScreen = (view: View, document: ColumnDocument | null, native: boolean): boolean =>
	native && view === 'document' && !!document && document.native !== false && isNote(document.path);

/** Whether the column shows a picture now, which the window draws with no duck-os. */
export const pictureOnScreen = (view: View, document: ColumnDocument | null): boolean =>
	view === 'document' && !!document && pictureMime(document.path) !== null;

/** A tab's name: its title, and its file until the page says the title. */
export const documentName = (d: ColumnDocument) => d.title ?? d.path.split('/').pop() ?? d.path;

/**
 * A block of the agent's text in a turn's answers, as the page drew it: its start (whitespace
 * collapsed, at most `BLOCK_MAX` characters), where it starts in the page's scroll content and how
 * tall it is. The sync finds each one in the terminal (his call of 02/11).
 */
export interface PageBlock {
	text: string;
	top: number;
	height: number;
}

/**
 * A turn of the reading, as the page drew it: his message (whitespace collapsed, at most
 * `ASK_MAX` characters), where the turn starts in the page's scroll content, and the blocks of its
 * answers (a page from before them tells none).
 */
export interface PageTurn {
	id: string;
	ask: string;
	top: number;
	blocks?: PageBlock[];
}

/** Where the reading stands: its scroll, its height on screen and what its sticky top covers. */
export interface PageView {
	top: number;
	height: number;
	covered: number;
}

/** What the reading page told: its turns, its whole height, and where it stands once it said. */
export interface PageReading {
	turns: PageTurn[];
	height: number;
	view: PageView | null;
}

/** A column with no reading page, or one that told nothing yet: the spine is a plain axis. */
export const NO_READING: PageReading = { turns: [], height: 0, view: null };

export type GesturePhase = 'start' | 'change' | 'end';

/** The longest question the page sends, and the longest the window keeps. */
export const ASK_MAX = 280;

/** The longest start of a block the page sends, and the longest the window keeps. */
export const BLOCK_MAX = 80;

/** The longest answer to a decision the page sends (spec 2026-11-05): a longer one is not heard. */
export const ANSWER_MAX = 4000;

/** The longest file, target or command a card's button sends: a longer one is not heard. */
export const TARGET_MAX = 2000;

/**
 * What a page of the column tells its host: a link to open, the document it shows, a session it
 * asks for, his answer to a decision that session asked, and what the buttons of a card ask (10/11):
 * a file to show in the Finder, a target to open, what an `open` command would do on a click,
 * whether a command goes to the terminal, and to take one to the shell of the row that holds the
 * card's conversation (slice D).
 */
export type FrameMessage =
	| { kind: 'open'; url: string }
	| Extract<Link, { kind: 'path' }>
	| Extract<Link, { kind: 'reveal' }>
	| { kind: 'open-target'; target: string }
	| { kind: 'opens-as'; command: string }
	| { kind: 'takes'; command: string }
	| { kind: 'take'; id: string; command: string }
	| { kind: 'document'; path: string; title: string }
	| { kind: 'session'; id: string }
	| { kind: 'sessions' }
	| { kind: 'answer'; id: string; text: string }
	| { kind: 'turns'; turns: PageTurn[]; height: number }
	| ({ kind: 'view' } & PageView)
	| { kind: 'gesture'; phase: GesturePhase; scale: number }
	| { kind: 'pinch-wheel'; deltaY: number };

/** What the window tells the reading page: go to a turn, or stand at a place of its scroll. */
export type PageMessage = { kind: 'go'; id: string } | { kind: 'scroll'; top: number };

/** A path as the page sends it: only the page knows its conversation's folder, and a visit makes it another session's. */
const whole = (path: string) => path.startsWith('/') || path.startsWith('~/');
/** A file or a target a card's button sends: text, to the longest. */
const sent = (v: unknown): v is string => typeof v === 'string' && v.length <= TARGET_MAX;
/**
 * A target a card may open: a web address, or a whole path. A card may be another session's, so
 * nothing here resolves against a folder; the shell decides what opens and what is only shown.
 */
const opens = (target: string) => !target.includes('\n') && (opensAs(target) === 'web' || whole(target));
/** The one target of an `open` command that a card may open, or null: no button. */
function cardTarget(command: string): string | null {
	const target = openTarget(command);
	return target !== null && opens(target) ? target : null;
}
const lineOf = (line: unknown): line is number | null =>
	line === null || (typeof line === 'number' && Number.isInteger(line) && line > 0);
const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const size = (v: unknown): v is number => finite(v) && v >= 0;
const PHASES: readonly unknown[] = ['start', 'change', 'end'] satisfies GesturePhase[];

/**
 * A turn's id as the window keeps it: the duck-os numbers its turns by their keys, and reads a key
 * back in a `go` as its text too.
 */
const turnId = (id: unknown): string | null =>
	typeof id === 'string' && id ? id : Number.isSafeInteger(id) ? String(id) : null;

/** The blocks that are blocks: one the page got wrong is left out, and the sync keeps the rest. */
function blocksOf(list: unknown[]): PageBlock[] {
	return list.flatMap((b) => {
		if (typeof b !== 'object' || b === null) return [];
		const { text, top, height } = b as Record<string, unknown>;
		if (typeof text !== 'string' || !text || !finite(top) || !size(height)) return [];
		return [{ text: text.slice(0, BLOCK_MAX), top, height }];
	});
}

/** The turns that are turns: one the page got wrong is left out, and the spine keeps the rest. */
function turnsOf(list: unknown[]): PageTurn[] {
	return list.flatMap((t) => {
		if (typeof t !== 'object' || t === null) return [];
		const { id: said, ask, top, blocks } = t as Record<string, unknown>;
		const id = turnId(said);
		if (id === null || typeof ask !== 'string' || !finite(top)) return [];
		const turn: PageTurn = { id, ask: ask.slice(0, ASK_MAX), top };
		return [Array.isArray(blocks) ? { ...turn, blocks: blocksOf(blocks) } : turn];
	});
}

export function frameMessage(data: unknown): FrameMessage | null {
	if (typeof data !== 'object' || data === null) return null;
	const m = data as Record<string, unknown>;
	if (m.kind === 'open' && typeof m.url === 'string') return { kind: 'open', url: m.url };
	if (m.kind === 'path' && typeof m.path === 'string' && whole(m.path) && lineOf(m.line)) {
		return { kind: 'path', path: m.path, line: m.line };
	}
	if (m.kind === 'reveal' && sent(m.path) && whole(m.path)) return { kind: 'reveal', path: m.path };
	if (m.kind === 'open-target' && sent(m.target) && opens(m.target)) return { kind: 'open-target', target: m.target };
	if (m.kind === 'opens-as' && sent(m.command)) return { kind: 'opens-as', command: m.command };
	if (m.kind === 'takes' && sent(m.command)) return { kind: 'takes', command: m.command };
	if (m.kind === 'take' && typeof m.id === 'string' && sent(m.command)) {
		return { kind: 'take', id: m.id, command: m.command };
	}
	if (m.kind === 'document' && typeof m.path === 'string' && typeof m.title === 'string') {
		return { kind: 'document', path: m.path, title: m.title };
	}
	if (m.kind === 'session' && typeof m.id === 'string') return { kind: 'session', id: m.id };
	if (m.kind === 'sessions') return { kind: 'sessions' };
	if (m.kind === 'answer' && typeof m.id === 'string' && typeof m.text === 'string' && m.text.length <= ANSWER_MAX) {
		return { kind: 'answer', id: m.id, text: m.text };
	}
	if (m.kind === 'turns' && Array.isArray(m.turns) && size(m.height)) {
		return { kind: 'turns', turns: turnsOf(m.turns), height: m.height };
	}
	if (m.kind === 'view' && finite(m.top) && size(m.height) && size(m.covered)) {
		return { kind: 'view', top: m.top, height: m.height, covered: m.covered };
	}
	if (m.kind === 'gesture' && PHASES.includes(m.phase)) {
		const phase = m.phase as GesturePhase;
		// The end lets the fingers go whatever it says: a held flight would hold the window too.
		if (phase === 'end') return { kind: 'gesture', phase, scale: finite(m.scale) ? m.scale : 1 };
		if (finite(m.scale)) return { kind: 'gesture', phase, scale: m.scale };
	}
	if (m.kind === 'pinch-wheel' && finite(m.deltaY)) return { kind: 'pinch-wheel', deltaY: m.deltaY };
	return null;
}

/** What the column does with what its page says. */
export interface FrameHandlers {
	link(link: Link): void;
	shown(path: string, title: string): void;
	/** Whether a session here holds that conversation, which it then chooses. */
	session(id: string): boolean;
	/** The conversations the page may list, for its "Em outras sessões". */
	sessions(): RailConversation[];
	/** His answer to a decision: whether it is now in the input of the session that asked it. */
	answer(id: string, text: string): AnswerResult;
	/**
	 * Whether the column can take a command now, as the terminal's word of an answer can: the
	 * column is there and the chosen row's argosd hosts a shell.
	 */
	takes(): boolean;
	/**
	 * A card's command to the shell of the row that holds its conversation: what came of it, once
	 * the column answered, and what the window does after the page is told. Never rejects.
	 */
	take(id: string, command: string): Promise<CardTake>;
	/** What the window reads now of a click of his in the page (`hisClick`). */
	click(): FrameClick;
	/** The reading's turns and its whole height, for the spine and the scroll. */
	turns(turns: PageTurn[], height: number): void;
	/** Where the reading stands now. */
	view(view: PageView): void;
	/** A pinch inside the page, which never reaches the window by itself. */
	gesture(phase: GesturePhase, scale: number): void;
	pinchWheel(deltaY: number): void;
}

/**
 * What the window reads of his click in the page at the moment a card's take arrives (final
 * review I-1): the focus alone is no credential, since a script in the page can focus one of its
 * own inputs and make the frame the window's focused element.
 */
export interface FrameClick {
	/** The column's frame is the window's focused element. */
	focused: boolean;
	/** The Argos window is in front (`document.hasFocus()`). */
	front: boolean;
	/** A gesture of his just happened (`navigator.userActivation.isActive`), which no script can make. */
	active: boolean;
	/** The pointer is over the frame: it came in (`pointerenter`) and did not leave since. */
	over: boolean;
}

/**
 * What a card's take needs before anything is placed: all four, read together. They show a gesture
 * of his somewhere in the window in the last 5 s with his pointer on the page, not where the click
 * was; only the landing's `quietBefore` makes it his click in the page.
 */
export const hisClick = (c: FrameClick) => c.focused && c.front && c.active && c.over;

/**
 * How long before a card's take the window must have had no key or click of his on itself for
 * the take to move his keys (addendum 2): the browsers' 5 s of transient activation, plus a margin.
 */
export const OWN_INPUT_SPAN = 6000;

/**
 * Where his pointer and his own input were, for a card's take: which frame element the pointer
 * came over and has not left, and when it came (a frame mounted anew is another element, so it
 * starts with none), and when the window last had a key or a click of his on itself (`input`: a
 * press or its release; only a trusted event is his), on a monotonic clock (`now`). The window's
 * activation is the whole window's and lasts 5 s after such an input, so the gesture behind a take
 * heard at `heard` is his click in the page only when his last own input came `OWN_INPUT_SPAN` or
 * more before it, or when his pointer crossed onto the frame after that input and no later than
 * `heard` (`quietBefore`; his choice of 13/11: a click on the Pendências or the rail, then the
 * card). Crossed: the browser also fires a trusted entry when a frame is mounted, or slides, under
 * a pointer that never moved (#62's review, measured in WebKit and Chromium), so an entry counts
 * only after a move of his on the window (`move`, a trusted pointermove, which the window gets
 * only while the pointer is off the frames) that came after his last own input, at a point outside
 * the frame as it lies at the entry. The pointer resting on the page when he typed or clicked in
 * the window does not count, nor a frame that comes under it. It reads the record as it is when
 * asked: an input of his after `heard`, on the take's way, fails it too.
 */
export function pointerWatch(now: () => number = () => performance.now()) {
	let ownInput: number | null = null;
	let pointed: HTMLIFrameElement | null = null;
	/** When the pointer crossed onto `pointed`; null while it is over no frame, or came by no crossing. */
	let entered: number | null = null;
	/** His last move on the window: where, in the window's coordinates, and when. */
	let moved: { x: number; y: number; at: number } | null = null;
	return {
		now,
		input(e: Pick<Event, 'isTrusted'>) {
			if (e.isTrusted) ownInput = now();
		},
		move(e: Pick<PointerEvent, 'isTrusted' | 'clientX' | 'clientY'>) {
			if (e.isTrusted) moved = { x: e.clientX, y: e.clientY, at: now() };
		},
		/** The pointer over `frame`, which lies at `rect` now. */
		enter(frame: HTMLIFrameElement, rect: Pick<DOMRect, 'left' | 'top' | 'right' | 'bottom'>) {
			pointed = frame;
			const from = moved;
			const outside =
				!!from && (from.x < rect.left || from.x > rect.right || from.y < rect.top || from.y > rect.bottom);
			entered = from && outside && (ownInput === null || from.at > ownInput) ? now() : null;
		},
		leave(frame: HTMLIFrameElement) {
			if (pointed !== frame) return;
			pointed = null;
			entered = null;
		},
		over: (frame: HTMLIFrameElement | null | undefined) => !!frame && pointed === frame,
		quietBefore: (heard: number) =>
			ownInput === null ||
			heard - ownInput >= OWN_INPUT_SPAN ||
			(entered !== null && ownInput < entered && entered <= heard)
	};
}

/** A conversation of the rail, as the page lists it. */
export interface RailConversation {
	id: string;
	name: string;
}

/**
 * The rows the page may hear about, closed ones included: the caller gives the shown profile's. This
 * goes to the duck-os, so nothing of a session whose reading stays in the terminal goes along.
 */
export function railConversations(rows: SessionView[]): RailConversation[] {
	return rows.flatMap((s) =>
		s.claude_session_id && s.reading === 'duckos' ? [{ id: s.claude_session_id, name: s.name }] : []
	);
}

/**
 * Why an answer is not in a session's input: no open session of the shown profile holds that
 * conversation (`closed`), or the text is not one to place there (`refused`).
 */
export type AnswerRefusal = 'closed' | 'refused';
export type AnswerResult = { placed: true } | { placed: false; why: AnswerRefusal };

/** Every control character but the new line: an escape would end a bracketed paste, and what came after it would be keys. */
const CONTROL = /[\u0000-\u0009\u000b-\u001f\u007f-\u009f]/g;

/**
 * Where his answer to a decision goes (spec 2026-11-05): the open session of the shown profile that
 * holds the conversation, and the text without its control characters, as it is pasted there. A
 * text that would start a slash command or a shell command (`/` or `!` first) is refused, looked at
 * once stripped, and so is one with nothing left to place: the page's always starts with "Sobre a
 * decisão:", so only a wrong or hostile page gets here.
 */
export function placeAnswer(
	sessions: SessionView[],
	profile: string,
	id: string,
	text: string
): { key: string; text: string } | { why: AnswerRefusal } {
	const held = id ? railRows(sessions, profile).find((s) => s.open && s.claude_session_id === id) : undefined;
	if (!held) return { why: 'closed' };
	const clean = text.replace(CONTROL, '');
	const first = clean.trimStart()[0];
	if (first === undefined || first === '/' || first === '!') return { why: 'refused' };
	return { key: held.key, text: clean };
}

/**
 * An answer as it is pasted: as it came, or after a blank line when an earlier answer still waits in
 * that input. Each one is pasted where the last one ended, so several decisions answered before he
 * sends read as one run of text (his request of 10/11).
 */
export const answerPaste = (text: string, waiting: boolean) => (waiting ? `\n\n${text}` : text);

/**
 * What a card hears of its command taken to a row's shell (slice D): at the prompt, never run
 * (`placed`); no row of the profile on show holds its conversation (`closed`); the shell is not at
 * its prompt, or not there yet, so a later click may find it free (`busy`); or anything else
 * (`refused`).
 */
export type TakeResult = 'placed' | 'closed' | 'busy' | 'refused';

/**
 * The window's take of a card's command: what came of it, and what the window does once the page
 * was told (`hearFrame` tells it first: choosing the row takes the page off the screen). That is
 * the landing for a line placed, and the keys given back to the page otherwise.
 */
export interface CardTake {
	result: TakeResult;
	after?: () => void;
}

/**
 * The row a card's command goes to: the one of the profile on show that holds the card's
 * conversation, as for an answer, but open or closed, since a closed session's row keeps its shell.
 */
export function takeRow(sessions: SessionView[], profile: string, id: string): SessionView | null {
	if (!id) return null;
	return railRows(sessions, profile).find((s) => s.claude_session_id === id) ?? null;
}

/** What the column's take answered (null once placed, or its phrase), as a card hears it. */
export function takeResult(answer: string | null): TakeResult {
	if (answer === null) return 'placed';
	return answer === TERMINAL_BUSY || answer === TERMINAL_STARTING ? 'busy' : 'refused';
}

/**
 * Whether what a terminal sends for his keyboard empties the session's input of the answers placed
 * in it: Enter and "send now" send them, Ctrl+C clears the box. A paste does not, though xterm
 * sends its new lines as Enters, nor does the new line of Shift+Enter, which starts with an escape.
 */
export const emptiesInput = (data: string) => data === '\r' || data === SEND_NOW || data === '\x03';

/** A message to the window: only the frame of the column is heard, and only from the duck-os. */
export function hearFrame(
	e: Pick<MessageEvent, 'origin' | 'source' | 'data'>,
	frame: Window | null | undefined,
	on: FrameHandlers
) {
	if (e.origin !== DUCKOS || !frame || e.source !== frame) return;
	const message = frameMessage(e.data);
	switch (message?.kind) {
		case 'open':
			on.link({ kind: 'url', url: message.url });
			break;
		case 'path':
		case 'reveal':
			on.link(message);
			break;
		case 'open-target':
			// The same link as the terminal's button: the shell decides what opens and what is only shown.
			on.link({ kind: 'open', target: message.target });
			break;
		case 'opens-as': {
			// Asked before the click, so the card's button says what it will do; nothing opens here.
			const target = cardTarget(message.command);
			const as = target === null ? null : opensAs(target);
			frame.postMessage({ kind: 'opens-as-result', command: message.command, target, as }, e.origin);
			break;
		}
		case 'takes': {
			// Asked before the click, so the card draws the button or not; nothing is placed here. The
			// message names no conversation, so only the chosen row's shell can say no.
			const text = on.takes() ? takeText(message.command) : null;
			frame.postMessage({ kind: 'takes-result', command: message.command, text }, e.origin);
			break;
		}
		case 'take': {
			const { id, command } = message;
			const told = (result: TakeResult) => frame.postMessage({ kind: 'take-result', id, command, result }, e.origin);
			// Only for his click in the page: one that sent it by itself would take the keys, and his
			// next Enter, meant for Claude Code, would run the line. Without it, refused at once and
			// nothing changes, so the card says so instead of waiting; the answer tells the page nothing.
			if (!hisClick(on.click())) {
				told('refused');
				break;
			}
			void on.take(id, command).then(({ result, after }) => {
				// The page first: choosing the row unmounts it, and an answer after that would be lost.
				told(result);
				after?.();
			});
			break;
		}
		case 'document':
			on.shown(message.path, message.title);
			break;
		case 'session':
			frame.postMessage({ kind: 'session-result', id: message.id, shown: on.session(message.id) }, e.origin);
			break;
		case 'sessions':
			frame.postMessage({ kind: 'sessions-result', sessions: on.sessions() }, e.origin);
			break;
		case 'answer':
			frame.postMessage({ kind: 'answer-result', id: message.id, ...on.answer(message.id, message.text) }, e.origin);
			break;
		case 'turns':
			on.turns(message.turns, message.height);
			break;
		case 'view':
			on.view({ top: message.top, height: message.height, covered: message.covered });
			break;
		case 'gesture':
			on.gesture(message.phase, message.scale);
			break;
		case 'pinch-wheel':
			on.pinchWheel(message.deltaY);
			break;
	}
}

/** A word to the reading page, which only the duck-os may read. */
export function tellPage(frame: Window | null | undefined, message: PageMessage) {
	frame?.postMessage(message, DUCKOS);
}
