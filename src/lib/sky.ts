// The sky of the hour behind the window, as the approved mockup draws it. It is computed here, away
// from WebGL: each terminal holds one of the few contexts WebKit gives a page, and a window open all
// day must not spend frame after frame on a background that hardly moves. A worker runs this at low
// resolution every few minutes, and the clouds slide inside their own small canvas.

export type Rgb = [number, number, number];

export interface Star {
	x: number;
	y: number;
	/** How bright, from 0 to 1. */
	a: number;
}

/** Hour, then the sky from its top down to the glow on the horizon. */
const STOPS: [number, string, string, string, string][] = [
	[0, '#070a13', '#0c111f', '#141a2c', '#2b3556'],
	[5, '#0a0f1f', '#171a30', '#352840', '#b86c54'],
	[6.5, '#16203a', '#433f62', '#a9685a', '#eea26e'],
	[9, '#1f3047', '#2c4356', '#465b68', '#93a9ae'],
	[13, '#223548', '#2f4457', '#475c6b', '#a3b5ba'],
	[16.5, '#223047', '#3a455c', '#74656b', '#dba476'],
	[18, '#191f3c', '#463758', '#ae5c4e', '#f09259'],
	[19.5, '#0e1326', '#20203a', '#472d42', '#a2574c'],
	[21, '#090d19', '#0f1428', '#1c1e30', '#383d60'],
	[24, '#070a13', '#0c111f', '#141a2c', '#2b3556']
];

/** How fast the clouds slide, in pixels of the window a second. */
export const DRIFT_PX_PER_S = 4;

/**
 * How far the clouds have slid after `seconds`, in pixels of their canvas `width` pixels wide,
 * drawn across a window `windowWidth` pixels wide: one window width in `windowWidth / 4` seconds,
 * then again from the start. Nothing slides before both widths are known.
 */
export function cloudShift(seconds: number, width: number, windowWidth: number): number {
	if (width <= 0 || windowWidth <= 0) return 0;
	return ((seconds * DRIFT_PX_PER_S * width) / windowWidth) % width;
}

/** A clock of the time the window shows: the slide stands still while it is hidden. */
export function visibleClock() {
	let walked = 0;
	let since: number | null = null;
	return {
		/** The window shows from `now` on (again, if it was hidden). */
		start(now: number) {
			since ??= now;
		},
		/** The window is hidden from `now` on. */
		stop(now: number) {
			if (since === null) return;
			walked += now - since;
			since = null;
		},
		/** The milliseconds the window has shown, up to `now`. */
		elapsed(now: number): number {
			return walked + (since === null ? 0 : now - since);
		}
	};
}

/**
 * The clouds' layer twice, side by side, at whole pixels, into a canvas twice its width: put once
 * for each layer the worker paints, never at each step.
 */
export function fillDouble(context: Pick<CanvasRenderingContext2D, 'putImageData'>, layer: ImageData): void {
	context.putImageData(layer, 0, 0);
	context.putImageData(layer, layer.width, 0);
}

/**
 * A step of the slide: the clouds `x` pixels on, one draw from the doubled layer. Never two copies
 * whose edges meet mid-pixel: in WebKit their two partial covers add up to less than the column
 * (02/12, the review of the slide: alpha 113 of 128 on that column), a seam that walks with them.
 */
export function paintClouds(
	context: Pick<CanvasRenderingContext2D, 'clearRect'> & { drawImage(image: CanvasImageSource, dx: number, dy: number): void },
	doubled: CanvasImageSource,
	width: number,
	height: number,
	x: number
): void {
	context.clearRect(0, 0, width, height);
	context.drawImage(doubled, -x, 0);
}

/** The sky at full light: the sheet of Ver todas. `Sky.svelte` dims it for the working window. */
const FULL_LIGHT = 1.12;
/** The last part of each row that fades into the row's start, so the clouds join when they slide. */
const SEAM = 0.18;
const MAX_STARS = 2500;

const rgb = (hex: string): Rgb => [
	parseInt(hex.slice(1, 3), 16) / 255,
	parseInt(hex.slice(3, 5), 16) / 255,
	parseInt(hex.slice(5, 7), 16) / 255
];
const clamp = (v: number, low: number, high: number) => Math.max(low, Math.min(high, v));
const mix = (a: number, b: number, t: number) => a * (1 - t) + b * t;
const fract = (v: number) => v - Math.floor(v);
const smoothstep = (from: number, to: number, v: number) => {
	const t = clamp((v - from) / (to - from), 0, 1);
	return t * t * (3 - 2 * t);
};

/** The four colours of an hour of the day, from 0 to 24. */
export function skyColours(hour: number): [Rgb, Rgb, Rgb, Rgb] {
	const at = clamp(hour, 0, 24);
	let i = 1;
	while (STOPS[i][0] < at) i++;
	const [from, to] = [STOPS[i - 1], STOPS[i]];
	const t = (at - from[0]) / (to[0] - from[0]);
	const blend = (k: 1 | 2 | 3 | 4): Rgb => {
		const [a, b] = [rgb(from[k]), rgb(to[k])];
		return [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];
	};
	return [blend(1), blend(2), blend(3), blend(4)];
}

