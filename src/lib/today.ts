// The Hoje lens: what waits on him today, for the profile the rail shows. argosd builds it
// (`argos_core::today::mine`) and sends it only to the window (`today`); this holds the words and
// the small rules of the drawing. First what has an hour, by the hour; then the rest from the
// oldest ask on (his choice of 01/12). The screen is the ceiling: what has an hour always shows,
// and the rest shows while it fits, from the oldest, with "mais N" for the others.

export type Who =
	| { kind: 'session'; name: string }
	| { kind: 'central'; name: string }
	| { kind: 'chief'; sector: string; at: number }
	| { kind: 'unread'; name: string; closed: boolean }
	| { kind: 'kept'; at: number }
	| { kind: 'reminder'; due: number };

export interface TodayEntry {
	id: string;
	/** The row that asked it first: a click on its line chooses that row. */
	key: string;
	kind: 'task' | 'decision';
	title: string;
	commands: string[];
	recommendation: string | null;
	/** The head of his answer, for a decision. */
	answer: { head: string; room: number } | null;
	asked_at: number;
}

export interface TodayGroup {
	front: string;
	who: Who;
	hour: string | null;
	since: number;
	entries: TodayEntry[];
	/** `hh:mm`, his reminder's hour, when it passed an hour ago with no proof yet. */
	expired: string | null;
}

export interface Tally {
	open: number;
	waiting: number;
	answered: number;
	replaced: number;
	repeated: number;
	nobody: number;
}

/** Why one left his screen, with its proof: his answer, a row done, or a repeat of another. */
export type Exit =
	| { by: 'answered'; at: number }
	| { by: 'replaced'; at: number; name: string }
	| { by: 'repeated'; at: number; of: string }
	| { by: 'expired'; at: number; due: number };

export interface TodayLeft {
	entry: TodayEntry;
	exit: Exit;
}

/** One line of "desde que você olhou": a front and what happened there. */
export interface TodayNews {
	front: string;
	text: string;
	at: number;
	by: { kind: 'answer'; key: string } | { kind: 'board'; sector: string };
}

/** One line of "Frentes andando sem você": a board's front that does not wait on him. */
export interface TodayFront {
	/** The sector's id on the board and the front's id in its sheet: the line's identity, since a
	 *  sheet may hold two fronts of one title. */
	sector_id: string;
	id: string;
	/** The sector's label. */
	sector: string;
	front: string;
	/** Where it is and what comes, in one short line. */
	short: string;
	/** The first row of the front: a click chooses it. */
	key: string | null;
}

export interface TodayFronts {
	moving: TodayFront[];
	stopped: number;
	closed: number;
}

export interface Today {
	timed: TodayGroup[];
	untimed: TodayGroup[];
	tally: Tally;
	/** His last look, else his last message in the profile; null before either. */
	since: number | null;
	/** What the rule took off his screen after `since`, newest first. */
	left: TodayLeft[];
	/** When argosd read it: his look sends it back (`today_seen`). Null from an older argosd. */
	at: number | null;
	/** What happened after `since`, one line per front, newest first. */
	news: TodayNews[];
	/** The fronts moving without him, and the count of the rest. */
	fronts: TodayFronts;
}

export const TODAY_TITLE = 'Hoje';
export const NEWS_TITLE = 'Desde que você olhou';
/** At most this many lines of what happened, as argosd sends them. */
export const NEWS_MAX = 5;
export const MINE_TITLE = 'É com você';
export const UNTIMED_SPLIT = 'Sem hora · do mais antigo que ainda espera você';
export const EMPTY_TODAY = 'Nada espera você agora.';
export const OLD_DAEMON_TODAY = 'O Hoje chega quando o processo de fundo for reiniciado.';
/** How often the lens asks again while on screen. */
export const TODAY_EVERY = 60_000;

/** How long the lens stays in front, with the window focused, before it counts as his look. */
export const TODAY_LOOK = 3_000;
export const SEE_LEFT = 'ver';
export const HIDE_LEFT = 'esconder';
export const KEEP = 'desfazer';
export const KEEP_FAILED = 'Não deu para trazer de volta.';

export const moreLine = (n: number) => `mais ${n} esperando você`;
export const fewerLine = 'mostrar menos';

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** The count line under the title of the block. */
export function headCount(t: Pick<Today, 'timed' | 'untimed'>): string {
	const fronts = t.timed.length + t.untimed.length;
	const parts: string[] = [];
	if (t.timed.length) parts.push(`${t.timed.length} com hora`);
	parts.push(plural(fronts, 'frente esperando você', 'frentes esperando você'));
	return parts.join(' · ');
}

