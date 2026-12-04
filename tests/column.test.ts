import { describe, expect, test, vi } from 'vitest';
import { get } from 'svelte/store';

import {
	ANSWER_MAX,
	answerPaste,
	columnContent,
	argosLensOf,
	argosRowOf,
	columnShown,
	documentName,
	DUCKOS,
	emptiesInput,
	frameMessage,
	hearFrame,
	LENSES,
	OWN_INPUT_SPAN,
	pictureOnScreen,
	placeAnswer,
	pointerWatch,
	railConversations,
	TARGET_MAX,
	takeResult,
	takeRow,
	tellPage,
	type CardTake,
	type FrameClick
} from '../src/lib/column';
import { createSessionsStore, type SessionsState } from '../src/lib/stores/sessions';
import type { ColumnDocument } from '../src/lib/tabs';
import type { Transport } from '../src/lib/transport';
import type { DaemonEvent, SessionView } from '../src/lib/types';

const ID = 'f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17';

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
		claude_session_id: ID,
		closed_at: null,
		reading: 'duckos',
		pid: 4242,
		arriving: false,
		profile: 'workspace',
		...over
	};
}

const line = (text: string) => ({ kind: 'line', text });
const frame = (url: string) => ({ kind: 'frame', url });

describe('the reading column', () => {
	test('the duck-os is at 3200', () => {
		expect(DUCKOS).toBe('http://localhost:3200');
	});

	test('a picture in a tab is the window\'s to draw, with the duck-os up or down', () => {
		// His idea of 23/11. Mutation: every tab a page of the duck-os -> the picture waits for a
		// reader that only reads `.md`, and shows nothing with the duck-os down.
		const tab = (path: string): ColumnDocument => ({ id: 1, path, title: null, moved: null });
		const picture = { kind: 'picture', path: '/Users/v/workspace/docs/tela.png' };
		expect(columnContent('document', session(), false, tab(picture.path))).toEqual(picture);
		expect(columnContent('document', session(), true, tab(picture.path))).toEqual(picture);
		expect(columnContent('document', null, false, tab(picture.path))).toEqual(picture);
		// Any other document is still the reader's.
		expect(columnContent('document', session(), false, tab('/Users/v/workspace/plano.md'))).toEqual(
			line('O duck-os está fora do ar; o documento volta quando ele subir.')
		);
		expect(columnContent('document', session(), true, tab('/Users/v/workspace/logo.svg')).kind).toBe('frame');
		// Under a lens the lens shows, the tab kept or not.
		expect(columnContent('panorama', session(), true, tab(picture.path)).kind).toBe('panorama');
		expect(columnContent('terminal', session({ terminal: { open: true, busy: false } }), false, tab(picture.path))).toEqual({
			kind: 'shell'
		});
	});

	test('a picture on screen is one the column needs no duck-os for', () => {
		const tab = (path: string): ColumnDocument => ({ id: 1, path, title: null, moved: null });
		expect(pictureOnScreen('document', tab('/w/tela.png'))).toBe(true);
		expect(pictureOnScreen('document', tab('/w/plano.md'))).toBe(false);
		expect(pictureOnScreen('document', null)).toBe(false);
		// Mutation: the tab alone asked -> a picture under the Panorama keeps the column of a Mac with no duck-os.
		expect(pictureOnScreen('panorama', tab('/w/tela.png'))).toBe(false);
	});

	test('with the duck-os down it says so in a line', () => {
		const down = line('O duck-os está fora do ar; a leitura volta quando ele subir.');
		expect(columnContent('reading', session(), false)).toEqual(down);
	});

	test('the Panorama is the window\'s own lens, which says itself when the duck-os is down', () => {
		// Plan 2026-11-25, slice 1: no frame of the duck-os, and no line in its place either.
		expect(columnContent('panorama', session(), true)).toEqual({ kind: 'panorama', profile: 'workspace' });
		expect(columnContent('panorama', session(), false)).toEqual({ kind: 'panorama', profile: 'workspace' });
		expect(columnContent('panorama', null, true)).toEqual({ kind: 'panorama', profile: null });
	});

	test('the Volta carries no session: the rail\'s profile, duck-os up or down', () => {
		expect(columnContent('volta', session(), true, null, 'oficina')).toEqual({ kind: 'volta', profile: 'oficina' });
		expect(columnContent('volta', session(), false, null, 'oficina')).toEqual({ kind: 'volta', profile: 'oficina' });
		expect(columnContent('volta', null, false, null, 'oficina')).toEqual({ kind: 'volta', profile: 'oficina' });
		// Mutation: the chosen session's profile -> a row of another profile would name the book.
		expect(columnContent('volta', session(), true, null, null)).toEqual({ kind: 'volta', profile: 'workspace' });
	});

	test('the Hoje carries no session either: the rail\'s profile, duck-os up or down', () => {
		expect(columnContent('today', session(), true, null, 'oficina')).toEqual({ kind: 'today', profile: 'oficina' });
		expect(columnContent('today', session(), false, null, 'oficina')).toEqual({ kind: 'today', profile: 'oficina' });
		expect(columnContent('today', null, false, null, 'oficina')).toEqual({ kind: 'today', profile: 'oficina' });
		expect(columnContent('today', session(), true, null, null)).toEqual({ kind: 'today', profile: 'workspace' });
	});

	test('a tab at a page of the duck-os frames that page, with the hash kept last', () => {
		const tab = (path: string): ColumnDocument => ({ id: 1, path, title: null, moved: null });
		expect(columnContent('document', session(), true, tab('http://localhost:3200/embed/today'))).toEqual(
			frame('http://localhost:3200/embed/today?host=argos&profile=workspace')
		);
		expect(columnContent('document', session(), true, tab('http://localhost:3200/embed/wiki/cerebro/index?a=1#fim'))).toEqual(
			frame('http://localhost:3200/embed/wiki/cerebro/index?a=1&host=argos&profile=workspace#fim')
		);
		expect(columnContent('document', session(), true, { ...tab('http://localhost:3200/embed/today'), visit: 2 })).toEqual(
			frame('http://localhost:3200/embed/today?visit=2&host=argos&profile=workspace')
		);
		expect(columnContent('document', session(), false, tab('http://localhost:3200/embed/today'))).toEqual(
			line('O duck-os está fora do ar; o documento volta quando ele subir.')
		);
	});

	test('the reading with no session asks for one', () => {
		expect(columnContent('reading', null, true)).toEqual(line('Escolha uma sessão no trilho.'));
	});

	test('with no session chosen, the Panorama still carries the shown profile', () => {
		// Review M3: the Estudio rail with no session chosen loaded the pages unfiltered.
		const c = columnContent('panorama', null, true, null, 'oficina');
		expect(c.kind === 'panorama' && c.profile).toBe('oficina');
	});

	test('the column of an unknown reading says why', () => {
		// No perfis table: no profile is known, and the mod sends nothing (spec perfis §4 and §11).
		expect(columnContent('reading', session({ reading: 'unknown' }), true)).toEqual(
			line('Sem a tabela de perfis, a leitura fica só no terminal.')
		);
	});

	test('every page of the column carries the profile', () => {
		const s = session({ profile: 'oficina' });
		const shown = (c: ReturnType<typeof columnContent>) => (c.kind === 'frame' ? new URL(c.url) : null);
		for (const view of ['reading'] as const) {
			const url = shown(columnContent(view, s, true));
			expect(url?.searchParams.get('profile'), view).toBe('oficina');
			expect(url?.searchParams.get('host'), view).toBe('argos');
		}
		const doc = shown(columnContent('document', s, true, { id: 1, path: '/h/a.md', title: null, moved: null }));
		expect(doc?.searchParams.get('profile')).toBe('oficina');
	});

	test('a session that never answered has no reading yet', () => {
		// With no conversation there is nothing of it to wait for either.
		expect(columnContent('reading', session({ claude_session_id: null }), true)).toEqual(
			line('A leitura aparece quando a sessão responder pela primeira vez.')
		);
	});

	test('the Pendências are pinned to the chosen session', () => {
		expect(columnContent('reading', session(), true)).toEqual(
			frame(`http://localhost:3200/embed/pending?session=${ID}&host=argos&profile=workspace`)
		);
		// A closed session's requests still wait for him there.
		expect(columnContent('reading', session({ open: false, activity: null, closed_at: 9 }), true)).toEqual(
			frame(`http://localhost:3200/embed/pending?session=${ID}&host=argos&profile=workspace`)
		);
	});

	// His call of 06/11: the Conversa left the switch, and nothing of the column reads the whole conversation.
	// His call of 24/11: the Panorama joins, and Hoje and Quadro leave the switch for now.
	// The livro de pedidos: the Volta comes right after the Panorama.
	// The Hoje took the Pendências' place (his "aprovado" of 01/12).
	// The Hoje comes first (his "aprovado" of 01/12); each slice after it takes one of the three
	// lenses it replaces off the switch.
	// The Fila goes between the Pendências and the Terminal, as in the sample he approved on 01/12.
	test('the switch is Hoje, Panorama, Volta, Pendências, Fila and Terminal', () => {
		expect(LENSES).toEqual([
			{ view: 'today', label: 'Hoje' },
			{ view: 'panorama', label: 'Panorama' },
			{ view: 'volta', label: 'Volta' },
			{ view: 'reading', label: 'Pendências' },
			{ view: 'queue', label: 'Fila' },
			{ view: 'terminal', label: 'Terminal' }
		]);
	});

	test('the Fila is the whole Mac, with no session and no duck-os', () => {
		expect(columnContent('queue', session(), true, null, 'oficina')).toEqual({ kind: 'queue' });
		expect(columnContent('queue', null, false, null, null)).toEqual({ kind: 'queue' });
	});

	test('the Terminal shows the shell, with the duck-os down or not', () => {
		const withTerminal = session({ terminal: { open: false, busy: false } });
		expect(columnContent('terminal', withTerminal, false)).toEqual({ kind: 'shell' });
		expect(columnContent('terminal', withTerminal, true)).toEqual({ kind: 'shell' });
		expect(columnContent('terminal', null, false)).toEqual({ kind: 'shell' });
	});

	test('a row with no terminal field is a background process older than the terminal', () => {
		expect(columnContent('terminal', session(), true)).toEqual(
			line('O terminal chega quando o processo de fundo for reiniciado.')
		);
		expect(columnContent('terminal', session(), false)).toEqual(
			line('O terminal chega quando o processo de fundo for reiniciado.')
		);
	});

	test('the reading wins over the view only for reading', () => {
		const unknown = session({ reading: 'unknown' });
		expect(columnContent('panorama', unknown, true)).toEqual({ kind: 'panorama', profile: 'workspace' });
	});
});

