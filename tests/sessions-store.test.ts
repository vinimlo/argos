import { describe, expect, test, vi } from 'vitest';
import { get } from 'svelte/store';

import { WRITTEN_BATCH, WRITTEN_DELAY_MS, createSessionsStore } from '../src/lib/stores/sessions';
import { encodeBase64, type Transport } from '../src/lib/transport';
import type { DaemonEvent, SessionView } from '../src/lib/types';

type Reply = { error: string | null; key: string | null };

/** A transport that keeps what was asked and lets the test speak for the background process. */
function fakeTransport() {
	const asked: object[] = [];
	const sent: object[] = [];
	const replies: Reply[] = [];
	const written: number[] = [];
	const bounced: number[] = [];
	let listener: ((e: DaemonEvent) => void) | null = null;
	const transport: Transport = {
		sessionLines: async () => ({}),
		async request(body) {
			asked.push(body);
			return replies.shift() ?? { error: null, key: null };
		},
		async send(body) {
			sent.push(body);
		},
		subscribe(on) {
			listener = on;
		},
		written(chars) {
			written.push(chars);
		},
		async attention() {
			bounced.push(1);
		},
		async duckosUp() {
			return true;
		},
		async openLink() {
			return { read: null, error: null };
		}
	};
	const emit = (e: DaemonEvent) => {
		if (!listener) throw new Error('nobody subscribed');
		listener(e);
	};
	return { transport, asked, sent, replies, written, bounced, emit };
}

