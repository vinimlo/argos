import type { CompanyView } from './companyRail';
import type { PendingItem } from './pending';
// What the background process sends, as the shell hands it over (argos_core::proto, snake_case).

export type Activity = 'starting' | 'working' | 'waiting' | 'background' | 'idle' | 'unknown';

/** `unknown`: no perfis table, so the reading stays in the terminal (spec perfis §11). */
export type Reading = 'duckos' | 'unknown';

/** Where a session outside argos lives. */
export type Host = 'iterm' | 'claude_app' | 'other';

/** A session as the rail shows it. `activity` is null for a closed session. */
export interface SessionView {
	key: string;
	number: number;
	name: string;
	cwd: string;
	central: boolean;
	open: boolean;
	activity: Activity | null;
	reason: string | null;
	claude_session_id: string | null;
	/** How many requests of his are open in it (the Pendências do Argos); absent from a background process older than them. */
	pending?: number;
	closed_at: number | null;
	reading: Reading;
	pid: number | null;
	/** A conversation still open outside argos: it opens here once the outside one is gone. */
	arriving: boolean;
	/** Closed and waiting its wave of Retomar todas; absent from a background process older than the waves. */
	queued?: boolean;
	/** Closed because it slept after 3 h at rest; it wakes on Retomar. Absent from a background process older than the sleep. */
	asleep?: boolean;
	/** Closed with an id no account of Claude Code wrote down: nothing to resume, and Retomar todas does not count it. Absent from a background process older than it. */
	empty?: boolean;
	/** The perfis id of its folder; empty from a background process older than the window. */
	profile: string;
	/** When he last typed in it, in this life of argosd (Unix seconds); absent from an older one. */
	last_input_at?: number | null;
	/** The terminal of the column; absent from a background process older than it. */
	terminal?: TerminalView;
	/** The folders it works in beyond `cwd`; absent from a background process older than them. */
	folders?: string[];
	/**
	 * Its window is attached to a conversation it sent into Claude Code's background, where an
	 * `/exit` only detaches the window; absent from a background process older than it.
	 */
	forked?: boolean;
	/** In the pause that holds: its tree stopped where it was, or closed at rest by it; absent from an argosd before the pause. */
	paused?: 'frozen' | 'closed' | null;
	/** The id of the group its folder is in (`groups`); absent outside every group and from an argosd before them. */
	group?: string | null;
	/** The title Claude Code gave the conversation of a row born with no name, shown in place of the name; absent for a row he named. */
	title?: string | null;
}

/** A group of the rail: a folder with a label, in a profile (`argos_core::groups::Group`). */
export interface Group {
	id: string;
	profile: string;
	label: string;
	folder: string;
	/** The folders its sessions also work in (--add-dir); absent when there is none. */
	folders?: string[];
}

/** The shell of a session's column terminal: whether it is alive, and whether it runs a command. */
export interface TerminalView {
	open: boolean;
	busy: boolean;
}

/** A Claude Code session alive outside argos (iTerm, the Claude app), seen through Janus. */
export interface OutsideView {
	claude_session_id: string;
	cwd: string;
	title: string | null;
	activity: Activity;
	reason: string | null;
	host: Host;
	reading: Reading;
	/** The perfis id of its folder. */
	profile: string;
}

/** A profile, and the folder a session of it is born in. */
export interface ProfileView {
	id: string;
	root: string | null;
	/** Its word on screen (`rotulo` of the perfis policy); none from an older process. */
	label?: string | null;
	/**
	 * A profile perfis prepared and no folder opens in yet (`preparados` in its policy): no session is
	 * of it and argosd opens no central there. Absent from an older process and on every other profile.
	 */
	prepared?: boolean;
	/** The Claude Code account its sessions use, as the table writes it; absent from an older process. */
	account?: string | null;
	/**
	 * Where its account takes his Pendências from (`pendencias` of argos-session in its settings):
	 * absent when the argosd does not know, or is from before the field.
	 */
	pending?: 'argos' | 'duck-os' | null;
}

/**
 * An event of the link to the background process. `disconnected` carries `error` when a
 * background process of another version refused the window. `terminal_screen` and
 * `terminal_output` are a row's column terminal (its shell), never a session's: they go by the
 * row's key, which is its session's too. `redraw` comes from the shell: the page fell behind,
 * output of these sessions (`keys`) and of these rows' shells (`terminals`) was let go, and their
 * terminals attach again.
 */
export type DaemonEvent =
	| { kind: 'sessions'; sessions: SessionView[]; outside: OutsideView[]; profiles?: ProfileView[]; groups?: Group[] }
	| { kind: 'company'; profile: string; company: CompanyView | null; lines: Record<string, unknown>; on?: string[] }
	| { kind: 'show'; key: string }
	| { kind: 'screen'; key: string; data: string }
	| { kind: 'output'; key: string; data: string }
	| { kind: 'terminal_screen'; key: string; data: string }
	| { kind: 'terminal_output'; key: string; data: string }
	| { kind: 'connected' }
	| { kind: 'disconnected'; error?: string }
	/** The packaged window's install line (Mac installer plan, part 3); null takes it away. */
	| { kind: 'install'; text: string | null }
	| { kind: 'redraw'; keys: string[]; terminals: string[] }
	| { kind: 'pending'; key: string; items: PendingItem[]; elsewhere?: PendingItem[]; cleared?: PendingItem[] }
	| { kind: 'asks'; profile: string; volta: unknown }
	/** A profile's block "É com você" (`today`, the window's alone), read by `readToday`. */
	| { kind: 'today'; profile: string; mine: unknown; since?: unknown; left?: unknown; at?: unknown; news?: unknown; fronts?: unknown }
	/** The work queue of the Mac (`queue`, to the window that asked), read by `readQueue`. */
	| { kind: 'queue'; classes: unknown; bare?: unknown }
	/** A profile's board of the fronts joined with the live rail (`board`), read by `readBoard`. */
	| { kind: 'board'; profile: string; board: unknown }
	/** One old page of a row's conversation (`pages`, the window's alone), read by `readPage`. */
	| { kind: 'pages'; key: string; conversation: unknown; entries: unknown; older: unknown }
	| { kind: 'confirm'; ask: number; profile: string; title: string; what: string; verb: string; by: string; reason: string; secs: number; until?: number; action?: string; code?: string }
	| { kind: 'confirm_gone'; ask: number }
	/** The pause of every session (`pause.ts`), after the hello and at each change. */
	| { kind: 'pause'; since: number | null; available: boolean; said?: string | null };