describe('a document in the column', () => {
	const doc: ColumnDocument = {
		id: 1,
		path: '/Users/v/workspace/docs/meu plano.md',
		title: null,
		moved: null
	};
	const READER = 'http://localhost:3200/embed/wiki/open?path=%2FUsers%2Fv%2Fworkspace%2Fdocs%2Fmeu%20plano.md&host=argos&profile=workspace';

	test('it is the reader at that file', () => {
		expect(columnContent('document', session(), true, doc)).toEqual(frame(READER));
	});

	test('a document opened again has another address', () => {
		expect(columnContent('document', session(), true, { ...doc, visit: 1 })).toEqual(
			frame(READER.replace('&host=argos', '&visit=1&host=argos'))
		);
	});

	// What may go to the duck-os was settled by the file, in the shell, whatever the session is.
	test('a session whose own reading stays in the terminal shows it too', () => {
		expect(columnContent('document', session({ reading: 'unknown' }), true, doc)).toEqual(frame(READER));
		// With no session there is no profile to tell the page.
		expect(columnContent('document', null, true, doc)).toEqual(frame(READER.replace('&profile=workspace', '')));
	});

	test('with the duck-os down it says so in a line', () => {
		expect(columnContent('document', session(), false, doc)).toEqual(
			line('O duck-os está fora do ar; o documento volta quando ele subir.')
		);
	});

	test('with no tab on screen the view is the Pendências', () => {
		expect(columnContent('document', session(), true, null)).toEqual(
			frame(`http://localhost:3200/embed/pending?session=${ID}&host=argos&profile=workspace`)
		);
	});

	test('its name is its title, and its file until the page says the title', () => {
		expect(documentName(doc)).toBe('meu plano.md');
		expect(documentName({ ...doc, title: 'O plano' })).toBe('O plano');
	});
});

describe('what the frame says', () => {
	test('a link it hands over and the document it shows', () => {
		const url = 'http://localhost:3200/wiki/open?path=/a.md';
		expect(frameMessage({ kind: 'open', url })).toEqual({ kind: 'open', url });
		expect(frameMessage({ kind: 'document', path: '/a.md', title: 'A' })).toEqual({
			kind: 'document',
			path: '/a.md',
			title: 'A'
		});
	});

	test('a path it hands over, as the shell opens it', () => {
		// Mutation: `line` left out -> a path with a line opens the file at its top.
		expect(frameMessage({ kind: 'path', path: '/w/a.py', line: 3 })).toEqual({ kind: 'path', path: '/w/a.py', line: 3 });
		expect(frameMessage({ kind: 'path', path: '~/w/pasta', line: null })).toEqual({
			kind: 'path',
			path: '~/w/pasta',
			line: null
		});
	});

	test('a file to show in the Finder and a target to open, as the buttons of a card ask', () => {
		expect(frameMessage({ kind: 'reveal', path: '/w/entrega/relatorio.pdf' })).toEqual({ kind: 'reveal', path: '/w/entrega/relatorio.pdf' });
		expect(frameMessage({ kind: 'reveal', path: '~/w/pasta' })).toEqual({ kind: 'reveal', path: '~/w/pasta' });
		for (const target of ['https://exemplo.com/a?b=1', 'http://localhost:3200/wiki', '/w/entrega/relatorio.pdf', '~/w/pagina.html']) {
			expect(frameMessage({ kind: 'open-target', target }), target).toEqual({ kind: 'open-target', target });
		}
		expect(frameMessage({ kind: 'opens-as', command: 'open ~/w/a.pdf' })).toEqual({ kind: 'opens-as', command: 'open ~/w/a.pdf' });
	});

	test('a card of another session knows no folder: a relative file or target is nothing, nor another scheme', () => {
		// Mutation: any string -> `docs/a.pdf` opens against the chosen session's folder, not the card's.
		for (const path of ['docs/a.pdf', './a.pdf', '../a.pdf', 'a.pdf', '~', '~root/a', '', 7, null]) {
			expect(frameMessage({ kind: 'reveal', path }), String(path)).toBeNull();
			expect(frameMessage({ kind: 'open-target', target: path }), String(path)).toBeNull();
		}
		// Mutation: any address -> a card reaches an app's own scheme.
		for (const target of ['file:///w/a.command', 'vscode://file/w/a.md', 'javascript:alert(1)', 'ssh://forja', '/w/a.pdf\n/w/b.pdf']) {
			expect(frameMessage({ kind: 'open-target', target }), target).toBeNull();
		}
		expect(frameMessage({ kind: 'opens-as', command: 7 })).toBeNull();
	});

	test('a file, a target or a command past the longest is not heard', () => {
		const path = '/' + 'a'.repeat(TARGET_MAX - 1);
		expect(frameMessage({ kind: 'reveal', path })).toEqual({ kind: 'reveal', path });
		expect(frameMessage({ kind: 'reveal', path: `${path}a` })).toBeNull();
		expect(frameMessage({ kind: 'open-target', target: path })).toEqual({ kind: 'open-target', target: path });
		expect(frameMessage({ kind: 'open-target', target: `${path}a` })).toBeNull();
		const command = 'open ' + 'a'.repeat(TARGET_MAX - 5);
		expect(frameMessage({ kind: 'opens-as', command })).toEqual({ kind: 'opens-as', command });
		expect(frameMessage({ kind: 'opens-as', command: `${command}a` })).toBeNull();
		// The terminal's button of a card asks within the same bounds.
		expect(frameMessage({ kind: 'takes', command })).toEqual({ kind: 'takes', command });
		expect(frameMessage({ kind: 'takes', command: `${command}a` })).toBeNull();
		expect(frameMessage({ kind: 'take', id: 'conv', command })).toEqual({ kind: 'take', id: 'conv', command });
		expect(frameMessage({ kind: 'take', id: 'conv', command: `${command}a` })).toBeNull();
	});

	test('what a card asks of the terminal\'s button: whether it takes a command, and to take it for a conversation', () => {
		expect(frameMessage({ kind: 'takes', command: 'make test' })).toEqual({ kind: 'takes', command: 'make test' });
		expect(frameMessage({ kind: 'take', id: 'conv', command: '! make test' })).toEqual({
			kind: 'take',
			id: 'conv',
			command: '! make test'
		});
		// Mutation: any shape -> a page's mistake reaches the shell's pane as `undefined`.
		for (const data of [
			{ kind: 'takes' },
			{ kind: 'takes', command: 7 },
			{ kind: 'take', command: 'make test' },
			{ kind: 'take', id: 7, command: 'make test' },
			{ kind: 'take', id: 'conv' },
			{ kind: 'take', id: 'conv', command: ['make test'] }
		]) {
			expect(frameMessage(data), JSON.stringify(data)).toBeNull();
		}
	});

	test('a relative path is nothing: the page knows its conversation\'s folder, the window does not', () => {
		// Mutation: any string -> `src/a.py` resolves against the chosen session, during a visit the wrong one.
		for (const path of ['src/a.py', './a.py', '../a.py', 'a.py', '~', '~root/a', '']) {
			expect(frameMessage({ kind: 'path', path, line: null }), path).toBeNull();
		}
	});

	test('a line is a line or nothing at all', () => {
		// Mutation: `typeof line === 'number'` -> 1.5 or -1 fails in the shell, as a raw error above the terminal.
		for (const line of [0, -1, 1.5, '3', undefined, NaN]) {
			expect(frameMessage({ kind: 'path', path: '/w/a.py', line }), String(line)).toBeNull();
		}
	});

	test('an answer to a decision, for the session that asked it', () => {
		const text = 'Sobre a decisão: a cor do botão\nMinha resposta: a mais clara';
		expect(frameMessage({ kind: 'answer', id: 'conv', text })).toEqual({ kind: 'answer', id: 'conv', text });
	});

	test('an answer is at most 4000 characters', () => {
		// Mutation: no limit -> a page pastes a book into the input.
		expect(ANSWER_MAX).toBe(4000);
		const longest = 'a'.repeat(ANSWER_MAX);
		expect(frameMessage({ kind: 'answer', id: 'conv', text: longest })).toEqual({ kind: 'answer', id: 'conv', text: longest });
		expect(frameMessage({ kind: 'answer', id: 'conv', text: `${longest}a` })).toBeNull();
	});

	test('an answer with no text or no conversation is nothing', () => {
		for (const data of [
			{ kind: 'answer', id: 'conv' },
			{ kind: 'answer', text: 'oi' },
			{ kind: 'answer', id: 7, text: 'oi' },
			{ kind: 'answer', id: 'conv', text: 7 },
			{ kind: 'answer', id: 'conv', text: ['oi'] }
		]) {
			expect(frameMessage(data), JSON.stringify(data)).toBeNull();
		}
	});

	test('anything else is nothing', () => {
		for (const data of [
			null,
			'open',
			7,
			{},
			{ kind: 'other', url: 'x' },
			{ kind: 'open' },
			{ kind: 'open', url: 7 },
			{ kind: 'document', path: '/a.md' },
			{ kind: 'document', title: 'A' }
		]) {
			expect(frameMessage(data), JSON.stringify(data)).toBeNull();
		}
	});
});