function session(over: Partial<SessionView> = {}): SessionView {
	return {
		key: 'k2',
		number: 2,
		name: 'forja-x',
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

const central = session({ key: 'kc', number: 1, name: 'central', central: true });

function started() {
	const fake = fakeTransport();
	const store = createSessionsStore(fake.transport);
	store.start();
	return { ...fake, store };
}

describe('the profiles', () => {
	const PROFILES = [
		{ id: 'workspace', root: null },
		{ id: 'estudio', root: '/Users/v/estudio' }
	];
	const a = session({ key: 'a', number: 2 });
	const b = session({ key: 'b', number: 3 });
	const r = session({ key: 'r', number: 4, profile: 'estudio' });
	const r2 = session({ key: 'r2', number: 5, profile: 'estudio' });

	function opened(sessions: SessionView[]) {
		const fake = started();
		fake.emit({ kind: 'sessions', sessions, outside: [], profiles: PROFILES });
		return fake;
	}

	test('each profile keeps the session chosen in it', () => {
		const { store } = opened([central, a, b, r]);
		store.select('b');
		store.setProfile('estudio');
		expect(get(store).selectedKey).toBe('r');
		store.setProfile('workspace');
		expect(get(store).selectedKey).toBe('b');
		expect(get(store).profile).toBe('workspace');
	});

	test('an empty profile chooses nothing, and stays there through the next line', () => {
		const { store, emit } = opened([central, a]);
		store.setProfile('estudio');
		emit({ kind: 'sessions', sessions: [central, a], outside: [], profiles: PROFILES });
		expect(get(store)).toMatchObject({ profile: 'estudio', selectedKey: null });
	});

	test('choosing a session of the other profile opens that profile', () => {
		const { store } = opened([central, r]);
		store.select('r');
		expect(get(store).profile).toBe('estudio');
	});

	test('so does a show', () => {
		const { store, emit } = opened([central, r]);
		emit({ kind: 'show', key: 'r' });
		expect(get(store)).toMatchObject({ profile: 'estudio', selectedKey: 'r' });
	});

	test('a session born in the other profile opens it when its line arrives', async () => {
		const { store, emit, replies } = opened([central]);
		replies.push({ error: null, key: 'r' });
		await store.create('r', '/Users/v/estudio');
		emit({ kind: 'sessions', sessions: [central, r], outside: [], profiles: PROFILES });
		expect(get(store)).toMatchObject({ profile: 'estudio', selectedKey: 'r' });
	});

	test('with the chosen session gone, the first of the profile takes its place', () => {
		const { store, emit } = opened([central, r, r2]);
		store.select('r2');
		emit({ kind: 'sessions', sessions: [central, r], outside: [], profiles: PROFILES });
		expect(get(store)).toMatchObject({ profile: 'estudio', selectedKey: 'r' });
	});

	test('taking the chosen session off the rail stays in the profile', async () => {
		const { store } = opened([central, r, r2]);
		store.select('r2');
		await store.dismiss('r2');
		expect(get(store)).toMatchObject({ profile: 'estudio', selectedKey: 'r' });
	});

	test('the keys go round the profiles', () => {
		const { store } = opened([central, r]);
		store.switchProfile();
		expect(get(store).profile).toBe('estudio');
		store.switchProfile();
		expect(get(store).profile).toBe('workspace');
	});

	test('a line from an older process leaves the default profile, with the whole rail', () => {
		const { store, emit } = started();
		emit({ kind: 'sessions', sessions: [{ ...central, profile: '' }], outside: [] });
		expect(get(store)).toMatchObject({ profile: 'workspace', selectedKey: 'kc', noTable: false });
		expect(get(store).profiles.map((p) => p.id)).toEqual(['workspace']);
	});

	test('a process with no perfis table says so, and the rail stays whole', () => {
		// Spec perfis §11, "Falha à vista": the plate says it instead of a log nobody reads.
		const { store, emit } = started();
		emit({ kind: 'sessions', sessions: [central], outside: [], profiles: [] });
		expect(get(store)).toMatchObject({ profile: 'workspace', selectedKey: 'kc', noTable: true });
		expect(get(store).profiles.map((p) => p.id)).toEqual(['workspace']);
		emit({ kind: 'sessions', sessions: [central], outside: [], profiles: PROFILES });
		expect(get(store).noTable).toBe(false);
	});

	test('the central of the shown profile is the one opened', async () => {
		const c2 = session({ key: 'c2', number: 1, central: true, profile: 'estudio', open: false, closed_at: 3 });
		const { store, asked } = opened([central, c2, r]);
		store.switchProfile();
		expect(get(store).profile).toBe('estudio');
		expect(await store.openCentral()).toBeNull();
		expect(await store.resume('c2')).toBeNull();
		expect(asked).toContainEqual({ op: 'open_central', profile: 'estudio' });
	});

	test('a move asks for the new place', async () => {
		const { store, asked } = opened([central, a, b]);
		await store.reorder('b', 'a');
		await store.reorder('a', null);
		expect(asked).toEqual([
			{ op: 'reorder', key: 'b', before: 'a' },
			{ op: 'reorder', key: 'a', before: null }
		]);
	});

	test('Retomar todas asks for the open profile', async () => {
		const { store, asked } = opened([central, r]);
		store.setProfile('estudio');
		expect((await store.resumeProfile()).error).toBeNull();
		// The older rows only when asked: a request without `older` is the one it always was.
		await store.resumeProfile('1700000000000-1');
		expect(asked).toEqual([
			{ op: 'resume_profile', profile: 'estudio' },
			{ op: 'resume_profile', profile: 'estudio', older: '1700000000000-1' }
		]);
	});

	test('with nothing chosen, a line leaves the Panorama where they are', () => {
		const { store, emit } = opened([central, a]);
		store.setProfile('estudio');
		store.setView('panorama');
		emit({ kind: 'sessions', sessions: [central, a], outside: [], profiles: PROFILES });
		expect(get(store).view).toBe('panorama');
	});

	test('a show is counted, for the session already chosen too', () => {
		const { store, emit } = opened([central, r]);
		store.select('r');
		const before = get(store).showTick;
		emit({ kind: 'show', key: 'r' });
		expect(get(store).showTick).toBe(before + 1);
	});

	test('a conversation is shown when an open session holds it', () => {
		const held = session({ key: 'h', claude_session_id: 'conv' });
		const gone = session({ key: 'g', claude_session_id: 'old', open: false, activity: null, closed_at: 1 });
		const { store } = opened([central, held, gone]);
		expect(store.showConversation('conv')).toBe(true);
		expect(get(store).selectedKey).toBe('h');
		expect(store.showConversation('old')).toBe(false);
		expect(store.showConversation('none')).toBe(false);
		expect(get(store).selectedKey).toBe('h');
	});
});

describe('ending a session', () => {
	function withOthers(activity: SessionView['activity']) {
		const fake = started();
		fake.emit({ kind: 'sessions', sessions: [central, session({ activity })], outside: [] });
		fake.store.select('kc');
		return fake;
	}

	// `/exit` stops at Claude Code's question, and that one is his to answer on screen.
	test('with a command running behind it, it comes on screen', async () => {
		const { store, asked } = withOthers('background');
		await store.end('k2');
		expect(get(store).selectedKey).toBe('k2');
		expect(asked).toEqual([{ op: 'end', key: 'k2' }]);
	});

	test('at rest, the session on screen stays', async () => {
		const { store } = withOthers('idle');
		await store.end('k2');
		expect(get(store).selectedKey).toBe('kc');
	});
});

describe('the sessions store', () => {
	test('applies the sessions event', () => {
		const { store, emit } = started();
		expect(get(store).connected).toBe(false);
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [session()], outside: [] });
		const s = get(store);
		expect(s.connected).toBe(true);
		expect(s.sessions).toEqual([session()]);
		expect(s.notice).toBeNull();
	});

	test('selecting a session goes back to the reading', () => {
		const { store, emit } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [central, session()], outside: [] });
		store.setView('panorama');
		expect(get(store).view).toBe('panorama');
		store.select('k2');
		expect(get(store).view).toBe('reading');
		expect(get(store).selectedKey).toBe('k2');
	});

	test('selects the central when nothing is selected', () => {
		const { store, emit } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [session(), central], outside: [] });
		expect(get(store).selectedKey).toBe('kc');
		store.select('k2');
		emit({ kind: 'sessions', sessions: [session({ activity: 'working' }), central], outside: [] });
		expect(get(store).selectedKey).toBe('k2');
	});

	test('without a central nothing is selected for him', () => {
		const { store, emit } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [session()], outside: [] });
		expect(get(store).selectedKey).toBeNull();
	});

	test('a disconnect shows the notice', () => {
		const { store, emit } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [session()], outside: [] });
		emit({ kind: 'disconnected' });
		const s = get(store);
		expect(s.connected).toBe(false);
		expect(s.notice).toBe('O processo de fundo reiniciou; reconectando…');
		expect(s.sessions).toEqual([session()]);
	});

	test('before the first connection the notice says it is not running', () => {
		const { store, emit } = started();
		emit({ kind: 'disconnected' });
		expect(get(store).notice).toBe('O processo de fundo não está rodando; tentando de novo…');
	});

	test('a refusal of the background process is said as it came', () => {
		const { store, emit } = started();
		const error = 'O processo de fundo é de outra versão: rode make restart-daemon.';
		emit({ kind: 'disconnected', error });
		expect(get(store).notice).toBe(error);
	});

	test('a reconnect asks every terminal to attach again', () => {
		const { store, emit } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [session()], outside: [] });
		const before = get(store).attachTick;
		emit({ kind: 'disconnected' });
		expect(get(store).attachTick).toBe(before);
		emit({ kind: 'connected' });
		const s = get(store);
		expect(s.attachTick).toBe(before + 1);
		expect(s.notice).toBeNull();
		expect(s.connected).toBe(true);
	});

	test('create returns the daemon error', async () => {
		const { store, asked, replies } = started();
		replies.push({ error: 'Já existe uma sessão com esse nome.', key: null });
		expect(await store.create('forja-x', '/Users/v/workspace')).toBe(
			'Já existe uma sessão com esse nome.'
		);
		expect(asked).toEqual([{ op: 'create', name: 'forja-x', cwd: '/Users/v/workspace' }]);
		expect(get(store).selectedKey).toBeNull();
	});

	test('a session with extra folders asks for them, and one with none asks as before', async () => {
		const { store, asked, replies } = started();
		replies.push({ error: null, key: 'k3' }, { error: null, key: 'k4' });
		await store.create('dupla', '/Users/v/loja', undefined, ['/Users/v/agente']);
		await store.create('uma', '/Users/v/loja', undefined, []);
		expect(asked).toEqual([
			{ op: 'create', name: 'dupla', cwd: '/Users/v/loja', folders: ['/Users/v/agente'] },
			{ op: 'create', name: 'uma', cwd: '/Users/v/loja' }
		]);
	});

	test('a group\'s "+" opens a session in its folder, in its other folders too, waiting for its title', async () => {
		const { store, asked, replies } = started();
		replies.push({ error: null, key: 'k5' }, { error: null, key: 'k6' });
		const loja = { id: 'g1', profile: 'workspace', label: 'Loja', folder: '/Users/v/loja' };
		expect(await store.createIn(loja, '/Users/v')).toBeNull();
		await store.createIn({ ...loja, folders: ['/Users/v/api'] }, '/Users/v');
		expect(asked).toEqual([
			{ op: 'create', name: 'loja', cwd: '/Users/v/loja', auto_title: true },
			{ op: 'create', name: 'loja', cwd: '/Users/v/loja', folders: ['/Users/v/api'], auto_title: true }
		]);
	});

	test('the groups go by their own lines, the folders only when there are some', async () => {
		const { store, asked, replies } = started();
		replies.push(...Array.from({ length: 4 }, () => ({ error: null, key: null })));
		await store.groupCreate('workspace', 'Loja', '/Users/v/loja');
		await store.groupCreate('workspace', 'Caixa', '/Users/v/caixa', ['/Users/v/api']);
		await store.groupEdit('g1', 'Loja nova', ['/Users/v/docs']);
		await store.groupRemove('g1');
		expect(asked).toEqual([
			{ op: 'group_create', profile: 'workspace', label: 'Loja', folder: '/Users/v/loja' },
			{ op: 'group_create', profile: 'workspace', label: 'Caixa', folder: '/Users/v/caixa', folders: ['/Users/v/api'] },
			{ op: 'group_edit', group: 'g1', label: 'Loja nova', folders: ['/Users/v/docs'] },
			{ op: 'group_remove', group: 'g1' }
		]);
	});

	test('a created session is the one chosen', async () => {
		const { store, emit, replies } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [central], outside: [] });
		store.setView('panorama');
		replies.push({ error: null, key: 'k3' });
		expect(await store.create('nova', '/Users/v/workspace')).toBeNull();
		expect(get(store).selectedKey).toBe('k3');
		expect(get(store).view).toBe('reading');
	});

	test('each action asks the background process and returns its error', async () => {
		const { store, asked, replies } = started();
		replies.push(
			{ error: null, key: 'k2' },
			{ error: 'A sessão está trabalhando; espere ela parar.', key: null },
			{ error: null, key: 'k2' },
			{ error: 'A sessão está aberta.', key: null }
		);
		expect(await store.resume('k2')).toBeNull();
		expect(await store.rename('k2', 'outro')).toBe('A sessão está trabalhando; espere ela parar.');
		expect(await store.end('k2')).toBeNull();
		expect((await store.dismiss('k2')).error).toBe('A sessão está aberta.');
		expect(asked).toEqual([
			{ op: 'resume', key: 'k2' },
			{ op: 'rename', key: 'k2', name: 'outro' },
			{ op: 'end', key: 'k2' },
			{ op: 'dismiss', key: 'k2' }
		]);
	});

	test('dismissing the chosen session goes back to the central', async () => {
		const { store, emit } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [central, session({ open: false, closed_at: 5 })], outside: [] });
		store.select('k2');
		expect((await store.dismiss('k2')).error).toBeNull();
		expect(get(store).selectedKey).toBe('kc');
	});

	test('a row whose terminal runs a command stays, and with his yes the dismiss is forced', async () => {
		// Mutation: force never sent -> his yes asks the same and hears the same refusal, for good.
		const RUNNING = 'O terminal desta sessão está rodando um comando.';
		const { store, emit, asked, replies } = started();
		emit({ kind: 'connected' });
		const closed = session({ open: false, closed_at: 5, terminal: { open: true, busy: true } });
		emit({ kind: 'sessions', sessions: [central, closed], outside: [] });
		store.select('k2');
		replies.push({ error: RUNNING, key: null });
		expect((await store.dismiss('k2')).error).toBe(RUNNING);
		expect(get(store).sessions.map((s) => s.key)).toEqual(['kc', 'k2']);
		expect(get(store).selectedKey).toBe('k2');
		expect((await store.dismiss('k2', true)).error).toBeNull();
		expect(asked).toEqual([
			{ op: 'dismiss', key: 'k2' },
			{ op: 'dismiss', key: 'k2', force: true }
		]);
		expect(get(store).sessions.map((s) => s.key)).toEqual(['kc']);
		expect(get(store).selectedKey).toBe('kc');
	});

	test('terminal data is decoded from base64', () => {
		const { store, emit } = started();
		const got: Array<[string, string, string]> = [];
		const off = store.onTerminalData((key, bytes, kind) => {
			got.push([key, new TextDecoder().decode(bytes), kind]);
		});
		emit({ kind: 'output', key: 'k2', data: 'b2xh' });
		emit({ kind: 'screen', key: 'k2', data: 'w6fDo28=' });
		off();
		emit({ kind: 'output', key: 'k2', data: 'b2xh' });
		expect(got).toEqual([
			['k2', 'ola', 'output'],
			['k2', 'ção', 'screen']
		]);
	});

	test('output is told written once the terminals wrote it, in batches', async () => {
		vi.useFakeTimers();
		try {
			const { store, emit, written } = started();
			let finish = () => {};
			store.onTerminalData((_key, _bytes, kind) =>
				kind === 'output' ? new Promise<void>((done) => (finish = done)) : undefined
			);
			emit({ kind: 'output', key: 'k2', data: 'b2xh' });
			await vi.advanceTimersByTimeAsync(1000);
			expect(written).toEqual([]);
			finish();
			await vi.advanceTimersByTimeAsync(0);
			expect(written).toEqual([]);
			await vi.advanceTimersByTimeAsync(WRITTEN_DELAY_MS);
			expect(written).toEqual([4]);
			// A screen is not output; a batch's worth goes at once.
			emit({ kind: 'screen', key: 'k2', data: 'b2xh' });
			emit({ kind: 'output', key: 'k2', data: 'A'.repeat(WRITTEN_BATCH) });
			finish();
			await vi.advanceTimersByTimeAsync(0);
			expect(written).toEqual([4, WRITTEN_BATCH]);
		} finally {
			vi.useRealTimers();
		}
	});

	test('output nobody writes is told written too', async () => {
		vi.useFakeTimers();
		try {
			const { emit, written } = started();
			emit({ kind: 'output', key: 'k9', data: 'b2xh' });
			await vi.advanceTimersByTimeAsync(WRITTEN_DELAY_MS);
			expect(written).toEqual([4]);
		} finally {
			vi.useRealTimers();
		}
	});

	test('a redraw asks each terminal it names to attach again', () => {
		const { store, emit } = started();
		const asked: string[] = [];
		const off = store.onRedraw((key) => asked.push(key));
		emit({ kind: 'redraw', keys: ['k2', 'k3'], terminals: [] });
		off();
		emit({ kind: 'redraw', keys: ['k2'], terminals: [] });
		expect(asked).toEqual(['k2', 'k3']);
	});

	test('a central that never had a conversation opens again instead of resuming', async () => {
		const { store, emit, asked } = started();
		const fallen = { ...central, open: false, activity: null, closed_at: 5 };
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [fallen, session({ open: false, closed_at: 6 })], outside: [] });
		expect(await store.resume('kc')).toBeNull();
		// Any other session without a conversation is still the background process's to refuse.
		expect(await store.resume('k2')).toBeNull();
		emit({ kind: 'sessions', sessions: [{ ...fallen, claude_session_id: 'c-1' }], outside: [] });
		expect(await store.resume('kc')).toBeNull();
		expect(await store.openCentral()).toBeNull();
		expect(asked).toEqual([
			{ op: 'open_central', profile: 'workspace' },
			{ op: 'resume', key: 'k2' },
			{ op: 'resume', key: 'kc' },
			{ op: 'open_central', profile: 'workspace' }
		]);
	});
});

