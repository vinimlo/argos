<script lang="ts">
	// The rail, glass over the sky: one profile's central on its plate and then its sessions, each in
	// the place he gave it. The state is the dot, and in words only when it waits for him. The key
	// Cmd+1…9 of a row shows under the mouse. A row is dragged to another place. At the end, the Claude
	// Code sessions of this profile alive outside argos, each with the way in. What acts on a session
	// lives on the sheet's header and in a row's right-click menu, so a row keeps one height.
	import { ctrlKeys, keyName, profileKey, standalone, systemFrame } from '$lib/platform';
	import { tick, untrack } from 'svelte';

	import CentralPlate from '$lib/components/CentralPlate.svelte';
	import { ACTIVITY_LABEL, REASON_LABEL } from '$lib/labels';
	import {
		HOST_LABEL,
		type RailNotice,
		centralAction,
		centralless,
		centralOf,
		emptyLine,
		keyOf,
		listRows,
		moveTarget,
		nextWaiting,
		outsideLabel,
		outsideOf,
		plateLine,
		profileItems,
		profileLabel,
		railRows,
		resumableCount,
		shownName,
		stateOf,
		waitingCount,
		waitingLine
	} from '$lib/rail';
	import { PAUSE_KEY, PAUSE_TIP, RESUME_TIP, bandOf, pauseAction, type PauseView } from '$lib/pause';
	import { rowDrag } from '$lib/rowDrag';
	import type { Group, OutsideView, ProfileView, SessionView } from '$lib/types';

	import type { RailGroup } from '$lib/companyRail';
	import type { Glass } from '$lib/layout';

	interface Props {
		groups?: RailGroup[];
		grouped?: boolean;
		hasCompany?: boolean;
		onMode?: (on: boolean) => void;
		/** Opens the company map; the button is there only with a company. */
		onMap?: () => void;
		sessions: SessionView[];
		outside: OutsideView[];
		selectedKey: string | null;
		profile: string;
		profiles: ProfileView[];
		/** The background process has no perfis table. */
		noTable?: boolean;
		/** The line about the link to the background process. */
		notice: string | null;
		/** The install line, under it (a packaged window only). */
		install?: string | null;
		/** A refusal of the last action, said under the session it was about. */
		error: RailNotice | null;
		onSelect: (key: string) => void;
		onProfile: (id: string) => void;
		/** The menu of the profiles closed with no other profile chosen: the keys go back where they were. */
		onDismiss: () => void;
		onMove: (key: string, before: string | null) => void;
		/** A drag is over: the keyboard goes back where it was. */
		onDragEnd: () => void;
		onNew: () => void;
		onOverview: () => void;
		onResume: (s: SessionView) => void;
		onResumeAll: () => void;
		/** Opens the shown profile's central, when it has none. */
		onOpenCentral: () => void;
		/** A right click on a row or on the central's plate: what can be done to that session. */
		onMenu: (s: SessionView) => void;
		onBring: (o: OutsideView) => void;
		/** "Novo perfil…", the last profile line of the title's menu (slice 3 part D): the dialog opens. */
		onNewProfile?: () => void;
		/** A group's "+": a session born at once in its folder. */
		onGroupNew?: (group: Group) => void;
		/** A right click on a group's header: edit it or take it away. */
		onGroupMenu?: (group: Group) => void;
		/** "Novo grupo", under the list. */
		onNewGroup?: () => void;
		/** The pause of every session as argosd says it; none, no button and no band. */
		pause?: PauseView | null;
		/** The pause button and the band's Retomar: pauses, or resumes while a pause holds. */
		onPause?: () => void;
		/** The rail itself, for Ver todas to move it aside. */
		element?: HTMLElement;
		/** The glass he chose in the settings; the frosted one when none is given. */
		glass?: Glass;
	}

	let {
		groups, grouped = false, hasCompany = false, onMode,
		sessions,
		outside,
		selectedKey,
		profile,
		profiles,
		noTable = false,
		notice,
		install = null,
		error,
		onSelect,
		onProfile,
		onDismiss,
		onMove,
		onDragEnd,
		onNew,
		onMap,
		onOverview,
		onResume,
		onResumeAll,
		onOpenCentral,
		onMenu,
		onBring,
		onNewProfile,
		onGroupNew,
		onGroupMenu,
		onNewGroup,
		pause = null,
		onPause,
		element = $bindable(),
		glass = 'blur'
	}: Props = $props();

	// The band says the pause in every profile; the button is there only where the system pauses.
	const band = $derived(bandOf(pause));
	const pausing = $derived(pauseAction(pause));
	// The key is the Mac's alone: on Linux the button pauses with no key.
	const pauseTip = $derived.by(() => {
		const tip = pausing === 'resume' ? RESUME_TIP : PAUSE_TIP;
		return ctrlKeys ? tip : `${tip} (${PAUSE_KEY})`;
	});

	/** What a press travels before it stops being a click. */
	const DRAG_THRESHOLD_PX = 4;

	const rows = $derived(railRows(sessions, profile));
	const sections = $derived(groups ?? [{ label: '', count: '', rows: listRows(rows) }]);
	// With sections (the company's sectors, or the groups of folders) a row moves only by Cmd+Opt+arrows
	// of the plain list: a drag across sections would put it in another group's place.
	const sectioned = $derived(grouped || sections.length > 1 || sections.some((s) => s.group));
	const shown = $derived(sections.flatMap(g => g.rows));
	/** The rows as listed, the central first: the digits and a drag count these, not the whole rail. */
	const keyOrder = $derived([...rows.filter(r => r.central), ...shown]);
	const removed = $derived(error?.formerPlace?.profile === profile ? error : null);
	const central = $derived(centralOf(sessions, profile));
	// No table, or a prepared profile: no central to show or offer.
	// A standalone build has no central: no plate, nothing to open.
	const noCentral = $derived($standalone || centralless(profile, profiles, noTable));
	const plate = $derived(plateLine(rows, central, noCentral));
	const elsewhere = $derived(outsideOf(outside, sessions, profile));
	const waits = $derived(waitingLine(waitingCount(rows, elsewhere)));
	const next = $derived(nextWaiting(rows, selectedKey));
	const resumable = $derived(resumableCount(rows));
	const items = $derived(profileItems(sessions, outside, profiles, profile));
	const waitsElsewhere = $derived(items.some((i) => i.waits));

	// The profile shown is the rail's title, and a click opens the list of the profiles (his pick B,
	// 12/11). While the list is open it has the keys: an Esc or a letter of his never reaches a session.
	let switcher: HTMLElement | undefined = $state();
	let title: HTMLButtonElement | undefined = $state();
	let menu: HTMLElement | undefined = $state();
	let menuOpen = $state(false);
	/** The keys opened the menu (a click with `detail` 0): closing it gives the title the focus. */
	let byKeys = false;
	/** The profile the menu opened over: a key that shows another one (⇧⌘1…9, Ctrl+Cmd+1…9, ⇧⌘P) closes it. */
	let openedOver = '';

	const menuItems = () => [...(menu?.querySelectorAll<HTMLElement>('[role="menuitemradio"]') ?? [])];

	/** The focus on the shown profile's item, or on the first one. */
	function focusShown() {
		const all = menuItems();
		(all.find((el) => el.getAttribute('aria-checked') === 'true') ?? all[0])?.focus();
	}

	async function openMenu(keys: boolean) {
		byKeys = keys;
		openedOver = profile;
		menuOpen = true;
		await tick();
		focusShown();
	}

	// What changes under the open menu from outside it (#59's review, and #60's): a key that shows
	// another profile, or argosd's next list, with the shown profile out of the table (its session
	// then shows in another), a profile fewer, or a new order. While the menu is open the focus is in
	// it, so a focus on the body fell from it, as a removed or moved item drops it. Another profile
	// shown, or one profile left (the title goes), closes the menu, and the keys go back to whoever
	// had them; a key of the window gives them to the new profile's session after that (`keysAfter`).
	// Otherwise the menu stays, and a focus that fell goes to the shown item, or the first.
	$effect(() => {
		const shown = profile;
		const alone = profiles.length <= 1;
		void items;
		untrack(() => {
			if (!menuOpen) return;
			const active = document.activeElement;
			const fell = !active || active === document.body;
			if (alone || shown !== openedOver) {
				menuOpen = false;
				if (fell || switcher?.contains(active)) onDismiss();
			} else if (fell) focusShown();
		});
	});

	/**
	 * The menu closes, and the focus goes `back` to the title when the keys opened it, or else to
	 * whoever had the keys; with no `back`, the focus already went on its way (Tab, a click elsewhere).
	 */
	function closeMenu(back: boolean) {
		if (!menuOpen) return;
		menuOpen = false;
		if (!back) return;
		if (byKeys) title?.focus();
		else onDismiss();
	}

	/** The menu goes and the dialog takes the keys: none go back to the session on the way. */
	function newProfile() {
		menuOpen = false;
		onNewProfile?.();
	}

	function pick(id: string) {
		if (id === profile) return closeMenu(true);
		menuOpen = false;
		onProfile(id);
	}

	function titleKey(e: KeyboardEvent) {
		if (menuOpen || (e.key !== 'ArrowDown' && e.key !== 'ArrowUp')) return;
		e.preventDefault();
		void openMenu(true);
	}

	function menuKey(e: KeyboardEvent) {
		const all = menuItems();
		const at = all.indexOf(document.activeElement as HTMLElement);
		const to =
			e.key === 'ArrowDown' ? at + 1 : e.key === 'ArrowUp' ? at - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? -1 : null;
		if (to !== null && all.length) {
			e.preventDefault();
			all[(to + all.length) % all.length].focus();
		} else if (e.key === 'Escape') {
			e.preventDefault();
			e.stopPropagation();
			closeMenu(true);
		} else if (e.key === 'Tab') {
			// From the title, so Tab and Shift+Tab go on from where the menu stood.
			title?.focus();
			closeMenu(false);
		}
	}

	// The window's WebKit moves no focus to a pressed button and drops it from the one that had it, which
	// would close the menu under the press before its click: a press inside keeps the focus where it is.
	const keepFocus = (e: MouseEvent) => e.preventDefault();

	function focusLeft(e: FocusEvent) {
		if (switcher?.contains(e.relatedTarget as Node | null)) return;
		// The window went to the back (Cmd+Tab): the focus left for no one, so the keys go back now and
		// are where they were when it comes to the front. A focus gone into the column's frame leaves the
		// window with the focus, and stays where it went.
		const back = e.relatedTarget === null && !document.hasFocus();
		// Chromium also says it for an item argosd took out of the list or moved in it (WebKit does
		// not): that focus went nowhere, and the list's own effect, above, gave it a place again. So the
		// close waits, and comes only for an item still there and a focus not back in the menu. A click
		// into the column's frame leaves the focus on the body then, in WebKit and Chromium alike: that
		// one closes it.
		const left = e.target as Node;
		queueMicrotask(() => {
			const now = document.activeElement;
			if (!left.isConnected) return;
			if (!back && now && switcher?.contains(now)) return;
			closeMenu(back);
		});
	}

	$effect(() => {
		if (!menuOpen) return;
		// A press elsewhere is the mouse's: the keys go back to whoever had them, and the press does
		// what it does there.
		const away = (e: Event) => {
			if (switcher?.contains(e.target as Node | null)) return;
			byKeys = false;
			closeMenu(true);
		};
		window.addEventListener('pointerdown', away, true);
		return () => window.removeEventListener('pointerdown', away, true);
	});

	let list: HTMLElement | undefined = $state();
	let lit: HTMLElement | undefined = $state();
	/** The row on its way, and where its line stands inside the list. */
	let moving: string | null = $state(null);
	let line: number | null = $state(null);
	let tops: number[] = [];

	const drag = rowDrag({
		threshold: DRAG_THRESHOLD_PX,
		onDrop: (toIndex) => {
			// The list leaves the central out, and the rail's order counts it.
			const target = moving ? moveTarget(keyOrder, moving, toIndex + (central ? 1 : 0)) : null;
			if (moving && target) onMove(moving, target.before);
		}
	});

	function press(e: PointerEvent, index: number, key: string) {
		// A click a past drag left unheard is not this one's to swallow.
		drag.justDragged();
		if (e.button !== 0 || !list) return;
		const boxes = [...list.querySelectorAll('.row[data-key]')].map((el) => el.getBoundingClientRect());
		tops = [...boxes.map((b) => b.top), boxes[boxes.length - 1].bottom];
		moving = key;
		drag.down(e.clientY, tops, index);
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
	}

	function pull(e: PointerEvent) {
		const gap = drag.move(e.clientY);
		if (gap === null || !list) return;
		line = tops[gap] - list.getBoundingClientRect().top + list.scrollTop;
	}

	function settle() {
		line = null;
		moving = null;
	}

	function release() {
		const dragged = drag.dragging;
		drag.up();
		settle();
		if (dragged) onDragEnd();
	}

	function lose() {
		drag.cancel();
		settle();
	}

	function choose(s: SessionView) {
		if (!drag.justDragged()) onSelect(s.key);
	}

	const outsideState = (o: OutsideView) => {
		const word = ACTIVITY_LABEL[o.activity];
		return o.activity === 'waiting' && o.reason
			? `${word}: ${REASON_LABEL[o.reason] ?? o.reason}`
			: word;
	};

	/** Where the highlight stands, and the profile it stood in. */
	let litAt: { y: number; height: number } | null = null;
	let litProfile = '';

	/** One highlight for the rail: it stretches to the new row and lets go of the old one. */
	function place() {
		if (!lit || !list) return;
		const row = list.querySelector<HTMLElement>('.row.chosen');
		if (!row) {
			lit.style.opacity = '0';
			litAt = null;
			// Faded, it leaves the row it lit: hidden, it still counts in the list's scroll, and a rail
			// emptied under a far row scrolled on into bare glass (his report of 03/12). The list's
			// transitionend brings this back once the fade is over.
			if (getComputedStyle(lit).opacity === '0') {
				lit.style.transform = '';
				lit.style.height = '';
			}
			return;
		}
		const [y, height] = [row.offsetTop, row.offsetHeight];
		lit.style.opacity = '1';
		const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
		if (litAt && litAt.y !== y && !still) {
			const up = y < litAt.y;
			const span = Math.abs(y - litAt.y) + (up ? litAt.height : height);
			lit.animate(
				[
					{ transform: `translateY(${litAt.y}px)`, height: `${litAt.height}px` },
					{ transform: `translateY(${up ? y : litAt.y}px)`, height: `${span}px`, offset: 0.44 },
					{ transform: `translateY(${y}px)`, height: `${height}px` }
				],
				{ duration: 400, easing: 'cubic-bezier(.3,.8,.2,1)' }
			);
		}
		lit.style.height = `${height}px`;
		lit.style.transform = `translateY(${y}px)`;
		litAt = { y, height };
	}

	$effect(() => {
		void selectedKey;
		void shown;
		if (profile !== litProfile) litAt = null;
		litProfile = profile;
		void tick().then(place);
	});