describe('what the reading page says of its turns', () => {
	const turn = (id: string, top: number, ask = `pergunta ${id}`) => ({ id, ask, top });

	test('its turns, where each one starts, and how tall it all is', () => {
		const turns = [turn('a', 0), turn('b', 420.5)];
		expect(frameMessage({ kind: 'turns', turns, height: 1800 })).toEqual({ kind: 'turns', turns, height: 1800 });
	});

	test('no turn at all is a page with nothing asked yet', () => {
		expect(frameMessage({ kind: 'turns', turns: [], height: 0 })).toEqual({ kind: 'turns', turns: [], height: 0 });
	});

	test('a turn the duck-os numbers keeps its number, as the text the page reads back', () => {
		// The duck-os's ids are its turns' keys, numbers, and a go may carry one back as its text.
		// Mutation: only text ids -> every turn of the real page is left out, and the spine has no tick.
		const turns = [
			{ id: 0, ask: 'oi', top: 0 },
			{ id: 3, ask: 'e a leitura?', top: 26 }
		];
		expect(frameMessage({ kind: 'turns', turns, height: 900 })).toEqual({
			kind: 'turns',
			turns: [
				{ id: '0', ask: 'oi', top: 0 },
				{ id: '3', ask: 'e a leitura?', top: 26 }
			],
			height: 900
		});
	});

	test('a turn that is not one is left out, and the rest stays', () => {
		// Mutation: one bad turn drops the message -> a page bug leaves the spine with no tick at all.
		const turns = [
			turn('a', 0),
			{ id: 7.5, ask: 'x', top: 1 },
			{ id: '', ask: 'z', top: 2 },
			{ id: 'c', ask: 'y', top: NaN },
			null,
			turn('d', 90)
		];
		expect(frameMessage({ kind: 'turns', turns, height: 400 })).toEqual({
			kind: 'turns',
			turns: [turn('a', 0), turn('d', 90)],
			height: 400
		});
	});

	test("each turn's blocks of text: where each starts and how tall, the bad ones left out", () => {
		// His call of 02/11: the sync aligns on every block of the agent's text. Mutation: blocks
		// dropped -> the sync has only his messages, and the terminal runs ahead of the reading.
		const blocks = [
			{ text: 'Primeiro parágrafo da resposta.', top: 200, height: 60 },
			{ text: '', top: 260, height: 10 },
			{ text: 'sem altura', top: 270 },
			{ text: 'um item', top: 300.5, height: 24 },
			'nada'
		];
		const said = frameMessage({ kind: 'turns', turns: [{ ...turn('a', 100), blocks }], height: 900 });
		expect(said?.kind === 'turns' && said.turns[0].blocks).toEqual([
			{ text: 'Primeiro parágrafo da resposta.', top: 200, height: 60 },
			{ text: 'um item', top: 300.5, height: 24 }
		]);
		// A block's text is never longer than the page promised.
		const long = frameMessage({ kind: 'turns', turns: [{ ...turn('a', 0), blocks: [{ text: 'x'.repeat(900), top: 1, height: 2 }] }], height: 9 });
		expect(long?.kind === 'turns' && long.turns[0].blocks?.[0].text.length).toBe(80);
		// A page from before blocks still has its turns.
		const old = frameMessage({ kind: 'turns', turns: [turn('a', 0)], height: 9 });
		expect(old?.kind === 'turns' && old.turns).toEqual([turn('a', 0)]);
	});

	test('the question is never longer than the page promised', () => {
		// Mutation: no cap -> a pasted log becomes a hint taller than the window.
		const said = frameMessage({ kind: 'turns', turns: [turn('a', 0, 'x'.repeat(5000))], height: 10 });
		expect(said?.kind === 'turns' && said.turns[0].ask.length).toBe(280);
	});

	test('with no height or no list it is nothing', () => {
		for (const data of [
			{ kind: 'turns', turns: [] },
			{ kind: 'turns', turns: [], height: '9' },
			{ kind: 'turns', turns: [], height: Infinity },
			{ kind: 'turns', turns: [], height: -1 },
			{ kind: 'turns', turns: 'a', height: 9 },
			{ kind: 'turns', height: 9 }
		]) {
			expect(frameMessage(data), JSON.stringify(data)).toBeNull();
		}
	});

	test('where it stands: its scroll, its height on screen and what the sticky top covers', () => {
		expect(frameMessage({ kind: 'view', top: 300, height: 820, covered: 64 })).toEqual({
			kind: 'view',
			top: 300,
			height: 820,
			covered: 64
		});
	});

	test('a view that is not all numbers is nothing', () => {
		for (const data of [
			{ kind: 'view', top: 1, height: 2 },
			{ kind: 'view', top: '1', height: 2, covered: 0 },
			{ kind: 'view', top: NaN, height: 2, covered: 0 },
			{ kind: 'view', top: 1, height: -2, covered: 0 }
		]) {
			expect(frameMessage(data), JSON.stringify(data)).toBeNull();
		}
	});

	test('a pinch inside the page, in its three moments', () => {
		expect(frameMessage({ kind: 'gesture', phase: 'start', scale: 1 })).toEqual({ kind: 'gesture', phase: 'start', scale: 1 });
		expect(frameMessage({ kind: 'gesture', phase: 'change', scale: 0.62 })).toEqual({
			kind: 'gesture',
			phase: 'change',
			scale: 0.62
		});
		expect(frameMessage({ kind: 'gesture', phase: 'end', scale: 0.5 })).toEqual({ kind: 'gesture', phase: 'end', scale: 0.5 });
	});

	test('the end of a pinch ends it even with no scale', () => {
		// Mutation: scale required on end -> the flight stays held to fingers that already let go.
		expect(frameMessage({ kind: 'gesture', phase: 'end' })).toEqual({ kind: 'gesture', phase: 'end', scale: 1 });
	});

	test('a pinch with no scale to follow, or of no known moment, is nothing', () => {
		for (const data of [
			{ kind: 'gesture', phase: 'change' },
			{ kind: 'gesture', phase: 'start', scale: NaN },
			{ kind: 'gesture', phase: 'middle', scale: 1 },
			{ kind: 'gesture', scale: 1 }
		]) {
			expect(frameMessage(data), JSON.stringify(data)).toBeNull();
		}
	});

	test('the wheel of a pinch, where the engine sends one', () => {
		expect(frameMessage({ kind: 'pinch-wheel', deltaY: -12.5 })).toEqual({ kind: 'pinch-wheel', deltaY: -12.5 });
		expect(frameMessage({ kind: 'pinch-wheel', deltaY: '3' })).toBeNull();
		expect(frameMessage({ kind: 'pinch-wheel' })).toBeNull();
	});
});

