<script lang="ts">
	// The settings screen's Aparência section: the rail's glass, his choice of three. The pick is handed
	// up at once; the window keeps it in its layout, so it holds from the next draw and after a restart.
	import { GLASSES, type Glass } from '$lib/layout';

	let {
		glass,
		onGlass
	}: {
		glass: Glass;
		onGlass: (glass: Glass) => void;
	} = $props();

	// What each choice costs, as the probe measured on 02/12: the blur is the whole cost (352 MB of
	// graphics with it, 284 MB without it, glass or not), so the last two differ only in the look.
	const CHOICES: Record<Glass, { word: string; cost: string }> = {
		blur: { word: 'com desfoque', cost: 'o de hoje' },
		clear: { word: 'sem desfoque', cost: 'cerca de 68 MB a menos na janela (sonda de 02/12)' },
		none: { word: 'sem vidro', cost: 'os mesmos 68 MB a menos; muda só a aparência' }
	};
</script>

<section class="look">
	<header>
		<h1>Aparência</h1>
	</header>
	<fieldset>
		<legend>Vidro do trilho</legend>
		{#each GLASSES as g (g)}
			<label>
				<input type="radio" name="rail-glass" value={g} checked={glass === g} onchange={() => onGlass(g)} />
				<span class="word">{CHOICES[g].word}</span><span class="cost">{` · ${CHOICES[g].cost}`}</span>
			</label>
		{/each}
	</fieldset>
</section>

<style lang="scss">
	// Drawn like the Plugins section beside it: the title in the reading face, the choices as words
	// with the system's radio, never pills.
	.look {
		padding: 22px 30px 26px;
		font: 14px/1.45 var(--ui);
		color: var(--ink);
	}
	header {
		margin-bottom: 14px;
		h1 {
			font: 500 28px/1.15 var(--read-title);
			color: var(--strong);
			margin: 0;
		}
	}
	fieldset {
		border: 0;
		margin: 0;
		padding: 0;
	}
	legend {
		padding: 0;
		margin-bottom: 8px;
		color: var(--strong);
		font-weight: 600;
	}
	label {
		display: flex;
		align-items: baseline;
		gap: 8px;
		padding: 3px 0;
		cursor: pointer;
	}
	input {
		margin: 0;
		accent-color: var(--strong);
	}
	.cost {
		color: var(--faint);
		font-size: 13.5px;
	}
</style>
