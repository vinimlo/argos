import { describe, expect, test } from 'vitest';

import {
	ARRIVING_LABEL,
	ARRIVING_NOTICE,
	ASLEEP_LABEL,
	QUEUED_LABEL,
	HOST_LABEL,
	afterDismiss,
	dismissNote,
	OLDER_CONFIRM_MS,
	olderAnswer,
	olderNote,
	resumableCount,
	byBirth,
	centralAction,
	centralless,
	centralNotice,
	centralOf,
	emptyLine,
	endMessage,
	keyOf,
	listRows,
	outsideLabel,
	outsideRows,
	paneNotice,
	paneState,
	plateLine,
	moveTarget,
	nextWaiting,
	outsideOf,
	profileItems,
	profileLabel,
	profileWaits,
	railRows,
	rowActions,
	stateOf,
	waitingCount,
	waitingLine,
	whereLine
} from '../src/lib/rail';
import type { OutsideView, SessionView } from '../src/lib/types';

function session(over: Partial<SessionView> = {}): SessionView {
	return {
		key: `k${over.number ?? 2}`,
		number: 2,
		name: `s${over.number ?? 2}`,
		cwd: '/Users/v/workspace',
		central: false,
		open: true,
		activity: 'idle',
		reason: null,
		claude_session_id: null,
		closed_at: null,
		reading: 'duckos',
		pid: 4242,
		arriving: false,
		profile: 'workspace',
		...over
	};
}

const closed = (number: number, closed_at: number) =>
	session({ number, open: false, activity: null, closed_at });

const central = session({ number: 1, name: 'central', central: true, activity: 'working' });

describe('the rail', () => {
	test('it does not wait for him', () => {
		expect(waitingCount([session({ activity: 'background' })])).toBe(0);
	});





	test('a fallen central is said at the top', () => {
		const fallen = { ...central, open: false, activity: null, closed_at: 5 };
		expect(centralNotice([session(), fallen], 'workspace')).toBe('A central está fechada.');
		expect(centralNotice([session(), central], 'workspace')).toBeNull();
		expect(centralNotice([session()], 'workspace')).toBeNull();
	});
});

test('how many sessions wait for him: the open ones, a closed one never', () => {
	const rail = [
		central,
		session({ number: 3, activity: 'waiting', reason: 'question' }),
		session({ number: 4, activity: 'waiting', reason: 'failed' }),
		session({ number: 5, activity: 'working' }),
		closed(6, 10)
	];
	expect(waitingCount(rail)).toBe(2);
	expect(waitingCount([central])).toBe(0);
	expect(waitingLine(2)).toBe('2 esperando você');
	expect(waitingLine(1)).toBe('1 esperando você');
	expect(waitingLine(0)).toBeNull();
});

describe('the rows of a profile', () => {
	const central = session({ key: 'c', number: 1, central: true });
	const gama = session({ key: 'g', number: 2 });
	const argos = session({ key: 'a', number: 3 });
	const estudio = session({ key: 'r', number: 4, profile: 'estudio' });

	test('the central first, then the order of the file, in that profile', () => {
		const keys = (id: string) => railRows([gama, central, estudio, argos], id).map((s) => s.key);
		expect(keys('workspace')).toEqual(['c', 'g', 'a']);
		expect(keys('estudio')).toEqual(['r']);
	});

	test('a closed session stays in its place', () => {
		const closed = session({ key: 'g', open: false, activity: null, closed_at: 5 });
		expect(railRows([central, closed, argos], 'workspace').map((s) => s.key)).toEqual(['c', 'g', 'a']);
	});

	// The window is installed before the background process restarts, and in between its rail is whole.
	test('a session from an older process has no profile and is in the default one', () => {
		expect(railRows([session({ key: 'v', profile: '' })], 'workspace').map((s) => s.key)).toEqual(['v']);
	});

	// Moving a live terminal in the page is no part of moving a row of the rail.
	test('the terminals keep the order they were born in', () => {
		expect(byBirth([argos, gama, central]).map((s) => s.key)).toEqual(['c', 'g', 'a']);
	});

});