describe('what the column hears', () => {
	const DUCKOS_ORIGIN = 'http://localhost:3200';

	const handlers = (answer = true) => ({
		link: vi.fn(),
		shown: vi.fn(),
		session: vi.fn(() => answer),
		sessions: vi.fn(() => [{ id: 'conv', name: 'gama' }]),
		answer: vi.fn(() => (answer ? { placed: true as const } : { placed: false as const, why: 'closed' as const })),
		takes: vi.fn(() => true),
		take: vi.fn(async (_id: string, _command: string): Promise<CardTake> => ({ result: 'placed' })),
		click: vi.fn((): FrameClick => ({ focused: true, front: true, active: true, over: true })),
		turns: vi.fn(),
		view: vi.fn(),
		gesture: vi.fn(),
		pinchWheel: vi.fn()
	});

	/** `click`: what the window reads of his click in the page, all of it true unless said; `takes` false: no shell to take a command. */
	function heard(
		data: unknown,
		over: { origin?: string; other?: boolean; click?: Partial<FrameClick>; takes?: boolean; take?: CardTake } = {},
		answer = true
	) {
		const frame = { postMessage: vi.fn() } as unknown as Window;
		const source = over.other ? ({ postMessage: vi.fn() } as unknown as Window) : frame;
		const on = handlers(answer);
		on.click.mockReturnValue({ focused: true, front: true, active: true, over: true, ...over.click });
		on.takes.mockReturnValue(over.takes ?? true);
		if (over.take) on.take.mockResolvedValue(over.take);
		hearFrame({ origin: over.origin ?? DUCKOS_ORIGIN, source, data }, frame, on);
		// `post` is the sender's; `told` is the column's own frame, which is whom the window answers.
		return {
			on,
			post: source.postMessage as ReturnType<typeof vi.fn>,
			told: frame.postMessage as ReturnType<typeof vi.fn>
		};
	}

	/** What is on its way lands: a take is answered once the page's take resolves. */
	const landed = () => new Promise((done) => setTimeout(done, 0));

	test('the turns and the view of the reading reach the spine', () => {
		const turns = [{ id: 'a', ask: 'oi', top: 0 }];
		expect(heard({ kind: 'turns', turns, height: 900 }).on.turns).toHaveBeenCalledExactlyOnceWith(turns, 900);
		expect(heard({ kind: 'view', top: 10, height: 700, covered: 60 }).on.view).toHaveBeenCalledExactlyOnceWith({
			top: 10,
			height: 700,
			covered: 60
		});
	});

	test('a pinch inside the page reaches the flight', () => {
		expect(heard({ kind: 'gesture', phase: 'change', scale: 0.7 }).on.gesture).toHaveBeenCalledExactlyOnceWith(
			'change',
			0.7
		);
		expect(heard({ kind: 'pinch-wheel', deltaY: 8 }).on.pinchWheel).toHaveBeenCalledExactlyOnceWith(8);
	});

	test('turns from another origin or another frame leave the spine a plain axis', () => {
		const turns = { kind: 'turns', turns: [{ id: 'a', ask: 'oi', top: 0 }], height: 900 };
		expect(heard(turns, { origin: 'https://exemplo.com' }).on.turns).not.toHaveBeenCalled();
		expect(heard(turns, { other: true }).on.turns).not.toHaveBeenCalled();
		const pinch = { kind: 'gesture', phase: 'start', scale: 1 };
		expect(heard(pinch, { origin: 'http://localhost:5185' }).on.gesture).not.toHaveBeenCalled();
		expect(heard(pinch, { other: true }).on.gesture).not.toHaveBeenCalled();
	});

	test('a link and a document reach their handlers', () => {
		const url = heard({ kind: 'open', url: 'https://x' }).on.link;
		expect(url).toHaveBeenCalledExactlyOnceWith({ kind: 'url', url: 'https://x' });
		const path = heard({ kind: 'path', path: '/w/a.py', line: 3 }).on.link;
		expect(path).toHaveBeenCalledExactlyOnceWith({ kind: 'path', path: '/w/a.py', line: 3 });
		expect(heard({ kind: 'document', path: '/a', title: 'A' }).on.shown).toHaveBeenCalledExactlyOnceWith('/a', 'A');
	});

	test('a card\'s Finder and open buttons ask the shell for what the terminal\'s buttons ask', () => {
		const reveal = heard({ kind: 'reveal', path: '/w/entrega/relatorio.pdf' });
		expect(reveal.on.link).toHaveBeenCalledExactlyOnceWith({ kind: 'reveal', path: '/w/entrega/relatorio.pdf' });
		expect(reveal.post).not.toHaveBeenCalled();
		const open = heard({ kind: 'open-target', target: '~/w/pagina.html' });
		expect(open.on.link).toHaveBeenCalledExactlyOnceWith({ kind: 'open', target: '~/w/pagina.html' });
		expect(open.post).not.toHaveBeenCalled();
		// Only the column's own frame, from the duck-os.
		const data = { kind: 'open-target', target: '/w/a.pdf' };
		expect(heard(data, { origin: 'https://exemplo.com' }).on.link).not.toHaveBeenCalled();
		expect(heard(data, { other: true }).on.link).not.toHaveBeenCalled();
		expect(heard({ kind: 'reveal', path: '/w/a.pdf' }, { other: true }).on.link).not.toHaveBeenCalled();
	});

	test('the page asks what a command\'s open would do, and hears the target and the word of its button', () => {
		const said = (command: string) => {
			const { on, post } = heard({ kind: 'opens-as', command });
			// Asking opens nothing.
			expect(on.link, command).not.toHaveBeenCalled();
			expect(post, command).toHaveBeenCalledTimes(1);
			return post.mock.calls[0];
		};
		expect(said('open https://exemplo.com/a')).toEqual([
			{ kind: 'opens-as-result', command: 'open https://exemplo.com/a', target: 'https://exemplo.com/a', as: 'web' },
			DUCKOS_ORIGIN
		]);
		expect(said('open "~/w/proposta final.docx"')[0]).toMatchObject({ target: '~/w/proposta final.docx', as: 'document' });
		expect(said('open /w/pagina.html')[0]).toMatchObject({ target: '/w/pagina.html', as: 'document' });
		expect(said('open /w/instalar.command')[0]).toMatchObject({ target: '/w/instalar.command', as: 'finder' });
		// No button: not an open of one target, or a target the card's folder would have to resolve.
		for (const command of ['make install', 'open -a Calculator /w/a.pdf', 'open /w/a.pdf /w/b.pdf', 'open /w/a.pdf && rm -rf /w', 'open docs/a.pdf', 'open a.pdf', 'open vscode://file/w/a.md']) {
			expect(said(command)[0], command).toEqual({ kind: 'opens-as-result', command, target: null, as: null });
		}
		// The answer goes only to the frame that asked, from the duck-os.
		expect(heard({ kind: 'opens-as', command: 'open /w/a.pdf' }, { origin: 'https://exemplo.com' }).post).not.toHaveBeenCalled();
		expect(heard({ kind: 'opens-as', command: 'open /w/a.pdf' }, { other: true }).told).not.toHaveBeenCalled();
	});

	test('the page asks whether a command goes to the terminal, and hears the text that would go, before any click', () => {
		const said = (command: string, over: { takes?: boolean; click?: Partial<FrameClick> } = {}) => {
			const { on, post } = heard({ kind: 'takes', command }, over);
			// Asking places nothing.
			expect(on.take, command).not.toHaveBeenCalled();
			expect(post, command).toHaveBeenCalledTimes(1);
			return post.mock.calls[0];
		};
		// The text is `takeText`'s: the `!` in front goes.
		expect(said('! make -C ~/obra test')).toEqual([
			{ kind: 'takes-result', command: '! make -C ~/obra test', text: 'make -C ~/obra test' },
			DUCKOS_ORIGIN
		]);
		// It changes nothing, so it needs no click of his.
		const none = { focused: false, front: false, active: false, over: false };
		expect(said('git status', { click: none })[0]).toEqual({ kind: 'takes-result', command: 'git status', text: 'git status' });
		// Mutation: the command's own text -> a card draws the button for what the terminal's word never takes.
		for (const command of ['/clear', 'open /w/a.pdf', 'Rua das Flores, 12', 'make test\nmake lint', 'echo !!']) {
			expect(said(command)[0], command).toEqual({ kind: 'takes-result', command, text: null });
		}
		// Mutation: `takes` deaf to the shell -> the button over an argosd that hosts none.
		expect(said('make test', { takes: false })[0]).toEqual({ kind: 'takes-result', command: 'make test', text: null });
		// Only the column's own frame, from the duck-os, hears it.
		expect(heard({ kind: 'takes', command: 'make test' }, { origin: 'https://exemplo.com' }).post).not.toHaveBeenCalled();
		expect(heard({ kind: 'takes', command: 'make test' }, { other: true }).told).not.toHaveBeenCalled();
	});

	test('a take with the focus in the frame goes to the page\'s take, and the page hears its result', async () => {
		for (const result of ['placed', 'closed', 'busy', 'refused'] as const) {
			const { on, post } = heard({ kind: 'take', id: 'conv', command: '! make test' }, { take: { result } });
			expect(on.take).toHaveBeenCalledExactlyOnceWith('conv', '! make test');
			await landed();
			expect(post, result).toHaveBeenCalledExactlyOnceWith(
				{ kind: 'take-result', id: 'conv', command: '! make test', result },
				DUCKOS_ORIGIN
			);
		}
	});

	test('the page is told before the window changes anything: choosing the row unmounts it', async () => {
		// Plan's test. Mutation: the switch first -> the answer goes to a page that is gone.
		const order: string[] = [];
		const after = vi.fn(() => order.push('switch'));
		const { post } = heard({ kind: 'take', id: 'conv', command: 'make test' }, { take: { result: 'placed', after } });
		post.mockImplementation(() => order.push('told'));
		await landed();
		expect(order).toEqual(['told', 'switch']);
	});

	test('a take from another origin or another frame is not heard, nor answered', async () => {
		// Plan's test. Mutation: no check -> any page in a frame puts a line at his prompt.
		for (const over of [{ origin: 'https://exemplo.com' }, { origin: 'http://localhost:5185' }, { other: true }]) {
			const { on, told } = heard({ kind: 'take', id: 'conv', command: 'make test' }, over);
			await landed();
			expect(on.take, JSON.stringify(over)).not.toHaveBeenCalled();
			expect(told, JSON.stringify(over)).not.toHaveBeenCalled();
		}
	});

	test('a take with no click of his in the page is refused at once, and the column is not asked', async () => {
		// Final review I-1: a page can focus its own input by script, so the focus alone is no
		// credential. Each reading fails alone. Mutation: any one of them left out -> a page that
		// posts by itself takes the keys, and his next Enter, meant for Claude Code, runs the line.
		const refused = { kind: 'take-result', id: 'conv', command: 'make test', result: 'refused' };
		const cases: [string, Partial<FrameClick>][] = [
			['the frame focused but no gesture of his', { active: false }],
			['a gesture but the pointer not over the frame', { over: false }],
			['the pointer and a gesture but the window not in front', { front: false }],
			['the pointer and a gesture but the frame not focused', { focused: false }]
		];
		for (const [why, click] of cases) {
			const { on, told } = heard({ kind: 'take', id: 'conv', command: 'make test' }, { click });
			// At once: before anything is awaited.
			expect(told, why).toHaveBeenCalledExactlyOnceWith(refused, DUCKOS_ORIGIN);
			await landed();
			expect(on.click, why).toHaveBeenCalledOnce();
			expect(on.take, why).not.toHaveBeenCalled();
			expect(told, why).toHaveBeenCalledOnce();
		}
	});

	test('a session held here is chosen, and the page is told', () => {
		const { on, post } = heard({ kind: 'session', id: 'conv' });
		expect(on.session).toHaveBeenCalledExactlyOnceWith('conv');
		expect(post).toHaveBeenCalledExactlyOnceWith({ kind: 'session-result', id: 'conv', shown: true }, DUCKOS_ORIGIN);
	});

	test('one held by no session is answered too: the page shows it itself', () => {
		const { post } = heard({ kind: 'session', id: 'conv' }, {}, false);
		expect(post).toHaveBeenCalledExactlyOnceWith({ kind: 'session-result', id: 'conv', shown: false }, DUCKOS_ORIGIN);
	});

	test('the sessions of the rail are answered to the page that asked', () => {
		const { post } = heard({ kind: 'sessions' });
		expect(post).toHaveBeenCalledExactlyOnceWith(
			{ kind: 'sessions-result', sessions: [{ id: 'conv', name: 'gama' }] },
			DUCKOS_ORIGIN
		);
	});

	test('nobody else gets the sessions of the rail', () => {
		const other = heard({ kind: 'sessions' }, { origin: 'https://exemplo.com' });
		expect(other.on.sessions).not.toHaveBeenCalled();
		expect(other.post).not.toHaveBeenCalled();
		const nested = heard({ kind: 'sessions' }, { other: true });
		expect(nested.on.sessions).not.toHaveBeenCalled();
	});

	test('an answer goes to the session, and the page is told it is in the input', () => {
		const { on, post } = heard({ kind: 'answer', id: 'conv', text: 'Minha resposta: sim' });
		expect(on.answer).toHaveBeenCalledExactlyOnceWith('conv', 'Minha resposta: sim');
		expect(post).toHaveBeenCalledExactlyOnceWith({ kind: 'answer-result', id: 'conv', placed: true }, DUCKOS_ORIGIN);
	});

	test('an answer that found no place is told why, to the page that sent it', () => {
		// Mutation: no reply on a refusal -> the page waits its 3 s and says the window never answered.
		const { post } = heard({ kind: 'answer', id: 'conv', text: 'oi' }, {}, false);
		expect(post).toHaveBeenCalledExactlyOnceWith(
			{ kind: 'answer-result', id: 'conv', placed: false, why: 'closed' },
			DUCKOS_ORIGIN
		);
	});

	test('nobody else puts an answer in a session', () => {
		const data = { kind: 'answer', id: 'conv', text: 'oi' };
		const other = heard(data, { origin: 'https://exemplo.com' });
		expect(other.on.answer).not.toHaveBeenCalled();
		expect(other.post).not.toHaveBeenCalled();
		const nested = heard(data, { other: true });
		expect(nested.on.answer).not.toHaveBeenCalled();
		expect(nested.post).not.toHaveBeenCalled();
		const dev = heard(data, { origin: 'http://localhost:5185' });
		expect(dev.on.answer).not.toHaveBeenCalled();
	});

	test('an answer too long is dropped, unanswered', () => {
		const { on, post } = heard({ kind: 'answer', id: 'conv', text: 'a'.repeat(ANSWER_MAX + 1) });
		expect(on.answer).not.toHaveBeenCalled();
		expect(post).not.toHaveBeenCalled();
	});

	test('only the duck-os, only that frame', () => {
		const other = heard({ kind: 'session', id: 'conv' }, { origin: 'https://exemplo.com' });
		expect(other.on.session).not.toHaveBeenCalled();
		expect(other.post).not.toHaveBeenCalled();
		const nested = heard({ kind: 'session', id: 'conv' }, { other: true });
		expect(nested.on.session).not.toHaveBeenCalled();
		expect(nested.post).not.toHaveBeenCalled();
	});

	test('any other shape is dropped', () => {
		const { on, post } = heard({ kind: 'session', id: 7 });
		expect(on.session).not.toHaveBeenCalled();
		expect(post).not.toHaveBeenCalled();
	});

	test('with no frame nothing is heard', () => {
		const on = handlers();
		hearFrame({ origin: DUCKOS_ORIGIN, source: null, data: { kind: 'open', url: 'x' } }, null, on);
		expect(on.link).not.toHaveBeenCalled();
	});
});

