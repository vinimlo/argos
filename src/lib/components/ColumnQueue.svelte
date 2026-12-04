<script lang="ts">
	// The Fila lens, as the sample he approved on 01/12 ("sim"): the work queue of the one argosd of
	// the Mac, for every profile. On top, what runs, what waits and what ran with no argosd; then
	// who waits, the slots of each class, and what runs now with its program, session and profile,
	// longest first. Never the command (argosd never has it) nor a job's key. It asks when it shows
	// and every `QUEUE_EVERY` while the page is not hidden (a window behind others still counts as
	// shown), and again the moment a hidden page shows.
	import { onMount } from 'svelte';

	import { bareLine, className, jobRows, numbers, slotsLine, waitLines, type QueueView } from '$lib/queue';

	interface Props {
		/** What argosd last sent; null before it came. */
		queue: QueueView | null;
		/** The background process does not keep the queue yet. */
		old?: boolean;
		/** Asks argosd for the queue; it comes back through `queue`. */
		ask: () => Promise<void> | void;
	}

	let { queue, old = false, ask }: Props = $props();

	/** The queue moves by the second; a look every 2 s keeps the ages true without a load. */
	const QUEUE_EVERY = 2_000;

	const shown = () => document.visibilityState !== 'hidden';

	onMount(() => {
		if (shown()) void ask();
		const timer = setInterval(() => {
			if (shown()) void ask();
		}, QUEUE_EVERY);
		const again = () => {
			if (shown()) void ask();
		};
		document.addEventListener('visibilitychange', again);
		return () => {
			clearInterval(timer);
			document.removeEventListener('visibilitychange', again);
		};
	});

	const count = $derived(queue ? numbers(queue) : null);
	const rows = $derived(queue ? jobRows(queue) : []);
	const waits = $derived(queue ? waitLines(queue) : []);
	const classes = $derived(queue?.classes ?? []);
</script>

<div class="queue">
	<header>
		<h1>Fila</h1>
		<span>todos os perfis · um argosd</span>
	</header>
	{#if old && !queue}
		<p class="quiet">O processo de fundo de pé ainda não tem a fila.</p>
	{:else if !queue || !count}
		<p class="quiet">Lendo a fila…</p>
	{:else}
		<div class="nums">
			<p><b>{count.running}</b> <span>rodando</span></p>
			<p><b>{count.waiting}</b> <span>esperando a vez</span></p>
			<p><b>{count.bare}</b> <span>sem fila</span></p>
		</div>

		{#if waits.length > 0}
			<h2>Esperando</h2>
			<ul class="waits">
				{#each waits as w (w.head + w.rest)}
					<li class:late={w.late}><b>{w.head}</b> {w.rest}</li>
				{/each}
			</ul>
		{/if}

		<h2>Vagas</h2>
		<div class="classes">
			{#each classes as c (c.cls)}
				<p><b>{className(c.cls)}</b> <span>{slotsLine(c)}</span></p>
			{/each}
		</div>

		<h2>Rodando agora</h2>
		{#if rows.length === 0}
			<p class="quiet">Nada rodando agora.</p>
		{:else}
			<div class="rows">
				<table>
					<thead>
						<tr><th>sessão e perfil</th><th>programa</th><th>classe</th><th class="num">há</th></tr>
					</thead>
					<tbody>
						{#each rows as r (r.id)}
							<tr>
								<td class="who"><b>{r.who ?? 'fora de uma sessão'}</b> <small>{r.profile ?? ''}</small></td>
								<td class="prog">{r.program}</td>
								<td class="cls">{r.cls}</td>
								<td class="num">{r.age}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}

		<p class="foot">{bareLine(queue.bare)}</p>
	{/if}
</div>

<style lang="scss">
	// The approved sample of 01/12: the three numbers large, then small headings, the slots in a
	// row and what runs in a quiet table. No colored side, no pill: words and the reading face.
	.queue {
		height: 100%;
		overflow: hidden;
		padding: 6px 30px 20px;
		display: flex;
		flex-direction: column;
		font: 14px/1.45 var(--ui);
		color: var(--ink);
	}
	header {
		display: flex;
		align-items: baseline;
		gap: 14px;
		margin: 2px 0 12px;
		h1 {
			font: 400 30px/1 var(--read-title);
			color: var(--strong);
			margin: 0;
		}
		span {
			color: var(--faint);
			font-size: 12.5px;
		}
	}
	.nums {
		display: flex;
		gap: 34px;
		padding: 12px 0 14px;
		border-top: 1px solid var(--line);
		border-bottom: 1px solid var(--line);
		p {
			margin: 0;
			display: flex;
			flex-direction: column;
		}
		b {
			font: 400 28px/1.1 var(--read-title);
			color: var(--strong);
		}
		span {
			font-size: 12.5px;
			color: var(--soft);
		}
	}
	h2 {
		font: 600 11.5px/1 var(--ui);
		letter-spacing: 0.09em;
		text-transform: uppercase;
		color: var(--soft);
		margin: 20px 0 8px;
	}
	.waits {
		list-style: none;
		margin: 0;
		padding: 0;
		li {
			margin: 0 0 4px;
		}
		li.late b {
			color: var(--call);
		}
		b {
			font-weight: 600;
			color: var(--strong);
		}
	}
	.classes {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
		gap: 6px 14px;
		p {
			margin: 0;
			display: flex;
			flex-direction: column;
		}
		b {
			font-weight: 500;
			color: var(--strong);
		}
		span {
			font-size: 13px;
			color: var(--soft);
		}
	}
	.rows {
		min-height: 0;
		overflow-y: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 13.5px;
	}
	th {
		text-align: left;
		font: 500 12px var(--ui);
		color: var(--faint);
		padding: 0 10px 6px 0;
		border-bottom: 1px solid var(--line);
	}
	td {
		padding: 6px 10px 6px 0;
		border-bottom: 1px solid var(--line);
		vertical-align: baseline;
	}
	td.who {
		b {
			font-weight: 500;
			color: var(--strong);
		}
		small {
			margin-left: 6px;
			color: var(--faint);
			font-size: 12px;
		}
	}
	td.prog {
		font: 12.5px var(--mono);
		color: var(--work);
	}
	td.cls {
		color: var(--soft);
	}
	.num {
		text-align: right;
		font-variant-numeric: tabular-nums;
		color: var(--soft);
		white-space: nowrap;
	}
	.quiet {
		color: var(--soft);
		margin: 6px 0;
	}
	.foot {
		margin: 16px 0 0;
		font-size: 12.5px;
		color: var(--faint);
	}
</style>