describe('what waits', () => {
	const waiting = (key: string, profile = 'workspace') => session({ key, activity: 'waiting', profile });
	const quiet = (key: string) => session({ key });
	const out = (id: string, profile: string, activity: OutsideView['activity'] = 'waiting'): OutsideView => ({
		claude_session_id: id,
		cwd: '/x',
		title: null,
		activity,
		reason: null,
		host: 'iterm',
		reading: 'duckos',
		profile
	});

	test('the count takes the sessions outside too', () => {
		expect(waitingCount([waiting('a'), quiet('b')], [out('x', 'workspace'), out('y', 'workspace', 'idle')])).toBe(2);
	});

	test('the sessions outside filter with the profile, and those on their way in are not listed', () => {
		const here = session({ key: 'a', claude_session_id: 'x' });
		const ids = (id: string) => outsideOf([out('x', 'estudio'), out('y', 'estudio'), out('z', 'workspace')], [here], id);
		expect(ids('estudio').map((o) => o.claude_session_id)).toEqual(['y']);
		expect(ids('workspace').map((o) => o.claude_session_id)).toEqual(['z']);
	});

	test('a closed profile says when something waits in it', () => {
		expect(profileWaits([waiting('a', 'estudio')], [], 'estudio')).toBe(true);
		expect(profileWaits([waiting('a', 'estudio')], [], 'workspace')).toBe(false);
		expect(profileWaits([quiet('a')], [out('x', 'estudio')], 'estudio')).toBe(true);
	});

	test('the next one after the chosen, coming round', () => {
		const rows = [waiting('a'), quiet('b'), waiting('c')];
		expect(nextWaiting(rows, 'a')?.key).toBe('c');
		expect(nextWaiting(rows, 'b')?.key).toBe('c');
		expect(nextWaiting(rows, 'c')?.key).toBe('a');
		expect(nextWaiting(rows, null)?.key).toBe('a');
		expect(nextWaiting([quiet('b')], 'b')).toBeNull();
	});
});

describe('a move on the rail', () => {
	const rows = [
		session({ key: 'central', central: true }),
		session({ key: 'a' }),
		session({ key: 'b' }),
		session({ key: 'c' })
	];

	test('it says which session it goes before, or the end', () => {
		expect(moveTarget(rows, 'c', 1)).toEqual({ before: 'a' });
		expect(moveTarget(rows, 'a', 2)).toEqual({ before: 'c' });
		expect(moveTarget(rows, 'a', 3)).toEqual({ before: null });
	});

	test('where it already is, nothing moves', () => {
		expect(moveTarget(rows, 'a', 1)).toBeNull();
	});

	test('past either end, nothing moves', () => {
		expect(moveTarget(rows.slice(1), 'a', -1)).toBeNull();
		expect(moveTarget(rows, 'c', 4)).toBeNull();
	});

	test('no row passes the central, and the central stays', () => {
		expect(moveTarget(rows, 'c', 0)).toBeNull();
		expect(moveTarget(rows, 'central', 2)).toBeNull();
	});

	test('with no central, the first place is free', () => {
		expect(moveTarget(rows.slice(1), 'c', 0)).toEqual({ before: 'a' });
	});
});

describe('what Encerrar promises', () => {
	// Seen on 01/11 with a real Claude Code: `/exit` stops at its own question while a command runs.
	test('with a command behind it, the terminal asks what to do with it', () => {
		expect(endMessage(session({ claude_session_id: 'c1', activity: 'background' }))).toBe(
			'O terminal vai perguntar o que fazer com o que roda em segundo plano. A conversa pode ser retomada.'
		);
	});

	// The Conversa left the column on 06/11: nothing there reads the whole conversation now.
	test('a session with a conversation can be resumed', () => {
		expect(endMessage(session({ claude_session_id: 'c1' }))).toBe('A conversa pode ser retomada.');
	});

	test('a session whose reading stays in the terminal can still be resumed', () => {
		expect(endMessage(session({ claude_session_id: 'c1', reading: 'unknown' }))).toBe(
			'A conversa pode ser retomada.'
		);
	});

	// Review of #70: on a line its window sent into Claude Code's background, `/exit` only detaches
	// the window, and the conversation keeps running there.
	test('a line on a conversation in the background says it keeps running there', () => {
		const forked = session({ claude_session_id: 'c1', forked: true });
		const phrase =
			'A conversa segue rodando no fundo do Claude Code: encerrar fecha esta sessão, não a conversa.';
		expect(endMessage(forked)).toBe(phrase);
		expect(endMessage({ ...forked, activity: 'background' })).toBe(phrase);
		expect(endMessage(session({ claude_session_id: 'c1', forked: false }))).toBe(
			'A conversa pode ser retomada.'
		);
	});

	test('a session still opening has no conversation to resume', () => {
		expect(endMessage(session({ activity: 'starting', claude_session_id: null }))).toBe(
			'Ela ainda não tem conversa guardada: encerrar não deixa nada para retomar.'
		);
	});
});