describe('what the window tells the reading page', () => {
	test('the turn to go to, and where to stand, only to the duck-os', () => {
		const frame = { postMessage: vi.fn() } as unknown as Window;
		tellPage(frame, { kind: 'go', id: 'turn-3' });
		tellPage(frame, { kind: 'scroll', top: 812 });
		expect(frame.postMessage).toHaveBeenNthCalledWith(1, { kind: 'go', id: 'turn-3' }, 'http://localhost:3200');
		expect(frame.postMessage).toHaveBeenNthCalledWith(2, { kind: 'scroll', top: 812 }, 'http://localhost:3200');
	});

	test('with no frame it says nothing', () => {
		expect(() => tellPage(null, { kind: 'go', id: 'x' })).not.toThrow();
		expect(() => tellPage(undefined, { kind: 'scroll', top: 0 })).not.toThrow();
	});
});

describe('the conversations the page may list', () => {
	test('each one by its Claude Code id and its name, a closed one too', () => {
		const rows = [session({ name: 'a' }), session({ name: 'b', open: false, claude_session_id: 'conv' })];
		expect(railConversations(rows)).toEqual([
			{ id: ID, name: 'a' },
			{ id: 'conv', name: 'b' }
		]);
	});

	test('a session with no conversation yet is left out', () => {
		expect(railConversations([session({ claude_session_id: null })])).toEqual([]);
	});

	test('nothing of a session with an unknown reading goes to the duck-os', () => {
		expect(railConversations([session({ reading: 'unknown' })])).toEqual([]);
	});
});

