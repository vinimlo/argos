// The Fila lens: the work queue of the one argosd of the Mac, for every profile. argosd sends it
// only to the client that asked (`queue`): each class with what holds its slots and what waits,
// and how many commands ran with no argosd. This holds the reading and the words of the drawing.
// A job says its program and its session, never its command (`argos_core::queue::Tag`).

export type Cls = 'sessao' | 'fundo' | 'local' | 'leve';
export type Why = 'full' | 'short' | 'awake';

export interface Job {
	id: number;
	key: string | null;
	pid: number | null;
	secs: number;
	label: string | null;
	who: string | null;
	profile: string | null;
}

export interface Wait extends Job {
	his: boolean;
	late: boolean;
}

export interface QueueClass {
	cls: Cls;
	/** 0 is no cap. */
	slots: number;
	held: Job[];
	waiting: Wait[];
	why: Why | null;
}

export interface Bare {
	count: number;
	first: number;
	last: number;
}

export interface QueueView {
	classes: QueueClass[];
	bare: Bare | null;
}

const CLASSES: Cls[] = ['sessao', 'fundo', 'local', 'leve'];
const WHYS: Why[] = ['full', 'short', 'awake'];
const WHY_TEXT: Record<Why, string> = { full: 'vagas cheias', short: 'memória', awake: '20 acordadas' };

/** A class as he reads it. */
export function className(cls: Cls): string {
	return cls === 'sessao' ? 'sessões' : cls;
}

/** What a job shows as its program: its label, else a word. Never its key: a routine's key is its own
 * name (`vaga fundo --chave <label>`), and a key may say what he never asked to see. */
function program(cls: Cls, job: Job): string {
	return job.label ?? (cls === 'fundo' ? 'rotina' : 'comando');
}

const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const str = (v: unknown): string | null => (typeof v === 'string' && v !== '' ? v : null);

function readJob(v: unknown): Job | null {
	if (!v || typeof v !== 'object') return null;
	const o = v as Record<string, unknown>;
	if (!isNum(o.id) || !isNum(o.secs)) return null;
	return {
		id: o.id,
		key: str(o.key),
		pid: isNum(o.pid) ? o.pid : null,
		secs: Math.max(0, o.secs),
		label: str(o.label),
		who: str(o.who),
		profile: str(o.profile)
	};
}

function readWait(v: unknown): Wait | null {
	const job = readJob(v);
	if (!job) return null;
	const o = v as Record<string, unknown>;
	return { ...job, his: o.urgency === 'his', late: o.late === true };
}

const list = <T>(v: unknown, read: (x: unknown) => T | null): T[] =>
	Array.isArray(v) ? v.map(read).filter((x): x is T => x !== null) : [];

/** The `queue` message's classes and count, field by field; null when it is not one. */
export function readQueue(classes: unknown, bare: unknown): QueueView | null {
	if (!Array.isArray(classes)) return null;
	const read: QueueClass[] = [];
	for (const v of classes) {
		if (!v || typeof v !== 'object') continue;
		const o = v as Record<string, unknown>;
		const cls = o.class as Cls;
		// A class a newer argosd has and this window does not know is left out.
		if (!CLASSES.includes(cls) || !isNum(o.slots)) continue;
		read.push({
			cls,
			slots: o.slots,
			held: list(o.held, readJob),
			waiting: list(o.waiting, readWait),
			why: WHYS.includes(o.why as Why) ? (o.why as Why) : null
		});
	}
	let b: Bare | null = null;
	if (bare && typeof bare === 'object') {
		const o = bare as Record<string, unknown>;
		if (isNum(o.count) && isNum(o.first) && isNum(o.last) && o.count > 0)
			b = { count: o.count, first: o.first, last: o.last };
	}
	return { classes: read, bare: b };
}

/** The three numbers on top: jobs holding a slot (sessions are counted by the rail), waiting, and
 * commands with no queue. */
export function numbers(q: QueueView): { running: number; waiting: number; bare: number } {
	let running = 0;
	let waiting = 0;
	for (const c of q.classes) {
		if (c.cls !== 'sessao') running += c.held.length;
		waiting += c.waiting.length;
	}
	return { running, waiting, bare: q.bare?.count ?? 0 };
}