describe('sessions outside argos', () => {
	const outside = (over: Partial<OutsideView> = {}): OutsideView => ({
		claude_session_id: 'c-out',
		cwd: '/Users/v/workspace/apps/gama',
		title: 'Plano do artefato Claude',
		activity: 'waiting',
		reason: 'question',
		host: 'iterm',
		reading: 'duckos',
		profile: 'workspace',
		...over
	});

	test('the outside sessions show apart, without the ones already on their way', () => {
		const onWay = session({ number: 4, open: false, activity: null, closed_at: 5, arriving: true, claude_session_id: 'c-way' });
		const rows = outsideRows([outside(), outside({ claude_session_id: 'c-way' })], [central, onWay]);
		expect(rows.map((o) => o.claude_session_id)).toEqual(['c-out']);
		expect(HOST_LABEL).toEqual({ iterm: 'no iTerm', claude_app: 'no app do Claude', other: 'fora do argos' });
		expect(ARRIVING_LABEL).toBe('entra quando você fechar a de fora');
	});

	test('an outside session with no title shows its folder', () => {
		expect(outsideLabel(outside())).toBe('Plano do artefato Claude');
		expect(outsideLabel(outside({ title: null }))).toBe('gama');
	});
});

test('the pane of a conversation on its way in says where it is, not that its screen was lost', () => {
	const lost = 'A tela dessa sessão não ficou guardada.';
	const arriving = session({ open: false, activity: null, arriving: true });
	expect(paneState(arriving)).toBe(ARRIVING_LABEL);
	expect(paneNotice(arriving, lost)).toBe(ARRIVING_NOTICE);
	expect(ARRIVING_NOTICE).toBe('A conversa entra aqui quando você fechar a sessão de fora (/exit lá).');
	const gone = closed(3, 100);
	expect(paneState(gone)).toBe('fechada');
	expect(paneNotice(gone, lost)).toBe(lost);
	expect(paneNotice(gone, undefined)).toBeUndefined();
	expect(paneState(session({ activity: 'working' }))).toBe('trabalhando');
});

describe('the central on its plate', () => {
	const central = session({ number: 1, name: 'central', central: true });
	const open = (number: number) => session({ number, name: `s${number}` });

	test('each profile finds its own central', () => {
		const estudio = session({ number: 9, name: 'x', profile: 'estudio' });
		expect(centralOf([central, open(2), estudio], 'workspace')?.key).toBe(central.key);
		expect(centralOf([central, open(2), estudio], 'estudio')).toBeNull();
	});

	test('the list holds every row but the central, in the same order', () => {
		expect(listRows([central, open(3), open(2)]).map((s) => s.number)).toEqual([3, 2]);
	});

	test('with a central the first row of the list is Cmd+2', () => {
		const rows = [central, open(2), open(3)];
		expect(keyOf(rows, central.key)).toBe('⌘1');
		expect(keyOf(rows, 'k2')).toBe('⌘2');
	});

	test('with no central the first row of the list is Cmd+1', () => {
		expect(keyOf([open(2), open(3)], 'k2')).toBe('⌘1');
	});

	test('past the ninth place a row has no key', () => {
		const rows = Array.from({ length: 11 }, (_, i) => open(i + 2));
		expect(keyOf(rows, 'k10')).toBe('⌘9');
		expect(keyOf(rows, 'k11')).toBeNull();
		expect(keyOf(rows, 'nobody')).toBeNull();
	});

	test('the plate counts the open sessions beside the central', () => {
		const closed = session({ number: 4, open: false, activity: null });
		expect(plateLine([central, open(2), open(3), closed], central)).toBe('Acompanhando 2 sessões');
		expect(plateLine([central, open(2)], central)).toBe('Acompanhando 1 sessão');
		expect(plateLine([central], central)).toBe('Nenhuma outra sessão aberta');
	});

	test('a closed central says so on the plate', () => {
		const fallen = session({ number: 1, central: true, open: false, activity: null });
		expect(plateLine([fallen, open(2)], fallen)).toBe('A central está fechada.');
	});

	test('a profile with no central says so on the plate', () => {
		expect(plateLine([open(2)], null)).toBe('Este perfil ainda não tem central');
	});

	test('a row dragged in the list lands where the rail counts it', () => {
		const withCentral = [central, open(2), open(3), open(4)];
		const offset = centralOf(withCentral, 'workspace') ? 1 : 0;
		expect(moveTarget(withCentral, 'k4', 0 + offset)).toEqual({ before: 'k2' });
		const without = [open(2), open(3), open(4)];
		expect(moveTarget(without, 'k4', 0)).toEqual({ before: 'k2' });
	});
});