describe('the shell of a row, a stream of its own', () => {
	const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes);
	const BUSY = 'O terminal está ocupado.';
	const NOT_THE_WINDOW = 'Só a janela do Argos fala com o terminal da coluna.';

	test("a shell's bytes never reach a session's terminal, nor a session's the shell", () => {
		const { store, emit } = started();
		const sessions: Array<[string, string, string]> = [];
		const shells: Array<[string, string, string]> = [];
		store.onTerminalData((key, bytes, kind) => {
			sessions.push([key, text(bytes), kind]);
		});
		const off = store.onShellData((key, bytes, kind) => {
			shells.push([key, text(bytes), kind]);
		});
		// The row and its session go by the same key: the kind of the message tells them apart.
		emit({ kind: 'terminal_screen', key: 'k2', data: encodeBase64('~/obra $ ') });
		emit({ kind: 'output', key: 'k2', data: encodeBase64('ola') });
		emit({ kind: 'terminal_output', key: 'k2', data: encodeBase64('ls\r\n') });
		emit({ kind: 'screen', key: 'k2', data: encodeBase64('ção') });
		off();
		emit({ kind: 'terminal_output', key: 'k2', data: encodeBase64('depois') });
		expect(shells).toEqual([
			['k2', '~/obra $ ', 'screen'],
			['k2', 'ls\r\n', 'output']
		]);
		expect(sessions).toEqual([
			['k2', 'ola', 'output'],
			['k2', 'ção', 'screen']
		]);
	});

	test("a shell's output is told written with the sessions', once its terminal wrote it", async () => {
		vi.useFakeTimers();
		try {
			const { store, emit, written } = started();
			let finish = () => {};
			store.onShellData((_key, _bytes, kind) =>
				kind === 'output' ? new Promise<void>((done) => (finish = done)) : undefined
			);
			emit({ kind: 'terminal_output', key: 'k2', data: 'b2xh' });
			emit({ kind: 'output', key: 'k2', data: 'b2xh' });
			await vi.advanceTimersByTimeAsync(1000);
			// The session's 4 went; the shell's wait for its terminal.
			expect(written).toEqual([4]);
			finish();
			await vi.advanceTimersByTimeAsync(WRITTEN_DELAY_MS);
			expect(written).toEqual([4, 4]);
			// A screen is not output.
			emit({ kind: 'terminal_screen', key: 'k2', data: 'b2xh' });
			await vi.advanceTimersByTimeAsync(WRITTEN_DELAY_MS);
			expect(written).toEqual([4, 4]);
		} finally {
			vi.useRealTimers();
		}
	});

	test('a redraw asks the shells it names apart from the sessions', () => {
		const { store, emit } = started();
		const sessions: string[] = [];
		const shells: string[] = [];
		store.onRedraw((key) => sessions.push(key));
		const off = store.onShellRedraw((key) => shells.push(key));
		emit({ kind: 'redraw', keys: ['k2'], terminals: ['k3'] });
		emit({ kind: 'redraw', keys: [], terminals: ['k2'] });
		off();
		emit({ kind: 'redraw', keys: [], terminals: ['k2'] });
		expect(sessions).toEqual(['k2']);
		expect(shells).toEqual(['k3', 'k2']);
	});

	test('the four calls go to the background process as the page wrote them, with no nonce', async () => {
		const { store, emit, asked, sent, replies } = started();
		emit({ kind: 'connected' });
		replies.push({ error: null, key: 'k2' }, { error: null, key: 'k2' });
		expect(await store.shellOpen('k2', 100, 30)).toBeNull();
		store.shellInput('k2', 'bHM=');
		store.shellResize('k2', 90, 20);
		expect(await store.shellPlace('k2', 'ls -la')).toBeNull();
		expect(asked).toEqual([
			{ op: 'terminal_open', key: 'k2', cols: 100, rows: 30 },
			{ op: 'terminal_place', key: 'k2', text: 'ls -la' }
		]);
		expect(sent).toEqual([
			{ op: 'terminal_input', key: 'k2', data: 'bHM=' },
			{ op: 'terminal_resize', key: 'k2', cols: 90, rows: 20 }
		]);
		// The shell puts the nonce in: the page never holds it.
		expect(JSON.stringify([asked, sent])).not.toContain('nonce');
	});

	test('a refusal comes back as its phrase', async () => {
		const { store, emit, replies } = started();
		emit({ kind: 'connected' });
		replies.push({ error: NOT_THE_WINDOW, key: null }, { error: BUSY, key: null });
		expect(await store.shellOpen('k2', 100, 30)).toBe(NOT_THE_WINDOW);
		expect(await store.shellPlace('k2', 'ls')).toBe(BUSY);
	});

	test("while the link is down the shell's keys and size do not go, and the session's word stays out", async () => {
		const { store, emit, sent, transport } = started();
		store.shellInput('k2', 'bHM=');
		store.shellResize('k2', 90, 20);
		expect(sent).toEqual([]);
		expect(get(store).keysLost).toBeNull();
		emit({ kind: 'connected' });
		transport.send = () => Promise.reject(new Error('gone'));
		store.shellInput('k2', 'bHM=');
		await Promise.resolve();
		expect(get(store).keysLost).toBeNull();
	});
});

