import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import {
	DEFAULT_LAYOUT,
	GLASSES,
	LAYOUT_KEY,
	READING_MIN,
	SPINE_WIDTH,
	TERMINAL_MIN,
	WINDOW_MARGIN,
	clampTerminal,
	loadLayout,
	railShown,
	saveLayout,
	settled,
	shareOf,
	type LayoutStore
} from '../src/lib/layout';

function memory(seed: Record<string, string> = {}): LayoutStore {
	const kept = new Map(Object.entries(seed));
	return {
		getItem: (k) => kept.get(k) ?? null,
		setItem: (k, v) => void kept.set(k, v)
	};
}

const blocked: LayoutStore = {
	getItem() {
		throw new Error('blocked');
	},
	setItem() {
		throw new Error('blocked');
	}
};

describe('the divider', () => {
	const WINDOW = 1600;
	const RAIL = 250;

	test('a drag stays between the floor of the terminal and the floor of the reading', () => {
		expect(clampTerminal(700, RAIL, WINDOW)).toBe(700);
		expect(clampTerminal(100, RAIL, WINDOW)).toBe(TERMINAL_MIN);
		expect(clampTerminal(5000, RAIL, WINDOW)).toBe(WINDOW - RAIL - SPINE_WIDTH - READING_MIN - WINDOW_MARGIN);
	});

	test('the spine and the margin leave the reading its floor', () => {
		expect(clampTerminal(9999, 292, 1680)).toBe(1680 - 292 - 52 - 360 - 10);
	});

	test('with the rail hidden the terminal has its width to go', () => {
		expect(clampTerminal(5000, 0, WINDOW)).toBe(WINDOW - SPINE_WIDTH - READING_MIN - WINDOW_MARGIN);
	});

	test('in a window too narrow for both, the terminal keeps its floor', () => {
		expect(clampTerminal(600, RAIL, 800)).toBe(TERMINAL_MIN);
	});

	test('the width is kept as a share of the window, so the arrangement follows the window', () => {
		expect(shareOf(800, 1600)).toBe(0.5);
	});
});

describe('the arrangement the window remembers', () => {
	test('nothing kept is the default', () => {
		expect(loadLayout(memory())).toEqual(DEFAULT_LAYOUT);
		expect(DEFAULT_LAYOUT).toEqual({ railHidden: false, terminalShare: null, glass: 'blur' });
	});

	test('what was kept comes back', () => {
		const store = memory();
		saveLayout({ railHidden: true, terminalShare: 0.55, glass: 'clear' }, store);
		expect(loadLayout(store)).toEqual({ railHidden: true, terminalShare: 0.55, glass: 'clear' });
	});

	test('anything else kept under the key is the default', () => {
		for (const stored of ['', 'not json', 'null', '7', '{"railHidden":"yes"}', '{"terminalShare":2}', '{"terminalShare":"x"}']) {
			expect(loadLayout(memory({ [LAYOUT_KEY]: stored })), stored).toEqual(DEFAULT_LAYOUT);
		}
	});

	test('a storage that refuses costs only the memory', () => {
		expect(loadLayout(blocked)).toEqual(DEFAULT_LAYOUT);
		expect(() => saveLayout(DEFAULT_LAYOUT, blocked)).not.toThrow();
	});
});

describe("the rail's glass", () => {
	test('three choices, and the default is the glass of today', () => {
		expect(GLASSES).toEqual(['blur', 'clear', 'none']);
		expect(loadLayout(memory()).glass).toBe('blur');
	});

	test('a layout kept before the glass keeps the divider, with the glass of today', () => {
		const stored = JSON.stringify({ railHidden: true, terminalShare: 0.4 });
		expect(loadLayout(memory({ [LAYOUT_KEY]: stored }))).toEqual({ railHidden: true, terminalShare: 0.4, glass: 'blur' });
	});

	test('a glass word it does not know reads as the glass of today, and the rest stays', () => {
		for (const glass of ['frosted', '', 3, null, true]) {
			const stored = JSON.stringify({ railHidden: false, terminalShare: 0.6, glass });
			expect(loadLayout(memory({ [LAYOUT_KEY]: stored })), String(glass)).toEqual({ railHidden: false, terminalShare: 0.6, glass: 'blur' });
		}
	});

	test('a broken arrangement does not cost the glass', () => {
		const stored = JSON.stringify({ railHidden: 'yes', terminalShare: 0.6, glass: 'none' });
		expect(loadLayout(memory({ [LAYOUT_KEY]: stored }))).toEqual({ ...DEFAULT_LAYOUT, glass: 'none' });
	});

	test('each choice is kept and comes back', () => {
		for (const glass of GLASSES) {
			const store = memory();
			saveLayout({ ...DEFAULT_LAYOUT, glass }, store);
			expect(loadLayout(store).glass).toBe(glass);
		}
	});
});

describe('hiding the rail', () => {
	test('it stays as he left it', () => {
		expect(railShown(false, false)).toBe(true);
		expect(railShown(true, false)).toBe(false);
	});

	// A fallen central and a lost link are said only there (spec §8.10: never closed unsaid).
	test('a line only the rail can say brings it back', () => {
		expect(railShown(true, true)).toBe(true);
	});
});

describe('a resize that goes on for a while', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	test('a drag of many steps resizes the session once, when it stops', () => {
		const fit = vi.fn();
		const step = settled(fit, 120);
		for (let i = 0; i < 30; i++) {
			step.call();
			vi.advanceTimersByTime(16);
		}
		expect(fit).not.toHaveBeenCalled();
		vi.advanceTimersByTime(120);
		expect(fit).toHaveBeenCalledTimes(1);
	});

	test('what goes away before it settles does nothing', () => {
		const fit = vi.fn();
		const step = settled(fit, 120);
		step.call();
		step.cancel();
		vi.advanceTimersByTime(500);
		expect(fit).not.toHaveBeenCalled();
	});
});