describe('the state of a session', () => {
	test('a closed session says it, and one on its way in says where it is', () => {
		expect(stateOf(session({ open: false, activity: null }))).toEqual({ tone: 'closed', text: 'fechada' });
		expect(stateOf(session({ open: false, activity: null, arriving: true })).text).toBe(ARRIVING_LABEL);
	});

	test('a closed session in the queue of Retomar todas says it waits its wave', () => {
		const waits = session({ open: false, activity: null, queued: true });
		expect(QUEUED_LABEL).toBe('na fila');
		expect(stateOf(waits)).toEqual({ tone: 'closed', text: 'na fila' });
		expect(paneState(waits)).toBe('na fila');
		// His click opens it now, ahead of the waves.
		expect(rowActions(waits).map((a) => a.action)).toContain('resume');
	});

	test('a sleeping session says it sleeps, and its Retomar wakes it', () => {
		const asleep = session({ open: false, activity: null, asleep: true, claude_session_id: 'c-a' });
		expect(ASLEEP_LABEL).toBe('dormindo');
		expect(stateOf(asleep)).toEqual({ tone: 'closed', text: 'dormindo' });
		expect(paneState(asleep)).toBe('dormindo');
		expect(rowActions(asleep).map((a) => a.action)).toContain('resume');
		// Waiting its wave says that first: it is on its way back.
		expect(stateOf({ ...asleep, queued: true }).text).toBe('na fila');
	});

	test('Retomar todas leaves the sleeping rows asleep', () => {
		const rows = [
			session({ key: 'a', open: false, activity: null, claude_session_id: 'c-a' }),
			session({ key: 'b', open: false, activity: null, claude_session_id: 'c-b', asleep: true })
		];
		expect(resumableCount(rows)).toBe(1);
	});

	test('Retomar todas does not count a closed row with no conversation to resume (69838f03)', () => {
		const rows = [
			session({ key: 'a', open: false, activity: null, claude_session_id: 'c-a', empty: true }),
			session({ key: 'b', open: false, activity: null, claude_session_id: 'c-b', empty: true })
		];
		// Only empty rows left: no button that would open nothing.
		expect(resumableCount(rows)).toBe(0);
		expect(resumableCount([...rows, session({ key: 'c', open: false, activity: null, claude_session_id: 'c-c' })])).toBe(1);
	});

	test('Retomar todas counts only the closed rows not already waiting', () => {
		const rows = [
			session({ key: 'a', open: false, activity: null, claude_session_id: 'c-a' }),
			session({ key: 'b', open: false, activity: null, claude_session_id: 'c-b', queued: true }),
			session({ key: 'c', open: false, activity: null, claude_session_id: 'c-c', arriving: true }),
			session({ key: 'd', open: false, activity: null, claude_session_id: null }),
			session({ key: 'e', claude_session_id: 'c-e' })
		];
		expect(resumableCount(rows)).toBe(1);
	});

	test('a session that waits says why', () => {
		expect(stateOf(session({ activity: 'waiting', reason: 'question' }))).toEqual({
			tone: 'waiting',
			text: 'esperando você: pergunta'
		});
	});

	test('an open session with no state yet is opening', () => {
		expect(stateOf(session({ activity: null }))).toEqual({ tone: 'starting', text: 'abrindo' });
	});

	test('on a Mac with no Janus a session says it has no state', () => {
		// Mutation: no word for it -> the row says "undefined".
		expect(stateOf(session({ activity: 'unknown' }))).toEqual({ tone: 'unknown', text: 'sem estado' });
		expect(paneState(session({ activity: 'unknown' }))).toBe('sem estado');
	});
});

