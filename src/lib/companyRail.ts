import type { Group, SessionView } from './types';

export interface PostView { name: string; label: string; role: string; holder: string | null; tasks: string[] }
export interface SectorView { id: string; label: string; sessions: number; waiting: number; stuck: number; to_hire: number; posts: PostView[] }
export interface CompanyView { sectors: SectorView[]; services: PostView[]; bench: string[]; waiting: string[]; stuck: string[]; done: string[] }
export interface RailGroup { label: string; count: string; rows: SessionView[]; /** A group of folders (`groupRail`): its header has the "+" and the menu. */ group?: Group }

/** Central keeps its plate. Each other row appears once, in its original rail order within a group. */
export function railGroups(rows: SessionView[], company: CompanyView | null): RailGroup[] {
	const rest = rows.filter(r => !r.central);
	if (!company) return [{ label: '', count: '', rows: rest }];
	const taken = new Set<string>();
	const group = (label: string, posts: PostView[], count = ''): RailGroup => {
		const keys = new Set(posts.flatMap(p => p.holder ? [p.holder, ...p.tasks] : p.tasks));
		const members = rest.filter(r => !taken.has(r.key) && keys.has(r.key));
		members.forEach(r => taken.add(r.key));
		return { label, count, rows: members };
	};
	const groups = company.sectors.map(s => group(s.label, s.posts,
		`${s.sessions} ${s.sessions === 1 ? 'sessão' : 'sessões'} · ${s.waiting} esperando você`));
	if (company.services.length) groups.push(group('Serviços', company.services));
	const loose = rest.filter(r => !taken.has(r.key));
	// An asleep row is not open, but no one closed it: it wakes by itself, so it is not "Fechadas".
	const asleep = loose.filter(r => !r.open && r.asleep);
	if (asleep.length) groups.push({ label: 'Dormindo', count: '', rows: asleep });
	const closed = loose.filter(r => !r.open && !r.asleep);
	if (closed.length) groups.push({ label: 'Fechadas', count: '', rows: closed });
	groups.push({ label: 'Bancada', count: '', rows: loose.filter(r => r.open) });
	return groups;
}

/**
 * The rows the Central view lists. His yes of 24/11, 01:12 ("podemos adotar essa regra para o trilho
 * central sim") answered: the central, who holds a fixed post, who waits on him and what is not hung
 * on a post yet stay; a session hung on a post shows only in the Empresa view and the map. So a task
 * of a post leaves this list unless it waits on him. Two readings are this session's, not his words:
 * "waits on him" also counts a question or a permission on its screen (as the rail's own gold does),
 * and the session on screen stays, so the list always shows where he is. A stuck task does not come
 * back (offered to him as a suggestion: every task parked overnight would). The services and the
 * closed rows stay. In the rail's own order.
 */
export function centralRail(rows: SessionView[], company: CompanyView | null, chosen: string | null): SessionView[] {
	const rest = rows.filter(r => !r.central);
	if (!company) return rest;
	const tasks = new Set([...company.sectors.flatMap(s => s.posts), ...company.services].flatMap(p => p.tasks));
	const waiting = new Set(company.waiting);
	return rest.filter(r => !tasks.has(r.key) || waiting.has(r.key) || r.activity === 'waiting' || r.key === chosen);
}

/** Only a task or bench session moves; holders keep their fixed posts. */
export function assignmentOptions(c: CompanyView, row: SessionView) {
	const posts = [...c.sectors.flatMap(s => s.posts), ...c.services];
	if (!row.open || row.central || posts.some(p => p.holder === row.key)) return [];
	if (posts.some(p => p.tasks.includes(row.key))) return [{ post: null, text: 'Voltar para a bancada' }];
	return c.bench.includes(row.key) ? posts.map(p => ({ post: p.name, text: `Passar para ${p.name}` })) : [];
}