/** A class's slots, under its name. */
export function slotsLine(c: QueueClass): string {
	if (c.slots === 0) return `${c.held.length} rodando, sem teto`;
	if (c.cls === 'sessao') {
		// Since 03/12 a wake, a message, a reminder or a talk goes past the 20 awake: only a
		// "Retomar todas" and the chiefs wait for them (argosd's `queue::AWAKE_HOLDS`).
		if (c.why === 'awake') return '20 acordadas: só o Retomar todas e os chefes esperam';
		return c.held.length === 0 ? 'nada abrindo' : `${c.held.length} de ${c.slots} abrindo`;
	}
	if (c.slots === 1) return c.held.length === 0 ? 'livre' : 'ocupada';
	const free = c.slots - c.held.length;
	if (c.held.length === 0) return `${c.slots} livres`;
	return free > 0 ? `${c.held.length} de ${c.slots} ocupadas` : `${c.slots} de ${c.slots} ocupadas`;
}

export interface JobRow {
	id: number;
	cls: Cls;
	/** The program, else the job's key. */
	program: string;
	who: string | null;
	profile: string | null;
	age: string;
	secs: number;
}

/** What runs now, outside the sessions, longest first. */
export function jobRows(q: QueueView): JobRow[] {
	return q.classes
		.filter((c) => c.cls !== 'sessao')
		.flatMap((c) =>
			c.held.map((j) => ({
				id: j.id,
				cls: c.cls,
				program: program(c.cls, j),
				who: j.who,
				profile: j.profile,
				age: age(j.secs),
				secs: j.secs
			}))
		)
		.sort((a, b) => b.secs - a.secs || a.id - b.id);
}

export interface WaitLine {
	head: string;
	rest: string;
	late: boolean;
}

/** Who waits: the sessions as one line, with the oldest; each job on its own. */
export function waitLines(q: QueueView): WaitLine[] {
	const out: WaitLine[] = [];
	for (const c of q.classes) {
		if (c.waiting.length === 0) continue;
		if (c.cls === 'sessao') {
			const oldest = Math.max(...c.waiting.map((w) => w.secs));
			const n = c.waiting.length;
			const his = c.waiting.every((w) => w.his);
			const head = `${n} ${n === 1 ? 'sessão' : 'sessões'}${his ? (n === 1 ? ' sua' : ' suas') : ''}`;
			const why = c.why === 'awake' ? 'uma vaga de acordada' : `a vez de abrir${c.why ? ` (${WHY_TEXT[c.why]})` : ''}`;
			const verb = n === 1 ? 'espera' : 'esperam';
			const late = c.waiting.some((w) => w.late);
			const tail = `${n === 1 ? 'Espera' : 'A mais antiga espera'} há ${age(oldest)}${late ? ', atrasada' : ''}.`;
			out.push({ head, rest: `${verb} ${why}. ${tail}`, late });
			continue;
		}
		for (const w of c.waiting) {
			const head = [program(c.cls, w), w.who].filter(Boolean).join(' · ');
			const why = c.why ? ` (${WHY_TEXT[c.why]})` : '';
			const late = w.late ? ', atrasada' : '';
			out.push({ head, rest: `espera uma vaga ${c.cls}${why}, há ${age(w.secs)}${late}.`, late: w.late });
		}
	}
	return out;
}

/** An age as he reads it: seconds, minutes, then hours and minutes. */
export function age(secs: number): string {
	const s = Math.max(0, Math.floor(secs));
	if (s < 60) return `${s} s`;
	const m = Math.floor(s / 60);
	if (m < 60) return `${m} min`;
	return `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, '0')} min`;
}

/** The last line: the commands that ran with no argosd to queue them. */
export function bareLine(bare: Bare | null): string {
	if (!bare) return 'Nenhum comando rodou sem fila desde a última queda do argosd.';
	return bare.count === 1
		? '1 comando rodou sem fila, com o argosd fora.'
		: `${bare.count} comandos rodaram sem fila, com o argosd fora.`;
}