describe('what a right click on a row offers', () => {
	const words = (s: SessionView) => rowActions(s).map((a) => a.text);

	test('an open session is renamed or ended', () => {
		expect(words(session())).toEqual(['Renomear', 'Encerrar']);
	});

	test('a closed session is resumed or taken off the rail', () => {
		expect(words(session({ open: false, closed_at: 1 }))).toEqual(['Retomar', 'Tirar do trilho']);
	});

	test('the central is never renamed nor taken off', () => {
		expect(words(central)).toEqual(['Encerrar']);
		expect(words({ ...central, open: false, closed_at: 1 })).toEqual(['Retomar']);
	});

	test('a session on its way in is not resumed again', () => {
		expect(words(session({ open: false, closed_at: 1, arriving: true }))).toEqual(['Tirar do trilho']);
	});

	test('what asks something before acting says so', () => {
		expect(rowActions(session()).map((a) => a.asks)).toEqual([true, true]);
		expect(rowActions(session({ open: false, closed_at: 1 })).map((a) => a.asks)).toEqual([false, false]);
	});
});

describe('the profiles, as the perfis table and policy say (spec perfis §11)', () => {
	const PROFILES = [
		{ id: 'workspace', root: null },
		{ id: 'oficina', root: '/h/oficina', label: 'Oficina' }
	];

	test("a profile's word is its label", () => {
		expect(profileLabel('oficina', PROFILES)).toBe('Oficina');
	});

	test('a profile with no label shows its id with a capital letter', () => {
		// An old daemon sends no label, and the policy may have no `rotulo` yet.
		expect(profileLabel('workspace', PROFILES)).toBe('Workspace');
		expect(profileLabel('sumida', PROFILES)).toBe('Sumida');
	});

	test('an empty profile says where a session of it is born', () => {
		expect(emptyLine('oficina', PROFILES)).toBe('Nenhuma sessão de Oficina aqui. ⌘N abre uma em /h/oficina.');
		expect(emptyLine('workspace', PROFILES)).toBe('Nenhuma sessão aqui.');
	});

	test('a prepared profile says that no folder opens in it yet, and has no central', () => {
		// perfis prepared it without moving any folder into it: no session can be of it, and argosd
		// opens no central there. Mutation: no look at `prepared` -> "Nenhuma sessão aqui." and an
		// offer to open a central argosd would refuse.
		const withPrepared = [...PROFILES, { id: 'loja', root: null, label: 'Loja', prepared: true }];
		expect(emptyLine('loja', withPrepared)).toBe('Perfil preparado: nenhuma pasta abre nele ainda.');
		expect(centralless('loja', withPrepared, false)).toBe(true);
		expect(centralless('oficina', withPrepared, false)).toBe(false);
		expect(centralless('oficina', withPrepared, true)).toBe(true);
		// What the plate and its offer read from it: nothing.
		expect(plateLine([], null, centralless('loja', withPrepared, false))).toBeNull();
		expect(centralAction(null, centralless('loja', withPrepared, false))).toBeNull();
	});

	test('with no table there is no plate: no profile is known, so no central either', () => {
		// Mutation: the old line -> a tester's Mac is told to run a target in a folder only one Mac has.
		expect(plateLine([], null, true)).toBeNull();
		expect(plateLine([], null)).toBe('Este perfil ainda não tem central');
	});

	test('two centrals numbered 1 keep their order, and each is its profile\'s first key', () => {
		const w = session({ key: 'w', number: 1, central: true, profile: 'workspace' });
		const o = session({ key: 'o', number: 1, central: true, profile: 'oficina' });
		const x = session({ key: 'x', number: 2, profile: 'oficina' });
		expect(byBirth([w, x, o]).map((s) => s.key)).toEqual(['w', 'o', 'x']);
		expect(keyOf(railRows([w, x, o], 'oficina'), 'o')).toBe('⌘1');
		expect(keyOf(railRows([w, x, o], 'workspace'), 'w')).toBe('⌘1');
	});
});