describe('keys typed into a session', () => {
	test('go out while the link is up', () => {
		const { store, emit, sent } = started();
		emit({ kind: 'connected' });
		store.input('k2', 'eWVz');
		expect(sent).toEqual([{ op: 'input', key: 'k2', data: 'eWVz' }]);
		expect(get(store).keysLost).toBeNull();
	});

	test('are not sent while the link is down, and the terminal says so', () => {
		const { store, emit, sent } = started();
		emit({ kind: 'connected' });
		emit({ kind: 'disconnected' });
		store.input('k2', 'eWVz');
		expect(sent).toEqual([]);
		expect(get(store).keysLost).toBe('k2');
	});

	test('a send that fails says the keys were lost', async () => {
		const { store, emit, transport } = started();
		emit({ kind: 'connected' });
		transport.send = () => Promise.reject(new Error('A janela ainda não se ligou ao processo de fundo.'));
		store.input('k2', 'eWVz');
		await vi.waitFor(() => expect(get(store).keysLost).toBe('k2'));
	});

	test('the word stays after the link comes back, until the next key goes', () => {
		const { store, emit, sent } = started();
		emit({ kind: 'disconnected' });
		store.input('k2', 'eWVz');
		emit({ kind: 'connected' });
		expect(get(store).keysLost).toBe('k2');
		store.input('k2', 'DQ==');
		expect(sent).toEqual([{ op: 'input', key: 'k2', data: 'DQ==' }]);
		expect(get(store).keysLost).toBeNull();
	});

	test('a resize while the link is down is not sent (the next attach carries the size)', async () => {
		const { store, emit, sent, transport } = started();
		store.resize('k2', 120, 40);
		expect(sent).toEqual([]);
		emit({ kind: 'connected' });
		transport.send = () => Promise.reject(new Error('gone'));
		store.resize('k2', 120, 40);
		await Promise.resolve();
		expect(get(store).keysLost).toBeNull();
	});
});

