// The rail (spec §8.8): one profile at a time, the central first and then the order he gave the
// sessions. The position on the list is the key Cmd+1…9 reaches a session by.

import { keyName, profileKey, rowKey } from '$lib/platform';
import { ACTIVITY_LABEL, CLOSED_LABEL, REASON_LABEL } from './labels';
import { SEAL, sealOf } from './pause';
import { RUNNING } from './shell';
import type { Host, OutsideView, ProfileView, SessionView } from './types';

export const CENTRAL_CLOSED = 'A central está fechada.';
const END_ASKS = 'O terminal vai perguntar o que fazer com o que roda em segundo plano. ';

export const DEFAULT_PROFILE = 'workspace';
export const DEFAULT_PROFILES: ProfileView[] = [{ id: DEFAULT_PROFILE, root: null }];

/** A profile's word on screen: its label, or its id with a capital letter. No profile is named here. */
export function profileLabel(id: string, profiles: ProfileView[]): string {
	const label = profiles.find((p) => p.id === id)?.label;
	return label || id.charAt(0).toUpperCase() + id.slice(1);
}

/** A session's profile; a line from a process older than the window has none. */
export const profileOf = (s: { profile: string }) => s.profile || DEFAULT_PROFILE;

/** The rows of a profile: the central first, then the order he gave them (`sessions.json`). */
export function railRows(sessions: SessionView[], profile: string): SessionView[] {
	const rows = sessions.filter((s) => profileOf(s) === profile);
	return [...rows.filter((s) => s.central), ...rows.filter((s) => !s.central)];
}

/** A profile's central; a profile may have none yet. */
export const centralOf = (sessions: SessionView[], profile: string): SessionView | null =>
	railRows(sessions, profile).find((s) => s.central) ?? null;

/** The rows the list shows: the central has its plate. */
export const listRows = (rows: SessionView[]) => rows.filter((s) => !s.central);

/** The key a row is reached by, from the rail's whole order; past the ninth place, none. */
export function keyOf(rows: SessionView[], key: string): string | null {
	const place = rows.findIndex((s) => s.key === key) + 1;
	return place >= 1 && place <= 9 ? rowKey(place) : null;
}

/**
 * What the plate says under the central's name. With no perfis table no profile is known, so no
 * central opens (spec perfis §11) and there is no plate: null.
 */
export function plateLine(rows: SessionView[], central: SessionView | null, noTable = false): string | null {
	if (noTable) return null;
	if (!central) return 'Este perfil ainda não tem central';
	if (!central.open) return CENTRAL_CLOSED;
	if (central.paused) return SEAL;
	const others = listRows(rows).filter((s) => s.open).length;
	if (!others) return 'Nenhuma outra sessão aberta';
	return `Acompanhando ${others} ${others === 1 ? 'sessão' : 'sessões'}`;
}

/** The sessions as they were born: the terminals' order, which a move on the rail leaves alone. */
export const byBirth = (sessions: SessionView[]) => [...sessions].sort((a, b) => a.number - b.number);

/**
 * What a profile with no sessions says: where one is born, when the profile has a folder of its own;
 * a prepared one, that no folder opens in it yet.
 */
export function emptyLine(profile: string, profiles: ProfileView[]): string {
	const shown = profiles.find((p) => p.id === profile);
	if (shown?.prepared) return 'Perfil preparado: nenhuma pasta abre nele ainda.';
	if (!shown?.root) return 'Nenhuma sessão aqui.';
	return `Nenhuma sessão de ${profileLabel(profile, profiles)} aqui. ${keyName('new')} abre uma em ${shown.root}.`;
}

/**
 * Whether the shown profile has no central to show or offer: with no perfis table no profile is
 * known, and a prepared profile gets none from argosd.
 */
export const centralless = (profile: string, profiles: ProfileView[], noTable: boolean) =>
	noTable || !!profiles.find((p) => p.id === profile)?.prepared;

/** How many sessions wait for him, the ones outside argos included. */
export const waitingCount = (sessions: SessionView[], outside: OutsideView[] = []) =>
	sessions.filter((s) => s.open && s.activity === 'waiting').length +
	outside.filter((o) => o.activity === 'waiting').length;