/** Where every open request went, for the foot of the lens. */
export function tallyLine(t: Tally): string {
	const out: string[] = [];
	if (t.answered) out.push(`${t.answered} você respondeu`);
	if (t.replaced) out.push(`${t.replaced} trocados por outros`);
	if (t.repeated) out.push(`${t.repeated} repetidos`);
	if (t.nobody) out.push(`${t.nobody} ninguém espera mais`);
	const head = `${t.open} abertos nas Pendências: ${t.waiting} esperam você, acima`;
	return out.length ? `${head}. Dos outros, ${out.join(', ')}.` : `${head}.`;
}

const two = (n: number) => String(n).padStart(2, '0');

/** "desde 29/11", or "desde 05:21" for today, on his clock (the page's). */
export function sinceLine(since: number, now: number): string {
	const d = new Date(since * 1000);
	const today = new Date(now * 1000);
	const sameDay =
		d.getFullYear() === today.getFullYear() && d.getMonth() === today.getMonth() && d.getDate() === today.getDate();
	return sameDay ? `desde ${two(d.getHours())}:${two(d.getMinutes())}` : `desde ${two(d.getDate())}/${two(d.getMonth() + 1)}`;
}

/** Who still waits, in words: the line under the request. */
export function whoLine(who: Who, now: number): string {
	if (who.kind === 'session') return `a ${who.name} espera`;
	if (who.kind === 'reminder') return 'lembrete seu';
	if (who.kind === 'central') return `a central leva, pela ${who.name}`;
	if (who.kind === 'unread')
		return who.closed ? `a ${who.name} está fechada, sem Estado lido` : `a ${who.name} ainda não falou desde o reinício`;
	const at = new Date(who.at * 1000);
	const when = sinceLine(who.at, now).replace('desde ', '');
	const hour = `${two(at.getHours())}:${two(at.getMinutes())}`;
	if (who.kind === 'kept') return `você trouxe de volta ${when.includes('/') ? `em ${when}` : `às ${hour}`}`;
	return `o chefe de ${who.sector} ainda pede, no quadro ${when.includes('/') ? `de ${when}` : `das ${hour}`}`;
}

