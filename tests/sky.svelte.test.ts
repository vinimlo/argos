// The sky's clouds in a DOM (jsdom), with a stand-in worker and 2D context: they slide only while
// the window shows, go on from where they stopped when it shows again, stand at the start with
// reduced motion asked, and draw nothing before the worker's layer comes.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { mount, unmount } from 'svelte';

import Sky from '../src/lib/components/Sky.svelte';

/** Every draw on the clouds' canvas: how far the slide had gone (the draw's -x). */
let slid: number[] = [];
let answers = true;
let hidden = false;
let reduced = false;
const motion = new Set<() => void>();

class StandInWorker {
	onmessage: ((e: { data: unknown }) => void) | null = null;
	onerror: (() => void) | null = null;
	postMessage(req: { width: number; height: number }) {
		if (!answers) return;
		const size = req.width * req.height * 4;
		setTimeout(() => this.onmessage?.({ data: { width: req.width, height: req.height, base: new Uint8ClampedArray(size), clouds: new Uint8ClampedArray(size) } }), 0);
	}
	terminate() {}
}

class StandInImageData {
	constructor(
		public data: Uint8ClampedArray,
		public width: number,
		public height: number
	) {}
}

const clouds = () => document.querySelectorAll<HTMLCanvasElement>('.sky canvas')[2];

let target: HTMLElement;
let sky: ReturnType<typeof mount> | null = null;

beforeEach(() => {
	slid = [];
	answers = true;
	hidden = false;
	reduced = false;
	motion.clear();
	vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'performance', 'Date'] });
	vi.stubGlobal('Worker', StandInWorker);
	vi.stubGlobal('ImageData', StandInImageData);
	vi.stubGlobal('matchMedia', () => ({
		get matches() {
			return reduced;
		},
		addEventListener: (_: string, f: () => void) => motion.add(f),
		removeEventListener: (_: string, f: () => void) => motion.delete(f)
	}));
	Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
	vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement) {
		const canvas = this;
		return {
			fillStyle: '',
			globalAlpha: 1,
			fillRect() {},
			clearRect() {},
			putImageData() {},
			drawImage(_: unknown, x: number) {
				if (canvas === clouds()) slid.push(-x);
			}
		} as unknown as CanvasRenderingContext2D;
	} as never);
	target = document.createElement('div');
	document.body.append(target);
});

afterEach(() => {
	if (sky) unmount(sky);
	sky = null;
	target.remove();
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

const show = (on: boolean) => {
	hidden = !on;
	document.dispatchEvent(new Event('visibilitychange'));
};

test('the clouds stand still while the window is hidden', async () => {
	sky = mount(Sky, { target });
	await vi.advanceTimersByTimeAsync(2000);
	expect(slid.length).toBeGreaterThan(4);
	show(false);
	const at = slid.length;
	await vi.advanceTimersByTimeAsync(10_000);
	expect(slid.length).toBe(at);
});

test('back from a hidden window the clouds go on from where they stopped', async () => {
	sky = mount(Sky, { target });
	await vi.advanceTimersByTimeAsync(4000);
	show(false);
	const stopped = slid[slid.length - 1];
	expect(stopped).toBeGreaterThan(0);
	await vi.advanceTimersByTimeAsync(10 * 60_000);
	show(true);
	// Drawn at once, where they were, not a step later somewhere else.
	const back = slid[slid.length - 1];
	expect(Math.abs(back - stopped)).toBeLessThan(0.01);
});

test('with reduced motion asked the clouds go back to the start at once and stay', async () => {
	sky = mount(Sky, { target });
	await vi.advanceTimersByTimeAsync(4000);
	expect(slid[slid.length - 1]).toBeGreaterThan(0);
	reduced = true;
	for (const f of motion) f();
	expect(slid[slid.length - 1]).toBe(0);
	const at = slid.length;
	await vi.advanceTimersByTimeAsync(5000);
	expect(slid.slice(at).every((x) => x === 0)).toBe(true);
});

test('before the worker paints a layer the clouds draw nothing', async () => {
	answers = false;
	sky = mount(Sky, { target });
	await vi.advanceTimersByTimeAsync(5000);
	expect(slid).toEqual([]);
	expect(clouds().width).toBe(300);
});