describe('conversations that arrive, and show', () => {
	test('the store keeps the outside sessions of the rail', () => {
		const { store, emit } = started();
		const o = {
			claude_session_id: 'c-out',
			cwd: '/Users/v/workspace',
			title: 'x',
			activity: 'idle' as const,
			reason: null,
			host: 'iterm' as const,
			reading: 'duckos' as const,
			profile: 'workspace'
		};
		emit({ kind: 'sessions', sessions: [central], outside: [o] });
		expect(get(store).outside).toEqual([o]);
	});

	test('bring asks to create with the conversation', async () => {
		const { store, emit, asked } = started();
		emit({ kind: 'connected' });
		await store.bring(
			{
				claude_session_id: 'f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17',
				cwd: '/Users/v/workspace',
				title: null,
				activity: 'idle',
				reason: null,
				host: 'iterm',
				reading: 'duckos',
				profile: 'workspace'
			},
			'trazida'
		);
		expect(asked).toEqual([
			{
				op: 'create',
				name: 'trazida',
				cwd: '/Users/v/workspace',
				resume: 'f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17'
			}
		]);
	});

	test('a new session with a conversation id resumes it', async () => {
		const { store, asked } = started();
		await store.create('velha', '/Users/v/workspace', 'f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17');
		await store.create('nova', '/Users/v/workspace');
		expect(asked).toEqual([
			{ op: 'create', name: 'velha', cwd: '/Users/v/workspace', resume: 'f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17' },
			{ op: 'create', name: 'nova', cwd: '/Users/v/workspace' }
		]);
	});

	test('a show event chooses the session', () => {
		const { store, emit } = started();
		emit({ kind: 'sessions', sessions: [central, session()], outside: [] });
		expect(get(store).selectedKey).toBe('kc');
		emit({ kind: 'show', key: 'k2' });
		expect(get(store).selectedKey).toBe('k2');
		expect(get(store).view).toBe('reading');
	});
});

