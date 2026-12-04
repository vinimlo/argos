// The tabs of the reading column (his call of 06/11): each document opened in the column is a tab
// of the chosen session, in a row of its own under the lens switch, as a browser keeps them. A
// session keeps its tabs while the window lives, and comes back to the one it showed; the lenses
// stay one click away, and a lens never closes a tab. Only rules here: the row is drawn by
// ColumnTabs.svelte, and the store keeps one `SessionTabs` per session.

import { isNote } from './note';

/**
 * The lenses of the switch: what the column shows when no tab does. The Volta, like the Panorama,
 * carries no session and is never kept as one's.
 */
export type Lens = 'panorama' | 'volta' | 'today' | 'reading' | 'queue' | 'terminal';

/** What the column shows: a lens, or the tab of the chosen session on screen. */
export type View = Lens | 'document';

/** A file open in a tab of the reading column. */
export interface ColumnDocument {
	/** Unique in its session's row, for as long as the row lives. */
	id: number;
	/** The address the frame was given for it. */
	path: string;
	/** What the page says it is; null until it does. */
	title: string | null;
	/** Where a link inside it took the frame; `path` follows when the frame loads it again. */
	moved: string | null;
	/** Set when the frame needs another address for the same `path`: the path alone would not move it. */
	visit?: number;
	/** Set when the shell said this note is out of the session's reach: the duck-os page shows it. */
	native?: false;
}

/** A session's tabs: the open documents in the row's order, and the one it shows. */
export interface SessionTabs {
	list: ColumnDocument[];
	/** The tab the session shows in the column, by id; null while it shows its Pendências. */
	shown: number | null;
	/**
	 * Set while the session's last word in the column is the Terminal: it comes back to it, though it
	 * has no tab. The Panorama is never kept; a tab shown later takes the Terminal's place.
	 */
	back?: 'terminal';
}

/**
 * The column for the chosen session: what is on screen, the lens it goes back to when its last tab
 * closes (the one on screen, or the one a tab took the column from), and the session's tabs.
 */
export interface ColumnState {
	view: View;
	lens: Lens;
	tabs: SessionTabs;
}

export const NO_TABS: SessionTabs = { list: [], shown: null };

/** The tab on screen, if one is. */
export function onScreen(c: ColumnState): ColumnDocument | null {
	if (c.view !== 'document') return null;
	return c.tabs.list.find((t) => t.id === c.tabs.shown) ?? null;
}

/** The page a tab shows now: where its frame was left, or the address it was given. */
const at = (t: ColumnDocument) => t.moved ?? t.path;

/**
 * An address no other tab of the row has for `path`: none when no other one is there, else past
 * the last visit. Two tabs at one address would share the frame's, and going from one to the other
 * would never load it.
 */
function visitFor(list: ColumnDocument[], id: number, path: string): number | undefined {
	const taken = list.filter((t) => t.id !== id && t.path === path).map((t) => t.visit ?? 0);
	return taken.length ? Math.max(...taken) + 1 : undefined;
}

/** A tab about to be shown again, at the page its frame was left on and with an address of its own. */
function settled(list: ColumnDocument[], t: ColumnDocument): ColumnDocument {
	if (t.moved === null) return t;
	const { visit: _old, ...rest } = t;
	const visit = visitFor(list, t.id, t.moved);
	return { ...rest, path: t.moved, moved: null, ...(visit === undefined ? {} : { visit }) };
}

/** The row with tab `id` on screen, at the page its frame was left on. */
function bring(c: ColumnState, id: number): ColumnState {
	const list = c.tabs.list.map((t) => (t.id === id ? settled(c.tabs.list, t) : t));
	return { ...c, view: 'document', tabs: { list, shown: id } };
}

/** A click on a tab: it comes on screen. The one already there stays as it is, so its frame does not load again. */
export function showTab(c: ColumnState, id: number): ColumnState {
	if (!c.tabs.list.some((t) => t.id === id)) return c;
	if (onScreen(c)?.id === id) return c;
	return bring(c, id);
}

/** A document for the column: the tab already showing it comes on screen, or a new one at the end of the row. */
export function openTab(c: ColumnState, path: string): ColumnState {
	const held = c.tabs.list.find((t) => at(t) === path);
	if (held) return showTab(c, held.id);
	const id = Math.max(0, ...c.tabs.list.map((t) => t.id)) + 1;
	const visit = visitFor(c.tabs.list, id, path);
	const tab: ColumnDocument = { id, path, title: null, moved: null, ...(visit === undefined ? {} : { visit }) };
	return { ...c, view: 'document', tabs: { list: [...c.tabs.list, tab], shown: id } };
}

/**
 * The × of a tab. The one on screen gives the column to its right neighbour, else to its left one,
 * else to the lens he was on before. One under a lens leaves the lens, and the session then shows
 * its Pendências.
 */
export function closeTab(c: ColumnState, id: number): ColumnState {
	const index = c.tabs.list.findIndex((t) => t.id === id);
	if (index < 0) return c;
	const list = c.tabs.list.filter((t) => t.id !== id);
	if (c.tabs.shown !== id) return { ...c, tabs: { ...c.tabs, list } };
	// `back` lives in two places on purpose. Under a lens (Terminal on screen over the tab) it is
	// carried over here. On a document it is never set (showing a tab drops it), so the last tab
	// closing below puts it back from the lens he was on before.
	const back = c.tabs.back ? { back: c.tabs.back } : {};
	const rest = { ...c, tabs: { list, shown: null, ...back } };
	if (c.view !== 'document') return rest;
	const next = list[index] ?? list[index - 1];
	if (next) return bring(rest, next.id);
	return { ...rest, view: c.lens, tabs: c.lens === 'terminal' ? { ...rest.tabs, back: 'terminal' } : rest.tabs };
}

/**
 * A lens of the switch. The Pendências is what the session shows from then on; the Panorama lies
 * over its tab, which comes back with the session.
 */
export function showLens(c: ColumnState, lens: Lens): ColumnState {
	const { back: _back, ...kept } = c.tabs;
	const tabs: SessionTabs =
		lens === 'reading' ? { ...kept, shown: null } : lens === 'terminal' ? { ...kept, back: 'terminal' } : kept;
	return { view: lens, lens, tabs };
}

/** What the page in the frame says it shows, for the tab on screen: its title, and where a link took it. */
export function tabSays(c: ColumnState, path: string, title: string): ColumnState {
	const tab = onScreen(c);
	if (!tab) return c;
	const told = { ...tab, title, moved: path === tab.path ? null : path };
	return { ...c, tabs: { ...c.tabs, list: c.tabs.list.map((t) => (t.id === tab.id ? told : t)) } };
}

/** The tab of `path` is a note the shell will not read: from now on the duck-os page shows it. */
export function tabElsewhere(c: ColumnState, path: string): ColumnState {
	const list = c.tabs.list.map((t) => (t.path === path && isNote(t.path) ? { ...t, native: false as const } : t));
	return { ...c, tabs: { ...c.tabs, list } };
}

/**
 * A session chosen: its column comes back to the tab it showed, or to its Pendências. The
 * Panorama never comes back with it, so the lens to go back to is the Pendências; the Terminal does,
 * and so does the tab shown after it.
 */
export function comeBack(tabs: SessionTabs): ColumnState {
	if (tabs.back === 'terminal') return { view: 'terminal', lens: 'terminal', tabs };
	const c: ColumnState = { view: 'reading', lens: 'reading', tabs };
	return tabs.list.some((t) => t.id === tabs.shown) ? bring(c, tabs.shown as number) : c;
}