const hash = (x: number, y: number) => fract(Math.sin(x * 127.1 + y * 311.7) * 43758.5453);

function noise(x: number, y: number): number {
	const [ix, iy] = [Math.floor(x), Math.floor(y)];
	const [ux, uy] = [x - ix, y - iy];
	const [sx, sy] = [ux * ux * (3 - 2 * ux), uy * uy * (3 - 2 * uy)];
	return mix(
		mix(hash(ix, iy), hash(ix + 1, iy), sx),
		mix(hash(ix, iy + 1), hash(ix + 1, iy + 1), sx),
		sy
	);
}

function fbm(x: number, y: number): number {
	let [px, py, value, weight] = [x, y, 0, 0.5];
	for (let i = 0; i < 5; i++) {
		value += weight * noise(px, py);
		[px, py] = [1.6 * px - 1.2 * py, 1.2 * px + 1.6 * py];
		weight *= 0.5;
	}
	return value;
}

/**
 * The sky of an hour in two RGBA layers, row by row from the top: `base`, opaque, and `clouds`, to
 * go over it. The same hour and seed always give the same sky.
 */
export function renderSky(
	hour: number,
	width: number,
	height: number,
	seed: number
): { base: Uint8ClampedArray<ArrayBuffer>; clouds: Uint8ClampedArray<ArrayBuffer> } {
	const [top, middle, low, glow] = skyColours(hour);
	const base = new Uint8ClampedArray(width * height * 4);
	const clouds = new Uint8ClampedArray(width * height * 4);
	const stretch = (width / height) * 1.5;
	const shift = seed * 13.7;
	const seam = Math.max(1, Math.ceil(width * SEAM));

	// How much cloud and how much shade at a column of the sky; a column past the seam is the sky's start.
	const field = (column: number, y: number): [number, number] => {
		const px = (column / width) * stretch + shift;
		const py = y * 3.4;
		const warp = fbm(px * 0.8, py * 0.8);
		const form = fbm(px + 1.6 * warp, py + 1.6 * warp);
		const cloud = smoothstep(0.42, 0.8, form) * smoothstep(0.02, 0.3, y) * (1 - smoothstep(0.62, 1, y));
		return [cloud, smoothstep(0.5, 0.75, fbm(px * 1.7 + 7, py * 1.7 + 7))];
	};

	for (let row = 0; row < height; row++) {
		const y = 1 - (row + 0.5) / height;
		const sky = [0, 1, 2].map((k) => {
			const lower = mix(low[k], middle[k], smoothstep(0, 0.42, y));
			return mix(lower, top[k], smoothstep(0.34, 1, y));
		});
		for (let column = 0; column < width; column++) {
			let [cloud, shade] = field(column, y);
			if (column >= width - seam) {
				const t = (column - (width - seam) + 1) / seam;
				const [startCloud, startShade] = field(column - width, y);
				cloud = mix(cloud, startCloud, t);
				shade = mix(shade, startShade, t);
			}
			const u = (column + 0.5) / width - 0.5;
			const edge = 1 - 0.32 * Math.pow(Math.hypot(u, y - 0.5) * 1.25, 2.2);
			const cover = cloud * 0.5;
			const keep = 1 - 0.28 * shade * 0.45;
			const alpha = 1 - (1 - cover) * keep;
			const at = (row * width + column) * 4;
			for (let k = 0; k < 3; k++) {
				base[at + k] = (sky[k] + glow[k] * Math.exp(-y * 7) * 0.2) * edge * FULL_LIGHT * 255;
				const tone = glow[k] * 0.72 + sky[k] * 0.4;
				clouds[at + k] = alpha ? ((tone * cover * keep) / alpha) * FULL_LIGHT * 255 : 0;
			}
			base[at + 3] = 255;
			clouds[at + 3] = alpha * 255;
		}
	}
	return { base, clouds };
}

/** A small generator of its own, for the same stars from the same seed. */
function random(seed: number) {
	let state = seed >>> 0;
	return () => {
		state = (state + 0x6d2b79f5) >>> 0;
		let t = state;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

/** The stars of an hour, in the window's own pixels: none by day, faint toward the horizon. */
export function starField(hour: number, width: number, height: number, seed: number): Star[] {
	const night = clamp((Math.abs(hour - 13) / 11 - 0.5) * 3, 0, 1);
	if (!night) return [];
	const next = random(seed);
	const count = Math.min(MAX_STARS, Math.round(((width * height) / 2.25) * 0.0028));
	return Array.from({ length: count }, () => {
		const x = next() * width;
		const y = next() * height;
		return { x, y, a: next() * night * smoothstep(0.25, 0.85, 1 - y / height) };
	});
}
