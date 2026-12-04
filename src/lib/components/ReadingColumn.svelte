<script lang="ts">
	// The reading column: one iframe that changes its src, or a line when there is nothing to read
	// here; the lens it shows is chosen on the sheet's header, and the chosen session's tabs are a
	// row on top of it (ColumnTabs), there only while it has one. Whether the duck-os answers is
	// asked every 10 s, so the reading comes back by itself when it is up again. The page in the
	// frame talks to it by message: only that frame, from the duck-os, is heard, and a link it hands
	// over goes through the same rule as a Cmd+click. A card's command for a row's shell is heard
	// only for his click in the page (`click`): the frame focused, the window in front, a gesture of
	// his and the pointer over the frame; while its line is on its way, the keys wait in the
	// column's holder, out of the page. It moves his keys only with no key or click of his on the
	// window in the 6 s before it was heard, or with his pointer come onto the page since the last
	// one, and none on its way (`quietBefore`), when that gesture can only be his click in the page.
	//
	// A page that says its turns and where it stands (`reading`, for the spine) scrolls as one with
	// the chosen terminal (`sync.ts`): the one under the pointer leads. Only the Conversa said them,
	// and it left the column on 06/11, so today the spine draws no tick and nothing syncs. Another
	// page, or none, starts the reading over. Any page passes on a pinch made over it, which never
	// reaches the window by itself.
	//
	// The Terminal lens is each row's shell (ColumnTerminal), mounted for the window's whole life
	// under every lens, so a row's xterm and its scrollback stay when he looks elsewhere; only the
	// Terminal shows it. It is the background process's, so it never waits for the duck-os.
	//
	// A picture in a tab (his idea of 23/11) is not the duck-os's either: the window draws it
	// (ColumnPicture) from the bytes the shell reads, in the place of the frame. Nor, since 25/11,
	// is the Panorama (ColumnPanorama): the shell reads the duck-os, the core builds the day.
	import { onMount } from 'svelte';

	import ColumnPanorama from '$lib/components/ColumnPanorama.svelte';
	import ColumnVolta from '$lib/components/ColumnVolta.svelte';
	import ColumnToday from '$lib/components/ColumnToday.svelte';
	import type { Today } from '$lib/today';
	import type { QueueView } from '$lib/queue';
	import ColumnQueue from '$lib/components/ColumnQueue.svelte';
	import ColumnNote from '$lib/components/ColumnNote.svelte';
	import ColumnPicture from '$lib/components/ColumnPicture.svelte';
	import ColumnTabs from '$lib/components/ColumnTabs.svelte';
	import ColumnTerminal from '$lib/components/ColumnTerminal.svelte';
	import {
		NO_READING,
		columnContent,
		noteOnScreen,
		pictureOnScreen,
		hearFrame,
		pointerWatch,
		tellPage,
		type AnswerResult,
		type CardTake,
		type FrameClick,
		type GesturePhase,
		type PageReading,
		type RailConversation
	} from '$lib/column';
	import type { Link } from '$lib/links';
	import { TERMINAL_BUSY } from '$lib/shell';
	import type { SessionsStore } from '$lib/stores/sessions';
	import { JOINT_SCROLL, createSync, type Side, type TerminalPort } from '$lib/sync';
	import type { ColumnDocument, SessionTabs, View } from '$lib/tabs';
	import type { Transport } from '$lib/transport';
	import type { ProfileView, SessionView } from '$lib/types';
	import type { PendingItem } from '$lib/pending';
	import type { PanoramaRail } from '$lib/panorama';
	import type { Volta } from '$lib/volta';
	import type { BoardView } from '$lib/board';
	import PendingList from './PendingList.svelte';
	import type { Take } from '$lib/commandView';

	interface Props {
		store: SessionsStore;
		transport: Transport;
		view: View;
		/** The store's rows, as argosd sent them: the shell reads a new array as a new list. */
		sessions: SessionView[];
		/** The chosen session. */
		session: SessionView | null;
		attachTick: number;
		home: string;
		/** The profile the rail shows. */
		profile: string;
		/** The chosen session's tabs, and the one on screen (null while a lens shows). */
		tabs: SessionTabs;
		document: ColumnDocument | null;
		/** What the reading page told of its turns and where it stands; none with no such page. */
		reading?: PageReading;
		/** The chosen session's terminal, which scrolls with the reading. */
		terminal: () => TerminalPort | null;
		/** A link clicked in the frame's page. */
		onLink: (link: Link) => void;
		/** A link of the shell that goes to the reading column. */
		onRead: (path: string) => void;
		onShown: (path: string, title: string) => void;
		/** A note the shell will not read for the window: the duck-os page shows it. */
		onElsewhere?: (path: string) => void;
		onShowTab: (id: number) => void;
		onCloseTab: (id: number) => void;
		/** A conversation the page asks for: whether a session here holds it. */
		onSession: (id: string) => boolean;
		/** The conversations the page may list. */
		onSessions: () => RailConversation[];
		/** His answer to a decision a session asked: whether it is now in that session's input. */
		onAnswer: (id: string, text: string) => AnswerResult;
		/** The Pendências do Argos are on screen, with these requests; `pendingOld` an argosd before them. */
		argosPending?: boolean;
		/**
		 * No duck-os on this Mac (it never answered since the window opened): the Pendências lens of
		 * the switch is the Argos's own (spec §4.3, after slice 1).
		 */
		argosLens?: boolean;
		/** The terminal's word of a command in the Pendências do Argos. */
		onPendingTake?: Take;
		/** The rail for the Panorama's rule (`railOf`): rows, conversations, sectors and the words that name them. */
		panoramaRail?: PanoramaRail;
		/** The row the Panorama asks the argosd's list by, for a profile on the Argos (`argosRowOf`). */
		panoramaArgos?: string | null;
		/** The Volta argosd last sent, with its profile (the store's `volta`). */
		volta?: { profile: string; volta: Volta } | null;
		/** The board of the fronts argosd last sent, with its profile (the store's `board`). */
		board?: { profile: string; view: BoardView } | null;
		/** The profiles of the table, for where each takes his Pendências from. */
		profiles?: ProfileView[];
		/** The background process does not keep the book of his asks yet. */
		voltaOld?: boolean;
		/** The Hoje argosd last sent, with its profile (the store's `today`). */
		today?: { profile: string; today: Today } | null;
		/** The background process does not build the Hoje yet. */
		todayOld?: boolean;
		/** The work queue argosd last sent (the store's `queue`). */
		queue?: QueueView | null;
		/** The background process does not keep the queue yet. */
		queueOld?: boolean;
		/** When he last typed in each row of the rail's profile (`inputMark`). */
		voltaMark?: string;
		/** A click on an item of the Volta: its row is chosen, as a rail click. */
		onSelectRow?: (key: string) => void;
		pendingItems?: PendingItem[];
		/** Every other row's of its profile (`Pending::view`), and a row's name on the rail. */
		pendingElsewhere?: PendingItem[];
		pendingNameOf?: (key: string) => string | null;
		/** The fold "Saiu porque foi feito" of its profile. */
		pendingCleared?: PendingItem[];
		/** A row whose session is closed, for "De sessões encerradas". */
		pendingEndedOf?: (key: string) => boolean;
		pendingOld?: boolean;
		/** The column can take a command now, as the terminal's word can (the page's `shellCan`); none by default. */
		takes?: boolean;
		/** A card's command to the shell of the row that holds its conversation; refused by default. */
		onTake?: (id: string, command: string) => Promise<CardTake>;
		/** A pinch over the page, as the window's own would be. */
		onGesture: (phase: GesturePhase, scale: number) => void;
		onPinchWheel: (deltaY: number) => void;
		/** Each answer of the duck-os, for the page to know whether the column takes its width. */
		onDuckos?: (up: boolean) => void;
	}

	let {
		store,
		transport,
		view,
		sessions,
		session,
		attachTick,
		home,
		profile,
		tabs,
		document,
		reading = $bindable(NO_READING),
		terminal,
		onLink,
		onRead,
		onShown,
		onElsewhere = () => {},
		onShowTab,
		onCloseTab,
		onSession,
		onSessions,
		onAnswer,
		takes = false,
		onTake = async () => ({ result: 'refused' }),
		onGesture,
		onPinchWheel,
		onDuckos,
		argosPending = false,
		argosLens = false,
		onPendingTake,
		panoramaRail = { rows: [], lines_known: false, lines_refused: null },
		panoramaArgos = null,
		volta = null,
		board = null,
		profiles = [],
		voltaOld = false,
		voltaMark = '',
		today = null,
		todayOld = false,
		queue = null,
		queueOld = false,
		onSelectRow = () => {},
		pendingItems = [],
		pendingElsewhere = [],
		pendingCleared = [],
		pendingNameOf = () => null,
		pendingEndedOf = () => false,
		pendingOld = false
	}: Props = $props();

	const DUCKOS_POLL_MS = 10_000;
	/**
	 * The inputs of his that may turn the window's activation on: the presses and their releases, and
	 * text that reaches the window with no key (dictation, the emoji viewer, Colar from the menu).
	 */
	const OWN_INPUTS = [
		'keydown',
		'keyup',
		'pointerdown',
		'pointerup',
		'mousedown',
		'mouseup',
		'click',
		'touchend',
		'beforeinput',
		'input',
		'paste',
		'cut',
		'copy',
		'compositionend',
		'contextmenu'
	] as const;
	/** The shell reads notes for the window (the native tab); one of before leaves them to the duck-os. */
	const native = $derived(!!transport.document);
	/** null until the first answer, so a duck-os that is up never flashes as down. */
	let duckosUp: boolean | null = $state(null);
	// The Terminal is not the duck-os's: it shows before the duck-os first answers too.
	const content = $derived(
		argosPending || (argosLens && view === 'reading')
			? { kind: 'pending' as const }
			: duckosUp === null &&
				  view !== 'terminal' &&
				  view !== 'volta' &&
				  view !== 'today' &&
				  view !== 'queue' &&
				  !pictureOnScreen(view, document) &&
				  !noteOnScreen(view, document, native)
				? null
				: columnContent(view, session, !!duckosUp, document, profile, native)
	);
	let frame: HTMLIFrameElement | undefined = $state();
	/** The Terminal is on screen, the row's shell or the line of no row chosen. */
	const shell = $derived(content?.kind === 'shell');
	let shellPane: ColumnTerminal | undefined = $state();

	/** The chosen row's shell takes the keys: only while it is on screen, never under an inert window. */
	export function focusShell() {
		if (shell) shellPane?.focus();
	}

	/**
	 * A command to the prompt of a row's shell, never run (`ColumnTerminal`'s take): null once
	 * placed, or the refusal's phrase, which the shell's pane says too unless the take is `quiet`
	 * (a card's, which says its own). It never rejects.
	 */
	export function take(key: string, text: string, quiet = false): Promise<string | null> {
		return shellPane ? shellPane.take(key, text, quiet) : Promise.resolve(TERMINAL_BUSY);
	}

	/** Where his pointer and his own input were (`pointerWatch`): the frame's entries, and his keys and clicks on the window. */
	const watch = pointerWatch();

	/**
	 * What the window reads of his click in the page, now (`FrameClick`): the frame has the DOM
	 * focus, the Argos window is in front (with him in another app, the focus left in the frame says
	 * nothing of him), a gesture of his just happened, and the pointer is over the frame. A missing
	 * `userActivation` reads as no gesture.
	 */
	function click(): FrameClick {
		const activation = (navigator as Navigator & { userActivation?: { isActive: boolean } }).userActivation;
		return {
			focused: !!frame && window.document.activeElement === frame,
			front: window.document.hasFocus(),
			active: activation?.isActive === true,
			over: watch.over(frame)
		};
	}

	/** The moment, on the watch's monotonic clock, a card's take is heard. */
	export function heardAt(): number {
		return watch.now();
	}

	/**
	 * Whether his last key or click on the window came `OWN_INPUT_SPAN` or more before `heard`, or his
	 * pointer crossed onto the page since it (`pointerWatch`), read now: then the gesture that let a
	 * card's take in can only be his click in the page, and the take may move his keys. An input of
	 * his after `heard` fails it.
	 */
	export function quietBefore(heard: number): boolean {
		return watch.quietBefore(heard);
	}

	/**
	 * The element that keeps the keys while a card's line is on its way (`hold`): in the column,
	 * out of the page, out of sight, and it types nowhere. The window cannot see what he types
	 * inside the page, so the keys never stay there while a landing may come.
	 */
	let holder: HTMLElement | undefined = $state();
	/** How many holds there were: a later one (his click on another card) makes an earlier one stale. */
	let holds = 0;

	/** Takes the keys out of the page to the holder, and says which hold this is. */
	export function hold(): number {
		holds += 1;
		holder?.focus();
		return holds;
	}

	/**
	 * Whether that hold still has the keys: the last one, with the holder still focused. A click of
	 * his anywhere, in the page or in the window, takes the focus from it.
	 */
	export function holding(hold: number): boolean {
		return hold === holds && !!holder && window.document.activeElement === holder;
	}

	/** The keys back to the page; false when there is no page to give them to. */
	export function release(): boolean {
		if (!frame) return false;
		frame.focus();
		return true;
	}

	// With the joint scroll off, the sync sees no terminal: neither pane follows the other.
	const sync = createSync({
		terminal: () => (JOINT_SCROLL ? terminal() : null),
		scrollPage: (top) => tellPage(frame?.contentWindow, { kind: 'scroll', top })
	});

	// A new address is another page: what the last one said is not this one's.
	const address = $derived(content?.kind === 'frame' ? content.url : null);
	$effect(() => {
		void address;
		reading = NO_READING;
		sync.reset();
	});

	/** Takes the reading to a turn, under its sticky top; the terminal follows it there. */
	export function go(id: string) {
		tellPage(frame?.contentWindow, { kind: 'go', id });
		sync.went();
	}

	/** The pointer came over a pane: that one leads the scroll. */
	export function lead(side: Side) {
		sync.lead(side);
	}

	/** The chosen terminal scrolled. */
	export function terminalScrolled() {
		sync.terminalScrolled();
	}

	onMount(() => {
		let alive = true;
		const probe = async () => {
			const up = await transport.duckosUp();
			if (!alive) return;
			duckosUp = up;
			onDuckos?.(up);
		};
		void probe();
		const timer = setInterval(probe, DUCKOS_POLL_MS);
		const hear = (e: MessageEvent) =>
			hearFrame(e, frame?.contentWindow, {
				link: onLink,
				shown: onShown,
				session: onSession,
				sessions: onSessions,
				answer: onAnswer,
				takes: () => takes,
				take: onTake,
				click,
				turns: (turns, height) => {
					reading = { ...reading, turns, height };
					sync.turns(turns, height);
				},
				view: (at) => {
					reading = { ...reading, view: at };
					sync.view(at);
				},
				gesture: onGesture,
				pinchWheel: onPinchWheel
			});
		window.addEventListener('message', hear);
		// Every key and click of his the window gets, before anyone else can stop it: each one turns
		// the window's activation on for 5 s, and a gesture then may be that one, not a click in the page.
		const own = (e: Event) => watch.input(e);
		for (const kind of OWN_INPUTS) window.addEventListener(kind, own, true);
		// His moves, for an entry onto the page that is his crossing, not a frame coming under a still pointer.
		const moving = (e: PointerEvent) => watch.move(e);
		window.addEventListener('pointermove', moving, true);
		return () => {
			alive = false;
			clearInterval(timer);
			window.removeEventListener('message', hear);
			for (const kind of OWN_INPUTS) window.removeEventListener(kind, own, true);
			window.removeEventListener('pointermove', moving, true);
		};
	});