describe('the tabs of the column', () => {
	const PLAN = '/w/docs/plano.md';
	const SPEC = '/w/docs/spec.md';
	const NOTES = '/w/docs/notas.md';

	function two() {
		const { store, emit } = started();
		emit({
			kind: 'sessions',
			sessions: [session({ key: 'a', number: 2 }), session({ key: 'b', number: 3 })],
			outside: []
		});
		store.select('a');
		return store;
	}
	const paths = (store: ReturnType<typeof two>, key: string) => get(store).tabs[key]?.list.map((t) => t.path);
	const shownPath = (store: ReturnType<typeof two>, key: string) => {
		const tabs = get(store).tabs[key];
		return tabs?.list.find((t) => t.id === tabs.shown)?.path ?? null;
	};

	test('a document takes a tab of the chosen session, on screen', () => {
		const store = two();
		store.openDocument(PLAN);
		const s = get(store);
		expect(s.view).toBe('document');
		expect(s.tabs.a).toEqual({ list: [{ id: 1, path: PLAN, title: null, moved: null }], shown: 1 });
		expect(s.tabs.b).toBeUndefined();
	});

	test('with no session chosen nothing opens', () => {
		const { store } = started();
		store.openDocument(PLAN);
		expect(get(store).view).toBe('reading');
		expect(get(store).tabs).toEqual({});
	});

	test('several stay open, each new one at the end, and one already open comes back to screen', () => {
		const store = two();
		store.openDocument(PLAN);
		store.openDocument(SPEC);
		store.openDocument(PLAN);
		expect(paths(store, 'a')).toEqual([PLAN, SPEC]);
		expect(shownPath(store, 'a')).toBe(PLAN);
	});

	test('switching sessions switches the row, and brings back the tab each one showed', () => {
		const store = two();
		store.openDocument(PLAN);
		store.openDocument(SPEC);
		store.select('b');
		expect(get(store).view).toBe('reading');
		store.openDocument(NOTES);
		expect(paths(store, 'b')).toEqual([NOTES]);
		store.select('a');
		expect(get(store).view).toBe('document');
		expect(paths(store, 'a')).toEqual([PLAN, SPEC]);
		expect(shownPath(store, 'a')).toBe(SPEC);
	});

	test('the Pendências is one click back, and a tab one click away', () => {
		const store = two();
		store.openDocument(PLAN);
		store.setView('reading');
		expect(get(store).view).toBe('reading');
		expect(paths(store, 'a')).toEqual([PLAN]);
		store.select('b');
		store.select('a');
		expect(get(store).view).toBe('reading');
		store.showTab(1);
		expect(get(store).view).toBe('document');
	});

	test('Panorama over a tab leaves it for when the session comes back', () => {
		const store = two();
		store.openDocument(PLAN);
		store.setView('panorama');
		expect(get(store).view).toBe('panorama');
		store.select('b');
		store.select('a');
		expect(get(store).view).toBe('document');
	});

	test('the Terminal comes back with the session, though it has no tab; Panorama does not', () => {
		const store = two();
		store.setView('terminal');
		store.select('b');
		expect(get(store).view).toBe('reading');
		store.select('a');
		expect(get(store).view).toBe('terminal');
		store.setView('panorama');
		store.select('b');
		store.select('a');
		expect(get(store).view).toBe('reading');
	});

	test('with nothing chosen, a lens still shows', () => {
		const { store } = started();
		store.setView('panorama');
		expect(get(store).view).toBe('panorama');
	});

	test('closing the tab on screen shows its neighbour, and the last one the lens he was on before', () => {
		const store = two();
		store.setView('panorama');
		store.openDocument(PLAN);
		store.openDocument(SPEC);
		store.closeTab(2);
		expect(shownPath(store, 'a')).toBe(PLAN);
		store.closeTab(1);
		expect(get(store).view).toBe('panorama');
		expect(get(store).tabs.a).toBeUndefined();
	});

	test('a tab of the session on screen is the one closed, never one of another', () => {
		const store = two();
		store.openDocument(PLAN);
		store.select('b');
		store.openDocument(SPEC);
		store.closeTab(1);
		expect(get(store).tabs.b).toBeUndefined();
		expect(paths(store, 'a')).toEqual([PLAN]);
	});

	test('the page says its title', () => {
		const store = two();
		store.openDocument(PLAN);
		store.documentShown(PLAN, 'O plano');
		expect(get(store).tabs.a.list).toEqual([{ id: 1, path: PLAN, title: 'O plano', moved: null }]);
	});

	// The frame moved by itself: its address stays, or the page would load again under him.
	test('a link followed inside it comes back with the session, without moving the frame', () => {
		const store = two();
		store.openDocument(PLAN);
		store.documentShown(SPEC, 'A spec');
		expect(get(store).tabs.a.list).toEqual([{ id: 1, path: PLAN, title: 'A spec', moved: SPEC }]);
		store.select('b');
		store.select('a');
		expect(get(store).tabs.a.list).toEqual([{ id: 1, path: SPEC, title: 'A spec', moved: null }]);
	});

	test('what a frame says with no tab on screen changes nothing', () => {
		const store = two();
		store.documentShown(SPEC, 'A spec');
		store.openDocument(PLAN);
		store.setView('reading');
		store.documentShown(SPEC, 'A spec');
		expect(get(store).tabs.a.list[0].title).toBeNull();
	});

	test('a session off the rail takes its tabs with it', async () => {
		const store = two();
		store.openDocument(PLAN);
		await store.dismiss('a');
		expect(get(store).tabs.a).toBeUndefined();
	});
});