/** When, in words: the hour for today, the day before. */
function whenWords(t: number, now: number): string {
	const d = new Date(t * 1000);
	const day = sinceLine(t, now).replace('desde ', '');
	return day.includes('/') ? `em ${day}` : `às ${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** Why one left, in words, with its proof. */
export function exitLine(exit: Exit, now: number): string {
	if (exit.by === 'answered') return `você respondeu ${whenWords(exit.at, now)}`;
	if (exit.by === 'replaced') return `a ${exit.name} disse que acabou, ${whenWords(exit.at, now)}`;
	if (exit.by === 'expired') {
		const due = new Date(exit.due * 1000);
		const hour = `${two(due.getHours())}:${two(due.getMinutes())}`;
		const day = new Date(now * 1000);
		day.setDate(day.getDate() - 1);
		const yesterday = due.toDateString() === day.toDateString();
		return yesterday ? `venceu ontem às ${hour}` : `venceu em ${two(due.getDate())}/${two(due.getMonth() + 1)} às ${hour}`;
	}
	return 'era o mesmo pedido de outra linha';
}

/** Waiting on him for three days or more: its age goes in terracotta. */
export const STALE_AFTER = 3 * 86_400;
export const isStale = (since: number, now: number): boolean => now - since >= STALE_AFTER;
export const expiredLine = (hour: string) => `venceu às ${hour}`;

/** The head of what left: how many, and since his look. */
export function leftHead(n: number, since: number | null, now: number): string {
	const many = n === 1 ? `${n} saiu` : `${n} saíram`;
	return since === null ? many : `${many} desde que você olhou, ${whenWords(since, now)}`;
}

/** A column shorter than this is a notebook's: what is his needs the room first. */
export const SHORT_COLUMN = 1000;
/**
 * How many lines of what happened a column of `height` pixels keeps while what is his is measured;
 * the room his list leaves under it then takes more, up to `NEWS_MAX`, before "mais N".
 */
export const newsRoom = (height: number): number => (height < SHORT_COLUMN ? 2 : NEWS_MAX);

export const FRONTS_TITLE = 'Frentes andando sem você';
export const FRONTS_SUB = 'onde está → o que vem';
export const moreFrontsLine = (n: number) => `mais ${n} andando`;
/** The fronts that are not on screen: the stopped (with a date, waiting on others) and the done today. */
export function frontsCount(stopped: number, closed: number): string {
	const parts: string[] = [];
	if (stopped) parts.push(`${stopped} ${stopped === 1 ? 'parada' : 'paradas'}`);
	if (closed) parts.push(`${closed} ${closed === 1 ? 'fechou hoje' : 'fecharam hoje'}`);
	return parts.join(' · ');
}
/**
 * How many fronts moving without him a column of `height` pixels keeps while what is his is
 * measured: none on a notebook's; the room left after what happened then takes more.
 */
export const frontsRoom = (height: number): number => (height < SHORT_COLUMN ? 0 : 3);
export const moreNewsLine = (n: number) => `mais ${n} desde que você olhou`;

/** When his look was, for the head of what happened; nothing before any. */
export const newsWhen = (since: number | null, now: number): string => (since === null ? '' : whenWords(since, now));

/** What happened, as shown while he looks: one per front, the newest, at most `NEWS_MAX`. */
export function mergeNews(shown: TodayNews[], got: TodayNews[]): TodayNews[] {
	const by = new Map(shown.map((n) => [n.front, n]));
	for (const n of got) if ((by.get(n.front)?.at ?? -Infinity) <= n.at) by.set(n.front, n);
	return [...by.values()].sort((a, b) => b.at - a.at).slice(0, NEWS_MAX);
}

/** What left, as shown while he looks: what came before stays, a newer proof replaces its own. */
export function mergeLeft(shown: TodayLeft[], got: TodayLeft[]): TodayLeft[] {
	const by = new Map(shown.map((l) => [l.entry.id, l]));
	for (const l of got) by.set(l.entry.id, l);
	return [...by.values()].sort((a, b) => b.exit.at - a.exit.at);
}

/** What one line says: its one request's title, or the oldest's with how many more. */
export function lineTitle(g: TodayGroup): string {
	const first = g.entries[0]?.title ?? g.front;
	return g.entries.length > 1 ? `${first} (+${g.entries.length - 1})` : first;
}

/** The word before the title: a line with a decision in it is one to decide. */
export const lineKind = (g: TodayGroup): 'Decisão' | 'Fazer' =>
	g.entries.some((e) => e.kind === 'decision') ? 'Decisão' : 'Fazer';

/**
 * How many untimed lines fit in `room` pixels, from the oldest: each needs its height, and once
 * one is left out the line "mais N" needs `moreHeight`. At least none; all when they all fit.
 */
export function fitting(room: number, heights: number[], moreHeight: number): number {
	const all = heights.reduce((a, b) => a + b, 0);
	if (all <= room) return heights.length;
	let used = moreHeight;
	let n = 0;
	for (const h of heights) {
		if (used + h > room) break;
		used += h;
		n += 1;
	}
	return n;
}

const isText = (v: unknown): v is string => typeof v === 'string';
const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);

function readWho(v: unknown): Who | null {
	if (!v || typeof v !== 'object') return null;
	const o = v as Record<string, unknown>;
	if ((o.kind === 'session' || o.kind === 'central') && isText(o.name)) return { kind: o.kind, name: o.name };
	if (o.kind === 'unread' && isText(o.name)) return { kind: 'unread', name: o.name, closed: o.closed === true };
	if (o.kind === 'chief' && isText(o.sector) && isNum(o.at)) return { kind: 'chief', sector: o.sector, at: o.at };
	if (o.kind === 'kept' && isNum(o.at)) return { kind: 'kept', at: o.at };
	if (o.kind === 'reminder' && isNum(o.due)) return { kind: 'reminder', due: o.due };
	return null;
}

function readEntry(v: unknown): TodayEntry | null {
	if (!v || typeof v !== 'object') return null;
	const o = v as Record<string, unknown>;
	if (!isText(o.id) || !isText(o.key) || !isText(o.title) || !isNum(o.asked_at)) return null;
	if (o.kind !== 'task' && o.kind !== 'decision') return null;
	const commands = Array.isArray(o.commands) ? o.commands.filter(isText) : [];
	const a = o.answer as Record<string, unknown> | undefined;
	const answer = a && isText(a.head) && isNum(a.room) ? { head: a.head, room: a.room } : null;
	return {
		id: o.id,
		key: o.key,
		kind: o.kind,
		title: o.title,
		commands,
		recommendation: isText(o.recommendation) ? o.recommendation : null,
		answer,
		asked_at: o.asked_at
	};
}

function readGroup(v: unknown): TodayGroup | null {
	if (!v || typeof v !== 'object') return null;
	const o = v as Record<string, unknown>;
	const who = readWho(o.who);
	if (!isText(o.front) || !who || !isNum(o.since) || !Array.isArray(o.entries)) return null;
	const entries = o.entries.map(readEntry).filter((e): e is TodayEntry => e !== null);
	if (!entries.length) return null;
	return {
		front: o.front,
		who,
		hour: isText(o.hour) ? o.hour : null,
		since: o.since,
		entries,
		expired: isText(o.expired) ? o.expired : null
	};
}

const readGroups = (v: unknown): TodayGroup[] =>
	Array.isArray(v) ? v.map(readGroup).filter((g): g is TodayGroup => g !== null) : [];

const ZERO: Tally = { open: 0, waiting: 0, answered: 0, replaced: 0, repeated: 0, nobody: 0 };

/** The block of a `today` message, checked field by field; null when it is not one. */
function readExit(v: unknown): Exit | null {
	if (!v || typeof v !== 'object') return null;
	const o = v as Record<string, unknown>;
	if (!isNum(o.at)) return null;
	if (o.by === 'answered') return { by: 'answered', at: o.at };
	if (o.by === 'replaced' && isText(o.name)) return { by: 'replaced', at: o.at, name: o.name };
	if (o.by === 'repeated' && isText(o.of)) return { by: 'repeated', at: o.at, of: o.of };
	if (o.by === 'expired' && isNum(o.due)) return { by: 'expired', at: o.at, due: o.due };
	return null;
}

function readLeft(v: unknown): TodayLeft[] {
	if (!Array.isArray(v)) return [];
	return v.flatMap((l) => {
		const o = (l ?? {}) as Record<string, unknown>;
		const entry = readEntry(o.entry);
		const exit = readExit(o.exit);
		return entry && exit ? [{ entry, exit }] : [];
	});
}

function readNews(v: unknown): TodayNews[] {
	if (!Array.isArray(v)) return [];
	return v.flatMap((n): TodayNews[] => {
		const o = (n ?? {}) as Record<string, unknown>;
		const b = (o.by ?? {}) as Record<string, unknown>;
		if (!isText(o.front) || !isText(o.text) || !isNum(o.at)) return [];
		if (b.kind === 'answer' && isText(b.key)) return [{ front: o.front, text: o.text, at: o.at, by: { kind: 'answer', key: b.key } }];
		if (b.kind === 'board' && isText(b.sector)) return [{ front: o.front, text: o.text, at: o.at, by: { kind: 'board', sector: b.sector } }];
		return [];
	});
}

function readFronts(v: unknown): TodayFronts {
	const o = (v ?? {}) as Record<string, unknown>;
	const moving = Array.isArray(o.moving)
		? o.moving.flatMap((l): TodayFront[] => {
				const f = (l ?? {}) as Record<string, unknown>;
				if (![f.sector_id, f.id, f.sector, f.front, f.short].every(isText)) return [];
				return [
					{
						sector_id: f.sector_id as string,
						id: f.id as string,
						sector: f.sector as string,
						front: f.front as string,
						short: f.short as string,
						key: isText(f.key) ? f.key : null
					}
				];
			})
		: [];
	return { moving, stopped: isNum(o.stopped) ? o.stopped : 0, closed: isNum(o.closed) ? o.closed : 0 };
}

/** The `today` message: its block, and the cut with what left and what happened after it (none from an older argosd). */
export function readToday(
	v: unknown,
	since?: unknown,
	left?: unknown,
	at?: unknown,
	news?: unknown,
	fronts?: unknown
): Today | null {
	if (!v || typeof v !== 'object') return null;
	const o = v as Record<string, unknown>;
	if (!Array.isArray(o.timed) || !Array.isArray(o.untimed)) return null;
	const t = (o.tally ?? {}) as Record<string, unknown>;
	const tally = Object.fromEntries(
		Object.keys(ZERO).map((k) => [k, isNum(t[k]) ? (t[k] as number) : 0])
	) as unknown as Tally;
	return {
		timed: readGroups(o.timed),
		untimed: readGroups(o.untimed),
		tally,
		since: isNum(since) ? since : null,
		left: readLeft(left),
		at: isNum(at) && at > 0 ? at : null,
		news: readNews(news),
		fronts: readFronts(fronts)
	};
}