describe('where an answer goes', () => {
	const OTHER = '0b7e5d21-6c4a-4e3f-8d19-7a2c5e9f1b30';
	const rows = [
		session({ key: 'k1', number: 1, name: 'central', central: true, claude_session_id: OTHER }),
		session({ key: 'k2', name: 'forja-x' }),
		session({ key: 'k3', number: 3, name: 'bancada', open: false, claude_session_id: 'fechada' }),
		session({ key: 'k4', number: 4, name: 'longe', profile: 'outro', claude_session_id: 'de-fora' })
	];

	test('the open session of the profile that holds the conversation, with the text as it came', () => {
		const text = 'Sobre a decisão: o nome\nVocê recomendou: curto\nMinha resposta: longo';
		expect(placeAnswer(rows, 'workspace', ID, text)).toEqual({ key: 'k2', text });
		expect(placeAnswer(rows, 'workspace', OTHER, 'Minha resposta: sim')).toEqual({ key: 'k1', text: 'Minha resposta: sim' });
	});

	test('an answer after one still in the input goes after a blank line', () => {
		// Mutation: no gap -> two decisions answered before he sends read "…Minha resposta: simSobre a decisão: …".
		const text = 'Sobre a decisão: a cor\nMinha resposta: azul';
		expect(answerPaste(text, false)).toBe(text);
		expect(answerPaste(text, true)).toBe(`\n\n${text}`);
	});

	test('his Enter, his send now and his Ctrl+C empty the input of its answers', () => {
		for (const data of ['\r', '\x1b[27;5;13~', '\x03']) expect(emptiesInput(data), JSON.stringify(data)).toBe(true);
	});

	test('a paste, a new line and what he types leave the answers in the input', () => {
		// Mutation: any Enter inside -> the answer's own paste, whose new lines xterm sends as Enters, empties it.
		const pasted = '\x1b[200~Sobre a decisão: a cor\rMinha resposta: azul\x1b[201~';
		for (const data of [pasted, '\x1b\r', 'e mais isto', '\x7f', '\x1b[I', '\x1b[?1;2c', ''])
			expect(emptiesInput(data), JSON.stringify(data)).toBe(false);
	});

	test('a closed session, one of another profile or none at all is closed', () => {
		// Mutation: any row with the id -> the text goes to a closed terminal, or to the other profile's.
		expect(placeAnswer(rows, 'workspace', 'fechada', 'oi')).toEqual({ why: 'closed' });
		expect(placeAnswer(rows, 'workspace', 'de-fora', 'oi')).toEqual({ why: 'closed' });
		expect(placeAnswer(rows, 'workspace', 'nenhuma', 'oi')).toEqual({ why: 'closed' });
		expect(placeAnswer([session({ claude_session_id: null })], 'workspace', '', 'oi')).toEqual({ why: 'closed' });
		expect(placeAnswer(rows, 'outro', 'de-fora', 'oi')).toEqual({ key: 'k4', text: 'oi' });
	});

	test('a text that would start a slash or shell command is refused', () => {
		// Mutation: no refusal -> a page puts `/exit` or `!rm` at the start of his input.
		for (const text of ['/exit', '!rm -rf ~/x', '   /clear', '\n\t!ls', ' \u00a0/model']) {
			expect(placeAnswer(rows, 'workspace', ID, text), JSON.stringify(text)).toEqual({ why: 'refused' });
		}
	});

	test('the refusal looks at the text once its control characters are gone', () => {
		// Mutation: refused before stripping -> an escape in front lets `/exit` through.
		expect(placeAnswer(rows, 'workspace', ID, '\x1b/exit')).toEqual({ why: 'refused' });
		expect(placeAnswer(rows, 'workspace', ID, '\x00\x07!ls')).toEqual({ why: 'refused' });
	});

	test('a text with nothing to place is refused', () => {
		for (const text of ['', '   ', '\n\n', '\x1b\x1b']) {
			expect(placeAnswer(rows, 'workspace', ID, text), JSON.stringify(text)).toEqual({ why: 'refused' });
		}
	});

	test('a slash or a bang further in is his text', () => {
		const text = 'Minha resposta: sim/não, e !importante';
		expect(placeAnswer(rows, 'workspace', ID, text)).toEqual({ key: 'k2', text });
	});

	test('control characters are stripped, the new line kept', () => {
		// Mutation: kept -> `\x1b[201~` ends the bracketed paste and a `\r` after it is his Enter.
		const text = 'Minha resposta: a\x1b[201~\r\nb\tc\x00d\x7fe\x9bf\ng';
		expect(placeAnswer(rows, 'workspace', ID, text)).toEqual({ key: 'k2', text: 'Minha resposta: a[201~\nbcdef\ng' });
	});
});

