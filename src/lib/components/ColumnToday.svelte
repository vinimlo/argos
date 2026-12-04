<script lang="ts">
	// The Hoje lens, block "É com você", as the sample he approved on 01/12 ("aprovado"): what has an
	// hour first, by the hour, then the rest from the oldest ask that still waits on him. argosd
	// builds it (`argos_core::today::mine`), and this only draws it. The screen is the ceiling:
	// what has an hour always shows, the rest while it fits, then "mais N", which opens in place. A
	// click on a line chooses the row that asked, as the rail does; a command has its copy. It asks
	// when it shows and every minute while on screen; hidden, it never asks.
	//
	// His look: once the lens has been in front for `TODAY_LOOK`, with the window focused, argosd
	// keeps the time, the cut of what left since. What left is one line under the block, "N saíram
	// desde que você olhou", with "ver": each exit with its proof and "desfazer", which keeps the
	// request his until it is asked again. While he looks, what was shown stays (`mergeLeft`), even
	// after his look moves the cut.
	import { onMount, tick, untrack } from 'svelte';

	import { copyButton } from '$lib/commandView';
	import {
		EMPTY_TODAY,
		HIDE_LEFT,
		KEEP,
		KEEP_FAILED,
		SEE_LEFT,
		TODAY_LOOK,
		exitLine,
		leftHead,
		mergeLeft,
		mergeNews,
		moreNewsLine,
		NEWS_TITLE,
		newsRoom,
		NEWS_MAX,
		FRONTS_SUB,
		FRONTS_TITLE,
		frontsCount,
		frontsRoom,
		moreFrontsLine,
		newsWhen,
		MINE_TITLE,
		OLD_DAEMON_TODAY,
		TODAY_EVERY,
		TODAY_TITLE,
		UNTIMED_SPLIT,
		fewerLine,
		fitting,
		expiredLine,
		isStale,
		headCount,
		lineKind,
		lineTitle,
		moreLine,
		sinceLine,
		tallyLine,
		whoLine,
		type Today,
		type TodayGroup,
		type TodayLeft,
		type TodayNews
	} from '$lib/today';

	interface Props {
		/** What argosd last sent for this profile; null before it came. */
		today: Today | null;
		/** The background process does not build the Hoje yet. */
		old?: boolean;
		/** Asks argosd for the Hoje of this profile; it comes back through `today`. */
		ask: () => Promise<void> | void;
		/** He looked at the data read at `at`: argosd moves the cut of what left there. */
		see?: (at: number | null) => Promise<string | null> | void;
		/** His undo of an exit: the refusal's phrase, or null. */
		keep?: (id: string) => Promise<string | null>;
		/** A click on a line: the row that asked is chosen. */
		onSelect: (key: string) => void;
	}

	let { today: sent, old = false, ask, see, keep, onSelect }: Props = $props();

	/**
	 * What argosd sent to this showing: what the store holds may be a showing before's, with its cut
	 * and what left then, and is never drawn. A `today` is this showing's when argosd read it at or
	 * after the second the lens came on screen (`at`, the same clock as the Mac's); the reply to the
	 * ask and the message come by different ways, in either order. From an argosd without `at`, the
	 * reply to its own ask is the mark.
	 */
	const shownAt = Math.floor(Date.now() / 1000);
	let replied = $state(false);
	const today = $derived(sent && (sent.at === null ? replied : sent.at >= shownAt) ? sent : null);

	/** What left, as shown since the lens came on screen. */
	let gone: TodayLeft[] = $state([]);
	/** What happened since his look, as shown since the lens came on screen. */
	let news: TodayNews[] = $state([]);
	/** Lines of what happened the column has room for; all of them once he opens it. */
	let newsFits = $state(5);
	let newsOpen = $state(false);
	/** The height the lines of what happened had closed: open, the rest scrolls inside it. */
	let newsHeight = $state(0);
	let newsBox: HTMLElement | undefined = $state();
	function openNews() {
		newsHeight = newsBox?.getBoundingClientRect().height ?? 0;
		newsOpen = true;
	}
	const newsShown = $derived(newsOpen ? news : news.slice(0, newsFits));
	/** Fronts moving without him the column has room for; all of them once he opens them. */
	let frontsFits = $state(3);
	let frontsOpen = $state(false);
	const fronts = $derived(today?.fronts ?? { moving: [], stopped: 0, closed: 0 });
	const frontsShown = $derived(frontsOpen ? fronts.moving : fronts.moving.slice(0, frontsFits));
	const frontsRest = $derived(frontsCount(fronts.stopped, fronts.closed));
	let since: number | null = $state(null);
	let open = $state(false);
	let failed: string | null = $state(null);

	$effect(() => {
		if (!today) return;
		const got = today.left;
		gone = mergeLeft(untrack(() => gone), got);
		news = mergeNews(untrack(() => news), today.news);
		// The cut it opened with: his look while here does not empty what he is reading.
		if (untrack(() => since) === null) since = today.since;
	});

	async function undo(id: string) {
		failed = null;
		const error = await keep?.(id);
		if (error) {
			failed = KEEP_FAILED;
			return;
		}
		gone = gone.filter((l) => l.entry.id !== id);
		void ask();
	}

	let now = $state(Math.floor(Date.now() / 1000));
	let more = $state(false);
	/** How many untimed lines fit; all until measured. */
	let fits = $state(Number.POSITIVE_INFINITY);

	let page: HTMLElement | undefined = $state();
	let list: HTMLElement | undefined = $state();

	const untimed = $derived(today?.untimed ?? []);
	const shown = $derived(more ? untimed : untimed.slice(0, Math.min(fits, untimed.length)));
	const hidden = $derived(untimed.length - shown.length);

	const date = $derived(
		new Date(now * 1000).toLocaleDateString('pt-BR', { weekday: 'long', day: 'numeric', month: 'long' })
	);

	let alive = false;
	function go() {
		if (!alive) return;
		now = Math.floor(Date.now() / 1000);
		void Promise.resolve(ask()).then(() => {
			replied = true;
		});
	}

	/** The newest measure: one that an older, still awaiting, must not undo. */
	let measuring = 0;

	/**
	 * The ceiling: with every untimed line drawn, the room the page leaves them is what is not taken
	 * by the rest; as many fit as that room holds, from the oldest. What is his comes first: they are
	 * measured with what happened at its least (`newsRoom`), and the room they leave under them goes
	 * to what happened, a line at a time while the page does not scroll, up to `NEWS_MAX`. Measured
	 * with all drawn, then cut, each time what came or the column's height changes.
	 */
	async function measure() {
		// Open, his list ("mais N") or what happened ("mais N desde que você olhou") keeps the room
		// measured closed: what is his stays on screen.
		if (!page || !list || more || newsOpen || frontsOpen) return;
		const run = ++measuring;
		fits = Number.POSITIVE_INFINITY;
		await tick();
		if (run !== measuring || !page || !list) return;
		newsFits = newsRoom(page.clientHeight);
		frontsFits = frontsRoom(page.clientHeight);
		await tick();
		if (run !== measuring || !page || !list) return;
		const rows = [...list.querySelectorAll<HTMLElement>('li.untimed')];
		const heights = rows.map((r) => r.getBoundingClientRect().height);
		const over = page.scrollHeight - page.clientHeight;
		const drawn = heights.reduce((a, b) => a + b, 0);
		fits = over <= 0 ? rows.length : fitting(drawn - over, heights, 34);
		while (newsFits < Math.min(NEWS_MAX, news.length)) {
			newsFits += 1;
			await tick();
			if (run !== measuring || !page) return;
			if (page.scrollHeight > page.clientHeight) {
				newsFits -= 1;
				return;
			}
		}
		// Then the fronts moving without him, with what is left.
		while (frontsFits < fronts.moving.length) {
			frontsFits += 1;
			await tick();
			if (run !== measuring || !page) return;
			if (page.scrollHeight > page.clientHeight) {
				frontsFits -= 1;
				return;
			}
		}
	}

	$effect(() => {
		void today;
		void open;
		void gone.length;
		void news.length;
		void newsOpen;
		void fronts.moving.length;
		void frontsOpen;
		void measure();
	});

	onMount(() => {
		alive = true;
		go();
		// His look: in front for a while, with the window focused, once per showing.
		let looked = false;
		const look = setInterval(() => {
			if (looked || !today || document.hidden || !document.hasFocus()) return;
			looked = true;
			void see?.(today?.at ?? null);
		}, TODAY_LOOK);
		const timer = setInterval(() => {
			if (!document.hidden) go();
		}, TODAY_EVERY);
		const resize = new ResizeObserver(() => void measure());
		if (page) resize.observe(page);
		return () => {
			alive = false;
			clearInterval(timer);
			clearInterval(look);
			resize.disconnect();
		};
	});

	/** The copy of a command, the terminal's own button. */
	function copy(node: HTMLElement, text: string) {
		node.append(copyButton(document, text));
	}