/** Whether something waits in a profile: the mark on one that is closed. */
export const profileWaits = (sessions: SessionView[], outside: OutsideView[], profile: string) =>
	waitingCount(railRows(sessions, profile), outsideOf(outside, sessions, profile)) > 0;

/** A profile in the menu of the rail's title (his pick B, 12/11). */
export interface ProfileItem {
	id: string;
	label: string;
	/** The profile the rail shows: the checked one. */
	shown: boolean;
	/** Something waits for him in it; never said of the one shown, whose rail says it. */
	waits: boolean;
	prepared: boolean;
	/** How many rows its rail has, in words; a prepared profile has none to count. */
	count: string;
	/** Shift+Cmd and its place in the list, which shows it (`keyAction`); none past the ninth. */
	key: string | null;
}

/** The words of a profile's count: its rows, the central and the closed ones too, as its rail lists them. */
function countLine(rows: number, prepared: boolean): string {
	if (prepared) return 'preparado';
	if (rows === 0) return 'nenhuma sessão';
	return rows === 1 ? '1 sessão' : `${rows} sessões`;
}

/** The profiles in the title's menu, in the order argosd sent them. */
export const profileItems = (
	sessions: SessionView[],
	outside: OutsideView[],
	profiles: ProfileView[],
	shown: string
): ProfileItem[] =>
	profiles.map((p, i) => ({
		id: p.id,
		label: profileLabel(p.id, profiles),
		shown: p.id === shown,
		waits: p.id !== shown && profileWaits(sessions, outside, p.id),
		prepared: !!p.prepared,
		count: countLine(railRows(sessions, p.id).length, !!p.prepared),
		key: i < 9 ? profileKey(i + 1) : null
	}));

/** The next row that waits after the chosen one, coming round. */
export function nextWaiting(rows: SessionView[], selectedKey: string | null): SessionView | null {
	const at = rows.findIndex((s) => s.key === selectedKey);
	const after = [...rows.slice(at + 1), ...rows.slice(0, at + 1)];
	return after.find((s) => s.open && s.activity === 'waiting') ?? null;
}

/**
 * What takes a row to `toIndex` of `rows`: the session it goes before, or the end. Null when nothing
 * moves, and when it would pass the central, whose first place is not for moving.
 */
export function moveTarget(rows: SessionView[], key: string, toIndex: number): { before: string | null } | null {
	const from = rows.findIndex((s) => s.key === key);
	if (from < 0 || rows[from].central || toIndex === from) return null;
	if (toIndex < 0 || toIndex >= rows.length) return null;
	const rest = rows.filter((s) => s.key !== key);
	const before = rest[Math.min(toIndex, rest.length)] ?? null;
	return before?.central ? null : { before: before?.key ?? null };
}

/** Those sessions in a line; none, no line. */
export const waitingLine = (count: number) => (count ? `${count} esperando você` : null);

/** The line on top of the rail while the central is closed; it never stays closed unsaid. */
export function centralNotice(sessions: SessionView[], profile: string): string | null {
	return sessions.some((s) => s.central && !s.open && profileOf(s) === profile) ? CENTRAL_CLOSED : null;
}

/**
 * What the plate offers for the shown profile's central: to open one it never had (a folder made
 * after the table, a central that beat elsewhere at the time), to bring a closed one back, or
 * nothing. With no perfis table no central opens, so nothing.
 */
export function centralAction(central: SessionView | null, noTable: boolean): 'open' | 'resume' | null {
	if (noTable) return null;
	if (!central) return 'open';
	return !central.open && !central.arriving ? 'resume' : null;
}

/**
 * What Encerrar's question promises: only a session with a conversation can be resumed (a session
 * still opening has none). While a command runs behind it, `/exit` stops at Claude Code's own
 * question, and that one is his to answer. Since the Conversa left the column (06/11), no lens
 * reads the whole conversation, so none is promised. On a conversation its window sent into Claude
 * Code's background, `/exit` only detaches the window, and the conversation keeps running there.
 */