describe('where his pointer and his own input were, for a card\'s take', () => {
	// The page's frame, as the window's watch keeps it: any object stands for the element.
	const frame = {} as HTMLIFrameElement;
	/** A watch on a clock the test moves, in ms. */
	function watched() {
		let clock = 100_000;
		const watch = pointerWatch(() => clock);
		return { watch, at: (ms: number) => (clock = ms) };
	}
	const own: Pick<Event, 'isTrusted'> = { isTrusted: true };
	/** Where the frame lies, in the window's coordinates. */
	const RECT = { left: 600, top: 120, right: 1200, bottom: 900 };
	/** A move of his on the window, at that point: off the frame unless said. */
	const at = (x = 500, y = 400) => ({ isTrusted: true, clientX: x, clientY: y });
	/** The kinds of his own input the window hears: the presses and their releases. */
	const KINDS = ['keydown', 'keyup', 'pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'touchend'];

	test('the pointer is over a frame from its entry until it leaves, and a frame mounted anew never had it', () => {
		const { watch } = watched();
		expect(watch.over(frame)).toBe(false);
		watch.enter(frame, RECT);
		expect(watch.over(frame)).toBe(true);
		expect(watch.over({} as HTMLIFrameElement)).toBe(false);
		expect(watch.over(null)).toBe(false);
		watch.leave(frame);
		expect(watch.over(frame)).toBe(false);
	});

	test('the browsers\' 5 s of transient activation, and a margin', () => {
		expect(OWN_INPUT_SPAN).toBe(6000);
		expect(KINDS).toHaveLength(8);
	});

	test('the watch\'s clock is the one it was given', () => {
		const { watch, at } = watched();
		expect(watch.now()).toBe(100_000);
		at(100_250);
		expect(watch.now()).toBe(100_250);
	});

	test('his own input 1 s before the take was heard: the gesture may be that one, not his click in the page', () => {
		// Addendum 2, item 8: the window's activation is the whole window's, for 5 s after any key or
		// click of his in it. Mutation: no record of his input -> a page that focuses itself within
		// 5 s of that input moves his keys to a shell.
		const { watch, at } = watched();
		watch.input(own);
		at(101_000);
		expect(watch.quietBefore(watch.now())).toBe(false);
	});

	test('his last own input 6 s or more before the take was heard, or none ever: only his click in the page can be the gesture', () => {
		const { watch, at } = watched();
		expect(watch.quietBefore(watch.now())).toBe(true);
		watch.input(own);
		expect(watch.quietBefore(105_999)).toBe(false);
		expect(watch.quietBefore(106_000)).toBe(true);
		// The last one counts.
		at(102_000);
		watch.input(own);
		expect(watch.quietBefore(106_000)).toBe(false);
	});

	test('his own input after the take was heard, on its way: the landing is read against it', () => {
		// The re-review, point 2. Mutation: a snapshot taken when the take was heard -> a key or a
		// click of his on its way, which gives the window the activation, lets the keys move.
		const { watch, at } = watched();
		at(110_000);
		const heard = watch.now();
		expect(watch.quietBefore(heard)).toBe(true);
		at(111_000);
		watch.input(own);
		expect(watch.quietBefore(heard)).toBe(false);
		// Long after it, too: a line can wait 5 s for a new shell's prompt and 3 s in the queue.
		// Mutation: the distance either way -> an input of his 7 s into the flight reads as quiet.
		const late = watched();
		late.at(110_000);
		const asked = late.watch.now();
		late.at(117_000);
		late.watch.input(own);
		expect(late.watch.quietBefore(asked)).toBe(false);
	});

	test('his pointer crossed onto the frame after his own input: the gesture behind the take can be his click in the page', () => {
		// His choice of 13/11 (option A): a click on the Pendências or the rail, then the card, moves
		// his keys. Mutation: the entry not counted -> his click on the card within 6 s of the tab
		// leaves the line at the prompt, unseen.
		const { watch, at: clock } = watched();
		watch.input(own);
		clock(100_300);
		watch.move(at());
		clock(100_400);
		watch.enter(frame, RECT);
		clock(101_000);
		expect(watch.quietBefore(watch.now())).toBe(true);
	});

	test('a frame mounted or slid under a pointer that never moved after his input: no crossing, the gesture may be that input', () => {
		// #62's review, F1: the browser fires a trusted entry for a frame that comes under a still
		// pointer (measured in WebKit and Chromium). Mutations: any entry counted -> a frame mounted
		// anew under his resting pointer lets a page move his keys; the move's time not read -> the
		// move that brought him over the old frame counts for the new one; the point not read -> a
		// frame slid up under the point of his last move counts.
		const none = watched();
		none.watch.input(own);
		none.at(100_400);
		none.watch.enter(frame, RECT);
		none.at(101_000);
		expect(none.watch.quietBefore(none.watch.now())).toBe(false);
		// His last move came before his input: he was resting on the page while he typed.
		const before = watched();
		before.watch.move(at());
		before.at(100_200);
		before.watch.input(own);
		before.at(100_400);
		before.watch.enter(frame, RECT);
		before.at(101_000);
		expect(before.watch.quietBefore(before.watch.now())).toBe(false);
		// His last move came after his input, at a point the frame now covers: it slid there.
		const slid = watched();
		slid.watch.input(own);
		slid.at(100_200);
		slid.watch.move(at(700, 130));
		slid.at(100_400);
		slid.watch.enter(frame, RECT);
		slid.at(101_000);
		expect(slid.watch.quietBefore(slid.watch.now())).toBe(false);
		// The edge is the frame's.
		const edge = watched();
		edge.watch.input(own);
		edge.at(100_200);
		edge.watch.move(at(600, 120));
		edge.watch.enter(frame, RECT);
		edge.at(101_000);
		expect(edge.watch.quietBefore(edge.watch.now())).toBe(false);
	});

	test('a move the window did not get from him is none of his', () => {
		const { watch, at: clock } = watched();
		watch.input(own);
		clock(100_200);
		watch.move({ ...at(), isTrusted: false });
		watch.enter(frame, RECT);
		clock(101_000);
		expect(watch.quietBefore(watch.now())).toBe(false);
	});

	test('his pointer already over the frame when he typed or clicked in the window: the gesture may be that input', () => {
		// He types to Claude Code with the mouse resting on the column. Mutation: the entry read
		// whenever it came -> a page that posts the take then moves his keys into a shell.
		const { watch, at: clock } = watched();
		watch.move(at());
		watch.enter(frame, RECT);
		clock(100_500);
		watch.input(own);
		clock(101_000);
		expect(watch.quietBefore(watch.now())).toBe(false);
		// In the same millisecond, the crossing is no later than the input.
		const same = watched();
		same.watch.input(own);
		same.watch.move(at());
		same.watch.enter(frame, RECT);
		same.at(101_000);
		expect(same.watch.quietBefore(same.watch.now())).toBe(false);
	});

	test('the crossing counts while the pointer stays: gone from the frame, it counts no more, and back, it counts again', () => {
		// Mutation: the entry kept after it left -> an old entry stands for one after his input.
		const { watch, at: clock } = watched();
		watch.input(own);
		clock(100_200);
		watch.move(at());
		clock(100_300);
		watch.enter(frame, RECT);
		clock(100_600);
		watch.leave(frame);
		expect(watch.quietBefore(101_000)).toBe(false);
		clock(100_700);
		watch.move(at());
		clock(100_800);
		watch.enter(frame, RECT);
		expect(watch.quietBefore(101_000)).toBe(true);
	});

	test('a crossing after his input still fails with an input of his on the take\'s way', () => {
		const { watch, at: clock } = watched();
		watch.input(own);
		clock(100_300);
		watch.move(at());
		clock(100_400);
		watch.enter(frame, RECT);
		clock(101_000);
		const heard = watch.now();
		clock(101_200);
		watch.input(own);
		expect(watch.quietBefore(heard)).toBe(false);
	});

	test('a crossing after the take was heard is not the click that sent it', () => {
		// Mutation: a crossing at any time -> a page posts, and his pointer coming in later lets it land.
		const { watch, at: clock } = watched();
		watch.input(own);
		clock(101_000);
		const heard = watch.now();
		clock(101_200);
		watch.move(at());
		clock(101_300);
		watch.enter(frame, RECT);
		expect(watch.quietBefore(heard)).toBe(false);
		// At the very moment it was heard, it counts.
		const now = watched();
		now.watch.input(own);
		now.at(100_500);
		now.watch.move(at());
		now.at(101_000);
		now.watch.enter(frame, RECT);
		expect(now.watch.quietBefore(101_000)).toBe(true);
	});

	test('an input the window did not get from him is none of his', () => {
		// Mutation: any event -> the window's own synthetic key keeps his click from moving the keys.
		const { watch, at } = watched();
		watch.input({ isTrusted: false });
		at(101_000);
		expect(watch.quietBefore(watch.now())).toBe(true);
	});
});

describe('the row a card\'s command goes to', () => {
	const OTHER = '3e8b1f60-2c7d-4a95-b1e4-6d0f8a2c9e57';
	const rows = [
		session({ key: 'k1', number: 1, name: 'central', central: true, claude_session_id: OTHER }),
		session({ key: 'k2', name: 'forja-x' }),
		session({ key: 'k3', number: 3, name: 'bancada', open: false, activity: null, claude_session_id: 'fechada' }),
		session({ key: 'k4', number: 4, name: 'longe', profile: 'outro', claude_session_id: 'de-fora' })
	];

	test('the row of the profile on show that holds the conversation, open or closed', () => {
		expect(takeRow(rows, 'workspace', ID)?.key).toBe('k2');
		expect(takeRow(rows, 'workspace', OTHER)?.key).toBe('k1');
		// Plan's test. Mutation: only an open row, as an answer -> a card of a closed session hears closed,
		// though its row's shell lives on.
		expect(takeRow(rows, 'workspace', 'fechada')?.key).toBe('k3');
		expect(takeRow(rows, 'outro', 'de-fora')?.key).toBe('k4');
	});

	test('a conversation no row of the profile on show holds has none', () => {
		// Mutation: any profile -> a card's command at the prompt of a row he cannot see on the rail.
		expect(takeRow(rows, 'workspace', 'de-fora')).toBeNull();
		expect(takeRow(rows, 'workspace', 'nenhuma')).toBeNull();
		// Mutation: no check of the id -> an empty one finds a row with no conversation yet.
		expect(takeRow([session({ claude_session_id: null })], 'workspace', '')).toBeNull();
		expect(takeRow([], 'workspace', ID)).toBeNull();
	});
});

describe('what a card hears of the column\'s take', () => {
	test('a line placed, a shell not at its prompt or not there yet, and every other refusal', () => {
		// Mutation: one phrase read as another -> a card says "ocupado" for a window to reopen, or
		// "recusado" for a shell that is only still opening.
		expect(takeResult(null)).toBe('placed');
		expect(takeResult('O terminal está ocupado.')).toBe('busy');
		expect(takeResult('O terminal ainda está abrindo.')).toBe('busy');
		for (const phrase of [
			'Reabra a janela do Argos para usar o terminal.',
			'Só a janela do Argos fala com o terminal da coluna.',
			'O terminal chega quando o processo de fundo for reiniciado.',
			'Essa sessão não existe mais.',
			'Não há comando para levar.',
			'O comando passa de 2000 caracteres.',
			'Comando de várias linhas não vai ao terminal; use o copiar.',
			'O comando tem um caractere que não se vê; use o copiar.',
			'A pasta não existe mais: /w/obra',
			'O processo de fundo não respondeu.',
			'O processo de fundo fechou a conexão.',
			'A janela ainda não se ligou ao processo de fundo.',
			''
		]) {
			expect(takeResult(phrase), phrase).toBe('refused');
		}
	});
});

describe('whether the column takes its width', () => {
	test('before the first answer it stays, so a window that opens never jumps', () => {
		expect(columnShown(false, null)).toBe(true);
	});

	test('a duck-os never seen gives the width to the terminal, and takes it back when it answers', () => {
		// Mutation: always shown -> a Mac with no duck-os spends 360 px on "fora do ar" for good.
		expect(columnShown(false, false)).toBe(false);
		expect(columnShown(true, true)).toBe(true);
	});

	test('once it answered, a fall keeps the column and says so in place', () => {
		// Mutation: hidden on any fall -> a restart of the duck-os makes the terminal jump twice.
		expect(columnShown(true, false)).toBe(true);
		// The Pendências do Argos shown: the column is there with no duck-os ever (spec §4.3).
		expect(columnShown(false, false, true)).toBe(true);
		expect(columnShown(false, false, false)).toBe(false);
	});
});

describe('the chosen row that leaves the rail, with its Terminal on screen', () => {
	const OTHER = '7c1e5b93-4a2f-4d8e-b6a0-3f9d2c7e1b54';
	/** A store on a background process that answers every request with no refusal. */
	function onScreen() {
		let listener: ((e: DaemonEvent) => void) | null = null;
		const transport: Transport = {
			request: async () => ({ error: null, key: null }),
			async send() {},
			subscribe(on) {
				listener = on;
			},
			written() {},
			duckosUp: async () => true,
			openLink: async () => ({ read: null, error: null }),
			sessionLines: async () => ({})
		};
		const store = createSessionsStore(transport);
		store.start();
		const emit = (e: DaemonEvent) => listener?.(e);
		const leaving = session({ key: 'k-a', number: 2, open: false, activity: null, closed_at: 9, terminal: { open: true, busy: false } });
		const staying = session({ key: 'k-b', number: 3, claude_session_id: OTHER, terminal: { open: false, busy: false } });
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [leaving, staying], outside: [] });
		// The next one's last lens was its own Terminal: what it would come back to.
		store.select('k-b');
		store.setView('terminal');
		store.select('k-a');
		store.setView('terminal');
		return { store, emit, staying };
	}
	/** What the column shows for the store's state, the duck-os up. */
	function shows(s: SessionsState) {
		const chosen = s.sessions.find((v) => v.key === s.selectedKey) ?? null;
		return columnContent(s.view, chosen, true, null, s.profile);
	}
	const pending = frame(`http://localhost:3200/embed/pending?session=${OTHER}&host=argos&profile=workspace`);

	test('taken off by the window, the column shows the Pendências of the session now chosen, whatever it showed last', async () => {
		// Plan review item 4. Mutation: the next one comes back to its own Terminal (`comeBack`) ->
		// a shell he never chose is on screen, and nobody has the keys.
		const { store } = onScreen();
		expect(shows(get(store))).toEqual({ kind: 'shell' });
		expect((await store.dismiss('k-a')).error).toBeNull();
		expect(get(store).selectedKey).toBe('k-b');
		expect(shows(get(store))).toEqual(pending);
	});

	test('taken off by argosd (argosd end, argos_end, the 7 days), the same', () => {
		// Mutation: only the window's dismiss goes to the Pendências -> argos_end leaves the next
		// session's Terminal on screen.
		const { store, emit, staying } = onScreen();
		emit({ kind: 'sessions', sessions: [staying], outside: [] });
		expect(get(store).selectedKey).toBe('k-b');
		expect(shows(get(store))).toEqual(pending);
	});
});