</script>

{#snippet line(g: TodayGroup, cls: string)}
	{@const first = g.entries[0]}
	<li class={cls}>
		<p class="meta">
			<span class="when" class:hour={!!g.hour} class:stale={!g.hour && isStale(g.since, now)}
				>{g.hour ?? sinceLine(g.since, now)}</span
			>
			<span class="k" class:gold={lineKind(g) === 'Decisão'}>{lineKind(g)}</span>
			{#if g.expired}<span class="expired">{expiredLine(g.expired)}</span>{/if}
		</p>
		<button class="what" onclick={() => onSelect(first.key)}>{lineTitle(g)}</button>
		<p class="sub"><span class="front">{g.front}</span> · {whoLine(g.who, now)}</p>
		{#if first.commands.length}
			<p class="command"><code>{first.commands[0]}</code><span use:copy={first.commands[0]}></span></p>
		{/if}
	</li>
{/snippet}

{#if old}
	<p class="line">{OLD_DAEMON_TODAY}</p>
{:else}
	<div class="today" bind:this={page}>
		<header>
			<h1>{TODAY_TITLE}</h1>
			<span>{date}</span>
		</header>
		{#if today}
			<section class:open={more}>
				<h2>{MINE_TITLE} <em>{headCount(today)}</em></h2>
				{#if !today.timed.length && !untimed.length}
					<p class="empty">{EMPTY_TODAY}</p>
				{/if}
				<!-- A line is known by its first request (never empty, readGroup): his reminder is a line of
				     its own, and may share its front with another of his lines. -->
				<ul class="mine" bind:this={list}>
					{#each today.timed as g (g.entries[0].id)}{@render line(g, 'timed')}{/each}
					{#if today.timed.length && untimed.length}
						<li class="split">{UNTIMED_SPLIT}</li>
					{/if}
					{#each shown as g (g.entries[0].id)}{@render line(g, 'untimed')}{/each}
				</ul>
				{#if hidden > 0}
					<button class="more" onclick={() => (more = true)}>{moreLine(hidden)}</button>
				{:else if more}
					<button class="more" onclick={() => ((more = false), void measure())}>{fewerLine}</button>
				{/if}
			</section>
			<!-- "mais N" open is reading the rest of his list: what happened steps aside for it. -->
			{#if !more && !frontsOpen && (news.length || gone.length)}
				<section class="left">
					<h2>{NEWS_TITLE} <em>{newsWhen(since, now)}</em></h2>
					{#if news.length}
						<ul
							class="news"
							class:open={newsOpen}
							style:max-height={newsOpen && newsHeight ? `${newsHeight}px` : null}
							bind:this={newsBox}
						>
							{#each newsShown as n (n.front)}
								<li>
									<p class="meta"><span class="when">{sinceLine(n.at, now).replace('desde ', '')}</span><span class="front">{n.front}</span></p>
									{#if n.by.kind === 'answer'}
										{@const key = n.by.key}
										<button class="said" onclick={() => onSelect(key)}>{n.text}</button>
									{:else}
										<p class="said">{n.text}</p>
									{/if}
								</li>
							{/each}
						</ul>
						{#if newsOpen}
							<button class="word" onclick={() => (newsOpen = false)}>{fewerLine}</button>
						{:else if news.length > newsShown.length}
							<button class="word" onclick={openNews}>{moreNewsLine(news.length - newsShown.length)}</button>
						{/if}
					{/if}
				{#if gone.length}
					<p class="head">
						<span>{leftHead(gone.length, null, now)}</span>
						<button class="word" onclick={() => (open = !open)}>{open ? HIDE_LEFT : SEE_LEFT}</button>
					</p>
					{#if open}
						<ul>
							{#each gone as l (l.entry.id)}
								<li>
									<p class="title">{l.entry.title}</p>
									<p class="sub">
										{exitLine(l.exit, now)} · <button class="word" onclick={() => undo(l.entry.id)}>{KEEP}</button>
									</p>
								</li>
							{/each}
						</ul>
						{#if failed}<p class="sub">{failed}</p>{/if}
					{/if}
				{/if}
				</section>
			{/if}
			<!-- The fronts moving without him, one line each, by sector: "mais N andando" opens the rest
			     in place, and what happened steps aside for it. -->
			{#if !more && (fronts.moving.length || frontsRest)}
				<section class="fronts" class:open={frontsOpen}>
					<h2>{FRONTS_TITLE} <em>{FRONTS_SUB}</em></h2>
					{#if frontsShown.length}
						<ul>
							{#each frontsShown as f, i (`${f.sector_id}\u0000${f.id}`)}
								<li>
									<span class="sector">{i === 0 || frontsShown[i - 1].sector_id !== f.sector_id ? f.sector : ''}</span>
									{#if f.key}
										{@const key = f.key}
										<button class="said" onclick={() => onSelect(key)}><b>{f.front}</b> · {f.short}</button>
									{:else}
										<p class="said"><b>{f.front}</b> · {f.short}</p>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
					<p class="foot">
						{#if frontsOpen}
							<button class="word" onclick={() => (frontsOpen = false)}>{fewerLine}</button>
						{:else if fronts.moving.length > frontsShown.length}
							<button class="word" onclick={() => (frontsOpen = true)}>{moreFrontsLine(fronts.moving.length - frontsShown.length)}</button>
						{/if}
						{#if frontsRest}
							{#if frontsOpen || fronts.moving.length > frontsShown.length}<span aria-hidden="true">·</span>{/if}
							<span>{frontsRest}</span>
						{/if}
					</p>
				</section>
			{/if}
			<p class="tally">{tallyLine(today.tally)}</p>
		{/if}
	</div>
{/if}

<style lang="scss">
	// The approved sample of 01/12: the hour large on the left, the title in the reading face, one
	// line each, and under it the front and who still waits.
	.today {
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
		justify-content: space-between;
		margin: 2px 0 14px;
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
	h2 {
		font: 600 11.5px/1 var(--ui);
		letter-spacing: 0.09em;
		text-transform: uppercase;
		color: var(--soft);
		margin: 0 0 6px;
		display: flex;
		justify-content: space-between;
		em {
			font-style: normal;
			font-weight: 400;
			letter-spacing: 0;
			text-transform: none;
			color: var(--faint);
			font-size: 12.5px;
		}
	}
	.mine {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	// "mais N" open: the list scrolls inside the column, and "mostrar menos" stays under it, on
	// screen. Closed, nothing scrolls: the cut is the ceiling, measured with everything drawn.
	section.open {
		display: flex;
		flex-direction: column;
		min-height: 0;
		.mine {
			min-height: 0;
			overflow-y: auto;
		}
		.more {
			flex: none;
		}
	}
	// The hour or the age and the kind in a small line over the title: at any width of the column
	// the title keeps it, in two lines at most.
	li.timed,
	li.untimed {
		padding: 7px 0;
		border-top: 1px solid var(--line);
		min-width: 0;
	}
	.meta {
		margin: 0 0 1px;
		display: flex;
		gap: 8px;
		align-items: baseline;
		font-size: 12.5px;
	}
	li:first-child {
		border-top: 0;
	}
	.when {
		color: var(--soft);
		font-variant-numeric: tabular-nums;
		&.hour {
			font: 600 14px/1.2 var(--ui);
			color: var(--strong);
		}
		// A line with no hour waiting on him for three days or more: its age in terracotta.
		&.stale {
			color: var(--call);
		}
	}
	// His reminder past its hour: "venceu às HH:MM" in terracotta too.
	.expired {
		color: var(--call);
	}
	.what {
		display: block;
		width: 100%;
		text-align: left;
		background: none;
		border: 0;
		padding: 0;
		cursor: pointer;
		font: 400 16.5px/1.32 var(--read-title);
		color: var(--strong);
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		&:hover {
			text-decoration: underline;
			text-underline-offset: 3px;
		}
	}
	.k {
		font: 500 12px var(--ui);
		color: var(--work);
		&.gold {
			color: var(--gold);
		}
	}
	.sub {
		margin: 1px 0 0;
		color: var(--soft);
		font-size: 12.5px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.command {
		margin: 2px 0 0;
		display: flex;
		gap: 8px;
		align-items: baseline;
		min-width: 0;
		// The copy is a word, as the terminal's: no box.
		:global(.copy) {
			flex: none;
			background: none;
			border: 0;
			padding: 0;
			font: 500 12.5px var(--ui);
			color: var(--soft);
			text-decoration: underline;
			text-underline-offset: 3px;
			cursor: pointer;
			&:hover {
				color: var(--strong);
			}
		}
		code {
			min-width: 0;
			font: 12px var(--mono);
			color: var(--ink);
			white-space: nowrap;
			overflow: hidden;
			text-overflow: ellipsis;
		}
	}
	.split {
		font: 500 11px var(--ui);
		letter-spacing: 0.06em;
		text-transform: uppercase;
		color: var(--faint);
		padding: 10px 0 3px;
		border-top: 1px solid var(--line);
	}
	.more {
		display: block;
		background: none;
		border: 0;
		border-top: 1px solid var(--line);
		width: 100%;
		text-align: left;
		padding: 8px 0 0;
		color: var(--soft);
		font: 13.5px var(--ui);
		text-decoration: underline;
		text-underline-offset: 3px;
		cursor: pointer;
	}
	.empty,
	.line {
		color: var(--soft);
	}
	.line {
		padding: 64px 32px 0;
		font-size: 17px;
	}
	// What left: one line, and under "ver" each exit with its proof, in a list that scrolls in
	// place; the block above gives it the room it takes.
	.left {
		margin: auto 0 0;
		padding-top: 10px;
		border-top: 1px solid var(--line);
		font-size: 12.5px;
		color: var(--soft);
		.news {
			margin: 0 0 8px;
			max-height: none;
			overflow: visible;
			&.open {
				overflow-y: auto;
			}
			li:first-child {
				border-top: 0;
			}
		}
		.news + .word {
			display: block;
			margin: -2px 0 8px;
		}
		.meta {
			margin: 0;
			display: flex;
			gap: 8px;
			color: var(--soft);
			.front {
				min-width: 0;
				white-space: nowrap;
				overflow: hidden;
				text-overflow: ellipsis;
			}
		}
		.said {
			display: block;
			width: 100%;
			margin: 1px 0 0;
			padding: 0;
			background: none;
			border: 0;
			text-align: left;
			font: 400 14.5px/1.3 var(--read-title);
			color: var(--ink);
		}
		button.said {
			cursor: pointer;
			&:hover {
				text-decoration: underline;
				text-underline-offset: 3px;
			}
		}
		.head {
			margin: 0;
			display: flex;
			justify-content: space-between;
			align-items: baseline;
			gap: 12px;
		}
		.word {
			background: none;
			border: 0;
			padding: 0;
			color: var(--soft);
			font: 12.5px var(--ui);
			text-decoration: underline;
			text-underline-offset: 3px;
			cursor: pointer;
			&:hover {
				color: var(--strong);
			}
		}
		ul {
			list-style: none;
			margin: 6px 0 0;
			padding: 0;
			max-height: 40vh;
			overflow: auto;
		}
		li {
			padding: 5px 0;
			border-top: 1px solid var(--line);
		}
		.title {
			margin: 0;
			font: 400 14.5px/1.3 var(--read-title);
			color: var(--ink);
		}
		.sub {
			white-space: normal;
		}
	}
	// What moves without him: a sector's label once, on the left, and each front in one line.
	.fronts {
		margin: auto 0 0;
		// The heading keeps one line: in a narrow column, "onde está → o que vem" wraps out of sight.
		h2 {
			flex-wrap: wrap;
			column-gap: 12px;
			// A wrapped subtitle lands well below the clip, never as a sliver under the title.
			row-gap: 40px;
			max-height: 14px;
			overflow: hidden;
			white-space: nowrap;
		}
		padding-top: 10px;
		border-top: 1px solid var(--line);
		font-size: 12.5px;
		color: var(--soft);
		&.open {
			flex: 1 1 auto;
			min-height: 0;
			display: flex;
			flex-direction: column;
			ul {
				min-height: 0;
				overflow-y: auto;
			}
		}
		ul {
			list-style: none;
			margin: 4px 0 6px;
			padding: 0;
		}
		li {
			display: grid;
			grid-template-columns: 6.5em minmax(0, 1fr);
			gap: 8px;
			align-items: baseline;
			padding: 3px 0;
		}
		.sector {
			font-size: 10.5px;
			letter-spacing: 0.08em;
			text-transform: uppercase;
			color: var(--faint);
			white-space: nowrap;
			overflow: hidden;
			text-overflow: ellipsis;
		}
		.said {
			display: block;
			min-width: 0;
			margin: 0;
			padding: 0;
			background: none;
			border: 0;
			text-align: left;
			white-space: nowrap;
			overflow: hidden;
			text-overflow: ellipsis;
			font: 13.5px/1.35 var(--ui);
			color: var(--ink);
			b {
				font-weight: 500;
				color: var(--strong);
			}
		}
		button.said {
			cursor: pointer;
			&:hover {
				text-decoration: underline;
				text-underline-offset: 3px;
			}
		}
		.foot {
			margin: 0;
			display: flex;
			gap: 6px;
			flex-wrap: wrap;
		}
		.word {
			background: none;
			border: 0;
			padding: 0;
			color: var(--soft);
			font: 12.5px var(--ui);
			text-decoration: underline;
			text-underline-offset: 3px;
			cursor: pointer;
			&:hover {
				color: var(--strong);
			}
		}
	}
	.left + .fronts {
		margin-top: 10px;
	}
	.left + .tally,
	.fronts + .tally {
		margin-top: 10px;
	}
	.tally {
		margin: auto 0 0;
		padding-top: 10px;
		border-top: 1px solid var(--line);
		color: var(--faint);
		font-size: 12.5px;
	}
</style>
