<script lang="ts">
	// Screen A (spec §8.8), with the terminal beside the rail and the reading column after it (his
	// call of 29/10). Choosing a session changes the terminal and the reading together; the one left
	// behind keeps running in the background process. The keys have one owner (`keyboard.ts`): the
	// chosen session's terminal, or the row's shell under the column's Terminal.
	import '@fontsource-variable/literata/opsz.css';
	import '@fontsource-variable/newsreader/opsz.css';
	import '../app.scss';

	import { loadEdition } from '$lib/platform';
	import { onMount, tick, untrack } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import { listen } from '@tauri-apps/api/event';
	import { Menu } from '@tauri-apps/api/menu';
	import { homeDir } from '@tauri-apps/api/path';
	import { getCurrentWebview } from '@tauri-apps/api/webview';

	import BringSession from '$lib/components/BringSession.svelte';
	import { NO_ANSWER } from '$lib/components/ColumnTerminal.svelte';
	import Confirm from '$lib/components/Confirm.svelte';
	import CompanyAsk from '$lib/components/CompanyAsk.svelte';
	import { otherProfile } from '$lib/companyAsk';
	import DropNotice from '$lib/components/DropNotice.svelte';
	import NewProfile from '$lib/components/NewProfile.svelte';
	import NewSession from '$lib/components/NewSession.svelte';
	import GroupDialog from '$lib/components/GroupDialog.svelte';
	import CompanyMap from '$lib/components/CompanyMap.svelte';
	import Overview from '$lib/components/Overview.svelte';
	import ReadingColumn from '$lib/components/ReadingColumn.svelte';
	import Rail from '$lib/components/Rail.svelte';
	import SheetHeader from '$lib/components/SheetHeader.svelte';
	import Sky from '$lib/components/Sky.svelte';
	import Spine from '$lib/components/Spine.svelte';
	import RenameSession from '$lib/components/RenameSession.svelte';
	import Terminals from '$lib/components/Terminals.svelte';
	import {
		argosLensOf,
		argosRowOf,
		columnShown,
		pictureOnScreen,
		NO_READING,
		OLD_DAEMON,
		placeAnswer,
		railConversations,
		takeResult,
		takeRow,
		type AnswerResult,
		type CardTake,
		type PageReading
	} from '$lib/column';
	import { assignmentOptions, centralRail, railGroups } from '$lib/companyRail';
	import { groupSections } from '$lib/groupRail';
	import { railOf } from '$lib/panorama';
	import { afterDrop, dropNotice } from '$lib/drop';
	import {
		SESSION_KEY_EVENT,
		freshPress,
		keepsEscape,
		keyAction,
		menuKeyAction,
		pressOnce,
		type KeyAction
	} from '$lib/keys';
	import { actMove, hiddenMove, keyboardAfter, keyboardOwner, type Keyboard, type KeyboardMove } from '$lib/keyboard';
	import { DEFAULT_LAYOUT, loadLayout, railShown, saveLayout, shareOf, type Layout } from '$lib/layout';
	import { RUNNING, takeText, TERMINAL_BUSY } from '$lib/shell';
	import { JOINT_SCROLL, fullScreenLine } from '$lib/sync';
	import { NO_TABS, onScreen, type Lens, type View } from '$lib/tabs';
	import { inputMark } from '$lib/volta';
	import { proposedFolder } from '$lib/newSession';
	import { pauseAction } from '$lib/pause';
	import { sessionEnded } from '$lib/pendingList';
	import {
		afterDismiss,
	dismissNote,
	olderAnswer,
	olderNote,
	type RailNotice,
		centralNotice,
		endMessage,
		moveTarget,
		outsideRows,
		profileLabel,
		railRows,
		rowActions,
		waitingCount,
		type RowAction
	} from '$lib/rail';
	import { createSessionsStore } from '$lib/stores/sessions';
	import { tauriTransport } from '$lib/transport';
	import type { Link } from '$lib/links';
	import type { Group, OutsideView, SessionView } from '$lib/types';

	const transport = tauriTransport();
	const store = createSessionsStore(transport);

	const profile = $derived($store.profile);
	const sessions = $derived($store.sessions);
	const connected = $derived($store.connected);
	const map = $derived($store.company?.profile === profile ? $store.company.map : null);
	let companyModes = $state<Record<string, boolean>>({});
	const grouped = $derived(!!map && !!companyModes[profile]);
	const stateLines = $derived($store.company?.profile === profile ? $store.company.lines : {});
	const powered = $derived($store.company?.profile === profile ? $store.company.on : []);
	// The company map lies over the window, as Ver todas does; only a profile with a company has one.
	let mapWanted = $state(false);
	const mapOpen = $derived(mapWanted && !!map);
	$effect(() => {
		// A company that went away (another profile, a structure taken out) leaves no map behind.
		if (mapWanted && !map) untrack(() => closeMap());
	});
	const rows = $derived(railRows(sessions, profile));
	// The Central view with a company lists fewer rows (his yes of 24/11); the Empresa view all.
	const groups = $derived(
		grouped && map
			? railGroups(rows, map)
			: groupSections(centralRail(rows, map, $store.selectedKey), $store.groups, profile)
	);
	/** The rows as the rail shows them, the central first: what Cmd+1…9 counts. */
	const ordered = $derived([...rows.filter(r => r.central), ...groups.flatMap(g => g.rows)]);
	// Coalesce rail snapshots during a read. Switching the view itself never requests anything.
	let readingCompany = false;
	let wantedProfile: string | null = null;
	/** The last company read argosd refused, by profile: the Panorama says it in place of the counts. */
	let companyRefused = $state<{ profile: string; why: string } | null>(null);
	async function refreshCompany(id: string) {
		wantedProfile = id;
		if (readingCompany) return;
		readingCompany = true;
		try {
			while (wantedProfile !== null) {
				const next: string = wantedProfile;
				wantedProfile = null;
				const reply = await transport.request({ op: 'company', profile: next });
				companyRefused = reply.error ? { profile: next, why: reply.error } : null;
			}
		} finally { readingCompany = false; }
	}
	$effect(() => {
		void sessions;
		if (connected) void refreshCompany(profile);
	});
	// Each connection tells argosd this window shows his ok for a company action (`confirm`); an
	// argosd of before the confirmations refuses, and none come.
	$effect(() => {
		if (connected) void transport.request({ op: 'confirm_listen' });
	});

	let home = $state('');
	let terminals: Terminals | undefined = $state();
	let overview: Overview | undefined = $state();
	let windowElement: HTMLElement | undefined = $state();
	let column: ReadingColumn | undefined = $state();
	/** What the reading page told, for the spine. */
	let reading: PageReading = $state(NO_READING);
	let sheet: HTMLElement | undefined = $state();
	let railElement: HTMLElement | undefined = $state();
	type Dialog =
		| { kind: 'new'; folder: string; folders: string[]; name?: string }
		| { kind: 'new-profile' }
		| { kind: 'rename'; session: SessionView }
		| { kind: 'end'; session: SessionView }
		| { kind: 'dismiss'; session: SessionView }
		| { kind: 'bring'; outside: OutsideView }
		// "Novo grupo" (no group) or "Editar grupo".
		| { kind: 'group'; group: Group | null; folder: string };
	let dialog: Dialog | null = $state(null);
	let error: RailNotice | null = $state(null);

	const selected = $derived($store.sessions.find((s) => s.key === $store.selectedKey) ?? null);
	/** The chosen session's tabs, and the one on screen, if one is. */
	const tabs = $derived($store.selectedKey ? ($store.tabs[$store.selectedKey] ?? NO_TABS) : NO_TABS);
	const document = $derived(onScreen({ view: $store.view, lens: $store.lens, tabs }));

	let layout: Layout = $state(DEFAULT_LAYOUT);
	let dragging = $state(false);
	/** The duck-os's last answer (null before the first) and whether it ever answered here. */
	let duckos: boolean | null = $state(null);
	let duckosEver = $state(false);
	/**
	 * The Pendências lens is the Argos's own (`argosLensOf`): on a Mac with no duck-os (it never
	 * answered since the window opened; spec 2026-11-17 §4.3, after slice 1), and for a profile whose
	 * account takes his Pendências from the Argos. The column is there for it.
	 */
	const argosLens = $derived(argosLensOf(duckosEver, duckos, $store.profiles, $store.profile));
	// What the window draws itself keeps the column, duck-os or not: the Pendências do Argos, the Volta, a picture.
	const columnless = $derived(
		!columnShown(duckosEver, duckos, $store.argosPending || argosLens || $store.view === 'today' || $store.view === 'volta' || $store.view === 'queue' || pictureOnScreen($store.view, document))
	);
	// The store asks the shown list again on another row's change only with a lens of it on screen.
	$effect(() => {
		const shows = argosLens && $store.view === 'reading' && !!$store.selectedKey;
		untrack(() => store.setPendingShown(shows));
	});
	// The Argos's lens asks for the chosen row's list when it comes on screen and for each row after.
	let listedFor: string | null = null;
	$effect(() => {
		const key = $store.selectedKey;
		const shows = argosLens && $store.view === 'reading' && !!key;
		if (!shows) {
			listedFor = null;
			return;
		}
		if (key === listedFor) return;
		listedFor = key;
		untrack(() => void store.listPending(key as string));
	});
	/** Who was last given the keys; `owner` is who has them now. */
	let keyboard: Keyboard = $state('session');
	/** The chosen row has a shell the column can show: the column is there, and its argosd hosts one. */
	const shellCan = $derived(!columnless && !!selected?.terminal);
	/** And it is on screen: the Terminal is the column's lens. */
	const shellShown = $derived(shellCan && $store.view === 'terminal');
	const owner = $derived(keyboardOwner(keyboard, shellShown));
	// A shell gone from sight while it had the keys hands them to the session's terminal; one back
	// on screen takes none by itself.
	$effect(() => {
		const move = hiddenMove(untrack(() => keyboard), shellShown);
		if (move) untrack(() => void keysAfter(move));
	});
	let lenses: HTMLElement | undefined = $state();
	/** What a drag over the window says, and the time left for one that brought no file. */
	let dragLine: string | null = $state(null);
	let dragHold: ReturnType<typeof setTimeout> | undefined;
	/** Why the reading stays while a terminal in full screen scrolls, for a moment after the wheel. */
	let paneLine: string | null = $state(null);
	let paneHold: ReturnType<typeof setTimeout> | undefined;

	function wheelOverTerminal(e: WheelEvent) {
		if (!JOINT_SCROLL || !(e.target as Element | null)?.closest?.('section.terminal')) return;
		const line = fullScreenLine(terminals?.scrollPort()?.normal ?? null, reading.turns.length > 0);
		if (!line) return;
		paneLine = line;
		clearTimeout(paneHold);
		paneHold = setTimeout(() => (paneLine = null), DROP_LINE_MS);
	}
	/** The session the sheet showed: the new one comes in from its side of the rail. */
	let shownKey: string | null = null;
	$effect(() => {
		const key = $store.selectedKey;
		if (key === shownKey) return;
		const order = railRows($store.sessions, $store.profile).map((s) => s.key);
		const [from, to] = [order.indexOf(shownKey ?? ''), order.indexOf(key ?? '')];
		shownKey = key;
		if (from < 0 || to < 0 || !lenses || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
		// Only the arrival moves: the switch itself stays instant, and no key ever goes to the wrong session.
		const offset = to > from ? 14 : -14;
		// The terminal's stack and the column's body; the shell's own stack moves with the body.
		for (const body of lenses.querySelectorAll('section.terminal > .stack, section.column > .body')) {
			body.animate(
				[
					{ opacity: 0, filter: 'blur(6px)', transform: `translateY(${offset}px)` },
					{ opacity: 1, filter: 'blur(0)', transform: 'none' }
				],
				{ duration: 300, easing: 'cubic-bezier(.22,1,.36,1)' }
			);
		}
	});
	const DROP_LINE_MS = 3000;
	const railPress = freshPress();
	const overviewPress = freshPress();
	const mapPress = freshPress();
	const profilePress = freshPress();
	const movePress = freshPress();
	const pausePress = freshPress();
	// A `show` (the Janus island, the clock) brings the keyboard along: to another session's terminal,
	// or, for the session already chosen, back to whoever had it.
	let showSeen = 0;
	let chosenSeen: string | null = null;
	$effect(() => {
		const key = $store.selectedKey;
		const before = chosenSeen;
		chosenSeen = key;
		if ($store.showTick === showSeen) return;
		showSeen = $store.showTick;
		untrack(() => {
			void overview?.close();
			// The session shown is on screen, not behind the map.
			mapWanted = false;
			void keysAfter(actMove(before, key));
		});
	});
	// What only the rail says never stays behind a hidden rail.
	const rail = $derived(
		railShown(layout.railHidden, !!$store.notice || !!$store.install || !!error || !!centralNotice($store.sessions, $store.profile))
	);
	// With the rail hidden, the header says what waits in every profile.
	const waiting = $derived(waitingCount($store.sessions, outsideRows($store.outside, $store.sessions)));

	function arrange(next: Partial<Layout>) {
		layout = { ...layout, ...next };
		saveLayout(layout, localStorage);
	}

	onMount(() => {
		void loadEdition();
		layout = loadLayout(localStorage);
		store.start();
		homeDir()
			.then((h) => (home = h.replace(/\/+$/, '')))
			.catch(() => {});
		// The same keys from the app menu, which hears them with the keyboard in the duck-os page.
		const stopMenu = listen<string>(SESSION_KEY_EVENT, (e) => perform(menuKeyAction(e.payload))).catch(
			() => null
		);
		// A file dropped anywhere on the window goes to the chosen session as iTerm pastes it, the
		// reading column included: the shell hears the drop before any page does. The drag itself
		// only says where it would land; the drop comes from the shell (`argos://dropped`), which has
		// already copied what the system only staged for the drag, like a screenshot's thumbnail.
		const stopDrag = getCurrentWebview()
			.onDragDropEvent((e) => {
				const blocked = !!dialog || !!$store.ask || !!overview?.isOpen() || mapOpen;
				clearTimeout(dragHold);
				if (e.payload.type === 'enter') dragLine = dropNotice(e.payload.paths, selected, blocked);
				if (e.payload.type === 'leave') dragLine = null;
			})
			.catch(() => null);
		const stopDrop = listen<string[]>('argos://dropped', (e) => {
			clearTimeout(dragHold);
			const landed = afterDrop(e.payload, selected, !!dialog || !!$store.ask || !!overview?.isOpen() || mapOpen);
			const pasted = landed.paste !== null && !!terminals?.paste(landed.paste);
			// The paste took the keys to the session's terminal.
			if (pasted) void keysAfter('pasted');
			const line = landed.paste !== null && !pasted ? dropNotice(e.payload, selected && { ...selected, open: false }, false) : landed.line;
			const note = pasted ? 'pasted' : (landed.note ?? 'refused');
			invoke('note_drop', { what: note }).catch(() => undefined);
			// What a drop that pasted nothing said stays long enough to read.
			dragLine = line;
			if (line) dragHold = setTimeout(() => (dragLine = null), DROP_LINE_MS);
		}).catch(() => null);
		return () => {
			void stopMenu.then((stop) => stop?.());
			void stopDrag.then((stop) => stop?.());
			void stopDrop.then((stop) => stop?.());
		};
	});

	/** One of `rowActions`, from the sheet's header or a row's menu. */
	function sessionAction(s: SessionView, action: RowAction) {
		if (action === 'rename') dialog = { kind: 'rename', session: s };
		else if (action === 'end') dialog = { kind: 'end', session: s };
		else if (action === 'resume') void act(s.key, () => store.resume(s.key));
		else void dismiss(s);
	}

	/**
	 * Tirar do trilho. A row whose column terminal runs a command is refused by argosd (`RUNNING`):
	 * that refusal asks him, and his yes asks again with force. Any other refusal stays under the row.
	 */
	async function dismiss(s: SessionView, force = false): Promise<string | null> {
		error = null;
		const before = $store.selectedKey;
		const index = ordered.findIndex(row => row.key === s.key);
		const formerPlace = { before: index < 0 ? null : ordered[index + 1]?.key ?? null, profile };
		const { error: text, mail_left, mail_lost } = await store.dismiss(s.key, force);
		if (force && text) return text; // Confirm keeps a refusal in the dialog.
		const note = dismissNote(mail_left, mail_lost);
		if (!text && note) error = { key: null, text: note, formerPlace };
		const next = afterDismiss(text, !!dialog);
		if (next === 'ask') {
			dialog = { kind: 'dismiss', session: s };
			return null;
		}
		if (next === 'refused' && text) error = { key: s.key, text };
		if (!force) void keysAfter(actMove(before, $store.selectedKey));
		return null;
	}

	/** A right click on a row: the macOS menu of what can be done to that session. */
	async function rowMenu(s: SessionView) {
		const items: { id: string; text: string; action: () => void }[] = rowActions(s).map((a) => ({
			id: a.action,
			text: a.asks ? `${a.text}…` : a.text,
			action: () => sessionAction(s, a.action)
		}));
		if (grouped && map) {
			for (const option of assignmentOptions(map, s)) items.push({
				id: `post-${option.post ?? 'bench'}`, text: option.text,
				action: () => void act(s.key, async () => (await transport.request({ op: 'company_assign', key: s.key, post: option.post })).error)
			});
		}
		if (!grouped && !s.group) {
			items.push({ id: 'group-new', text: 'Criar grupo com esta pasta…', action: () => openGroup(s.cwd) });
		}
		if (!items.length) return;
		const menu = await Menu.new({ items }).catch(() => null);
		await menu?.popup().catch(() => undefined);
	}

	/** "Novo grupo": the folder field starts at `folder`, the chosen session's, or the profile's root. */
	function openGroup(folder?: string) {
		error = null;
		const root = $store.profiles.find((p) => p.id === $store.profile)?.root;
		dialog = { kind: 'group', group: null, folder: folder ?? selected?.cwd ?? root ?? home };
	}

	/** A right click on a group's header: edit it (its label and folders), or take it away (its sessions stay). */
	async function groupMenu(group: Group) {
		const items = [
			{ id: 'group-edit', text: 'Editar grupo…', action: () => (dialog = { kind: 'group', group, folder: group.folder }) },
			{ id: 'group-remove', text: 'Tirar grupo', action: () => void act(null, () => store.groupRemove(group.id)) }
		];
		const menu = await Menu.new({ items }).catch(() => null);
		await menu?.popup().catch(() => undefined);
	}

	function openNew(name?: string) {
		error = null;
		const root = $store.profiles.find((p) => p.id === $store.profile)?.root;
		dialog = { kind: 'new', folder: proposedFolder(selected?.cwd, root, home), folders: selected?.folders ?? [], name };
	}

	/** The map goes and the keys are the terminal's again; with `then`, what comes after it (a dialog) takes them. */
	function closeMap(then?: () => void) {
		if (!mapWanted) return;
		mapWanted = false;
		if (then) then();
		else void tick().then(() => keysAfter('overview-left'));
	}

	/** Shift+Cmd+M and the rail's button: over Ver todas or with no company, nothing. */
	function toggleMap() {
		if (mapOpen) closeMap();
		else if (map && !overview?.isOpen()) mapWanted = true;
	}

	function closeDialog() {
		dialog = null;
		void keysAfter('dialog-closed');
	}

	function select(key: string) {
		error = null;
		const before = $store.selectedKey;
		store.select(key);
		// The chosen one clicked again gives the keyboard back too, from the rail or the duck-os page.
		void keysAfter(actMove(before, key));
	}

	/**
	 * His answer to a decision, from the column (spec 2026-11-05): pasted into the input of the
	 * session that asked it, which comes on screen with the keyboard. The Enter stays his, and an
	 * answer after one he has not sent starts after a blank line. Unlinked, the keys would never
	 * arrive; with no bracketed paste, each new line would be an Enter.
	 */
	function answer(id: string, text: string): AnswerResult {
		const place = placeAnswer($store.sessions, $store.profile, id, text);
		if ('why' in place) return { placed: false, why: place.why };
		if (!$store.connected || !terminals?.answer(place.text, place.key)) return { placed: false, why: 'closed' };
		error = null;
		store.selectAfterAnswer(place.key);
		void keysAfter('pasted');
		return { placed: true };
	}

	/**
	 * Retomar todas: the rows the last restart closed. The others it left out it says on the rail,
	 * and only a Retomar todas while that note is there sends its offer back (`olderAnswer`);
	 * argosd brings them only while the offer holds, and otherwise says why.
	 */
	async function resumeAll() {
		const older = olderAnswer(error, profile, Date.now());
		const before = $store.selectedKey;
		error = null;
		const reply = await store.resumeProfile(older ?? undefined);
		const note = reply.error ? null : olderNote(reply.older_left);
		if (reply.error) error = { key: null, text: reply.error };
		else if (note && reply.older_offer)
			error = { key: null, text: note, older: { profile, at: Date.now(), offer: reply.older_offer } };
		else if (note) error = { key: null, text: note };
		void keysAfter(actMove(before, $store.selectedKey));
	}

	/** An action of the rail; its refusal stays under the session it was about. */
	async function act(key: string | null, run: () => Promise<string | null>) {
		error = null;
		const before = $store.selectedKey;
		const text = await run();
		if (text) error = { key, text };
		void keysAfter(actMove(before, $store.selectedKey));
	}

	/**
	 * How many moves of the keys there were, his keys in the session's terminal counted too
	 * (`onKey`): a take lands them in the shell only if none came on its way.
	 */
	let moves = 0;

	/**
	 * The keys after a move (`keyboard.ts`), to whoever has them then, once what the move changed is
	 * drawn: the shell only once it is on screen, and nobody under an inert window. `counts` is false
	 * only for a take's own refusal, which gives the owner the focus again and is no move of his.
	 */
	async function keysAfter(move: KeyboardMove, counts = true) {
		if (counts) moves += 1;
		keyboard = keyboardAfter(keyboard, move, { can: shellCan, inert: !!sheet?.closest('[inert]') });
		await tick();
		requestAnimationFrame(() => (owner === 'shell' ? column?.focusShell() : terminals?.focus()));
	}

	/** A lens of the switch; the Terminal brings the keys to the shell. */
	function chooseLens(lens: Lens) {
		store.setView(lens);
		if (lens === 'terminal') void keysAfter('terminal-lens');
	}

	/**
	 * The terminal's word of a command in the chosen session's answer (slice C): the row's Terminal
	 * comes on screen, and the column places the line at its shell's prompt, never with Enter.
	 * Placed, the keys go to the shell, as when he chooses the Terminal; refused, they stay with
	 * whoever had them, who takes the focus again, the Terminal stays, and the column says why over
	 * the shell. His typing in the session, a move of the keys on its way (a press, a drop, another
	 * session), or another lens or tab chosen meanwhile wins over both.
	 * What the column's take answered goes back to the button, which waits for it: this never rejects.
	 */
	async function take(key: string, text: string): Promise<string | null> {
		try {
			// The word shows only where it can be pressed (`takes`); this holds by itself too.
			const row = $store.sessions.find((s) => s.key === key);
			if (sheet?.closest('[inert]') || columnless || !row) return TERMINAL_BUSY;
			if (!row.terminal) return OLD_DAEMON;
			// The press came from the chosen session's terminal, the only one on screen: another is stale.
			if (key !== $store.selectedKey) return TERMINAL_BUSY;
			store.setView('terminal');
			const seen = moves;
			const answer = column ? await column.take(key, text) : TERMINAL_BUSY;
			// He typed in the session or moved the keys on its way, or chose another session, lens or
			// tab (which moves no key): nothing moves, and the keys stay where they were.
			if (moves !== seen || $store.selectedKey !== key || $store.view !== 'terminal') return answer;
			// Placed: to the shell. Refused: the owner keeps them and takes the focus again, since the
			// frame that had it may have left the page for the shell's pane.
			void (answer === null ? keysAfter('placed') : keysAfter('act', false));
			return answer;
		} catch {
			// The column's take says its own failures; this is only a backstop for the button.
			return NO_ANSWER;
		}
	}

	/** What the window shows: the chosen session, the column's view and the document tab on screen. */
	type Shown = { key: string | null; view: View; document: number | null };
	const shownNow = (): Shown => ({ key: $store.selectedKey, view: $store.view, document: document?.id ?? null });
	const sameShown = (a: Shown, b: Shown) => a.key === b.key && a.view === b.view && a.document === b.document;

	/**
	 * The terminal's button of a card in the column's page (slice D): the command goes to the
	 * prompt of the shell of the row that holds the card's conversation, open or closed, chosen or
	 * not, and never runs. Unlike the word of an answer, nothing moves before the answer: no row is
	 * chosen and no lens shown. The keys leave the page at once for the column's holder (`hold`),
	 * since what he would type in the page is out of the window's sight. The page is told first
	 * (`hearFrame`); then, only for a line placed with nothing done on its way (`land`), that row
	 * comes on screen at its Terminal with the keys in its shell, and otherwise the page has the keys
	 * again (`giveBack`). The card says a refusal itself, so the column says none (`quiet`). It never
	 * rejects.
	 */
	async function cardTake(id: string, command: string): Promise<CardTake> {
		const seen = moves;
		const at = shownNow();
		// When it was heard: the landing asks whether his last key or click on the window came 6 s or
		// more before (`OWN_INPUT_SPAN`), or his pointer crossed onto the page since, when the gesture
		// can only be his click in the page.
		const heard = column?.heardAt() ?? 0;
		let held: number | null = null;
		try {
			const text = takeText(command);
			if (text === null || sheet?.closest('[inert]') || columnless || !column) return { result: 'refused' };
			const row = takeRow($store.sessions, $store.profile, id);
			if (!row) return { result: 'closed' };
			if (!row.terminal) return { result: 'refused' };
			const hold = column.hold();
			held = hold;
			const result = takeResult(await column.take(row.key, text, true));
			return { result, after: () => (result === 'placed' ? land(row.key, hold, seen, at, heard) : giveBack(hold)) };
		} catch {
			const hold = held;
			return { result: 'refused', after: hold === null ? undefined : () => giveBack(hold) };
		}
	}

	/**
	 * A card's line at its row's prompt, once the page was told: that row on screen, at its
	 * Terminal, with the keys in its shell. Not if anything happened on its way: a click of his
	 * anywhere, in the page or in the window, or another card's take (the hold is gone); a move of
	 * the keys, his typing in the session or while the keys were held (`moves`); the Argos window
	 * no longer in front; another session, lens or document, by the window or by the page; Ver
	 * todas; or the row gone from argosd's list. Nor if a key or a click of his on the window came
	 * less than 6 s before the card asked with his pointer on the page since before it, or on its
	 * way (`quietBefore`, read now): the gesture may have been that one.
	 * Then the line waits at that prompt, and the window changes nothing but giving the page its
	 * keys back if they are still held. `seen`, `at` and `heard` are as the card asked; the choice
	 * here counts after the check.
	 */
	function land(key: string, hold: number, seen: number, at: Shown, heard: number) {
		const row = $store.sessions.find((s) => s.key === key);
		const front = window.document.hasFocus();
		const his = !!column?.quietBefore(heard);
		const still = his && moves === seen && front && sameShown(at, shownNow()) && !!column?.holding(hold);
		if (!still || sheet?.closest('[inert]') || !row?.terminal) return giveBack(hold);
		error = null;
		store.select(key);
		store.setView('terminal');
		void keysAfter('placed');
	}

	/**
	 * The keys back to the page a card's take held them from, if that hold still has them: his next
	 * key goes where it went before. With the page gone (the duck-os fell, say), to their owner.
	 */
	function giveBack(hold: number) {
		if (!column?.holding(hold)) return;
		if (!column.release()) void keysAfter('act', false);
	}

	/** A press inside one of the two terminals gives it the keys. */
	function pressed(e: PointerEvent) {
		const at = e.target as Element | null;
		// The terminal's word gives them nowhere by its press: its answer decides (`take`).
		if (at?.closest?.('section.terminal .take')) return;
		if (at?.closest?.('section.shell')) void keysAfter('shell-click');
		else if (at?.closest?.('section.terminal')) void keysAfter('session-click');
	}

	/** Cmd+Option+↑/↓: the chosen session one place up or down. */
	function moveChosen(delta: number) {
		const key = $store.selectedKey;
		// Among the rows he sees: a task the Central rail leaves out is no place to move to.
		const target = key ? moveTarget(ordered, key, ordered.findIndex((s) => s.key === key) + delta) : null;
		if (key && target) void act(key, () => store.reorder(key, target.before));
	}

	/** A link clicked in the column's page: the same rule as a Cmd+click in a terminal. */
	async function openFromColumn(link: Link) {
		const outcome = await transport.openLink(link, selected?.cwd ?? home, selected?.folders ?? []);
		if (outcome.read) store.openDocument(outcome.read);
		else if (outcome.error) error = { key: null, text: outcome.error };
	}

	function toggleRail() {
		arrange({ railHidden: !layout.railHidden });
	}

	function endDrag() {
		arrange({});
		void keysAfter('act');
	}

	/** A window key, from the page or from the menu; one that comes both ways does it twice, the same. */
	function perform(action: KeyAction) {
		// His ok on screen holds every window key until he answers.
		if (dialog || $store.ask || !action) return;
		if (action.kind === 'new') {
			// Behind the cards the new session would be out of sight, and the keyboard with it.
			if (mapOpen) closeMap(() => openNew());
			else if (overview?.isOpen()) void overview.close(null, () => openNew());
			else openNew();
			return;
		}
		if (action.kind === 'new-profile') {
			const openIt = () => {
				error = null;
				dialog = { kind: 'new-profile' };
			};
			if (mapOpen) closeMap(openIt);
			else if (overview?.isOpen()) void overview.close(null, openIt);
			else openIt();
			return;
		}
		if (action.kind === 'send-now') {
			terminals?.sendNow();
			return;
		}
		if (action.kind === 'argos-pending') {
			void store.showArgosPending();
			return;
		}
		if (action.kind === 'toggle-rail') {
			if (railPress()) toggleRail();
			return;
		}
		if (action.kind === 'overview') {
			// With the map over the window, Cmd+Esc is its way out, as Esc is.
			if (!overviewPress()) return;
			if (mapOpen) closeMap();
			else overview?.toggle();
			return;
		}
		if (action.kind === 'company-map') {
			if (mapPress()) toggleMap();
			return;
		}
		if (action.kind === 'pause') {
			if (pausePress()) togglePause();
			return;
		}
		if (action.kind === 'switch-profile') {
			const before = $store.selectedKey;
			if (profilePress()) store.switchProfile();
			void keysAfter(actMove(before, $store.selectedKey));
			return;
		}
		if (action.kind === 'profile') {
			// Shift+Cmd+1…9 or Ctrl+Cmd+1…9: the profile at that place of the title's menu; none there, nothing moves.
			const target = $store.profiles[action.position - 1];
			if (!target) return;
			const before = $store.selectedKey;
			store.setProfile(target.id);
			void keysAfter(actMove(before, $store.selectedKey));
			return;
		}
		if (action.kind === 'move-row') {
			if (!grouped && movePress()) moveChosen(action.delta);
			return;
		}
		const target = ordered[action.position - 1];
		if (!target) return;
		if (overview?.isOpen()) void overview.close(target.key);
		else chooseFromMap(target.key);
	}

	/**
	 * The pause button, its band's Retomar, ⇧⌘. and the Sessões item: no dialog, the click pauses,
	 * and the Retomar undoes it. Nothing where the system cannot pause or argosd is from before it.
	 */
	function togglePause() {
		const action = pauseAction($store.pause);
		if (action === 'pause') void act(null, () => store.pause());
		else if (action === 'resume') void act(null, () => store.resumePaused());
	}

	/** A session chosen with the map open (a click on it, Cmd+1…9): it is chosen, and the map goes. */
	function chooseFromMap(key: string) {
		select(key);
		closeMap();
	}

	function onKey(e: KeyboardEvent) {
		// His keys in the session's terminal are a move for a take on its way (`take`): a line that
		// lands then must not pull the keys from under what he is typing to Claude Code. So are his
		// keys while a card's take holds them (`cardTake`): he is typing, so the first one, which
		// goes nowhere, gives the page its keys back at once, and only that one is lost. A key of the
		// window's own (Cmd+1…9 and the rest) still does what it does, below.
		const target = e.target as Element | null;
		const held = !!target?.closest?.('section.column .holder');
		const action = keyAction(e);
		// Esc alone is the map's way back to the session of before; no session is under the keys there.
		if (mapOpen && !dialog && !$store.ask && e.key === 'Escape' && !e.isComposing && !e.metaKey && !e.ctrlKey && !e.altKey) {
			e.preventDefault();
			e.stopPropagation();
			if (!e.repeat) closeMap();
			return;
		}
		if (held || target?.closest?.('section.terminal')) moves += 1;
		if (held && !action && !column?.release()) void keysAfter('act', false);
		if (dialog || $store.ask || !action) return;
		e.preventDefault();
		e.stopPropagation();
		if (!(e.repeat && pressOnce(action))) perform(action);
	}

	/** After everyone heard it: the terminal and the dialogs keep their own Esc, and nothing else lets it out. */
	function keepEscape(e: KeyboardEvent) {
		if (keepsEscape(e, !!window.document.querySelector('dialog[open]'))) e.preventDefault();
	}
</script>

<svelte:window onkeydowncapture={onKey} onkeydown={keepEscape} />

<Sky />

<Overview
	bind:this={overview}
	{sheet}
	rail={railElement}
	rows={grouped ? ordered : rows}
	profile={$store.profile}
	profiles={$store.profiles}
	selectedKey={$store.selectedKey}
	tail={(key, rows) => terminals?.tail(key, rows) ?? []}
	fetchLines={(ids) => transport.sessionLines(ids)}
	onChoose={select}
	onClosed={() => keysAfter('overview-left')}
	onNew={() => openNew()}
	covered={mapOpen}
/>

{#if mapOpen && map}
	<CompanyMap
		page={windowElement}
		title={profileLabel(profile, $store.profiles)}
		company={map}
		rows={rows}
		lines={stateLines}
		chosen={$store.selectedKey}
		onChoose={chooseFromMap}
		onHire={(name) => closeMap(() => openNew(name))}
		on={powered}
		onPower={async (sector, on) => (await transport.request({ op: 'company_power', profile, sector, on })).error}
		onClose={() => closeMap()}
	/>
{/if}

<div
	class="window"
	bind:this={windowElement}
	class:railless={!rail}
	class:dragging
	style:--terminal-share={layout.terminalShare === null ? null : `${layout.terminalShare * 100}vw`}
>
	{#if rail}
		<Rail
			bind:element={railElement}
			glass={layout.glass}
			{groups}
			{grouped}
			hasCompany={!!map}
			onMode={(on) => { companyModes[profile] = on; void keysAfter('act'); }}
			onMap={toggleMap}
			sessions={$store.sessions}
			outside={$store.outside}
			selectedKey={$store.selectedKey}
			profile={$store.profile}
			profiles={$store.profiles}
			noTable={$store.noTable}
			notice={$store.notice}
			install={$store.install}
			{error}
			onSelect={select}
			onProfile={(id) => {
				const before = $store.selectedKey;
				store.setProfile(id);
				void keysAfter(actMove(before, $store.selectedKey));
			}}
			onDismiss={() => keysAfter('act')}
			onMove={(key, before) => act(key, () => store.reorder(key, before))}
			onDragEnd={() => keysAfter('act')}
			onNew={() => openNew()}
			onOverview={() => overview?.toggle()}
			onResume={(s) => act(s.key, () => store.resume(s.key))}
			onResumeAll={resumeAll}
			onOpenCentral={() => act(null, () => store.openCentral())}
			onMenu={rowMenu}
			onBring={(o) => (dialog = { kind: 'bring', outside: o })}
			onNewProfile={() => perform({ kind: 'new-profile' })}
			onGroupNew={(group) => act(null, () => store.createIn(group, home))}
			onGroupMenu={groupMenu}
			onNewGroup={() => openGroup()}
			pause={$store.pause}
			onPause={togglePause}
		/>
	{/if}
	<main class="sheet" bind:this={sheet}>
		<SheetHeader
			session={selected}
			{home}
			view={$store.view}
			{rail}
			{waiting}
			column={!columnless}
			onToggleRail={toggleRail}
			onView={chooseLens}
			onAction={sessionAction}
		/>
		<div
			class="lenses"
			class:columnless
			bind:this={lenses}
			onwheelcapture={wheelOverTerminal}
			onpointerdowncapture={pressed}
		>
			<Terminals
				bind:this={terminals}
				{store}
				{transport}
				keyboard={owner}
				takes={shellCan}
				onTake={take}
				onResumeOne={(key) => act(key, () => store.resumeOne(key))}
				sessions={$store.sessions}
				selectedKey={$store.selectedKey}
				attachTick={$store.attachTick}
				{home}
				connected={$store.connected}
				keysLost={$store.keysLost}
				onRead={(path) => store.openDocument(path)}
				onScrolled={() => column?.terminalScrolled()}
				onPointerEnter={() => column?.lead('terminal')}
			/>
			{#if !columnless}
				<Spine
					{reading}
					waiting={selected?.activity === 'waiting'}
					onMove={(width) => (layout = { ...layout, terminalShare: shareOf(width, window.innerWidth) })}
					onDragging={(on) => (dragging = on)}
					onCommit={endDrag}
					onReset={() => arrange({ terminalShare: null })}
					onGo={(id) => column?.go(id)}
				/>
			{/if}
			<!-- With no duck-os ever seen, the terminal takes the width; the column keeps asking. -->
			<div class="column-slot" class:gone={columnless}>
				<ReadingColumn
					bind:this={column}
					bind:reading
					terminal={() => terminals?.scrollPort() ?? null}
					{store}
					{transport}
					{home}
					view={$store.view}
					argosPending={$store.argosPending}
					{argosLens}
					onPendingTake={(text) => take($store.selectedKey ?? '', text)}
					panoramaArgos={argosRowOf($store.sessions, $store.profiles, profile)}
					panoramaRail={railOf(map, $store.sessions, $store.company?.profile === profile ? $store.company.lines : {}, {
						known: $store.company?.profile === profile,
						refused: companyRefused?.profile === profile ? companyRefused.why : null
					})}
					pendingItems={$store.selectedKey ? ($store.pending[$store.selectedKey] ?? []) : []}
					pendingElsewhere={$store.selectedKey ? ($store.pendingElsewhere[$store.selectedKey] ?? []) : []}
					pendingCleared={$store.selectedKey ? ($store.pendingCleared[$store.selectedKey] ?? []) : []}
					pendingNameOf={(key) => $store.sessions.find((s) => s.key === key)?.name ?? null}
					pendingEndedOf={(key) => sessionEnded($store.sessions.find((s) => s.key === key))}
					pendingOld={$store.pendingOld}
					volta={$store.volta}
					board={$store.board}
					profiles={$store.profiles}
					voltaOld={$store.voltaOld}
					today={$store.today}
					todayOld={$store.todayOld}
					queue={$store.queue}
					queueOld={$store.queueOld}
					voltaMark={inputMark($store.sessions, $store.profile)}
					onSelectRow={select}
					sessions={$store.sessions}
					attachTick={$store.attachTick}
					session={selected}
					profile={$store.profile}
					{tabs}
					{document}
					onLink={openFromColumn}
					onRead={(path) => store.openDocument(path)}
					onShown={(path, title) => store.documentShown(path, title)}
					onElsewhere={(path) => store.documentElsewhere(path)}
					onShowTab={(id) => store.showTab(id)}
					onCloseTab={(id) => store.closeTab(id)}
					onSession={(id) => store.showConversation(id)}
					onSessions={() => railConversations(railRows($store.sessions, $store.profile))}
					onAnswer={answer}
					takes={shellCan}
					onTake={cardTake}
					onGesture={(phase, scale) => overview?.gesture(phase, scale)}
					onPinchWheel={(deltaY) => overview?.pinchWheel(deltaY)}
					onDuckos={(up) => {
						duckos = up;
						if (up) duckosEver = true;
					}}
				/>
			</div>
			{#if dragLine}
				<DropNotice line={dragLine} />
			{:else if paneLine}
				<DropNotice line={paneLine} image={false} />
			{/if}
		</div>
	</main>
</div>

{#if dialog?.kind === 'new'}
	<NewSession
		sessions={$store.sessions}
		{home}
		folder={dialog.folder}
		folders={dialog.folders}
		name={dialog.name}
		onCreate={(name, cwd, resume, folders) => store.create(name, cwd, resume, folders)}
		onClose={closeDialog}
	/>
{:else if dialog?.kind === 'new-profile'}
	<NewProfile
		profiles={$store.profiles}
		{home}
		folder=""
		onCreate={(body) => store.profileCreate(body)}
		onClose={closeDialog}
	/>
{:else if dialog?.kind === 'bring'}
	{@const outside = dialog.outside}
	<BringSession
		{outside}
		sessions={$store.sessions}
		{home}
		onBring={(name) => store.bring(outside, name)}
		onClose={closeDialog}
	/>
{:else if dialog?.kind === 'group'}
	{@const group = dialog.group}
	<GroupDialog
		{home}
		{group}
		folder={dialog.folder}
		onCreate={(label, folder, folders) => store.groupCreate(profile, label, folder, folders)}
		onEdit={(label, folders) => (group ? store.groupEdit(group.id, label, folders) : Promise.resolve(null))}
		onClose={closeDialog}
	/>
{:else if dialog?.kind === 'rename'}
	{@const session = dialog.session}
	<RenameSession
		{session}
		sessions={$store.sessions}
		onRename={(name) => store.rename(session.key, name)}
		onClose={closeDialog}
	/>
{:else if dialog?.kind === 'end'}
	{@const session = dialog.session}
	<Confirm
		title={`Encerrar ${session.name}?`}
		message={endMessage(session)}
		action="Encerrar"
		onConfirm={() => store.end(session.key)}
		onClose={closeDialog}
	/>
{:else if dialog?.kind === 'dismiss'}
	{@const session = dialog.session}
	<Confirm
		title={`Tirar ${session.name} do trilho?`}
		message={RUNNING}
		action="Tirar do trilho"
		onConfirm={() => dismiss(session, true)}
		onClose={closeDialog}
	/>
{/if}

<!-- His ok for a company action a session asked through the MCP: over every other layer, the map,
     Ver todas and a dialog included, until he answers or argosd takes it off his screen. -->
{#if $store.ask}
	{@const ask = $store.ask}
	{#key ask.ask}
		<CompanyAsk
			{ask}
			note={ask.profile ? otherProfile(ask.profile, profile, $store.profiles) : null}
			onAnswer={(yes) => store.answerAsk(ask.ask, yes)}
		/>
	{/key}
{/if}

<style lang="scss">
	// The floors are `TERMINAL_MIN` and `READING_MIN`, and `SPINE_WIDTH` and `WINDOW_MARGIN` the two
	// gaps: the share follows the window, and these hold at any width of it.
	$terminal-min: 480px;
	$reading-min: 360px;
	$spine: 52px;
	$margin: 10px;

	.window {
		position: relative;
		z-index: 2;
		display: grid;
		grid-template-columns: var(--rail-width) minmax(0, 1fr);
		gap: $margin;
		height: 100vh;
		padding: $margin;
		overflow: hidden;

		&.railless {
			grid-template-columns: minmax(0, 1fr);
		}

		// The reading column is another page: over it, the mouse would never come back to this one.
		&.dragging {
			cursor: col-resize;
			user-select: none;

			:global(iframe) {
				pointer-events: none;
			}
		}
	}

	.sheet {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		border-radius: 16px;
		overflow: hidden;
		background: var(--sheet);
		box-shadow:
			inset 0 1px rgb(255 255 255 / 0.08),
			0 0 0 0.5px rgb(255 255 255 / 0.07),
			0 46px 110px rgb(0 0 0 / 0.55),
			0 6px 18px rgb(0 0 0 / 0.3);
	}

	.lenses {
		--ceiling: calc(100% - #{$spine} - #{$reading-min});

		position: relative;
		flex: 1;
		display: grid;
		grid-template-columns:
			max(#{$terminal-min}, min(var(--terminal-share, calc((100% - #{$spine}) / 2.12)), var(--ceiling)))
			$spine minmax(0, 1fr);
		min-height: 0;

		&.columnless {
			grid-template-columns: minmax(0, 1fr);
		}
	}

	// A grid item only through its column; gone, the column still asks for the duck-os.
	.column-slot {
		display: contents;

		&.gone {
			display: none;
		}
	}
</style>