describe('the Volta lens in the store', () => {
	/** A store whose background process answers every request, and the requests it got. */
	function store(answer: string | null = null) {
		let listener: ((e: DaemonEvent) => void) | null = null;
		const asked: object[] = [];
		const transport: Transport = {
			request: async (body) => {
				asked.push(body);
				return { error: answer, key: null };
			},
			async send() {},
			subscribe(on) {
				listener = on;
			},
			written() {},
			duckosUp: async () => true,
			openLink: async () => ({ read: null, error: null }),
			sessionLines: async () => ({})
		};
		const s = createSessionsStore(transport);
		s.start();
		const emit = (e: DaemonEvent) => listener?.(e);
		emit({ kind: 'connected' });
		emit({ kind: 'sessions', sessions: [session({ key: 'k-a', number: 2 }), session({ key: 'k-b', number: 3 })], outside: [] });
		return { s, emit, asked };
	}

	test('it is never kept as a session\'s lens: the session comes back to its own', () => {
		// Mutation: the Volta kept like the Terminal -> choosing a row would bring the book back over it.
		const { s } = store();
		s.select('k-a');
		s.setView('volta');
		expect(get(s).view).toBe('volta');
		s.select('k-b');
		s.select('k-a');
		expect(get(s).view).toBe('reading');
	});

	test('the window asks argosd for the profile\'s book, and keeps what comes back', async () => {
		const { s, emit, asked } = store();
		await s.listVolta('oficina');
		expect(asked).toContainEqual({ op: 'asks', profile: 'oficina' });
		const volta = { title_count: 1, items: [{ id: 'i1', key: 'k-a', hour: '09:10', question: 'pergunta inventada', label: null, lead: 'Resposta.', waiting: null }], seen: [] };
		emit({ kind: 'asks', profile: 'oficina', volta });
		expect(get(s).volta).toEqual({ profile: 'oficina', volta });
		expect(get(s).voltaOld).toBe(false);
		// A message that is not a Volta is not kept.
		emit({ kind: 'asks', profile: 'oficina', volta: { items: [] } });
		expect(get(s).volta).toEqual({ profile: 'oficina', volta });
	});

	test('an argosd that does not know the op is an old one', async () => {
		const { s } = store('O processo de fundo não entendeu o pedido.');
		await s.listVolta('oficina');
		expect(get(s).voltaOld).toBe(true);
	});
});

describe('where the Pendências lens of a profile comes from', () => {
	const profiles = [
		{ id: 'casa', root: '/h/casa', pending: 'argos' as const },
		{ id: 'loja', root: '/h/loja', pending: 'duck-os' as const },
		{ id: 'velha', root: '/h/velha' }
	];

	test('a profile whose account is on the Argos shows the Argos lens with the duck-os up', () => {
		// Mutation: the field never read -> his tab stays on the duck-os's list after his switch.
		expect(argosLensOf(true, true, profiles, 'casa')).toBe(true);
	});

	test('on the duck-os, or with no field (an argosd from before), the duck-os stays', () => {
		// Mutation: anything but duck-os read as the Argos -> an argosd from before switches his tab.
		expect(argosLensOf(true, true, profiles, 'loja')).toBe(false);
		expect(argosLensOf(true, true, profiles, 'velha')).toBe(false);
		expect(argosLensOf(true, true, profiles, 'outro')).toBe(false);
		expect(argosLensOf(true, true, [], 'casa')).toBe(false);
	});

	test('a Mac with no duck-os keeps the Argos lens, whatever the field says', () => {
		expect(argosLensOf(false, false, profiles, 'loja')).toBe(true);
		expect(argosLensOf(false, null, profiles, 'loja')).toBe(false);
	});

	test('the Panorama of a profile on the Argos reads by its central, else by a row of it', () => {
		const row = (key: string, profile: string, central = false) =>
			({ key, profile, central, open: true }) as unknown as SessionView;
		const rows = [row('k-loja', 'loja', true), row('k-um', 'casa'), row('k-central', 'casa', true)];
		expect(argosRowOf(rows, profiles, 'casa')).toBe('k-central');
		expect(argosRowOf([row('k-um', 'casa')], profiles, 'casa')).toBe('k-um');
		// Mutation: another profile's central -> his Panorama shows another profile's asks.
		expect(argosRowOf([row('k-loja', 'loja', true)], profiles, 'casa')).toBe(null);
		// a profile on the duck-os reads the duck-os
		expect(argosRowOf(rows, profiles, 'loja')).toBe(null);
	});
});