export function endMessage(s: SessionView): string {
	if (!s.claude_session_id) {
		return 'Ela ainda não tem conversa guardada: encerrar não deixa nada para retomar.';
	}
	if (s.forked) {
		return 'A conversa segue rodando no fundo do Claude Code: encerrar fecha esta sessão, não a conversa.';
	}
	const asks = s.activity === 'background' ? END_ASKS : '';
	return `${asks}A conversa pode ser retomada.`;
}

export type RowAction = 'rename' | 'end' | 'resume' | 'dismiss';

/**
 * What can be done to a session, in order, as the sheet's header and a right click on its row both
 * offer it: an open one is renamed or ended, a closed one resumed or taken off the rail. The central
 * keeps its name and its place. `asks` marks what opens a dialog before acting.
 */
export function rowActions(s: SessionView): { action: RowAction; text: string; asks: boolean }[] {
	if (s.open) {
		return [
			...(s.central ? [] : [{ action: 'rename' as const, text: 'Renomear', asks: true }]),
			{ action: 'end', text: 'Encerrar', asks: true }
		];
	}
	return [
		...(s.arriving ? [] : [{ action: 'resume' as const, text: 'Retomar', asks: false }]),
		...(s.central ? [] : [{ action: 'dismiss' as const, text: 'Tirar do trilho', asks: false }])
	];
}

/**
 * What Tirar do trilho does with argosd's answer: the row is gone (`done`); argosd refused it
 * because its column terminal runs a command (`RUNNING`), which his yes overrules with force, so
 * he is asked (`ask`); or the refusal is said under the row (`refused`), as any other is, and as
 * this one is too when a dialog is already open.
 */
export function afterDismiss(refusal: string | null, dialogOpen: boolean): 'done' | 'ask' | 'refused' {
	if (!refusal) return 'done';
	return refusal === RUNNING && !dialogOpen ? 'ask' : 'refused';
}

/**
 * The same words as mail::left_with: the messages that went back and the ones nobody took, with who
 * sent them (`lost`, one name per message); an older daemon sends no count.
 */
export function dismissNote(count?: number, lost: string[] = []): string | null {
	const back = !count
		? null
		: count === 1
			? '1 recado que esperava por ela foi devolvido.'
			: `${count} recados que esperavam por ela foram devolvidos.`;
	const names = [...new Set(lost)];
	const who = names.length > 1 ? `${names.slice(0, -1).join(', ')} e ${names[names.length - 1]}` : (names[0] ?? '');
	const gone = !lost.length
		? null
		: lost.length === 1
			? `1 recado de ${who} saiu sem volta: ninguém no trilho o recebe.`
			: `${lost.length} recados de ${who} saíram sem volta: ninguém no trilho os recebe.`;
	return back && gone ? `${back} ${gone}` : (back ?? gone);
}

/**
 * A Retomar todas's note of the closed rows the last restart did not close, which it left out and
 * which only a second Retomar todas asks for; none, or an older daemon, says nothing.
 */
export function olderNote(count?: number): string | null {
	if (!count) return null;
	return count === 1
		? '1 sessão que o último reinício não fechou ficou de fora. Retomar todas de novo a traz também.'
		: `${count} sessões que o último reinício não fechou ficaram de fora. Retomar todas de novo traz também essas.`;
}

/** How long the note is on the rail before a Retomar todas answers it: a double click is no answer. */
export const OLDER_CONFIRM_MS = 1_000;

/**
 * The offer a Retomar todas of `profile` at `now` sends back, when it answers the note on the rail
 * long enough; argosd brings the rows only while that offer still holds (a note of before a
 * restart, or whose rows changed, brings nothing).
 */
export function olderAnswer(notice: RailNotice | null, profile: string, now: number): string | null {
	const older = notice?.older;
	return older && older.profile === profile && now - older.at >= OLDER_CONFIRM_MS ? older.offer : null;
}

export type RailNotice = {
	key: string | null;
	text: string;
	formerPlace?: { before: string | null; profile: string };
	/** A Retomar todas's note of the older rows it left out, for `profile`, shown at `at` (ms), with argosd's offer. */
	older?: { profile: string; at: number; offer: string };
};

/** Where an outside session lives, in a word. */
export const HOST_LABEL: Record<Host, string> = {
	iterm: 'no iTerm',
	claude_app: 'no app do Claude',
	other: 'fora do argos'
};