describe("Argos's own requests", () => {
	const callout = {
		kind: 'callout',
		tone: 'yours',
		title: [{ text: 'Rodar o roteiro inventado.', bold: false, code: false }],
		paragraphs: [],
		commands: [{ copy: 'make teste' }]
	} as unknown as Parameters<ReturnType<typeof createSessionsStore>['pendingSeen']>[1];

	test('a drawn Para você goes to argosd with the conversation of its row', () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		f.emit({ kind: 'sessions', sessions: [session({ claude_session_id: 'c-inventada' })], outside: [] });
		store.pendingSeen('k2', callout);
		expect(f.asked.at(-1)).toEqual({
			op: 'pending_seen',
			seen: {
				key: 'k2',
				conversation: 'c-inventada',
				kind: 'task',
				title: 'Rodar o roteiro inventado.',
				body: '',
				commands: ['make teste']
			}
		});
	});

	test('with the link down, nothing is sent until it is back', () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'disconnected' });
		f.emit({ kind: 'sessions', sessions: [session()], outside: [] });
		store.pendingSeen('k2', callout);
		expect(f.asked).toEqual([]);
		f.emit({ kind: 'connected' });
		expect(f.asked).toHaveLength(1);
		expect(f.asked[0]).toMatchObject({ op: 'pending_seen', seen: { title: 'Rodar o roteiro inventado.' } });
	});

	test('one an argosd refused goes again at the next connection, once', async () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		f.emit({ kind: 'sessions', sessions: [session()], outside: [] });
		f.replies.push({ error: 'O processo de fundo não entendeu o pedido.', key: null });
		store.pendingSeen('k2', callout);
		await vi.waitFor(() => expect(f.asked).toHaveLength(1));
		await Promise.resolve();
		// The background process restarted with the requests: the window connects again.
		f.emit({ kind: 'connected' });
		await vi.waitFor(() => expect(f.asked).toHaveLength(2));
		f.emit({ kind: 'connected' });
		await Promise.resolve();
		expect(f.asked).toHaveLength(2);
	});
});

describe('the Pendências do Argos lens', () => {
	test('it opens on the chosen session, asks its list, and another lens closes it', async () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		f.emit({ kind: 'sessions', sessions: [session()], outside: [] });
		store.select('k2');
		await store.showArgosPending();
		expect(get(store).argosPending).toBe(true);
		expect(f.asked.at(-1)).toEqual({ op: 'pending_list', key: 'k2' });
		f.emit({ kind: 'pending', key: 'k2', items: [] });
		expect(get(store).pending.k2).toEqual([]);
		store.setView('panorama');
		expect(get(store).argosPending).toBe(false);
	});

	test('an answer that lands in a session keeps the lens on screen', async () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		f.emit({ kind: 'sessions', sessions: [session()], outside: [] });
		store.select('k2');
		await store.showArgosPending();
		store.selectAfterAnswer('k2');
		expect(get(store).argosPending).toBe(true);
		expect(get(store).selectedKey).toBe('k2');
		// Landing in another session with the list open: that session's list is asked.
		const before = f.asked.length;
		store.selectAfterAnswer('k3');
		expect(get(store).argosPending).toBe(true);
		expect(f.asked.slice(before)).toEqual([{ op: 'pending_list', key: 'k3' }]);
		// With the lens away, it chooses as any answer does.
		store.setView('panorama');
		store.selectAfterAnswer('k2');
		expect(get(store).argosPending).toBe(false);
	});

	test('the other rows come apart, and a change in one asks the shown list again', async () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		f.emit({ kind: 'sessions', sessions: [session()], outside: [] });
		store.select('k2');
		await store.showArgosPending();
		const other = { id: 'ffff', key: 'k3', title: 'Ler a outra.' } as never;
		f.emit({ kind: 'pending', key: 'k2', items: [], elsewhere: [other] });
		expect(get(store).pendingElsewhere.k2).toEqual([other]);
		const before = f.asked.length;
		// A change in another row: its own list comes, and the shown one is asked again.
		f.emit({ kind: 'pending', key: 'k3', items: [other], elsewhere: [] });
		await Promise.resolve();
		expect(f.asked.slice(before)).toEqual([{ op: 'pending_list', key: 'k2' }]);
		// The shown row's own list asks nothing more.
		f.emit({ kind: 'pending', key: 'k2', items: [], elsewhere: [] });
		await Promise.resolve();
		expect(f.asked.slice(before)).toHaveLength(1);
		// From an argosd before the other rows, none.
		f.emit({ kind: 'pending', key: 'k2', items: [] });
		expect(get(store).pendingElsewhere.k2).toEqual([]);
		expect(get(store).pendingCleared.k2).toEqual([]);
		// The fold comes with the list, and Limpar asks argosd.
		const left = { id: 'eeee', key: 'k2', title: 'Feito.', state: 'cleared' } as never;
		f.emit({ kind: 'pending', key: 'k2', items: [], elsewhere: [], cleared: [left] });
		expect(get(store).pendingCleared.k2).toEqual([left]);
		const asked = f.asked.length;
		await store.pendingClear(['eeee']);
		expect(f.asked.slice(asked)).toEqual([{ op: 'pending_clear', items: ['eeee'] }]);
		// With the lens away, another row's change asks nothing.
		store.setView('panorama');
		const away = f.asked.length;
		f.emit({ kind: 'pending', key: 'k3', items: [other], elsewhere: [] });
		await Promise.resolve();
		expect(f.asked.slice(away)).toEqual([]);
		// The page says the lens is on screen with no duck-os: it asks again.
		store.setPendingShown(true);
		f.emit({ kind: 'pending', key: 'k3', items: [other], elsewhere: [] });
		await Promise.resolve();
		expect(f.asked.slice(away)).toEqual([{ op: 'pending_list', key: 'k2' }]);
	});

	test('the lens said on screen again notifies nobody, so the page effect that says it never loops', () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		let told = 0;
		const stop = store.subscribe(() => told++);
		const at = told;
		store.setPendingShown(false);
		expect(told).toBe(at);
		store.setPendingShown(true);
		expect(told).toBe(at + 1);
		store.setPendingShown(true);
		expect(told).toBe(at + 1);
		stop();
	});

	test('an argosd before the requests is told', async () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		f.emit({ kind: 'sessions', sessions: [session()], outside: [] });
		store.select('k2');
		f.replies.push({ error: 'O processo de fundo não entendeu o pedido.', key: null });
		await store.showArgosPending();
		expect(get(store).pendingOld).toBe(true);
	});

	test('taking off and putting back go to argosd', async () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		expect(await store.pendingRemove('abc')).toBeNull();
		expect(await store.pendingRestore('abc')).toBeNull();
		expect(f.asked).toEqual([
			{ op: 'pending_remove', item: 'abc' },
			{ op: 'pending_restore', item: 'abc' }
		]);
	});
});

