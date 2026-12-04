// The rail by groups: each group of the shown profile is a section with its own "+", in the order
// they were made, then "Sem grupo" with the rest. Which group a row is in is argosd's word
// (`group` in the row, the longest folder that holds its own); a profile with no group keeps the
// one plain list.

import type { RailGroup } from './companyRail';
import { suggestion } from './newSession';
import type { Group, SessionView } from './types';

export const NO_GROUP = 'Sem grupo';
/** The ninth folder beyond a group's own, as argosd says it. */
export const GROUP_FOLDERS_TOO_MANY = 'Um grupo leva até 8 pastas a mais.';

/** The groups of `profile`, in the order argosd keeps them. */
export const groupsOf = (groups: Group[], profile: string) => groups.filter((g) => g.profile === profile);

/** One section per group, even an empty one (its "+" is the way in), then the rows of none. */
export function groupSections(rows: SessionView[], groups: Group[], profile: string): RailGroup[] {
	const mine = groupsOf(groups, profile);
	const rest = rows.filter((r) => !r.central);
	if (!mine.length) return [{ label: '', count: '', rows: rest }];
	const ids = new Set(mine.map((g) => g.id));
	const sections: RailGroup[] = mine.map((g) => ({
		label: g.label,
		count: '',
		rows: rest.filter((r) => r.group === g.id),
		group: g
	}));
	const loose = rest.filter((r) => !r.group || !ids.has(r.group));
	if (loose.length) sections.push({ label: NO_GROUP, count: '', rows: loose });
	return sections;
}

/**
 * The name a session opened by a group's "+" is born with: the group folder's suggestion, then
 * `-2`, `-3`… as `free_name` does, the first no row of the rail holds. Without a suggestion
 * (the home folder), `sessao`.
 */
export function provisionalName(group: Group, sessions: SessionView[], home: string): string {
	const base = suggestion(group.folder, home).replace(/-+$/, '') || 'sessao';
	const taken = new Set(sessions.map((s) => s.name));
	if (!taken.has(base) && base !== 'central') return base;
	for (let n = 2; n <= 99; n++) {
		const name = `${base.slice(0, 40 - String(n).length - 1)}-${n}`;
		if (!taken.has(name)) return name;
	}
	return base;
}

/** The label a new group of `folder` proposes, as `default_label`: its last name. */
export function groupLabel(folder: string): string {
	const last = folder.replace(/\/+$/, '').split('/').pop() ?? '';
	return [...last].slice(0, 40).join('');
}