/** The state of a conversation on its way in. */
export const ARRIVING_LABEL = 'entra quando você fechar a de fora';
/** Where a conversation on its way in is, said by "Trazer" and by its pane. */
export const ARRIVING_NOTICE = 'A conversa entra aqui quando você fechar a sessão de fora (/exit lá).';

/** A closed session waiting its wave of Retomar todas (plan 2026-11-25-retomar-em-ondas). */
export const QUEUED_LABEL = 'na fila';

/** A closed session that slept after 3 h at rest (plan 2026-11-25-dormir-as-paradas). */
export const ASLEEP_LABEL = 'dormindo';

/** What a closed session says: on its way in, waiting its wave, or closed. */
function closedLabel(s: SessionView): string {
	if (s.arriving) return ARRIVING_LABEL;
	if (s.queued) return QUEUED_LABEL;
	return s.asleep ? ASLEEP_LABEL : CLOSED_LABEL;
}

/**
 * The closed rows Retomar todas would bring back: with a conversation, not on their way in, not
 * already waiting, not asleep, and not closed by the pause, which only the pause's Retomar brings back.
 */
export function resumableCount(rows: SessionView[]): number {
	return rows.filter((s) => !s.open && !s.arriving && !s.queued && !s.asleep && !s.paused && !s.empty && s.claude_session_id).length;
}

/** A session's state: the tone of its dot, and the words that say it. */
export function stateOf(s: SessionView): { tone: string; text: string } {
	// In the pause the seal stands where the state goes, open or closed.
	const seal = sealOf(s);
	if (seal) return { tone: 'paused', text: seal };
	if (!s.open) return { tone: 'closed', text: closedLabel(s) };
	const activity = s.activity ?? 'starting';
	const word = ACTIVITY_LABEL[activity];
	if (activity === 'waiting' && s.reason) {
		return { tone: 'waiting', text: `${word}: ${REASON_LABEL[s.reason] ?? s.reason}` };
	}
	return { tone: activity, text: word };
}

/** The state word over a session's pane. */
export function paneState(s: SessionView): string {
	if (s.paused) return SEAL;
	if (s.open) return ACTIVITY_LABEL[s.activity ?? 'starting'];
	return closedLabel(s);
}

/** What a pane says instead of a screen: a conversation on its way in never had one here. */
export function paneNotice(s: SessionView, missing: string | undefined): string | undefined {
	return !s.open && s.arriving ? ARRIVING_NOTICE : missing;
}

/** The outside sessions the rail lists: not the ones already on it (on their way in). */
export function outsideRows(outside: OutsideView[], sessions: SessionView[]): OutsideView[] {
	const onRail = new Set(sessions.map((s) => s.claude_session_id).filter(Boolean));
	return outside.filter((o) => !onRail.has(o.claude_session_id));
}

/** The outside sessions of a profile. */
export const outsideOf = (outside: OutsideView[], sessions: SessionView[], profile: string) =>
	outsideRows(outside, sessions).filter((o) => profileOf(o) === profile);

/** An outside session's line: its title, or its folder's last part. */
export function outsideLabel(o: OutsideView): string {
	return o.title ?? o.cwd.replace(/\/+$/, '').split('/').pop() ?? o.cwd;
}

/**
 * Where a session works, for the sheet's header: its folder, with the home as `~`, and after it
 * the last name of each folder it also works in ("~/loja, com agente e bar").
 */
export function whereLine(cwd: string, folders: string[] | undefined, home: string): string {
	const own = home && (cwd === home || cwd.startsWith(`${home}/`)) ? `~${cwd.slice(home.length)}` : cwd;
	const more = (folders ?? []).map((f) => f.replace(/\/+$/, '').split('/').pop() || f);
	if (!more.length) return own;
	const last = more.pop();
	return `${own}, com ${more.length ? `${more.join(', ')} e ${last}` : last}`;
}

/** The words a row shows: the title Claude Code gave its conversation (a group's "+"), or its name. */
export const shownName = (s: Pick<SessionView, 'name' | 'title'>): string => s.title || s.name;