</script>

<nav class="rail" aria-label="Sessões" data-glass={glass} bind:this={element}>
	{#if systemFrame}
		<div class="edge"></div>
	{:else}
		<div class="lights" data-tauri-drag-region></div>
	{/if}

	{#if notice || install}
		<div class="top">
			{#if notice}<p class="notice" role="status">{notice}</p>{/if}
			{#if install}<p class="notice" role="status">{install}</p>{/if}
		</div>
	{/if}

	{#if profiles.length > 1}
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="profiles" bind:this={switcher} onmousedown={keepFocus} onfocusout={focusLeft}>
			<button
				class="title"
				class:open={menuOpen}
				bind:this={title}
				aria-haspopup="menu"
				aria-expanded={menuOpen}
				aria-controls={menuOpen ? 'profile-menu' : undefined}
				title={`Trocar de perfil (${profileKey('1…9')} escolhe, ${keyName('profile')} passa ao próximo)`}
				onclick={(e) => (menuOpen ? closeMenu(true) : openMenu(e.detail === 0))}
				onkeydown={titleKey}
			>
				<span class="current">{profileLabel(profile, profiles)}</span>
				<svg class="chevron" viewBox="0 0 11 11" width="11" height="11" aria-hidden="true">
					<path d="M2 4l3.5 3.5L9 4" />
				</svg>
				{#if waitsElsewhere}
					<i class="mark" title="Algo espera você em outro perfil"></i>
				{/if}
			</button>
			{#if menuOpen}
				<div class="menu" id="profile-menu" role="menu" aria-label="Perfil" tabindex="-1" bind:this={menu} onkeydown={menuKey}>
					{#each items as item (item.id)}
						<button
							class="item"
							class:on={item.shown}
							class:prepared={item.prepared}
							role="menuitemradio"
							aria-checked={item.shown}
							tabindex="-1"
							onclick={() => pick(item.id)}
						>
							<span class="check" aria-hidden="true">
								{#if item.shown}
									<svg viewBox="0 0 14 14" width="14" height="14"><path d="M3 7.5l2.6 2.5L11 4.5" /></svg>
								{/if}
							</span>
							<span class="label">{item.label}</span>
							{#if item.waits}
								<i class="mark" title="Algo espera você neste perfil"></i>
							{/if}
							<span class="count">{item.count}</span>
							{#if item.key}<kbd>{item.key}</kbd>{/if}
						</button>
					{/each}
					{#if onNewProfile}
						<!-- A line of the menu, out of the arrows' way (they go through the profiles); the
						     keys have it in the Perfis menu of the app. -->
						<button class="item new" role="menuitem" tabindex="-1" onclick={newProfile}>
							<span class="check" aria-hidden="true"></span>
							<span class="label">Novo perfil…</span>
						</button>
					{/if}
					<p class="next" role="none">{keyName('profile')} passa ao próximo</p>
				</div>
			{/if}
		</div>
	{/if}

	{#if band}
		<div class="band" class:going={band.tone === 'going'} role="status">
			<p><b>{band.lead}</b>{band.rest ? ` ${band.rest}` : ''}</p>
			{#if band.tone === 'held' && onPause}
				<button onclick={onPause}>
					<svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path class="fill" d="M5 3.2v9.6c0 .5.5.8.9.5l7-4.8a.6.6 0 0 0 0-1L5.9 2.7c-.4-.3-.9 0-.9.5z" /></svg>
					Retomar
				</button>
			{/if}
		</div>
	{/if}

	{#if hasCompany}
		<div class="company-switch" role="group" aria-label="Vista do trilho">
			<button aria-pressed={!grouped} onclick={() => onMode?.(false)}>Central</button>
			<span aria-hidden="true">·</span>
			<button aria-pressed={grouped} onclick={() => onMode?.(true)}>Empresa</button>
			<button class="map" title={`Mapa da empresa (${keyName('map')})`} onclick={() => onMap?.()}>Mapa</button>
		</div>
	{/if}
	{#if plate !== null}
		<CentralPlate
			{central}
			line={plate}
			{waits}
			chosen={!!central && central.key === selectedKey}
			onChoose={() => central && onSelect(central.key)}
			onNext={next ? () => next && onSelect(next.key) : null}
			onResume={() => central && onResume(central)}
			action={centralAction(central, noCentral)}
			onOpen={onOpenCentral}
			onMenu={() => central && onMenu(central)}
		/>
	{/if}
	{#if error && central && error.key === central.key}
		<p class="error" role="alert">{error.text}</p>
	{/if}

	<div class="list" class:dragging={line !== null} bind:this={list} ontransitionend={place}>
		<i class="lit" bind:this={lit} aria-hidden="true"></i>
		{#each sections as section}
			{#if section.group}
				{@const group = section.group}
				<h2
					class="company-group folder-group"
					title={[group.folder, ...(group.folders ?? [])].join('\n')}
					oncontextmenu={(e) => {
						e.preventDefault();
						onGroupMenu?.(group);
					}}
				>
					<span>{group.label}</span>
					<button class="add" title={`Nova sessão em ${group.label}`} aria-label={`Nova sessão em ${group.label}`} onclick={() => onGroupNew?.(group)}>
						<svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true"><path d="M8 3v10M3 8h10" /></svg>
					</button>
				</h2>
			{:else if grouped || section.label}<h2 class="company-group">{section.label} <small>{section.count}</small></h2>{/if}
		{#each section.rows as s, i (s.key)}
			{@const state = stateOf(s)}
			{@const key = keyOf(keyOrder, s.key)}
			{#if removed?.formerPlace?.before === s.key}
				<p class="error receipt" role="status">{removed.text}</p>
			{/if}
			<div
				class="row"
				class:chosen={s.key === selectedKey}
				class:closed={!s.open}
				class:waiting={state.tone === 'waiting'}
				class:paused={state.tone === 'paused'}
				class:moving={line !== null && moving === s.key}
				data-key={s.key}
			>
				<button
					class="pick"
					title={state.text}
					aria-current={s.key === selectedKey ? 'true' : undefined}
					onclick={() => choose(s)}
					oncontextmenu={(e) => {
						e.preventDefault();
						onMenu(s);
					}}
					onpointerdown={(e) => !sectioned && press(e, i, s.key)}
					onpointermove={pull}
					onpointerup={release}
					onpointercancel={lose}
					onlostpointercapture={lose}
				>
					<i class="dot {state.tone}" aria-hidden="true"></i>
					<span class="name" title={s.title ? s.name : undefined}>{shownName(s)}</span>
					{#if key}<kbd>{key}</kbd>{/if}
					<span class="why"><span>{state.text}</span></span>
				</button>
				{#if error && error.key === s.key}
					<p class="error" role="alert">{error.text}</p>
				{/if}
			</div>
		{/each}
		{/each}
		{#if removed && !shown.some(s => s.key === removed.formerPlace?.before)}
			<p class="error receipt" role="status">{removed.text}</p>
		{/if}
		{#if line !== null}
			<i class="drop" style:top="{line}px" aria-hidden="true"></i>
		{/if}
		{#if !shown.length}
			<p class="empty">{emptyLine(profile, profiles)}</p>
		{/if}
		{#if resumable >= 2}
			<button class="word all" onclick={onResumeAll}>Retomar todas</button>
		{/if}
		{#if onNewGroup && !grouped}
			<button class="word all" onclick={onNewGroup}>Novo grupo</button>
		{/if}
		{#if elsewhere.length}
			<section class="group">
				<h2>Fora do argos</h2>
				{#each elsewhere as o (o.claude_session_id)}
					<div class="outside">
						<div class="still">
							<i class="dot {o.activity}" aria-hidden="true"></i>
							<span class="name">{outsideLabel(o)}</span>
						</div>
						<p class="where">{HOST_LABEL[o.host]}, {outsideState(o)}</p>
						<button class="word" onclick={() => onBring(o)}>Trazer para o argos</button>
					</div>
				{/each}
			</section>
		{/if}
		{#if error && error.key === null && !error.formerPlace}
			<p class="error" class:receipt={!!error.older} role={error.older ? 'status' : 'alert'}>{error.text}</p>
		{/if}
	</div>

	<footer>
		<button title={`Nova sessão (${keyName('new')})`} onclick={onNew}>
			<svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M8 3v10M3 8h10" /></svg>
			Nova sessão
		</button>
		<button title={ctrlKeys ? `Ver todas (${keyName('overview')})` : 'Ver todas (⌘⎋, ou pinça no trackpad)'} onclick={onOverview}>
			<svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
				<rect x="2" y="2" width="5" height="5" rx="1.3" />
				<rect x="9" y="2" width="5" height="5" rx="1.3" />
				<rect x="2" y="9" width="5" height="5" rx="1.3" />
				<rect x="9" y="9" width="5" height="5" rx="1.3" />
			</svg>
			Ver todas
		</button>
		{#if pausing}
			<button
				class="pause"
				class:on={pausing === 'resume'}
				title={pauseTip}
				aria-label={pausing === 'resume' ? RESUME_TIP : PAUSE_TIP}
				onclick={() => onPause?.()}
			>
				<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
					{#if pausing === 'resume'}
						<path class="fill" d="M5 3.2v9.6c0 .5.5.8.9.5l7-4.8a.6.6 0 0 0 0-1L5.9 2.7c-.4-.3-.9 0-.9.5z" />
					{:else}
						<rect class="fill" x="4" y="3" width="2.6" height="10" rx="1" />
						<rect class="fill" x="9.4" y="3" width="2.6" height="10" rx="1" />
					{/if}
				</svg>
			</button>
		{/if}
	</footer>
</nav>

<style lang="scss">
	.company-switch { display: flex; align-items: baseline; gap: 6px; padding: 4px 8px; color: var(--soft); }
	.company-switch button { background: none; border: 0; color: inherit; cursor: pointer; font: inherit; }
	.company-switch button.map { margin-left: auto; }
	.company-switch button.map:hover { color: var(--strong); }
	.company-switch button[aria-pressed="true"] { color: var(--strong); text-decoration: underline; text-underline-offset: 3px; }
	.company-group { margin: 12px 8px 4px; color: var(--strong); font: 16px var(--read-title); }
	.company-group small { display: block; color: var(--soft); font: 12px system-ui; }
	.folder-group { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
	.folder-group span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	.folder-group .add {
		flex: none;
		display: grid;
		place-items: center;
		width: 22px;
		height: 22px;
		padding: 0;
		border: 0;
		border-radius: 5px;
		background: none;
		color: var(--soft);
		cursor: pointer;
	}
	.folder-group .add:hover { background: rgb(255 255 255 / 0.07); color: var(--strong); }
	.folder-group .add path { fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; }

	.rail {
		display: flex;
		flex-direction: column;
		min-height: 0;
		padding: 0 10px;
		border-radius: 16px;
		background: linear-gradient(180deg, rgb(13 13 16 / 0.46), rgb(13 13 16 / 0.6));
		-webkit-backdrop-filter: blur(34px) saturate(1.35);
		backdrop-filter: blur(34px) saturate(1.35);
		box-shadow:
			inset 0 1px rgb(255 255 255 / 0.1),
			inset 0 0 0 1px rgb(255 255 255 / 0.045),
			0 24px 60px rgb(0 0 0 / 0.35);
	}

	// His choice in the settings (Aparência): the same veil with the sky sharp behind it, or no glass.
	// Without the blur the window keeps no blurred copy of what is behind the rail.
	.rail[data-glass='clear'],
	.rail[data-glass='none'] {
		-webkit-backdrop-filter: none;
		backdrop-filter: none;
	}

	.rail[data-glass='none'] {
		background: linear-gradient(180deg, #17181d, #131418);
	}

	// The three buttons of macOS sit here, on the glass.
	.lights {
		flex: none;
		height: 34px;
	}

	// With the system's frame (Windows, Linux) there are none: only a margin above the rail.
	.edge {
		flex: none;
		height: 10px;
	}

	.top {
		padding: 4px 6px 8px;
	}

	.notice {
		margin: 0 0 6px;
		font-size: 13.5px;
		line-height: 1.45;
		color: var(--soft);
	}


	// The profile shown is the rail's title; its menu lies over the plate and the list. The space under
	// it is no one's (his report of 12/11: a click meant for the title landed on the central's plate).
	.profiles {
		position: relative;
		z-index: 4;
		flex: none;
		margin: 2px 0 18px;
	}

	// As wide as its word: the title's hit area is the box the hover shows, and nothing past it.
	.title {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		max-width: 100%;
		margin-left: -2px;
		padding: 4px 8px;
		background: none;
		border: 0;
		border-radius: 8px;
		font-family: var(--read-title);
		font-size: 21px;
		font-weight: 500;
		line-height: 1.3;
		color: var(--strong);
		cursor: pointer;
		transition: background 0.12s;

		&:hover,
		&.open {
			background: rgb(255 255 255 / 0.07);
		}

		// Not `.word`: that is the window's word button, small and underlined (`app.scss`).
		.current {
			min-width: 0;
			overflow: hidden;
			text-overflow: ellipsis;
			white-space: nowrap;
		}

		&:focus-visible {
			outline: 2px solid rgb(147 203 194 / 0.7);
			outline-offset: 1px;
		}
	}

	.chevron {
		flex: none;
		margin-top: 3px;
		fill: none;
		stroke: var(--soft);
		stroke-width: 1.6;
		stroke-linecap: round;
		stroke-linejoin: round;
		transition:
			stroke 0.14s,
			transform 0.2s var(--out);

		.title:hover &,
		.title.open & {
			stroke: var(--strong);
		}

		.title.open & {
			transform: rotate(180deg);
		}
	}

	.mark {
		flex: none;
		display: inline-block;
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: var(--call);
	}

	.menu {
		position: absolute;
		top: calc(100% + 6px);
		left: -2px;
		right: -2px;
		display: flex;
		flex-direction: column;
		gap: 2px;
		padding: 5px;
		border-radius: 12px;
		// Opaque: at 0.97 the central's plate under it still read through.
		background: #24221f;
		box-shadow:
			inset 0 0 0 1px rgb(255 255 255 / 0.08),
			0 18px 40px rgb(0 0 0 / 0.45);
		transform-origin: top;
		animation: drop 0.16s var(--out);

		&:focus {
			outline: none;
		}
	}

	@keyframes drop {
		from {
			opacity: 0;
			transform: translateY(-4px);
		}
	}

	.item {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		min-height: 34px;
		padding: 7px 8px;
		background: none;
		border: 0;
		border-radius: 8px;
		text-align: left;
		font-size: 14px;
		color: var(--ink);
		cursor: pointer;
		transition: background 0.12s;

		&.on {
			background: rgb(255 255 255 / 0.06);
		}

		&:hover,
		&:focus-visible {
			background: rgb(255 255 255 / 0.09);
			outline: none;
		}

		.check {
			flex: none;
			display: inline-flex;
			width: 14px;
			height: 14px;
		}

		svg {
			fill: none;
			stroke: var(--strong);
			stroke-width: 1.6;
			stroke-linecap: round;
			stroke-linejoin: round;
		}

		.label {
			min-width: 0;
			overflow: hidden;
			text-overflow: ellipsis;
			white-space: nowrap;
		}

		&.on .label {
			color: var(--strong);
		}

		&.prepared .label {
			color: var(--faint);
		}

		&.new .label {
			color: var(--soft);
		}

		.count {
			flex: none;
			margin-left: auto;
			font-size: 12.5px;
			color: var(--faint);
		}

		kbd {
			flex: none;
			margin-left: 6px;
		}
	}

	// Under the profiles, the key that goes to the next one; not an item, the arrows pass it by.
	.next {
		margin: 3px 0 0;
		padding: 7px 8px 3px;
		border-top: 1px solid rgb(255 255 255 / 0.07);
		font-size: 12px;
		color: var(--faint);
	}

	@media (prefers-reduced-motion: reduce) {
		.menu {
			animation: none;
		}

		.chevron {
			transition: none;
		}
	}

	.list {
		position: relative;
		flex: 1;
		min-height: 0;
		margin-top: 12px;
		overflow-y: auto;
		scrollbar-width: none;

		&::-webkit-scrollbar {
			display: none;
		}

		&.dragging {
			cursor: grabbing;
			user-select: none;
		}
	}

	.lit {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		border-radius: 10px;
		background: rgb(255 255 255 / 0.1);
		box-shadow: inset 0 1px rgb(255 255 255 / 0.09);
		opacity: 0;
		pointer-events: none;
		transition: opacity 0.2s;
	}

	.drop {
		position: absolute;
		left: 8px;
		right: 8px;
		height: 2px;
		margin-top: -1px;
		background: var(--work);
		pointer-events: none;
	}

	.empty {
		margin: 0;
		padding: 8px 12px;
		font-size: 14px;
		line-height: 1.45;
		color: var(--soft);
	}

	.all {
		display: block;
		margin: 12px 0 0 12px;
		font-size: 13.5px;
	}

	.group {
		margin: 20px 0 8px;
		padding: 0 12px;
	}

	h2 {
		margin: 0 0 6px;
		font-size: 13px;
		font-weight: 600;
		color: var(--soft);
	}

	.outside {
		padding: 4px 0 8px;
	}

	.still {
		display: flex;
		align-items: center;
		gap: 11px;
	}

	.where {
		margin: 2px 0 2px 19px;
		font-size: 13.5px;
		line-height: 1.4;
		color: var(--soft);
	}

	.outside .word {
		margin-left: 19px;
	}

	.row {
		position: relative;
		border-radius: 10px;
		transition: background 0.14s;

		&:hover {
			background: rgb(255 255 255 / 0.03);
		}

		&.moving {
			opacity: 0.5;
		}
	}

	.pick {
		display: grid;
		grid-template-columns: 8px minmax(0, 1fr) auto;
		grid-template-areas:
			'dot name key'
			'. why why';
		column-gap: 11px;
		align-items: center;
		width: 100%;
		padding: 8px 12px;
		background: none;
		border: 0;
		border-radius: 10px;
		text-align: left;
		cursor: pointer;

		&:focus-visible {
			outline: 2px solid rgb(147 203 194 / 0.7);
			outline-offset: -2px;
		}

		.dot {
			grid-area: dot;
		}

		kbd {
			grid-area: key;
			opacity: 0;
			transition: opacity 0.14s;
		}

		&:hover kbd,
		&:focus-visible kbd {
			opacity: 1;
		}
	}

	.name {
		grid-area: name;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 16.5px;
		font-weight: 500;
		line-height: 1.5;
		color: #ded8cb;
		transition: color 0.16s;
	}

	.chosen .name {
		font-weight: 600;
		color: var(--strong);
	}

	.closed .name {
		color: var(--soft);
	}

	.why {
		grid-area: why;
		display: grid;
		grid-template-rows: 0fr;
		transition: grid-template-rows 0.36s var(--out);

		> span {
			overflow: hidden;
			font-size: 14px;
			line-height: 1.4;
			color: var(--wait);
		}
	}

	.waiting .why,
	.paused .why {
		grid-template-rows: 1fr;
	}

	// In the pause the seal stands where the state goes, in gold, and the name steps back. It is
	// there at once, as the pause is: no row opens slowly under a click that froze them all.
	.paused .why {
		transition: none;
	}

	.paused .why > span {
		color: var(--gold);
	}

	.paused:not(.chosen) .name {
		color: var(--soft);
	}

	// The pause, at the top of the rail in every profile: gold while it holds, the color of work as
	// the sessions come back.
	.band {
		flex: none;
		margin: 0 0 12px;
		padding: 10px 12px 11px;
		border-radius: 10px;
		background: rgb(227 201 141 / 0.08);
		box-shadow: inset 0 0 0 1px rgb(227 201 141 / 0.22);

		p {
			margin: 0;
			font-size: 13.5px;
			line-height: 1.4;
			color: var(--ink);
		}

		b {
			font-weight: 600;
			color: var(--gold);
		}

		button {
			display: flex;
			align-items: center;
			gap: 6px;
			margin-top: 8px;
			padding: 4px 9px 4px 7px;
			background: rgb(255 255 255 / 0.07);
			border: 0;
			border-radius: 7px;
			font-size: 13.5px;
			font-weight: 600;
			color: var(--strong);
			cursor: pointer;
			transition: background 0.14s;

			&:hover,
			&:focus-visible {
				background: rgb(255 255 255 / 0.12);
				outline: none;
			}
		}

		&.going {
			background: rgb(147 203 194 / 0.07);
			box-shadow: inset 0 0 0 1px rgb(147 203 194 / 0.2);

			b {
				color: var(--work);
			}
		}
	}

	svg .fill {
		fill: currentColor;
		stroke: none;
	}

	.error {
		margin: 8px 12px;
		font-size: 13.5px;
		line-height: 1.45;
		color: var(--danger);
	}

	.receipt { color: inherit; }

	// Nova sessão, Ver todas and, at the right, the pause's icon: three words would not fit the 272 px.
	// Its auto margin takes the free space first; with no pause, the two words stand at the two ends.
	footer {
		flex: none;
		display: flex;
		justify-content: space-between;
		gap: 4px;
		margin-top: 6px;
		padding: 10px 2px 8px;
		border-top: 1px solid rgb(255 255 255 / 0.08);

		button {
			display: flex;
			align-items: center;
			gap: 6px;
			padding: 5px 6px;
			white-space: nowrap;
			background: none;
			border: 0;
			border-radius: 8px;
			font-size: 13.5px;
			font-weight: 550;
			color: #bdb7aa;
			cursor: pointer;
			transition:
				color 0.14s,
				background 0.14s;

			&:hover,
			&:focus-visible {
				color: var(--strong);
				background: rgb(255 255 255 / 0.05);
				outline: none;
			}
		}

		svg {
			fill: none;
			stroke: currentColor;
			stroke-width: 1.4;
			stroke-linecap: round;
		}

		.pause {
			margin-left: auto;
			padding: 5px 7px;

			&.on {
				color: var(--gold);
				background: rgb(227 201 141 / 0.1);
			}

			&.on:hover,
			&.on:focus-visible {
				background: rgb(227 201 141 / 0.16);
			}
		}
	}
</style>