describe("the profile title's menu (his pick B, 12/11)", () => {
	const PROFILES = [
		{ id: 'workspace', root: '/h/w', label: 'Pessoal' },
		{ id: 'oficina', root: '/h/o', label: 'Oficina' },
		{ id: 'loja', root: null, label: 'Loja', prepared: true },
		{ id: 'vazio', root: '/h/v' }
	];
	const here = [
		central,
		session({ number: 2 }),
		session({ number: 3, open: false, activity: null, closed_at: 9 }),
		session({ key: 'o4', number: 4, profile: 'oficina', activity: 'waiting' })
	];
	const outside = (profile: string): OutsideView => ({
		claude_session_id: 'fora',
		cwd: '/x',
		title: null,
		activity: 'waiting',
		reason: null,
		host: 'iterm',
		reading: 'duckos',
		profile
	});

	test('it lists every profile in the order argosd sent them, the one shown checked', () => {
		const items = profileItems(here, [], PROFILES, 'workspace');
		expect(items.map((i) => [i.id, i.label, i.shown])).toEqual([
			['workspace', 'Pessoal', true],
			['oficina', 'Oficina', false],
			['loja', 'Loja', false],
			['vazio', 'Vazio', false]
		]);
	});

	test("each says how many rows its rail has, the central and the closed ones counted, and a prepared one says so", () => {
		// Mutation: open rows only -> '2 sessões'; no look at `prepared` -> 'nenhuma sessão' for the shop.
		expect(profileItems(here, [], PROFILES, 'workspace').map((i) => i.count)).toEqual([
			'3 sessões',
			'1 sessão',
			'preparado',
			'nenhuma sessão'
		]);
		expect(profileItems(here, [], PROFILES, 'workspace').map((i) => i.prepared)).toEqual([false, false, true, false]);
	});

	test('each has the key that shows it, by its place in the list, up to the ninth', () => {
		expect(profileItems(here, [], PROFILES, 'workspace').map((i) => i.key)).toEqual(['⇧⌘1', '⇧⌘2', '⇧⌘3', '⇧⌘4']);
		const ten = Array.from({ length: 10 }, (_, i) => ({ id: `p${i + 1}`, root: `/h/${i + 1}` }));
		const keys = profileItems([], [], ten, 'p1').map((i) => i.key);
		expect(keys[8]).toBe('⇧⌘9');
		expect(keys[9]).toBeNull();
	});

	test('the mark is on a profile where something waits for him, never on the one shown', () => {
		expect(profileItems(here, [], PROFILES, 'workspace').map((i) => i.waits)).toEqual([false, true, false, false]);
		// Shown, the waiting one has its rail to say it.
		expect(profileItems(here, [], PROFILES, 'oficina').map((i) => i.waits)).toEqual([false, false, false, false]);
		// A session outside argos counts as on the rail does.
		expect(profileItems(here, [outside('vazio')], PROFILES, 'oficina').map((i) => i.waits)).toEqual([
			false,
			false,
			false,
			true
		]);
	});
});

describe('the review of perfis slice 4', () => {
	const w = session({ key: 'w', number: 1, central: true, profile: 'workspace' });
	const o = session({ key: 'o', number: 1, central: true, profile: 'oficina', open: false, activity: null, closed_at: 5 });

	test("a closed central is said only in its own profile's rail", () => {
		// I2: the Estudio central closing forced the Pessoal rail open, with nothing on it saying why.
		expect(centralNotice([w, o], 'workspace')).toBeNull();
		expect(centralNotice([w, o], 'oficina')).toBe('A central está fechada.');
	});

	test('the plate offers to open a missing central, to bring back a closed one, and nothing with no table', () => {
		// I3: a profile whose central never opened had no way to open it from the window.
		expect(centralAction(null, false)).toBe('open');
		expect(centralAction(o, false)).toBe('resume');
		expect(centralAction(w, false)).toBeNull();
		expect(centralAction({ ...o, arriving: true }, false)).toBeNull();
		expect(centralAction(null, true)).toBeNull();
	});
});

