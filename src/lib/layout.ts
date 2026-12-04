// The window's arrangement: the rail hidden or not and where the divider stands, remembered per
// Mac. A convenience, never state of a session: whatever goes wrong with it costs only the memory.

/**
 * The rail's glass: `blur` is the frosted glass over the sky (the default), `clear` the same veil with
 * nothing blurred behind it, and `none` an opaque fill. The blur is what costs the window memory.
 */
export const GLASSES = ['blur', 'clear', 'none'] as const;
export type Glass = (typeof GLASSES)[number];

export interface Layout {
	railHidden: boolean;
	/** The terminal's width as a share of the window; null is the default of the page's grid. */
	terminalShare: number | null;
	glass: Glass;
}

export const DEFAULT_LAYOUT: Layout = { railHidden: false, terminalShare: null, glass: 'blur' };

const isGlass = (v: unknown): v is Glass => (GLASSES as readonly unknown[]).includes(v);
export const LAYOUT_KEY = 'argos.layout';

/** The floors of the two columns; the grid in `+page.svelte` holds the same two at any window size. */
export const TERMINAL_MIN = 480;
export const READING_MIN = 360;
/** The spine between them, and the window's margin; `+page.svelte` draws the same two. */
export const SPINE_WIDTH = 52;
export const WINDOW_MARGIN = 10;
/** How far an arrow key moves the divider. */
export const NUDGE_PX = 24;
/** How long a resize has to stop before the sessions hear of it. */
export const SETTLE_MS = 120;

export type LayoutStore = Pick<Storage, 'getItem' | 'setItem'>;

/** The terminal's width for a place of the divider: `left` is where the terminal starts. */
export function clampTerminal(width: number, left: number, windowWidth: number): number {
	const ceiling = windowWidth - left - SPINE_WIDTH - READING_MIN - WINDOW_MARGIN;
	return Math.max(TERMINAL_MIN, Math.min(width, ceiling));
}

export const shareOf = (width: number, windowWidth: number) => width / windowWidth;

export function loadLayout(store: LayoutStore): Layout {
	try {
		const kept = JSON.parse(store.getItem(LAYOUT_KEY) ?? 'null');
		if (typeof kept !== 'object' || kept === null) return DEFAULT_LAYOUT;
		// The glass is read on its own: a layout kept before it, or a word this window does not know,
		// is the glass of today and never costs the divider; a broken divider never costs the glass.
		const glass = isGlass(kept.glass) ? kept.glass : DEFAULT_LAYOUT.glass;
		const { railHidden, terminalShare } = kept;
		if (typeof railHidden !== 'boolean') return { ...DEFAULT_LAYOUT, glass };
		if (terminalShare === null) return { railHidden, terminalShare, glass };
		const share = typeof terminalShare === 'number' && terminalShare > 0 && terminalShare < 1;
		return share ? { railHidden, terminalShare, glass } : { ...DEFAULT_LAYOUT, glass };
	} catch {
		return DEFAULT_LAYOUT;
	}
}

export function saveLayout(layout: Layout, store: LayoutStore): void {
	try {
		store.setItem(LAYOUT_KEY, JSON.stringify(layout));
	} catch {
		// A storage that refuses: the arrangement lasts until the window closes.
	}
}

/** The rail comes back by itself while it has a line nothing else says (spec §8.10). */
export const railShown = (hidden: boolean, railHasNews: boolean) => !hidden || railHasNews;

/** `fn` once, when the calls have stopped for `ms`: each step of a drag would resize the PTY. */
export function settled(fn: () => void, ms: number) {
	let timer: ReturnType<typeof setTimeout> | undefined;
	return {
		call() {
			clearTimeout(timer);
			timer = setTimeout(fn, ms);
		},
		cancel() {
			clearTimeout(timer);
		}
	};
}
