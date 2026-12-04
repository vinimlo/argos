<script lang="ts">
	// The board of the fronts, drawn as the sample he approved on 29/11: under each sector, one block
	// per front, with the state of the session that matters on its right, where it is in one sentence,
	// then what moved today, what is next, what is his (with the request's id, marked when it left the
	// open list) and the numbers, each with its source and when it was read there. argosd builds it
	// (`argos_core::board::view`); this only draws it.
	import { frontState, hisMark, numberSource, sessionWord, type BoardView } from '$lib/board';

	interface Props {
		view: BoardView;
	}

	let { view }: Props = $props();
</script>

{#snippet dot()}
	<svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="4" fill="currentColor" /></svg>
{/snippet}

<div class="board">
	{#each view.sectors as sector (sector.id)}
		<section aria-label={sector.label}>
			<h2>{sector.label}<span class="by">quadro de {sector.by}, {sector.age}</span></h2>
			{#each sector.fronts as f (f.id)}
				{@const state = frontState(f)}
				<article class="front">
					<header>
						<h3>{f.title}</h3>
						<span class="state {state.tone}">{@render dot()}{state.word}{#if state.who}, sessão {state.who}{/if}</span>
					</header>
					<p class="where">{f.at}</p>
					{#if f.moved.length}
						<div class="part">
							<span class="label">Andou hoje</span>
							<ul>{#each f.moved as m, i (i)}<li>{m}</li>{/each}</ul>
						</div>
					{/if}
					{#if f.next}
						<div class="part">
							<span class="label">Próximo</span>
							<p>{f.next}</p>
						</div>
					{/if}
					{#if f.his.length}
						<div class="part his">
							<span class="label">É seu</span>
							<ul>
								{#each f.his as h, i (i)}
									{@const mark = hisMark(h)}
									<li class:gone={mark}>
										{h.text}{#if h.id}<span class="id">{h.id}</span>{/if}{#if mark}<span class="mark">{mark}</span>{/if}
									</li>
								{/each}
							</ul>
						</div>
					{/if}
					{#if f.sessions.length > 1 || (f.sessions.length === 1 && !state.who)}
						<div class="part">
							<span class="label">Sessões</span>
							<ul>{#each f.sessions as s (s.name)}<li><span class="name">{s.name}</span> {sessionWord(s)}</li>{/each}</ul>
						</div>
					{/if}
					{#if f.numbers.length}
						<div class="part">
							<span class="label">Números</span>
							<div class="nums">
								{#each f.numbers as n, i (i)}
									<div class="num">
										<b>{n.value}</b>
										<span>{n.label}</span>
										<small>{numberSource(n)}</small>
									</div>
								{/each}
							</div>
						</div>
					{/if}
				</article>
			{/each}
		</section>
	{/each}
</div>

<style lang="scss">
	// The sample's page in the column: the sector a small line, each front a block between rules
	// (no box, no colored side), the title and "where it is" in Newsreader, the parts with their label
	// in a column of their own, his items in gold and the numbers in the terminal's letter.
	.board {
		max-width: 600px;
		margin-bottom: 10px;
	}

	h2 {
		display: flex;
		justify-content: space-between;
		gap: 12px;
		margin: 26px 0 0;
		padding-bottom: 6px;
		font: 600 12px/1.3 var(--ui);
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--dim);
	}

	.by {
		font-weight: 400;
		letter-spacing: 0;
		text-transform: none;
		color: var(--faint);
	}

	.front {
		padding: 14px 0 18px;
		border-top: 1px solid var(--line);
	}

	// The state sits right of the title while the title keeps room for its words (9em); in a narrower
	// column it goes under the title, and a long session's name wraps. A state on one line in a column
	// of its own once took the whole row and left the title a letter per line (01/12).
	.front header {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		align-items: baseline;
		gap: 4px 12px;
	}

	h3 {
		flex: 1 1 0;
		min-width: min(100%, 9em);
		margin: 0;
		font: 500 21px/1.25 var(--read-title);
		color: var(--strong);
		overflow-wrap: anywhere;
	}

	.state {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
		font-size: 13.5px;
		overflow-wrap: anywhere;

		svg {
			flex: none;
		}

		&.going {
			color: var(--work);
		}

		&.waits {
			color: var(--gold);
		}

		&.stops {
			color: var(--soft);
		}
	}

	.where {
		margin: 6px 0 12px;
		font: 400 17.5px/1.4 var(--read-title);
		color: var(--ink);
	}

	.part {
		display: grid;
		grid-template-columns: 92px minmax(0, 1fr);
		gap: 12px;
		padding: 7px 0;

		> .label {
			padding-top: 2px;
			font-size: 13px;
			color: var(--dim);
		}

		ul {
			margin: 0;
			padding: 0;
			list-style: none;
		}

		li + li {
			margin-top: 4px;
		}

		p {
			margin: 0;
		}
	}

	.his {
		> .label {
			color: var(--gold);
		}

		li {
			color: var(--strong);
		}

		li.gone {
			color: var(--soft);
		}
	}

	.id {
		margin-left: 6px;
		font: 13px var(--mono);
		color: var(--faint);
	}

	.mark {
		margin-left: 8px;
		font-size: 13px;
		color: var(--done);
	}

	.name {
		font-family: var(--mono);
		font-size: 13.5px;
		color: var(--strong);
	}

	.nums {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 10px 18px;
	}

	.num {
		b {
			display: block;
			font: 500 17px/1.25 var(--mono);
			color: var(--strong);
		}

		span {
			display: block;
			font-size: 13.5px;
			color: var(--soft);
		}

		small {
			display: block;
			margin-top: 2px;
			font-size: 12.5px;
			color: var(--faint);
		}
	}
</style>
