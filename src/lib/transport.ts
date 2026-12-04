import { invoke } from '@tauri-apps/api/core';

import type { Renderer } from './gpu';
import type { PageStats } from './pageStats';
import type { Panorama, PanoramaOutcome, PanoramaRail } from './panorama';
import type { Link } from './links';
import type { Note, NoteOutcome } from './note';
import type { DaemonEvent } from './types';

/** The reply to a request: the background process's error phrase, or the key it acted on. */
export type Reply = { error: string | null; key: string | null; mail_left?: number; mail_lost?: string[]; older_left?: number; older_offer?: string };

/** Where a link went: the file the reading column takes, or why nothing opened; neither once `open` took it. */
export type LinkOutcome = { read: string | null; error: string | null };

/** A picture the shell read for the column: its bytes, or why it read none. */
export type PictureOutcome = { bytes: ArrayBuffer | Uint8Array | null; error: string | null };

/** How the page talks to the background process; the shell passes it on and decides nothing. */
export interface Transport {
	/** A request that waits for its reply. A failure of the shell comes back as `error`. */
	request(body: object): Promise<Reply>;
	/** A request with no reply (`input`, `resize`), in the order sent. */
	send(body: object): Promise<void>;
	subscribe(on: (e: DaemonEvent) => void): void;
	/** How much output (base64 characters) the terminals wrote: the shell holds back a flood by it. */
	written(chars: number): void;
	duckosUp(): Promise<boolean>;
	/**
	 * A link clicked in a terminal or in the reading column, with the session's folder and the ones
	 * it has beyond it (a picture is the column's only inside them).
	 */
	openLink(link: Link, cwd: string, folders?: string[]): Promise<LinkOutcome>;
	/**
	 * The bytes of a picture for a tab of the column, or the phrase of the shell's refusal; never
	 * rejects. A shell of before the pictures has none.
	 */
	picture?(path: string, cwd: string, folders: string[]): Promise<PictureOutcome>;
	/**
	 * A note for a tab of the column, as typed blocks, or the phrase of the shell's refusal; never
	 * rejects. A shell of before the native notes has none, and the duck-os page shows the note.
	 */
	document?(path: string, cwd: string, folders: string[]): Promise<NoteOutcome>;
	/**
	 * The Panorama lens of a profile: the day the shell built from the duck-os, or the sentence for
	 * why there is none; never rejects. A shell of before the native lens has none.
	 */
	/** `argos`: a row of a profile on the Argos, whose asks are then the argosd's list of it. */
	panorama?(profile: string | null, rail?: PanoramaRail, argos?: string | null): Promise<PanoramaOutcome>;
	/** What each session said last, by its Claude Code id; a failure is no lines. */
	sessionLines(ids: string[]): Promise<Record<string, string>>;
	/** How the terminals draw, read once when the page opens; a shell of before has none. */
	renderer?(): Promise<Renderer>;
	/** One bounce of the Dock (`attention`), for his ok that came with the window behind; never rejects. */
	attention?(): Promise<void>;
	/** The page's counts of itself, for the memory measurement (`page_stats`); a shell without it has none. */
	pageStats?(stats: PageStats): Promise<void>;
}

export function tauriTransport(): Transport {
	// One send at a time: the shell runs each command on its own, and keys must not overtake.
	let previous: Promise<unknown> = Promise.resolve();
	return {
		async request(body) {
			try {
				const reply = await invoke<Reply>('request', {
					body
				});
				return { error: reply.error ?? null, key: reply.key ?? null, mail_left: reply.mail_left, mail_lost: reply.mail_lost, older_left: reply.older_left, older_offer: reply.older_offer };
			} catch (e) {
				return { error: String(e), key: null };
			}
		},
		send(body) {
			const next = previous.then(() => invoke<void>('send', { body }));
			previous = next.catch(() => undefined);
			return next;
		},
		subscribe(on) {
			void pullEvents(invoke, on);
		},
		written(chars) {
			// Not behind the keys: a count lost with the link is reset when the page subscribes again.
			invoke('written', { chars }).catch(() => undefined);
		},
		async duckosUp() {
			try {
				return await invoke<boolean>('duckos_up');
			} catch {
				return false;
			}
		},
		async openLink(link, cwd, folders = []) {
			try {
				return { read: (await invoke<string | null>('open_link', { link, cwd, folders })) ?? null, error: null };
			} catch (e) {
				return { read: null, error: String(e) };
			}
		},
		async picture(path, cwd, folders) {
			try {
				// The shell answers with the bytes themselves, not with text that holds them.
				return { bytes: await invoke<ArrayBuffer>('picture', { path, cwd, folders }), error: null };
			} catch (e) {
				return { bytes: null, error: String(e) };
			}
		},
		async document(path, cwd, folders) {
			try {
				return { note: await invoke<Note>('document', { path, cwd, folders }), error: null };
			} catch (e) {
				return { note: null, error: String(e) };
			}
		},
		async panorama(profile, rail = { rows: [], lines_known: false, lines_refused: null }, argos = null) {
			try {
				const got = await invoke<Panorama | { down: string }>('panorama', { profile, rail, argos });
				return 'down' in got ? { panorama: null, down: got.down } : { panorama: got, down: null };
			} catch (e) {
				return { panorama: null, down: String(e) };
			}
		},
		async sessionLines(ids) {
			try {
				return await invoke<Record<string, string>>('session_lines', { ids });
			} catch {
				return {};
			}
		},
		async pageStats(stats) {
			await invoke('page_stats', { stats });
		},
		async attention() {
			try {
				await invoke('attention');
			} catch {
				// A shell of before the bounce: the dialog is still there when he comes.
			}
		},
		async renderer() {
			try {
				return (await invoke<string>('renderer')) === 'dom' ? 'dom' : 'webgl';
			} catch {
				return 'webgl';
			}
		}
	};
}

/** How the page calls the shell: `invoke`, or a stand-in in the tests. */
export type Call = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

/** How long the page waits before it asks the shell again after a failure. */
const RETRY_MS = 500;

/**
 * The events of the background process, taken as the answer of the shell's `events`, which WebKit
 * gets as data. A Tauri channel handed each one to the page as JavaScript to run, and WebKit kept
 * every script's source: the window grew 0.7 to 1.2 GB an hour (18/11). `subscribe` gives the
 * page its number; `events` answers what waits, or the next ones (none, past its wait), or `null`
 * once the page stopped taking: then it subscribes again, and the `connected` the shell tells a
 * new page attaches the terminals again, as after a reconnection. Never ends.
 */
export async function pullEvents(
	call: Call,
	on: (e: DaemonEvent) => void,
	pause: (ms: number) => Promise<void> = (ms) => new Promise((r) => setTimeout(r, ms))
): Promise<void> {
	for (;;) {
		let page: number;
		try {
			page = await call<number>('subscribe');
		} catch {
			await pause(RETRY_MS);
			continue;
		}
		for (;;) {
			let batch: DaemonEvent[] | null;
			try {
				batch = await call<DaemonEvent[] | null>('events', { page });
			} catch {
				await pause(RETRY_MS);
				continue;
			}
			if (batch === null) break;
			for (const e of batch) on(e);
		}
	}
}

/** Terminal bytes from the base64 of the protocol. */
export function decodeBase64(data: string): Uint8Array {
	const binary = atob(data);
	const bytes = new Uint8Array(binary.length);
	for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
	return bytes;
}

/** What a terminal typed (UTF-8), in the base64 of the protocol. */
export function encodeBase64(text: string): string {
	let binary = '';
	for (const byte of new TextEncoder().encode(text)) binary += String.fromCharCode(byte);
	return btoa(binary);
}
