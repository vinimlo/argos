// @ts-nocheck
// A stand-in for the Tauri shell, so the real page runs in a plain browser beside the approved
// mockup: the rail of the mockup, a screen for each attach, a shell for each row's column
// terminal, and every request kept in window.__calls. No session of his is involved.
(() => {
	const home = '/Users/v';
	const session = (over) => ({
		key: `k${over.number}`,
		number: over.number,
		name: over.name,
		cwd: `${home}/workspace`,
		central: false,
		open: true,
		activity: 'idle',
		reason: null,
		claude_session_id: `00000000-0000-4000-8000-${String(over.number).padStart(12, '0')}`,
		closed_at: null,
		reading: 'duckos',
		pid: 4000 + over.number,
		arriving: false,
		profile: 'workspace',
		// The row's column terminal: no shell lives until the window opens one (`terminal_open`).
		terminal: { open: false, busy: false },
		...over
	});
	// A scene may bring a rail of its own (window.__rail), before this runs.
	const sessions = window.__rail?.(session) ?? [
		session({ number: 1, name: 'central', central: true, activity: 'working' }),
		session({ number: 2, name: 'argos', activity: 'working', cwd: `${home}/workspace/apps/argos` }),
		session({ number: 3, name: 'atlas', activity: 'working' }),
		session({ number: 4, name: 'forja', activity: 'background' }),
		session({ number: 5, name: 'pomar', activity: 'background' }),
		session({ number: 6, name: 'leitor', activity: 'working' }),
		session({ number: 7, name: 'leitor-turno', activity: 'background' }),
		session({ number: 8, name: 'caixa', activity: 'idle', cwd: `${home}/workspace/apps/caixa-app` }),
		session({ number: 9, name: 'mapa', activity: 'background' }),
		session({ number: 10, name: 'ponte', activity: 'waiting', reason: 'question' }),
		session({ number: 11, name: 'viagem', activity: 'working' }),
		session({ number: 12, name: 'disco', activity: 'working' }),
		session({ number: 13, name: 'ci', open: false, activity: null, closed_at: 1, pid: null }),
		session({ number: 14, name: 'reuniao-semanal', cwd: `${home}/estudio`, profile: 'estudio', reading: 'duckos' }),
		session({ number: 15, name: 'evals', activity: 'background', cwd: `${home}/estudio`, profile: 'estudio', reading: 'duckos' })
	];
	const lines = {
		argos: 'Redesenhando a experiência do zero',
		atlas: 'Auditoria dos avaliadores, fase 0',
		forja: 'Etapa 2 da esteira, tarefa 2 de 5',
		pomar: 'Mudança dos laços para a forja',
		leitor: 'Spec dos perfis com central',
		'leitor-turno': 'Fatia 4, esperando o QA',
		caixa: 'Parada desde a subida de 30/10',
		mapa: 'Revisando o mapa da arquitetura',
		viagem: 'Simulando a semana de 09/11',
		disco: 'Medindo o que ocupa o disco'
	};
	// As the perfis policy gives them after perfis slice 5 (`perfis.<id>.rotulo`).
	// A scene may bring profiles of its own (window.__profiles), before this runs.
	const profiles = window.__profiles ?? [
		{ id: 'workspace', root: `${home}/workspace`, label: 'Pessoal' },
		{ id: 'estudio', root: `${home}/estudio`, label: 'Estudio' }
	];
	// A scene may give a session a screen of its own (window.__screenOf), and the duck-os up
	// (window.__duckosUp), before this runs.
	const screen = (key) => {
		const s = sessions.find((x) => x.key === key);
		const own = s && window.__screenOf?.(s);
		if (own) return btoa(unescape(encodeURIComponent(own)));
		const say = lines[s?.name] ?? 'Sem novidades.';
		const rows = [`\x1b[1m> ${s?.name}\x1b[0m`, '', `\x1b[36m⏺\x1b[0m ${say}`, ''];
		for (let i = 1; i < 9; i++) rows.push(`\x1b[36m⏺\x1b[0m Read(src/lib/file-${i}.ts)`, `  ⎿  ${i * 12} lines`);
		return btoa(unescape(encodeURIComponent(rows.join('\r\n'))));
	};
	// A row's shell, invented: its prompt, a command run before the window looked and what it
	// printed. Its keys come back as a terminal echoes them, byte for byte, an Enter with the prompt
	// again; the prompt is ASCII, so no byte of his is decoded.
	const PROMPT = '\x1b[38;5;180m~/horta\x1b[0m % ';
	const shellScreen = () => btoa([`${PROMPT}ls canteiros`, 'alface.txt  couve.txt  manjericao.txt', PROMPT].join('\r\n'));
	const echo = (data) => btoa(atob(data).replaceAll('\r', `\r\n${PROMPT}`));
	window.__calls = [];
	/** Every line placed at a row's shell prompt (`terminal_place`), as the shell got it. */
	window.__placed = [];
	/** The items of every native menu the page built, newest last. */
	window.__menus = [];
	window.__sessions = sessions;
	// As the shell's outbox: the events wait until the page's `events` takes them, and a waiting
	// `events` is answered at once.
	let subscribed = false;
	let waiting = [];
	let taker = null;
	const push = (e) => {
		if (!subscribed) return;
		if (taker) {
			const take = taker;
			taker = null;
			take([e]);
		} else waiting.push(e);
	};
	// A copy each time, as the shell's answer gives a new list from each JSON: the page tells a new
	// list from argosd by a new array (ColumnTerminal reads who has a shell from it).
	const publish = () =>
		push({
			kind: 'sessions',
			sessions: JSON.parse(JSON.stringify(sessions)),
			outside: [],
			profiles,
			// A scene may bring groups of the rail (window.__groups), as argosd lists them.
			...(window.__groups ? { groups: window.__groups } : {})
		});
	window.__push = push;
	window.__publish = publish;
	// As argosd's pause (`argos_core::pause`): what is at rest closes, the rest freezes, and the band
	// says it in argosd's words. A scene may bring a system that cannot pause (window.__pauseAvailable
	// = false) and the hour it pauses at (window.__pauseAt, Unix seconds).
	let pausedAt = null;
	// As the shell's Hub: the last pause message, replayed to a page that subscribes again (argosd
	// says it only after a hello, which a reload of the page does not make). A scene that reloads
	// the page keeps argosd's side across it (window.__keepAcrossReload): the rows and the pause.
	let lastPause = null;
	const KEPT = 'argos-stub-argosd';
	const keep = () => {
		if (!window.__keepAcrossReload) return;
		try {
			sessionStorage.setItem(KEPT, JSON.stringify({ sessions, pausedAt, lastPause }));
		} catch {}
	};
	if (window.__keepAcrossReload) {
		try {
			const kept = JSON.parse(sessionStorage.getItem(KEPT) ?? 'null');
			if (kept) {
				sessions.splice(0, sessions.length, ...kept.sessions);
				pausedAt = kept.pausedAt;
				lastPause = kept.lastPause;
			}
		} catch {}
	}
	const counted = (n, one, many) => `${n} ${n === 1 ? one : many}`;
	const hhmm = (at) => {
		const d = new Date(at * 1000);
		return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
	};
	const band = () => {
		const frozen = sessions.filter((s) => s.paused === 'frozen').length;
		const closed = sessions.filter((s) => s.paused === 'closed').length;
		const parts = [frozen && counted(frozen, 'congelada', 'congeladas'), closed && counted(closed, 'fechada sem perda', 'fechadas sem perda')].filter(Boolean);
		return `Pausado desde ${hhmm(pausedAt)}.${parts.length ? ` ${parts.join(', ')}.` : ''}`;
	};
	const resuming = (back, queued) => {
		const parts = [back && counted(back, 'voltou', 'voltaram'), queued && `${queued} na fila das ondas`].filter(Boolean);
		return `Retomando: ${parts.join(', ')}.`;
	};
	const pauseSaid = (said) => {
		lastPause = { kind: 'pause', since: pausedAt, available: window.__pauseAvailable !== false, said: said ?? (pausedAt === null ? null : band()) };
		keep();
		push(lastPause);
	};
	const pauseEnds = (back, queued) => {
		pausedAt = null;
		publish();
		pauseSaid(resuming(back, queued));
	};
	const listeners = {};
	window.__emit = (event, payload) => {
		for (const id of listeners[event] ?? []) window[`_${id}`]?.({ event, id: 0, payload });
	};
	let nextId = 1;
	window.__TAURI_INTERNALS__ = {
		metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
		transformCallback(cb, once) {
			const id = nextId++;
			window[`_${id}`] = (...a) => {
				if (once) delete window[`_${id}`];
				return cb?.(...a);
			};
			return id;
		},
		unregisterCallback(id) {
			delete window[`_${id}`];
		},
		convertFileSrc: (s) => s,
		async invoke(cmd, args) {
			if (cmd === 'subscribe') {
				subscribed = true;
				waiting = [];
				setTimeout(() => {
					push({ kind: 'connected' });
					publish();
					// The first page hears argosd's hello pause; a page reloaded, the Hub's copy.
					if (lastPause) push(lastPause);
					else pauseSaid();
				}, 0);
				return 1;
			}
			if (cmd === 'events') {
				if (waiting.length) return waiting.splice(0);
				return new Promise((resolve) => (taker = resolve));
			}
			if (cmd === 'request') {
				window.__calls.push(args.body);
				// As argosd: a profile's company on a message of its own, then the reply. A scene says what
				// it is (window.__companyOf); with none the profile has no company, and the rail no switch.
				if (args.body.op === 'company') {
					const got = window.__companyOf?.(args.body.profile, sessions) ?? null;
					const message = { kind: 'company', profile: args.body.profile, company: got?.company ?? null, lines: got?.lines ?? {} };
					setTimeout(() => push(message), 0);
				}
				// As argosd: a row's open requests on a message of its own, then the reply. A scene says
				// what they are (window.__pendingOf); with none the row has none.
				// As argosd: "Novo perfil" refuses a folder that is a root of another profile, and else the
				// profile goes in (the rule is `add_from_window`; here, the scene's own profiles).
				// As argosd: his answer to the confirmation on his screen takes it off, for every window
				// that listens; one already gone hears so (`confirm::GONE`).
				if (args.body.op === 'confirm_answer') {
					const on = window.__ask === args.body.ask;
					window.__ask = null;
					if (on) setTimeout(() => push({ kind: 'confirm_gone', ask: args.body.ask }), 0);
					return { error: on ? null : 'Essa confirmação já saiu da tela.', key: null };
				}
				if (args.body.op === 'profile_create') {
					const owner = profiles.find((p) => p.root === args.body.pastas?.[0]);
					return { error: owner ? `A pasta ${owner.root} já é do perfil ${owner.id}.` : null, key: null };
				}
				// As argosd: the Volta of a profile on a message of its own, then the reply. A scene says
				// what it is (window.__voltaOf); with none nothing waits.
				if (args.body.op === 'asks') {
					const profile = args.body.profile ?? 'workspace';
					const volta = window.__voltaOf?.(profile) ?? { title_count: 0, items: [], seen: [] };
					setTimeout(() => push({ kind: 'asks', profile, volta }), 0);
				}
				// As argosd: the Hoje of a profile on a message of its own, then the reply. A scene says what
				// it is (window.__todayOf); with none nothing waits.
				if (args.body.op === 'today') {
					const profile = args.body.profile ?? 'workspace';
					const mine = window.__todayOf?.(profile) ?? { timed: [], untimed: [], tally: {} };
					const cut = window.__todayLeftOf?.(profile) ?? { since: null, left: [] };
					const left = cut.left.filter((l) => !(window.__todayKept ?? []).includes(l.entry.id));
					setTimeout(() => push({ kind: 'today', profile, mine, since: cut.since, left, news: cut.news ?? [], fronts: cut.fronts ?? { moving: [], stopped: 0, closed: 0 }, at: Math.floor(Date.now() / 1000) }), 0);
				}
				// As argosd: the work queue on a message of its own, then the reply. A scene says what it
				// is (window.__queue); with none nothing runs.
				if (args.body.op === 'queue') {
					const q = window.__queue ?? { classes: [] };
					setTimeout(() => push({ kind: 'queue', classes: q.classes, bare: q.bare }), 0);
				}
				// His look and his undo, kept where a scene reads them.
				if (args.body.op === 'today_seen') (window.__todaySeen ??= []).push(args.body.profile ?? null);
				if (args.body.op === 'today_keep') (window.__todayKept ??= []).push(args.body.item);
				// As argosd: a profile's board of the fronts on a message of its own, then the reply. A scene
				// says what it is (window.__boardOf); with none no sector wrote one.
				if (args.body.op === 'board') {
					const profile = args.body.profile;
					const board = window.__boardOf?.(profile) ?? { sectors: [] };
					setTimeout(() => push({ kind: 'board', profile, board }), 0);
				}
				// As argosd: one old page of a row on a message of its own, then the reply. A scene says
				// what the conversation holds (window.__pagesOf); with none it has nothing kept.
				if (args.body.op === 'pages') {
					const key = args.body.key;
					const page = window.__pagesOf?.(key, args.body.before ?? null) ?? { conversation: null, entries: [], older: null };
					setTimeout(() => push({ kind: 'pages', key, before: args.body.before ?? null, ...page }), 0);
				}
				if (args.body.op === 'pause') {
					if (pausedAt !== null) return { error: null, key: null };
					pausedAt = window.__pauseAt ?? Math.floor(Date.now() / 1000);
					for (const s of sessions.filter((x) => x.open)) {
						if (s.activity === 'idle' && !s.central) Object.assign(s, { open: false, activity: null, pid: null, closed_at: pausedAt, paused: 'closed' });
						else s.paused = 'frozen';
					}
					setTimeout(() => {
						publish();
						pauseSaid();
					}, 0);
					return { error: null, key: null };
				}
				if (args.body.op === 'pause_resume') {
					if (pausedAt === null) return { error: null, key: null };
					const frozen = sessions.filter((s) => s.paused === 'frozen');
					const closed = sessions.filter((s) => s.paused === 'closed');
					for (const s of frozen) s.paused = null;
					for (const s of closed) Object.assign(s, { paused: null, queued: true });
					setTimeout(() => pauseEnds(frozen.length, closed.length), 0);
					return { error: null, key: null };
				}
				if (args.body.op === 'pause_resume_one') {
					const row = sessions.find((s) => s.key === args.body.key && s.paused === 'frozen');
					if (row) row.paused = null;
					setTimeout(() => {
						if (sessions.some((s) => s.paused)) {
							publish();
							pauseSaid();
						} else pauseEnds(1, 0);
					}, 0);
					return { error: null, key: null };
				}
				if (args.body.op === 'pending_list') {
					const items = window.__pendingOf?.(args.body.key) ?? [];
					// The fold "Saiu porque foi feito" of the row's profile, when the scene gives one.
					const cleared = window.__clearedOf?.(args.body.key) ?? [];
					setTimeout(() => push({ kind: 'pending', key: args.body.key, items, cleared }), 0);
				}
				if (args.body.op === 'attach') {
					setTimeout(() => push({ kind: 'screen', key: args.body.key, data: screen(args.body.key) }), 0);
				}
				// As argosd: a row with no live shell gets one, and the rails hear it; then its whole
				// screen, on the shell's own message, never a session's.
				if (args.body.op === 'terminal_open') {
					const row = sessions.find((s) => s.key === args.body.key);
					if (!row) return { error: 'Essa sessão não existe mais.', key: null };
					const born = !row.terminal?.open;
					row.terminal = { open: true, busy: false };
					setTimeout(() => {
						if (born) publish();
						push({ kind: 'terminal_screen', key: row.key, data: shellScreen() });
					}, 0);
					return { error: null, key: row.key };
				}
				// As argosd: the line goes to the row's live shell as a paste, never run, and the shell
				// shows it at its prompt; with no shell alive, argosd's refusal.
				if (args.body.op === 'terminal_place') {
					const row = sessions.find((s) => s.key === args.body.key);
					if (!row) return { error: 'Essa sessão não existe mais.', key: null };
					if (!row.terminal?.open) return { error: 'O terminal está ocupado.', key: null };
					window.__placed.push({ key: row.key, text: args.body.text });
					const data = btoa(unescape(encodeURIComponent(args.body.text)));
					setTimeout(() => push({ kind: 'terminal_output', key: row.key, data }), 0);
					return { error: null, key: null };
				}
				return { error: null, key: null };
			}
			if (cmd === 'send') {
				window.__calls.push(args.body);
				if (args.body.op === 'terminal_input' && sessions.find((s) => s.key === args.body.key)?.terminal?.open) {
					setTimeout(() => push({ kind: 'terminal_output', key: args.body.key, data: echo(args.body.data) }), 0);
				}
				return null;
			}
			if (cmd === 'open_link') {
				window.__calls.push({ op: 'open_link', link: args.link });
				// A scene may say which links the shell would send to the reader (window.__readOf).
				return window.__readOf?.(args.link) ?? null;
			}
			if (cmd === 'panorama') {
				window.__calls.push({ op: 'panorama', profile: args.profile });
				// A scene says the day the shell built (window.__panoramaOf); without one, the duck-os is down.
				return window.__panoramaOf?.(args.profile) ?? { down: 'O duck-os está fora do ar; o Panorama volta quando ele subir.' };
			}
			if (cmd === 'picture') {
				window.__calls.push({ op: 'picture', path: args.path, cwd: args.cwd, folders: args.folders });
				// A scene may say what the shell reads for a picture (window.__pictureOf): its bytes, or
				// the phrase of a refusal. With none, the shell's refusal of a file out of the folders.
				const got = window.__pictureOf?.(args.path);
				if (got instanceof ArrayBuffer || ArrayBuffer.isView(got)) return got;
				throw got ?? 'A imagem está fora das pastas desta sessão.';
			}
			if (cmd === 'document') {
				window.__calls.push({ op: 'document', path: args.path, cwd: args.cwd, folders: args.folders });
				// A scene may say the note the shell reads (window.__noteOf): its blocks, or the phrase
				// of a refusal. With none, the shell's refusal of a note out of the folders, which sends
				// the tab to the duck-os page as before.
				const got = window.__noteOf?.(args.path);
				if (got && typeof got === 'object') return got;
				throw got ?? 'O documento está fora das pastas desta sessão.';
			}
			if (cmd === 'duckos_up') return !!window.__duckosUp;
			// A scene may draw the terminals with the DOM (window.__renderer), as ~/.argos/renderer says.
			// One bounce of the Dock, counted.
			if (cmd === 'attention') {
				window.__attention = (window.__attention ?? 0) + 1;
				return null;
			}
			if (cmd === 'renderer') return window.__renderer ?? 'webgl';
			if (cmd === 'plugin:menu|new') {
				window.__menus.push(args.options.items);
				return [1, 'menu'];
			}
			if (cmd === 'plugin:menu|popup') {
				window.__calls.push({ op: 'popup' });
				return null;
			}
			if (cmd === 'note_drop') {
				window.__calls.push({ op: 'note_drop', what: args.what });
				return null;
			}
			if (cmd === 'session_lines') {
				const out = {};
				for (const s of sessions) if (args.ids.includes(s.claude_session_id) && lines[s.name]) out[s.claude_session_id] = lines[s.name];
				return out;
			}
			if (cmd === 'plugin:path|resolve_directory') return home;
			// The folder picker: a scene says what he picks, one list per opening (window.__picks).
			if (cmd === 'plugin:dialog|open') return window.__picks?.shift() ?? null;
			if (cmd === 'plugin:event|listen') {
				(listeners[args.event] ??= []).push(args.handler);
				return args.handler;
			}
			return 0;
		}
	};
	window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
})();
