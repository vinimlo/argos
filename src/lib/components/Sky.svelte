<script lang="ts">
	// The sky behind the window. The hour's gradient paints at once, so a sky is there even with no
	// worker; the worker's two layers come over it. The clouds slide inside their own small canvas,
	// redrawn a small step at a time from their layer doubled, and stand still with the window hidden
	// (going on from there when it shows) or at the start with reduced motion asked.
	// Never a layer wider than the window moving by transform: on 02/12 the 200%-wide layer of the
	// clouds, stepping 4 times a second, cost the page 67 MB of graphics, which still clouds did not.
	// Ver todas opens it through `--sky-open`, from 0 to 1.
	import { onMount } from 'svelte';

	import { settled } from '$lib/layout';
	import { cloudShift, fillDouble, paintClouds, skyColours, starField, visibleClock, type Rgb } from '$lib/sky';

	/** How much smaller than the window the sums run; the blur of scaling up is part of the look. */
	const SCALE = 0.35;
	const REFRESH_MS = 5 * 60 * 1000;
	const STEPS_PER_S = 4;
	const RESIZE_SETTLE_MS = 300;

	let base: HTMLCanvasElement;
	let stars: HTMLCanvasElement;
	let clouds: HTMLCanvasElement;
	let gradient = $state('');

	const css = ([r, g, b]: Rgb) => `rgb(${Math.round(r * 255)} ${Math.round(g * 255)} ${Math.round(b * 255)})`;
	const hourNow = () => {
		const now = new Date();
		return now.getHours() + now.getMinutes() / 60;
	};

	function put(canvas: HTMLCanvasElement, width: number, height: number, data: Uint8ClampedArray<ArrayBuffer>) {
		canvas.width = width;
		canvas.height = height;
		canvas.getContext('2d')?.putImageData(new ImageData(data, width, height), 0, 0);
	}

	function drawStars(hour: number, seed: number) {
		stars.width = window.innerWidth;
		stars.height = window.innerHeight;
		const context = stars.getContext('2d');
		if (!context) return;
		context.fillStyle = 'rgb(191 204 242)';
		for (const s of starField(hour, stars.width, stars.height, seed)) {
			context.globalAlpha = s.a;
			context.fillRect(s.x, s.y, 1, 1);
		}
	}

	onMount(() => {
		const seed = Math.floor(Math.random() * 1000);
		let worker: Worker | null = null;
		let last = 0;

		function refresh() {
			last = Date.now();
			const hour = hourNow();
			const [top, middle, low] = skyColours(hour);
			gradient = `linear-gradient(to top, ${css(low)}, ${css(middle)} 42%, ${css(top)})`;
			drawStars(hour, seed);
			worker?.postMessage({
				hour,
				width: Math.ceil(window.innerWidth * SCALE),
				height: Math.ceil(window.innerHeight * SCALE),
				seed
			});
		}

		// The clouds the worker drew, twice side by side, off the page: each step draws `clouds` from
		// them. None until the worker's first layer comes, so a step draws nothing before it.
		const doubled = document.createElement('canvas');
		doubled.width = 0;
		doubled.height = 0;
		let layerWidth = 0;
		const still = window.matchMedia('(prefers-reduced-motion: reduce)');
		const shown = visibleClock();
		function slide() {
			if (!layerWidth) return;
			if (clouds.width !== layerWidth || clouds.height !== doubled.height) {
				clouds.width = layerWidth;
				clouds.height = doubled.height;
			}
			const context = clouds.getContext('2d');
			if (!context) return;
			const x = still.matches ? 0 : cloudShift(shown.elapsed(performance.now()) / 1000, layerWidth, window.innerWidth);
			paintClouds(context, doubled, layerWidth, clouds.height, x);
		}
		let stepper: ReturnType<typeof setInterval> | null = null;
		const move = () => {
			const on = !document.hidden && !still.matches;
			if (on) shown.start(performance.now());
			else shown.stop(performance.now());
			if (on && !stepper) stepper = setInterval(slide, 1000 / STEPS_PER_S);
			if (!on && stepper) {
				clearInterval(stepper);
				stepper = null;
			}
			// At once, not a step later: the clouds where they stopped, or at the start with reduced motion.
			slide();
		};

		const stale = () => {
			move();
			if (!document.hidden && Date.now() - last >= REFRESH_MS) refresh();
		};

		try {
			worker = new Worker(new URL('../sky.worker.ts', import.meta.url), { type: 'module' });
			worker.onmessage = (e) => {
				const { width, height, base: sky, clouds: layer } = e.data;
				put(base, width, height, sky);
				doubled.width = 2 * width;
				doubled.height = height;
				const context = doubled.getContext('2d');
				if (context) {
					fillDouble(context, new ImageData(layer, width, height));
					layerWidth = width;
				}
				slide();
			};
			worker.onerror = () => {
				worker?.terminate();
				worker = null;
			};
		} catch {
			worker = null;
		}

		refresh();
		move();
		still.addEventListener('change', stale);
		const timer = setInterval(stale, REFRESH_MS);
		const resized = settled(refresh, RESIZE_SETTLE_MS);
		const onResize = () => resized.call();
		document.addEventListener('visibilitychange', stale);
		window.addEventListener('focus', stale);
		window.addEventListener('resize', onResize);
		return () => {
			clearInterval(timer);
			if (stepper) clearInterval(stepper);
			still.removeEventListener('change', stale);
			resized.cancel();
			worker?.terminate();
			document.removeEventListener('visibilitychange', stale);
			window.removeEventListener('focus', stale);
			window.removeEventListener('resize', onResize);
		};
	});
</script>

<div class="sky" aria-hidden="true" style:background-image={gradient}>
	<canvas class="layer" bind:this={base}></canvas>
	<canvas class="layer" bind:this={stars}></canvas>
	<canvas class="layer" bind:this={clouds}></canvas>
	<i class="dim"></i>
</div>

<style lang="scss">
	.sky {
		position: fixed;
		inset: 0;
		z-index: 0;
		overflow: hidden;
		background-color: var(--void);
		transform: scale(calc(1 + 0.06 * var(--sky-open, 0)));
	}

	.layer,
	.dim {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
	}

	// The working window sits a little under full light, and Ver todas lifts it.
	.dim {
		background: #000;
		opacity: calc(0.232 * (1 - var(--sky-open, 0)));
	}
</style>