describe('what Tirar do trilho does with what argosd answered', () => {
	// The plan's phrase, as argosd sends it.
	const RUNNING = 'O terminal desta sessão está rodando um comando.';

	test('the rail says the messages that went back; zero or an older daemon stays quiet', () => {
		expect(dismissNote(2)).toBe('2 recados que esperavam por ela foram devolvidos.');
		expect(dismissNote(1)).toBe('1 recado que esperava por ela foi devolvido.');
		expect(dismissNote(0)).toBeNull();
		expect(dismissNote(undefined)).toBeNull();
	});

	test('Retomar todas says how many rows the last restart did not close it left out; none, or an older daemon, stays quiet', () => {
		// Review of #282: rows closed in this life are counted too, and the last restart never closed them.
		expect(olderNote(31)).toBe('31 sessões que o último reinício não fechou ficaram de fora. Retomar todas de novo traz também essas.');
		expect(olderNote(1)).toBe('1 sessão que o último reinício não fechou ficou de fora. Retomar todas de novo a traz também.');
		expect(olderNote(0)).toBeNull();
		expect(olderNote(undefined)).toBeNull();
	});

	test('only a second Retomar todas while its note is on the rail answers it, with the offer argosd gave', () => {
		// 01/12, 23:04: 31 rows of older restarts came with one click. A double click, the second
		// landing as the note appears, is no answer to it; argosd decides whether the offer still holds.
		const note = { key: null, text: 'x', older: { profile: 'workspace', at: 10_000, offer: '1700000000000-1' } };
		expect(olderAnswer(note, 'workspace', 10_000 + OLDER_CONFIRM_MS)).toBe('1700000000000-1');
		expect(olderAnswer(note, 'workspace', 10_000 + OLDER_CONFIRM_MS - 1)).toBeNull();
		expect(olderAnswer(note, 'estudio', 10_000 + OLDER_CONFIRM_MS)).toBeNull();
		expect(olderAnswer({ key: null, text: 'x' }, 'workspace', 99_999)).toBeNull();
		expect(olderAnswer(null, 'workspace', 99_999)).toBeNull();
	});

	test('the rail says the messages nobody took back, with who sent them, as argosd end does', () => {
		// Review of #286: one with no sender on the rail and no central open left in silence.
		expect(dismissNote(0, ['obra'])).toBe('1 recado de obra saiu sem volta: ninguém no trilho o recebe.');
		expect(dismissNote(2, ['obra', 'horta', 'obra'])).toBe(
			'2 recados que esperavam por ela foram devolvidos. 3 recados de obra e horta saíram sem volta: ninguém no trilho os recebe.'
		);
		expect(dismissNote(0, ['a', 'b', 'c'])).toBe('3 recados de a, b e c saíram sem volta: ninguém no trilho os recebe.');
		expect(dismissNote(1, [])).toBe('1 recado que esperava por ela foi devolvido.');
	});

	test('a row whose terminal runs a command asks him first', () => {
		// Mutation: another phrase compared -> the refusal goes under the row, and the yes never comes.
		expect(afterDismiss(RUNNING, false)).toBe('ask');
	});

	test('any other refusal is said under the row, as before', () => {
		expect(afterDismiss('A sessão está aberta.', false)).toBe('refused');
		expect(afterDismiss('Essa sessão não existe mais.', false)).toBe('refused');
	});

	test('with nothing refused the row is gone', () => {
		expect(afterDismiss(null, false)).toBe('done');
		expect(afterDismiss(null, true)).toBe('done');
	});

	test('with a dialog already open, the question waits for no one: it is said under the row', () => {
		// Mutation: asked over an open dialog -> the dialog he is in is replaced by another.
		expect(afterDismiss(RUNNING, true)).toBe('refused');
	});
});

describe('where a session works', () => {
	test('its folder alone, with the home as ~', () => {
		expect(whereLine('/Users/v/estudio/loja', undefined, '/Users/v')).toBe('~/estudio/loja');
		expect(whereLine('/Users/v', [], '/Users/v')).toBe('~');
		expect(whereLine('/opt/loja', [], '/Users/v')).toBe('/opt/loja');
	});

	test('with the last name of each folder it also works in', () => {
		expect(whereLine('/Users/v/estudio/loja', ['/Users/v/estudio/agente'], '/Users/v')).toBe('~/estudio/loja, com agente');
		expect(whereLine('/Users/v/estudio/loja', ['/Users/v/estudio/agente', '/Users/v/bar/', '/opt/x'], '/Users/v')).toBe(
			'~/estudio/loja, com agente, bar e x'
		);
	});
});