</script>

<section class="column" aria-label="Leitura">
	{#if tabs.list.length}
		<ColumnTabs {tabs} onScreen={document?.id ?? null} onShow={onShowTab} onClose={onCloseTab} />
	{/if}
	<div class="body">
		<!-- The keys wait here, typing nowhere, while a card's line is on its way (`hold`). -->
		<div class="holder" tabindex="-1" bind:this={holder}></div>
		{#if content?.kind === 'frame'}
			<!-- The pointer over the page says which pane leads the scroll, and whether a card's take may be his click: nothing to do by keyboard. -->
			<!-- svelte-ignore a11y_no_static_element_interactions -->
			<iframe
				bind:this={frame}
				src={content.url}
				title="Leitura do duck-os"
				referrerpolicy="no-referrer"
				allow="clipboard-write"
				onpointerenter={(e) => {
					watch.enter(e.currentTarget, e.currentTarget.getBoundingClientRect());
					sync.lead('column');
				}}
				onpointerleave={(e) => watch.leave(e.currentTarget)}
			></iframe>
		{:else if content?.kind === 'line'}
			<p class="line">{content.text}</p>
		{:else if content?.kind === 'picture'}
			<!-- One drawing per picture: another tab's is another component, with nothing of this one's. -->
			{#key content.path}
				<ColumnPicture
					path={content.path}
					cwd={session?.cwd ?? home}
					folders={session?.folders ?? []}
					{transport}
					{onLink}
				/>
			{/key}
		{:else if content?.kind === 'note'}
			{@const notePath = content.path}
			<!-- One drawing per note: another tab's is another component, with nothing of this one's. -->
			{#key notePath}
				<ColumnNote
					path={notePath}
					cwd={session?.cwd ?? home}
					folders={session?.folders ?? []}
					{transport}
					{onLink}
					onTitle={(title) => onShown(notePath, title)}
					onElsewhere={() => onElsewhere(notePath)}
				/>
			{/key}
		{:else if content?.kind === 'panorama'}
			<!-- One per profile: another profile's day never shows under this one while it reads. -->
			{#key content.profile}
				<ColumnPanorama
					profile={content.profile}
					{transport}
					rail={panoramaRail}
					argos={panoramaArgos}
					{takes}
					onTake={onPendingTake}
					board={board && board.profile === content.profile ? board.view : null}
					pending={profiles.find((p) => p.id === content.profile)?.pending ?? null}
					askBoard={(open) => (content.profile ? store.listBoard(content.profile, open) : Promise.resolve(null))}
				/>
			{/key}
		{:else if content?.kind === 'volta'}
			{@const voltaProfile = content.profile}
			<!-- One per profile: another profile's book never shows under this one while it reads.
			     Without a profile (no table), argosd answers with its default, which is the only one. -->
			{#key voltaProfile}
				<ColumnVolta
					volta={volta && (voltaProfile === null || volta.profile === voltaProfile) ? volta.volta : null}
					old={voltaOld}
					mark={voltaMark}
					ask={() => store.listVolta(voltaProfile)}
					onSelect={onSelectRow}
				/>
			{/key}
		{:else if content?.kind === 'today'}
			{@const todayProfile = content.profile}
			<!-- One per profile, as the Volta: another profile's day never shows under this one. -->
			{#key todayProfile}
				<ColumnToday
					today={today && (todayProfile === null || today.profile === todayProfile) ? today.today : null}
					old={todayOld}
					ask={() => store.listToday(todayProfile)}
					see={(at) => store.seeToday(todayProfile, at)}
					keep={(id) => store.keepToday(id)}
					onSelect={onSelectRow}
				/>
			{/key}
		{:else if content?.kind === 'queue'}
			<ColumnQueue {queue} old={queueOld} ask={() => store.listQueue()} />
		{:else if content?.kind === 'pending'}
			<PendingList
				items={pendingItems}
				old={pendingOld}
				onRemove={(id) => store.pendingRemove(id)}
				onSeparate={(id) => store.pendingSeparate(id)}
				onRestore={(id) => store.pendingRestore(id)}
				{takes}
				onTake={onPendingTake}
				{onAnswer}
				elsewhere={pendingElsewhere}
				nameOf={pendingNameOf}
				endedOf={pendingEndedOf}
				cleared={pendingCleared}
				onClear={(ids) => store.pendingClear(ids)}
			/>
		{/if}
		<div class="shell-pane" class:shown={shell}>
			<ColumnTerminal
				bind:this={shellPane}
				{store}
				{transport}
				{sessions}
				selectedKey={session?.key ?? null}
				shown={shell}
				{attachTick}
				{home}
				{onRead}
			/>
		</div>
	</div>
</section>

<style lang="scss">
	.column {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
	}

	.body {
		position: relative;
		flex: 1;
		min-height: 0;
	}

	// Out of sight and of the layout, with no focus ring, and never under the pointer; still a
	// box that can take the focus, which `display: none` or `visibility: hidden` would not be.
	.holder {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		outline: none;
		pointer-events: none;
	}

	iframe {
		display: block;
		width: 100%;
		height: 100%;
		border: 0;
		background: var(--sheet);
	}

	// Over the frame, at the body's size: the shell's section needs a definite height. Hidden, it
	// keeps its size, so an xterm made or fitted under another lens has the column's. The chosen
	// row's xterm is visible only while `shown` (ColumnTerminal), so nothing shows through.
	.shell-pane {
		position: absolute;
		inset: 0;
		visibility: hidden;

		&.shown {
			visibility: visible;
		}
	}

	.line {
		max-width: 460px;
		margin: 0;
		padding: 64px 32px 0;
		font-size: 17px;
		line-height: 1.55;
		color: var(--soft);
	}
</style>