describe('the company of the profile on screen', () => {
	test('its map is kept with the last state line of each row, and another profile\'s is left out', () => {
		const f = fakeTransport();
		const store = createSessionsStore(f.transport);
		store.start();
		f.emit({ kind: 'connected' });
		f.emit({ kind: 'sessions', sessions: [session()], outside: [] });
		const profile = get(store).profile;
		const map = { sectors: [], services: [], bench: ['k2'], waiting: [], stuck: [], done: [] };
		const line = { word: 'andando', front: 'forja nova', next: 'a suíte no nó', wait: null, at: 1_800_000_000, conversation: 'c-forja' };
		// Mutation: the lines dropped on the way in -> the map has the posts and nothing of what each session says.
		f.emit({ kind: 'company', profile, company: map, lines: { k2: line, broken: 'texto' } });
		expect(get(store).company).toEqual({ profile, map, lines: { k2: line }, on: [] });
		f.emit({ kind: 'company', profile: 'outro-perfil', company: null, lines: {} });
		expect(get(store).company?.profile).toBe(profile);
		f.emit({ kind: 'company', profile, company: null, lines: {} });
		expect(get(store).company).toEqual({ profile, map: null, lines: {}, on: [] });
		// The sectors that are on come with the map; anything but an id is left out.
		f.emit({ kind: 'company', profile, company: null, lines: {}, on: ['loja', 7 as unknown as string] });
		expect(get(store).company?.on).toEqual(['loja']);
	});
});

describe('his ok for a company action (plan 2026-11-25 empresa pelo MCP, slice 3)', () => {
	const confirm = (ask: number) => ({
		kind: 'confirm' as const,
		ask,
		profile: 'workspace',
		title: 'Ligar o setor padaria?',
		what: 'O chefe padaria-chefe abre em ~/padaria e começa a trabalhar.',
		verb: 'Ligar',
		by: 'central',
		reason: 'Um motivo inventado.',
		secs: 120
	});

	test('an ask comes on screen, and leaves when argosd says it went or the link drops', () => {
		const { store, ...fake } = started();
		fake.emit({ kind: 'connected' });
		fake.emit(confirm(3));
		expect(get(store).ask?.ask).toBe(3);
		fake.emit({ kind: 'confirm_gone', ask: 2 });
		expect(get(store).ask?.ask).toBe(3);
		fake.emit({ kind: 'confirm_gone', ask: 3 });
		expect(get(store).ask).toBeNull();
		fake.emit(confirm(4));
		fake.emit({ kind: 'disconnected' });
		expect(get(store).ask).toBeNull();
	});

	test('the Dock bounces once per ask with the window behind, not again for the same ask', () => {
		// The unit tests run with no document: the window counts as behind.
		const { store: _store, ...fake } = started();
		fake.emit(confirm(3));
		fake.emit(confirm(3));
		fake.emit({ kind: 'confirm_gone', ask: 3 });
		fake.emit(confirm(4));
		expect(fake.bounced.length).toBe(2);
	});

	test('a message the window cannot draw whole is no ask', () => {
		const { store, ...fake } = started();
		fake.emit({ ...confirm(5), secs: 0 });
		expect(get(store).ask).toBeNull();
	});

	test('his answer goes to argosd; the ask leaves on a yes that went or one already gone, and stays on a failure', async () => {
		const { store, ...fake } = started();
		fake.emit(confirm(6));
		expect(await store.answerAsk(6, true)).toBeNull();
		expect(fake.asked.at(-1)).toEqual({ op: 'confirm_answer', ask: 6, yes: true });
		expect(get(store).ask).toBeNull();
		fake.emit(confirm(7));
		fake.replies.push({ error: 'Essa confirmação já saiu da tela.', key: null });
		expect(await store.answerAsk(7, false)).toBeNull();
		expect(get(store).ask).toBeNull();
		fake.emit(confirm(8));
		fake.replies.push({ error: 'O processo de fundo não respondeu.', key: null });
		expect(await store.answerAsk(8, true)).toBe('O processo de fundo não respondeu.');
		expect(get(store).ask?.ask).toBe(8);
	});
});
