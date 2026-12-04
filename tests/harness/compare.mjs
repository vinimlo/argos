// The real interface beside the approved mockup, in WebKit (the window's engine) and Chromium, on
// the simulated shell of tauri-stub.js. Prints one line per check and exits 1 if any failed; the
// captures land in OUT for the two to be looked at side by side.
import { readFileSync } from 'node:fs';
import { chromium, webkit } from 'playwright';

const OUT = process.env.OUT ?? 'out';
const APP = 'http://localhost:5185/';
// The approved redesign mockup, with made-up sessions, beside the other samples.
const MOCK = 'file:///harness/redesign-sample.html';
const STUB = readFileSync(new URL('tauri-stub.js', `file:///harness/`), 'utf8');
const viewport = { width: 1680, height: 960 };
/** The recorded Claude Code's screen as the background process gives it back (`make record-claude`). */
const PIECES_SCREEN = readFileSync('/fixtures/pieces.replay.bin', 'utf8');

// The documents the column opens in the tabs scene (invented): two with a title the reader page
// says, the second too long for a tab, and the rest known only by their file.
const DOCS = '/Users/v/workspace/docs';
const PLAN = `${DOCS}/plano.md`;
const SPEC = `${DOCS}/especificacao.md`;
const NOTES = `${DOCS}/notas-soltas.md`;
const NOTE_DOC = `${DOCS}/notas.md`;
const TITLES = {
	[PLAN]: 'O plano da semana',
	[SPEC]: 'Uma especificação com um título comprido demais para caber inteiro numa aba'
};
// Every page of the column in the tabs scene: a link in it opens a file as the duck-os page does
// ({kind: 'path'}), and the reader says the title of the file it shows, when it knows one.
const LINK_FRAME = `<!doctype html><meta charset="utf-8"><body style="margin:0;padding:36px 40px;background:#2a2825;color:#d4cdbe;font:18.5px/1.64 Georgia,serif"><h1 style="margin:0;font-size:27px;font-weight:500;color:#ede7db"></h1><p></p><script>
window.__open = (path) => parent.postMessage({ kind: 'path', path, line: null }, '*');
const url = new URL(location.href);
const path = url.pathname === '/embed/wiki/open' ? url.searchParams.get('path') : null;
const titles = ${JSON.stringify(TITLES)};
document.querySelector('h1').textContent = path ? (titles[path] ?? path.split('/').pop()) : url.pathname.split('/').pop();
document.querySelector('p').textContent = path ?? '';
if (path && titles[path]) parent.postMessage({ kind: 'document', path, title: titles[path] }, '*');
</script></body>`;

/** A stub Pendências that passes on a pinch, as every page of the column does, and tells no turns, as the real one. */
const PINCH_FRAME = `<!doctype html><meta charset="utf-8"><body style="margin:0;background:#2a2825"><script>
window.__pinch = (phase, scale) => parent.postMessage({ kind: 'gesture', phase, scale }, '*');
</script></body>`;

let failed = 0;
const check = (engine, name, ok, detail = '') => {
	if (!ok) failed++;
	console.log(`${ok ? 'ok  ' : 'FAIL'} ${engine} ${name}${detail ? `: ${detail}` : ''}`);
};

const BLANK = '<!doctype html><meta charset="utf-8"><body style="margin:0;background:#2a2825"></body>';

// The window's keys, read from the user agent as the window reads them (src/lib/platform.ts): the Mac's
// with Cmd, and off the Mac (Windows and Linux) the table of `windowsKeyAction` (src/lib/keys.ts), where
// a row is Ctrl and its digit and the rest is Ctrl+Shift with a letter. The link click is Ctrl only on
// Linux (`linkKey`). Playwright's Chromium says Linux on a Linux machine, and its WebKit says Mac.
const linuxIn = (ua) => /\b(X11|Linux)\b/.test(ua) && !/Android/.test(ua);
const agents = new WeakMap();
async function agentOf(page) {
	if (!agents.has(page)) agents.set(page, await page.evaluate(() => navigator.userAgent));
	return agents.get(page);
}
const offMac = async (page) => {
	const ua = await agentOf(page);
	return /Windows/.test(ua) || linuxIn(ua);
};
const OFF_MAC = { 'Meta+n': 'Control+Shift+N', 'Meta+Escape': 'Control+Shift+O', 'Meta+Shift+M': 'Control+Shift+M' };
/** The chord the window takes for what the Mac does with `mac`; one this table does not know fails the scene. */
async function chord(page, mac) {
	if (!(await offMac(page))) return mac;
	const row = /^Meta\+([1-9])$/.exec(mac);
	if (row) return `Control+${row[1]}`;
	if (!OFF_MAC[mac]) throw new Error(`no key off the Mac for ${mac}`);
	return OFF_MAC[mac];
}
async function linkMod(page) {
	return linuxIn(await agentOf(page)) ? 'Control' : 'Meta';
}

// The first line of a failure, and the line that names what it waited for, which Playwright puts below.
const why = (e) => {
	const lines = String(e).split('\n');
	const what = lines.find((l) => /waiting for|locator\(/.test(l));
	return what ? `${lines[0]} (${what.trim()})` : lines[0];
};

async function open(browser, url, stub) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	page.errors = [];
	page.setDefaultTimeout(8000);
	page.on('pageerror', (e) => page.errors.push(String(e)));
	if (stub) {
		// As on this Mac, the duck-os is up, and its pages are a blank one. A Mac with none is its own scene.
		await page.route('http://localhost:3200/**', (route) =>
			route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
		);
		await page.addInitScript({ content: `window.__duckosUp = true;${STUB}` });
	}
	// A loaded machine took more than the 8 s of a step to load the mockup's fonts (02/11).
	await page.goto(url, { waitUntil: 'load', timeout: 30000 });
	return page;
}

const scenes = [
	async (page, say, name) => {
		await page.waitForSelector('.xterm-screen', { timeout: 60000 });
		await page.waitForTimeout(1500);
		await page.screenshot({ path: `${OUT}/app-${name}-work.png` });
		say('the page draws a terminal', true);
	},
	async function sideways(page, say) {
		// His screen of 02/11, 16:23: an accent composed at the right edge (´ then e) put the composition
		// box past the frame, the browser scrolled the frame sideways to show it, and the terminal stayed
		// cut on the left. The frame must never scroll sideways, whatever asks it to.
		const frameLeft = () =>
			page.evaluate(() => {
				const stack = document.querySelector('section.terminal .stack');
				// Something past the right edge, as the composition box was: only then is there room to scroll.
				const past = document.createElement('div');
				past.style.cssText = 'position:absolute;top:0;left:100%;width:300px;height:10px';
				stack.querySelector('.host.shown').append(past);
				stack.scrollLeft = 40;
				past.scrollIntoView({ inline: 'end' });
				const left = stack.scrollLeft;
				past.remove();
				return left;
			});
		const left = await frameLeft();
		say('the terminal frame never scrolls sideways', left === 0, String(left));
	},
	async function sky(page, say) {
		await page.waitForFunction(() => document.querySelector('.sky .layer')?.width > 100, null, { timeout: 45000 });
		const drawn = await page.evaluate(() => {
			const canvas = document.querySelector('.sky .layer');
			const [r, g, b] = canvas.getContext('2d').getImageData(canvas.width >> 1, canvas.height >> 1, 1, 1).data;
			return r + g + b;
		});
		say('the worker painted the sky', drawn > 0, String(drawn));
	},
	async function rail(page, say) {
		const plate = page.locator('.plate');
		say('the plate shows the central', (await plate.textContent()).includes('Central'));
		say('the plate counts the sessions', (await plate.textContent()).includes('Acompanhando 11 sessões'));
		say('the list leaves the central out', (await page.locator('.list .row[data-key="k1"]').count()) === 0);
		await page.click('.plate .next');
		await page.waitForSelector('.list .row.chosen[data-key="k10"]', { timeout: 5000 });
		say('the plate goes to the one who waits', true);
		await page.click('.profiles .title');
		await page.click('.profiles [role="menuitemradio"]:has-text("Estudio")');
		await page.waitForFunction(() => document.querySelector('.plate')?.textContent.includes('Este perfil ainda não tem central'), null, { timeout: 5000 });
		const first = await page.locator('.list .row[data-key]').first().locator('kbd').textContent();
		say('with no central the first row is Cmd+1 (Ctrl+1 off the Mac)', first === ((await offMac(page)) ? 'Ctrl+1' : '⌘1'), first);
		await page.click('.profiles .title');
		await page.click('.profiles [role="menuitemradio"]:has-text("Pessoal")');
		await page.waitForSelector('.list .row[data-key="k2"]', { timeout: 5000 });
		const box = async (i) => page.locator('.list .row[data-key]').nth(i).boundingBox();
		const [from, to] = [await box(2), await box(0)];
		await page.mouse.move(from.x + 60, from.y + from.height / 2);
		await page.mouse.down();
		await page.mouse.move(from.x + 60, from.y - 8, { steps: 4 });
		await page.mouse.move(to.x + 60, to.y + 2, { steps: 6 });
		await page.mouse.up();
		await page.waitForTimeout(200);
		const moved = await page.evaluate(() => window.__calls.filter((c) => c.op === 'reorder').at(-1));
		say('a dragged row lands before the first row', moved?.key === 'k4' && moved?.before === 'k2', JSON.stringify(moved));
		await page.screenshot({ path: `${OUT}/app-${page.engine}-rail.png` });
	},
	async function sheet(page, say) {
		await page.click('.list .row[data-key="k5"] .pick');
		await page.waitForFunction(() => document.querySelector('.sheet-head .name')?.textContent === 'pomar');
		say('choosing a session changes the header', true);
		await page.click('.sheet-head button:has-text("Renomear")');
		await page.waitForSelector('dialog.sheet[open]');
		say('the header renames the session', true);
		await page.keyboard.press('Escape');
		await page.waitForSelector('dialog.sheet[open]', { state: 'detached' });
		const width = async () => (await page.locator('section.terminal').boundingBox()).width;
		const before = await width();
		const spine = await page.locator('.spine').boundingBox();
		await page.mouse.move(spine.x + 26, spine.y + 200);
		await page.mouse.down();
		await page.mouse.move(spine.x - 54, spine.y + 200, { steps: 5 });
		// His call of 19/11: while it moves only a line follows the hand, and the widths wait for the release.
		const mid = await width();
		const ghosts = await page.locator('.spine .ghost').count();
		say('while dragged, only a line moves: the terminal keeps its width', Math.abs(mid - before) < 1 && ghosts === 1, `${before} to ${mid}, lines ${ghosts}`);
		await page.mouse.up();
		await page.waitForTimeout(200);
		const dragged = await width();
		say('the spine moves the terminal', Math.abs(before - 80 - dragged) < 3, `${before} to ${dragged}`);
		await page.locator('.spine').dblclick({ position: { x: 26, y: 200 } });
		await page.waitForTimeout(200);
		say('a double click gives the default back', Math.abs((await width()) - before) < 3, String(await width()));
		await page.click('.plate .head');
		await page.waitForSelector('.plate.on');
		const actions = await page.locator('.sheet-head .actions').textContent();
		say('the central cannot be renamed', actions.includes('Encerrar') && !actions.includes('Renomear'), actions.trim());
		await page.click('.list .row[data-key="k2"] .pick');
		await page.waitForTimeout(600);
		await page.screenshot({ path: `${OUT}/app-${page.engine}-sheet.png` });
	},
	async function drop(page, say) {
		const notice = () => page.locator('.drop-notice').textContent().catch(() => null);
		await page.evaluate(() => window.__emit('tauri://drag-enter', { paths: ['/tmp/a.png'], position: { x: 300, y: 300 } }));
		await page.waitForSelector('.drop-notice');
		await page.waitForTimeout(700);
		await page.screenshot({ path: `${OUT}/app-${page.engine}-drop.png` });
		say('a file over the window says where it goes', (await notice()).includes('Solte para anexar à sessão'), await notice());
		const band = await page.locator('.drop-notice').boundingBox();
		const lens = await page.locator('section.terminal').boundingBox();
		say('the notice stays under the terminal', band.x + band.width <= lens.x + lens.width + 1, `${band.width} of ${lens.width}`);
		await page.evaluate(() => window.__emit('tauri://drag-leave', {}));
		await page.waitForSelector('.drop-notice', { state: 'detached' });
		say('leaving takes the notice away', true);
		// The shell turns `tauri://drag-drop` into `argos://dropped`, with staged files already copied.
		await page.evaluate(() => {
			window.__emit('tauri://drag-enter', { paths: [], position: { x: 300, y: 300 } });
			window.__emit('tauri://drag-drop', { paths: [], position: { x: 300, y: 300 } });
			window.__emit('argos://dropped', []);
		});
		await page.waitForTimeout(500);
		say('a drag with no file stays to be read', (await notice())?.includes('não traz um arquivo'), await notice());
		await page.waitForSelector('.drop-notice', { state: 'detached', timeout: 6000 });
		say('and goes by itself', true);
		await page.evaluate(() => {
			window.__emit('tauri://drag-drop', { paths: ['/tmp/T/TemporaryItems/a b.png'], position: { x: 300, y: 300 } });
			window.__emit('argos://dropped', ['/u/.argos/drops/1-a b.png']);
		});
		await page.waitForTimeout(200);
		const written = await page.evaluate(() =>
			window.__calls.filter((c) => c.op === 'input').map((c) => atob(c.data)).join('')
		);
		say('a drop pastes the copy the shell made, once', written.includes('/u/.argos/drops/1-a\\ b.png ') && !written.includes('TemporaryItems'), JSON.stringify(written));
		const notes = await page.evaluate(() => window.__calls.filter((c) => c.op === 'note_drop').map((c) => c.what));
		say('the drop log hears what the page did', notes.join(',') === 'empty,pasted', notes.join(','));
	},
	async function rowMenu(page, say) {
		await page.locator('.row.closed .pick').first().click({ button: 'right' });
		await page.waitForFunction(() => window.__menus.length > 0, null, { timeout: 5000 });
		const texts = await page.evaluate(() => window.__menus.at(-1).map((i) => i.text));
		say('a closed row offers to resume it or take it off the rail', texts.join(',') === 'Retomar,Tirar do trilho', texts.join(','));
		const popped = await page.evaluate(() => window.__calls.some((c) => c.op === 'popup'));
		say('the menu is the native one, at the pointer', popped);
		await page.evaluate(() => window.__menus.at(-1).find((i) => i.text === 'Tirar do trilho').handler.onmessage('dismiss'));
		await page.waitForTimeout(150);
		const asked = await page.evaluate(() => window.__calls.filter((c) => c.op === 'dismiss').map((c) => c.key));
		say('choosing it takes that session off', asked.includes('k13'), JSON.stringify(asked));
		await page.locator('.row:not(.closed) .pick').first().click({ button: 'right' });
		await page.waitForFunction(() => window.__menus.length > 1, null, { timeout: 5000 });
		const open = await page.evaluate(() => window.__menus.at(-1).map((i) => i.text));
		say('an open row offers to rename or end it, each asking first', open.join(',') === 'Renomear…,Encerrar…', open.join(','));
	},
	async function escape(page, say) {
		// An Esc no one used would reach AppKit, and argos in full screen would leave it (his check, 02/11).
		const kept = await page.evaluate(() => {
			const row = document.querySelector('.row .pick');
			row.focus();
			const e = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
			row.dispatchEvent(e);
			return e.defaultPrevented;
		});
		say('an Esc on the rail stays in the window', kept);
		await page.locator('.sheet-head .actions button').first().click();
		await page.waitForSelector('dialog[open]');
		await page.keyboard.press('Escape');
		const closed = await page
			.waitForSelector('dialog[open]', { state: 'detached', timeout: 2000 })
			.then(() => true, () => false);
		say('an open dialog still closes on Esc', closed);
	},
	async function estudio(page, say) {
		await page.click('.profiles .title');
		await page.click('.profiles [role="menuitemradio"]:has-text("Estudio")');
		await page.waitForTimeout(500);
		await page.screenshot({ path: `${OUT}/app-${page.engine}-estudio.png` });
		say('a profile with no central keeps the plate', await page.locator('.plate').isVisible());
		await page.click('.profiles .title');
		await page.click('.profiles [role="menuitemradio"]:has-text("Pessoal")');
		await page.waitForTimeout(300);
	},
	async function cost(page, say, name) {
		if (name !== 'chromium') return;
		await page.evaluate(() => {
			window.__long = [];
			new PerformanceObserver((l) => window.__long.push(...l.getEntries().map((e) => e.duration))).observe({
				entryTypes: ['longtask']
			});
		});
		await page.waitForTimeout(6000);
		const long = await page.evaluate(() => window.__long.filter((d) => d > 200));
		say('at rest no task holds the page over 200 ms', long.length === 0, JSON.stringify(long));
	},
	async function interrupted(page, say) {
		const at = (state) =>
			page.waitForFunction((v) => document.querySelector('.overview')?.dataset.view === v, state, { timeout: 45000 });
		const arrives = (state, timeout) =>
			page
				.waitForFunction((v) => document.querySelector('.overview')?.dataset.view === v, state, { timeout })
				.then(() => true, () => false);
		const inputs = () => page.evaluate(() => window.__calls.filter((c) => c.op === 'input').length);
		const name = () => page.locator('.sheet-head .name').textContent();
		const open = async () => {
			await page.waitForTimeout(300);
			await page.keyboard.press(await chord(page, 'Meta+Escape'));
			await at('all');
		};
		const release = () => page.evaluate(() => window.dispatchEvent(new Event('gestureend', { cancelable: true })));

		await page.evaluate(() => {
			window.__landing = null;
			new MutationObserver(() => {
				if (document.querySelector('.overview').dataset.view === 'all' && window.__landing === null) {
					window.__landing = getComputedStyle(document.querySelector('.window')).opacity;
				}
			}).observe(document.querySelector('.overview'), { attributes: true, attributeFilter: ['data-view'] });
		});
		await open();
		const landing = await page.evaluate(() => window.__landing);
		say('the sheet is still there when the cards land', Number(landing) > 0.5, String(landing));
		await page.waitForTimeout(400);
		const card = await page.locator('.card[data-key="k4"]').textContent();
		say('every card shows its screen', card.includes('Read(src/lib/file-'), card.trim().slice(0, 50));
		const sky = await page.evaluate(() => document.documentElement.style.getPropertyValue('--sky-open'));
		say('the flight does not restyle the whole document', sky === '', sky);
		await page.evaluate(() => {
			window.__sessions.find((s) => s.key === 'k4').reading = 'duckos';
			window.__publish();
		});

		await page.evaluate(() => {
			window.__held = false;
			const tick = () => {
				const view = document.querySelector('.overview').dataset.view;
				if (view === 'flying' && document.activeElement?.className.includes('xterm')) window.__held = true;
				if (view !== 'work') requestAnimationFrame(tick);
			};
			requestAnimationFrame(tick);
		});
		await page.click('.card[data-key="k5"]');
		await at('work');
		say('no terminal holds the keys during a flight', !(await page.evaluate(() => window.__held)));

		await open();
		await page.keyboard.press('Escape');
		await page.keyboard.press(await chord(page, 'Meta+4'));
		await at('work');
		say('Cmd+4 on the way back still chooses', (await name()) === 'forja', await name());

		await open();
		await page.evaluate(() => window.__push({ kind: 'show', key: 'k6' }));
		say('the island brings him back to the sheet', await arrives('work', 8000));
		say('on the session it asked for', (await name()) === 'leitor', await name());

		await open();
		await page.keyboard.press(await chord(page, 'Meta+n'));
		say('Cmd+N comes back to the sheet', await arrives('work', 8000));
		await page.waitForSelector('dialog.sheet[open]', { timeout: 5000 }).catch(() => null);
		const asked = await page.locator('dialog.sheet[open]').count();
		say('and asks for the new session there', asked === 1, String(asked));
		await page.keyboard.press('Escape');

		await page.waitForTimeout(300);
		await page.evaluate(() => {
			const e = new Event('gesturestart', { cancelable: true });
			e.scale = 1;
			window.dispatchEvent(e);
			const c = new Event('gesturechange', { cancelable: true });
			c.scale = 0.8;
			window.dispatchEvent(c);
		});
		await page.waitForTimeout(600);
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		const freed = await arrives('all', 8000) || await arrives('work', 1000);
		say('a pinch that never ends does not hold the window', freed);
		await release();
		if (await arrives('all', 1000)) {
			await page.keyboard.press('Escape');
			await at('work');
		}
	},
	async function overview(page, say) {
		const at = (state) =>
			page.waitForFunction((v) => document.querySelector('.overview')?.dataset.view === v, state, { timeout: 45000 });
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		await at('all');
		await page.waitForTimeout(400);
		await page.screenshot({ path: `${OUT}/app-${page.engine}-all.png` });
		const painted = () =>
			page.evaluate(
				() =>
					[...document.querySelectorAll('.host')].filter(
						(h) =>
							getComputedStyle(h).visibility === 'visible' &&
							h.checkVisibility({ checkOpacity: true, opacityProperty: true })
					).length
			);
		const left = await painted();
		say('no terminal is painted over the cards', left === 0, String(left));
		say('Cmd+Esc opens every card', (await page.locator('.card').count()) === 13, String(await page.locator('.card').count()));
		const line = await page.locator('.card[data-key="k3"]').textContent();
		say('a card says what the session said last', line.includes('Auditoria dos avaliadores'), line.trim().slice(0, 60));
		const mini = await page.locator('.card[data-key="k3"] .page').textContent();
		say('a card shows the real screen', mini.includes('Read(src/lib/file-'), mini.slice(0, 40));
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		await at('work');
		say('Cmd+Esc comes back', true);
		const keys = () =>
			page
				.waitForFunction(() => document.activeElement?.className.includes('xterm'), null, { timeout: 5000 })
				.then(() => true, () => false);
		say('coming back gives the keys to the terminal', await keys());
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		await page.waitForFunction(() => document.querySelector('.overview')?.dataset.view === 'flying');
		await page.waitForTimeout(300);
		const midway = await page.evaluate(() => document.querySelector('.overview').dataset.view);
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		await at('work');
		say('the flight was in the air when it turned', midway === 'flying', midway);
		say('Cmd+Esc turns the flight around', true);
		await page.waitForTimeout(300);
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		await at('all');
		await page.fill('.overview input', 'zzzz');
		await page.waitForTimeout(100);
		say('a filter with no match leaves no card', (await page.locator('.card').count()) === 0);
		await page.keyboard.press('Escape');
		await at('work');
		say('Esc comes back from an empty filter', true);
		await page.waitForTimeout(300);
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		await at('all');
		await page.click('.card[data-key="k3"]');
		await at('work');
		await page.waitForFunction(() => document.querySelector('.sheet-head .name')?.textContent === 'atlas');
		say('a card chooses its session', true);
		await page.waitForTimeout(300);
		await page.keyboard.press(await chord(page, 'Meta+Escape'));
		await at('all');
		await page.evaluate(() => {
			const list = window.__sessions;
			list.splice(list.findIndex((s) => s.key === 'k3'), 1);
			window.__publish();
		});
		await page.waitForTimeout(300);
		const typing = await page.evaluate(() => document.activeElement?.tagName + '.' + document.activeElement?.className);
		say('the keys stay on the search when the chosen session goes', typing.startsWith('INPUT'), typing);
		await page.keyboard.press('Escape');
		await at('work');
		say('the chosen session gone, the flight still lands', true);
		await page.waitForTimeout(300);
		say('back on the sheet the keys go to the terminal', await keys());
		const pinch = (scale) =>
			page.evaluate((s) => {
				const fire = (type, value) => {
					const e = new Event(type, { cancelable: true });
					e.scale = value;
					window.dispatchEvent(e);
				};
				fire('gesturestart', 1);
				fire('gesturechange', s);
			}, scale);
		const release = () => page.evaluate(() => window.dispatchEvent(new Event('gestureend', { cancelable: true })));
		await pinch(0.9);
		await page.waitForTimeout(150);
		await pinch(0.9);
		await release();
		await at('work');
		say('a small pinch goes back', true);
		await page.waitForTimeout(300);
		await pinch(0.7);
		await page.waitForTimeout(150);
		await pinch(0.7);
		await page.waitForTimeout(300);
		await page.screenshot({ path: `${OUT}/app-${page.engine}-flight.png` });
		await pinch(0.4);
		await page.waitForTimeout(150);
		await release();
		await at('all');
		say('a wide pinch opens the cards', true);
		await page.keyboard.press('Escape');
		await at('work');
	}
];

/** The spine and the hint beside it, the same frame of both pages. */
const spineClip = (box) => ({ x: box.x - 80, y: box.y, width: 520, height: box.height });

/** A Mac with no duck-os: the column never takes its width, and the terminal has it all. */
async function noDuckos(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	page.setDefaultTimeout(8000);
	// One invented request of his in every row, with a command the terminal takes.
	const PENDING_OF = `(key) => [{ id: '0123456789abcdef', key, conversation: null, kind: 'task', title: 'Rodar o roteiro inventado.', body: 'Depois confira a saída.', commands: ['make teste'], state: 'open', seen_at: 100, removed_at: null, note: null }]`;
	// What an agent proved done, in the fold "Saiu porque foi feito": a Para você and a decision.
	// Mid-minute ages: the stub's clock and the list's can be seconds apart.
	const CLEARED_OF = `(key) => { const now = Math.floor(Date.now() / 1000); return [
		{ id: '1111111111111111', key: 'fora-do-trilho', session_name: 'teste-antiga', conversation: null, kind: 'decision', title: 'Qual vitrine fica na entrada?', body: '', commands: [], state: 'cleared', seen_at: now - 900, removed_at: null, note: 'Ele aprovou a vitrine A.', checked_at: now - 270, checked_by: null, cleared_at: now - 270 },
		{ id: '2222222222222222', key, conversation: null, kind: 'task', title: 'Gerar o relatório inventado.', body: '', commands: ['make relatorio'], state: 'cleared', seen_at: now - 1800, removed_at: null, note: 'Gravei em /tmp/relatorio.txt às 10:05.', checked_at: now - 630, checked_by: key, cleared_at: now - 630 }
	]; }`;
	await page.addInitScript({ content: `window.__duckosUp = false; window.__pendingOf = ${PENDING_OF}; window.__clearedOf = ${CLEARED_OF};${STUB}` });
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.waitForTimeout(500);
	// Spec 2026-11-17 §4.3, after slice 1: on a Mac with no duck-os the Pendências lens is the
	// Argos's own, and the column is there for it (until then the terminal took the width).
	await page.waitForSelector('section.column section.pending', { timeout: 8000 }).catch(() => null);
	const column = await page.locator('section.column').isVisible();
	const list = (await page.locator('section.column section.pending').textContent().catch(() => '')) ?? '';
	say('with no duck-os the column shows the Pendências do Argos', column && list.includes('Rodar o roteiro inventado.'), `column ${column}: ${list.slice(0, 80)}`);
	const lens = (await page.locator('.sheet-head .switch button.on').textContent().catch(() => '')) ?? '';
	say('with no duck-os the switch is there, on Pendências', lens.trim() === 'Pendências', lens);
	await page.screenshot({ path: `${OUT}/app-${name}-no-duckos.png` });
	// The fold, last and folded, then open: the duck-os's words.
	const head = page.locator('section.pending .done button.fold');
	const folded = (await head.getAttribute('aria-expanded').catch(() => null)) === 'false';
	const headText = ((await head.textContent().catch(() => '')) ?? '').trim();
	say('what left on a proof waits last, folded, with its count and Limpar', folded && headText === 'Saiu porque foi feito2' && (await page.locator('section.pending .done button', { hasText: 'Limpar' }).isVisible()), headText);
	// The head's words and Limpar on one line, as the duck-os's `.linha` (review of #221: Limpar sat
	// 3 px low in WebKit).
	const off = await page.evaluate(() => {
		const words = document.querySelector('section.pending .done .head .fold span')?.getBoundingClientRect();
		const clear = [...document.querySelectorAll('section.pending .done .head button')].find((b) => b.textContent?.trim() === 'Limpar')?.getBoundingClientRect();
		return words && clear ? Math.abs(words.top + words.height / 2 - (clear.top + clear.height / 2)) : null;
	});
	say('Limpar sits on the line of the fold\'s words', off !== null && off <= 1, `${off} px apart`);
	await page.locator('section.pending .done').scrollIntoViewIfNeeded();
	await page.screenshot({ path: `${OUT}/app-${name}-pending-fold.png` });
	await head.click();
	await page.waitForTimeout(200);
	const fold = ((await page.locator('#pendencias-feitos').textContent().catch(() => '')) ?? '').replace(/\s+/g, ' ');
	say('open, the fold says who checked each and when it left, a decision answered', fold.includes('Decisão sua · respondida') && fold.includes('o agente registrou a resposta às') && fold.includes('conferiu às') && fold.includes('saiu há 10 min') && fold.includes('teste-antiga · saiu há 4 min') && fold.indexOf('Qual vitrine') < fold.indexOf('Gerar o relatório'), fold.slice(0, 200));
	await page.locator('#pendencias-feitos').scrollIntoViewIfNeeded();
	await page.screenshot({ path: `${OUT}/app-${name}-pending-fold-open.png` });
	await head.click();
	await page.waitForTimeout(200);
	await page.locator('section.pending .command button', { hasText: 'terminal' }).click();
	await page.waitForTimeout(600);
	const placed = await page.evaluate(() => window.__placed.map((p) => p.text));
	const typed = await page.evaluate(() => window.__calls.filter((c) => c.op === 'input' || c.op === 'terminal_input').length);
	say('the terminal word of a request places its command at the row\'s shell, and nothing runs', placed.join() === 'make teste' && typed === 0, JSON.stringify({ placed, typed }));
	await page.close();
}

/**
 * The Pendências as a stub frame that answers a decision as the duck-os page does (spec 2026-11-05):
 * it keeps what the window replies, in its storage too, so a reply heard by a page the column then
 * left can still be read from the next one.
 */
const ANSWER_FRAME = `<!doctype html><meta charset="utf-8"><body style="margin:0;background:#2a2825"><script>
window.__heard = [];
addEventListener('message', (e) => {
	if (e.source !== parent) return;
	window.__heard.push(e.data);
	sessionStorage.setItem('heard', JSON.stringify([...JSON.parse(sessionStorage.getItem('heard') || '[]'), e.data]));
});
window.__answer = (id, text) => parent.postMessage({ kind: 'answer', id, text }, '*');
</script></body>`;

/** On a page of its own, the duck-os up: his answer to a decision goes into the input of the session that asked it. */
async function answer(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({
			status: 200,
			contentType: 'text/html; charset=utf-8',
			body: new URL(route.request().url()).pathname === '/embed/pending' ? ANSWER_FRAME : BLANK
		})
	);
	await page.addInitScript({ content: `window.__duckosUp = true;${STUB}` });
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');
	const conversation = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
	const pendingOf = async (id) => {
		for (let i = 0; i < 80; i++) {
			const f = page.frames().find((x) => x.url().includes(`/embed/pending?session=${id}`));
			if (f && (await f.evaluate(() => typeof window.__answer === 'function').catch(() => false))) return f;
			await page.waitForTimeout(100);
		}
		return null;
	};
	const frame = await pendingOf(conversation(2));
	say('the Pendências of the chosen session can answer', !!frame);
	if (!frame) return void (await page.close());
	const typed = (key) =>
		page.evaluate(
			(k) =>
				window.__calls
					.filter((c) => c.op === 'input' && c.key === k)
					.map((c) => new TextDecoder().decode(Uint8Array.from(atob(c.data), (ch) => ch.charCodeAt(0)))),
			key
		);
	const ask = async (id, text) => {
		await frame.evaluate(([i, t]) => {
			window.__heard = [];
			window.__answer(i, t);
		}, [id, text]);
		return frame
			.waitForFunction(() => window.__heard.find((m) => m.kind === 'answer-result'), null, { timeout: 3000 })
			.then((h) => h.jsonValue(), () => null);
	};
	const TEXT = 'Sobre a decisão: a cor do selo\nVocê recomendou: a mais clara\nMinha resposta: a escura, com borda fina';
	const PASTED = `\x1b[200~${TEXT.replaceAll('\n', '\r')}\x1b[201~`;
	const bracketed = (key) => page.evaluate((k) => window.__push({ kind: 'output', key: k, data: btoa('\x1b[?2004h') }), key);

	const refused = await ask(conversation(2), '  /exit');
	say('a text that would run a command is refused, and nothing is typed', refused?.why === 'refused' && refused.placed === false && !(await typed('k2')).length, JSON.stringify(refused));
	const closed = await ask(conversation(13), TEXT);
	say('a decision of a closed session is told closed', closed?.why === 'closed' && closed.placed === false && closed.id === conversation(13), JSON.stringify(closed));
	const plain = await ask(conversation(2), TEXT);
	say('a terminal that never asked for a bracketed paste gets nothing: each line would be an Enter', plain?.why === 'closed' && !(await typed('k2')).length, JSON.stringify(plain));

	await bracketed('k2');
	await page.waitForTimeout(200);
	await page.locator('section.column iframe').click();
	const before = await page.evaluate(() => document.activeElement?.tagName);
	const placed = await ask(conversation(2), TEXT);
	await page.waitForTimeout(300);
	const here = await typed('k2');
	say('the answer is told placed', placed?.placed === true && placed.id === conversation(2) && !('why' in placed), JSON.stringify(placed));
	say('the chosen terminal gets it as one bracketed paste, with no Enter', here.length === 1 && here[0] === PASTED, JSON.stringify(here));
	const keyboard = await page.evaluate(() => {
		const at = document.activeElement;
		return { tag: at?.tagName, shown: !!at?.closest('.host.shown'), key: document.querySelector('.row.chosen')?.dataset.key };
	});
	say('and the keyboard leaves the column for that terminal', before === 'IFRAME' && keyboard.tag === 'TEXTAREA' && keyboard.shown && keyboard.key === 'k2', `${before} -> ${JSON.stringify(keyboard)}`);

	// A decision of another session, from "Em outras sessões": that session comes on screen with the text.
	await bracketed('k3');
	await page.waitForTimeout(200);
	await frame.evaluate((i) => window.__answer(i, 'Sobre a decisão: o prazo\nMinha resposta: sexta'), conversation(3));
	const moved = await page
		.waitForFunction(() => document.querySelector('.row.chosen')?.dataset.key === 'k3', null, { timeout: 3000 })
		.then(() => true, () => false);
	await page.waitForTimeout(300);
	const there = await typed('k3');
	say('a decision of another session takes the window there, with the text in its input', moved && there.length === 1 && there[0] === '\x1b[200~Sobre a decisão: o prazo\rMinha resposta: sexta\x1b[201~' && (await typed('k2')).length === 1, JSON.stringify(there));
	const next = await pendingOf(conversation(3));
	const kept = next ? await next.evaluate(() => JSON.parse(sessionStorage.getItem('heard') || '[]')) : [];
	say('the page that asked heard it placed before the column moved', kept.some((m) => m.kind === 'answer-result' && m.id === conversation(3) && m.placed), JSON.stringify(kept.filter((m) => m.kind === 'answer-result')));
	await page.screenshot({ path: `${OUT}/app-${name}-answer.png` });
	say('no page error while answering', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

/**
 * The switch on the sheet's header: its labels, and the width each label needs against its slot's.
 */
const lensSwitch = (page) =>
	page.evaluate(() => {
		const buttons = [...document.querySelectorAll('.sheet-head .switch button')];
		const text = (b) => {
			const range = document.createRange();
			range.selectNodeContents(b);
			return range.getBoundingClientRect().width;
		};
		return {
			labels: buttons.map((b) => b.textContent.trim()),
			roomy: buttons.every((b) => text(b) <= b.getBoundingClientRect().width - 6),
			widths: buttons.map((b) => `${b.textContent.trim()} ${text(b).toFixed(1)}/${b.getBoundingClientRect().width}`).join(', ')
		};
	});

/**
 * The sheet's header as drawn: whether the switch sits whole in its own box, inside the header's
 * content box and past the actions, and how much of the name and of the folder shows of what each needs.
 */
const headerFit = (page) =>
	page.evaluate(() => {
		const head = document.querySelector('.sheet-head');
		const inner = head.getBoundingClientRect().right - parseFloat(getComputedStyle(head).paddingRight);
		const box = document.querySelector('.sheet-head .views').getBoundingClientRect();
		const lenses = document.querySelector('.sheet-head .switch').getBoundingClientRect();
		const actions = document.querySelector('.sheet-head .actions')?.getBoundingClientRect();
		const room = (el) => ({ shows: el?.clientWidth ?? 0, needs: el?.scrollWidth ?? 0 });
		return {
			fits: lenses.left >= box.left && lenses.right <= box.right && box.right <= inner && (!actions || actions.right <= lenses.left),
			at: `${actions?.right} | ${lenses.left}-${lenses.right} in ${box.left}-${box.right}, content ends at ${inner}`,
			name: room(document.querySelector('.sheet-head .name')),
			folder: room(document.querySelector('.sheet-head .where'))
		};
	});

/**
 * Whether the thumb comes to lie over the pressed lens, with its slot's width, once it slid: within
 * `within` px (1 by default), and within 3 s (WebKit headless draws the slide slowly).
 */
const thumbUnder = (page, within = 1) =>
	page
		.waitForFunction(
			(px) => {
				const thumb = document.querySelector('.sheet-head .switch .thumb')?.getBoundingClientRect();
				const on = document.querySelector('.sheet-head .switch button.on')?.getBoundingClientRect();
				return !!thumb && !!on && Math.abs(thumb.left - on.left) < px && Math.abs(thumb.width - on.width) < px;
			},
			within,
			{ timeout: 3000 }
		)
		.then(() => '', () =>
			page.evaluate(() => {
				const thumb = document.querySelector('.sheet-head .switch .thumb')?.getBoundingClientRect();
				const on = document.querySelector('.sheet-head .switch button.on')?.getBoundingClientRect();
				return `thumb ${thumb?.left}+${thumb?.width}, lens ${on?.left}+${on?.width}`;
			})
		);

/**
 * On a page of its own, the duck-os up: the switch, and the Pendências with what no longer runs since
 * the Conversa left (his call of 06/11). No page of the column tells its turns, so the spine draws no
 * tick and the reading follows no scroll; a pinch over the page still opens every card.
 */
async function reading(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({
			status: 200,
			contentType: 'text/html; charset=utf-8',
			body: new URL(route.request().url()).pathname === '/embed/pending' ? PINCH_FRAME : BLANK
		})
	);
	await page.addInitScript({ content: `window.__duckosUp = true;${STUB}` });
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');
	const src = () => page.locator('section.column iframe').getAttribute('src').catch(() => null);
	const pending = await page
		.waitForFunction(() => document.querySelector('section.column iframe')?.src.includes('/embed/pending?session='), null, { timeout: 5000 })
		.then(() => true, () => false);
	say('a session opens on its Pendências', pending, await src());
	const lenses = await lensSwitch(page);
	// The Volta lens came in right after the Panorama with the livro de pedidos (#175, 27/11), the Hoje
	// came back first, and the Fila sits before the Terminal (#268).
	say('the switch is Hoje, Panorama, Volta, Pendências, Fila and Terminal', lenses.labels.join(' · ') === 'Hoje · Panorama · Volta · Pendências · Fila · Terminal', lenses.labels.join(' · '));
	say('every lens has room for its word', lenses.roomy, lenses.widths);
	const under = await thumbUnder(page);
	say('the thumb lies over the Pendências', !under, under);
	// Each slot is as wide as its word, so its edges fall between pixels: the thumb takes them as
	// drawn, not rounded to whole pixels (`offsetLeft` and `offsetWidth` left it up to 0.45 px off).
	const exact = await thumbUnder(page, 0.05);
	say('and to the fraction of a pixel', !exact, exact);
	// A lens that changes width after the thumb is placed (the font arriving late, a word of another
	// width) carries the thumb with it: the words grow here, then shrink back.
	const wider = await page.addStyleTag({ content: '.sheet-head .switch button { letter-spacing: 0.12em; }' });
	const grown = await thumbUnder(page, 0.05);
	say('when the words grow, the thumb follows the pressed lens', !grown, grown);
	// Pressed again while grown, the thumb is measured at the grown width; only the shrink can bring
	// it back, so this check does not pass by a thumb that never moved.
	const press = async (lens) => {
		await page.click(`.sheet-head .switch button:has-text("${lens}")`);
		await page.waitForFunction((l) => document.querySelector('.sheet-head .switch button.on')?.textContent.trim() === l, lens);
	};
	await press('Volta');
	await press('Pendências');
	await thumbUnder(page, 0.05);
	await wider.evaluate((el) => el.remove());
	const back = await thumbUnder(page, 0.05);
	say('and when they shrink back, too', !back, back);
	// The Ver todas flies the sheet in and out by a scale on it, and a card clicked mid-flight picks
	// its session's lens while the sheet is still scaled. The thumb is measured in the sheet's own
	// units, so it lies whole over the lens once the sheet lands (no lens changes size then, so no
	// second measure would come).
	await page.evaluate(() => {
		const sheet = document.querySelector('main.sheet');
		sheet.style.transformOrigin = '0 0';
		sheet.style.transform = 'translate(40px, 30px) scale(0.3)';
	});
	await press('Volta');
	await page.waitForTimeout(400);
	await page.evaluate(() => (document.querySelector('main.sheet').style.transform = ''));
	const landed = await thumbUnder(page, 0.05);
	say('a lens picked while the sheet flies at a scale: once it lands, the thumb lies whole over it', !landed, landed);
	await press('Pendências');
	await page.waitForTimeout(600);
	const idle = await page.locator('.spine .tick').count();
	say('on the Pendências the spine draws no tick', idle === 0, String(idle));
	await page.screenshot({ path: `${OUT}/app-${name}-pending.png` });
	// The narrowest window (`minWidth` in tauri.conf.json): the lenses stay whole, past the actions,
	// in their own box and inside the header's padding (its border box would let the switch run 24 px
	// into the padding unseen). What gives way is the folder first, cut at its end, then the name.
	// Since the switch lost the Hoje and the Quadro (24/11), the session's own folder fits whole at
	// this width, so the folder is made longer for this check (an invented path).
	const folderOf = (cwd) =>
		page.evaluate((c) => {
			const s = window.__sessions.find((x) => x.key === 'k2');
			const was = s.cwd;
			s.cwd = c ?? `${was}/notas/de/campo/estufa-norte/canteiros-de-inverno/semana-quarenta-e-oito`;
			window.__publish();
			return was;
		}, cwd);
	const ownFolder = await folderOf(null);
	await page.setViewportSize({ width: 1194, height: viewport.height });
	await page.waitForTimeout(400);
	const narrow = await headerFit(page);
	await folderOf(ownFolder);
	say('at the narrowest window the switch stays whole beside the actions', narrow.fits, narrow.at);
	say('and the folder is what gives way, the name whole', narrow.folder.shows > 0 && narrow.folder.needs > narrow.folder.shows && narrow.name.needs <= narrow.name.shows, JSON.stringify(narrow));
	await page.screenshot({ path: `${OUT}/app-${name}-pending-narrow.png` });
	// The longest name the rule allows (invented), in the longest state word of an open session.
	const LONGEST = 'estufa-de-mudas-e-canteiros-hortas-norte';
	const restyle = (to) =>
		page.evaluate(([n, activity]) => {
			const s = window.__sessions.find((x) => x.key === 'k2');
			Object.assign(s, { name: n, activity });
			window.__publish();
		}, to);
	const titled = (n) => page.waitForFunction((v) => document.querySelector('.sheet-head .name')?.textContent === v, n, { timeout: 3000 }).then(() => true, () => false);
	await restyle([LONGEST, 'background']);
	const longest = (await titled(LONGEST)) ? await headerFit(page) : null;
	say('with the longest name, the switch still stays whole', !!longest?.fits, longest?.at ?? 'the name never came');
	say('and the name is the one cut, the folder gone', !!longest && longest.folder.shows === 0 && longest.name.shows > 0 && longest.name.needs > longest.name.shows, JSON.stringify(longest));
	await page.screenshot({ path: `${OUT}/app-${name}-pending-narrow-longest.png` });
	await restyle(['argos', 'working']);
	say('the session has its name back for what follows', await titled('argos'));
	await page.setViewportSize(viewport);
	await page.waitForTimeout(400);

	// A session still in full screen keeps no history; with no page that follows, the wheel says nothing.
	const terminal = await page.locator('section.terminal').boundingBox();
	await page.evaluate(() => window.__push({ kind: 'output', key: 'k2', data: btoa('\x1b[?1049h') }));
	await page.waitForTimeout(200);
	await page.mouse.move(terminal.x + terminal.width / 2, terminal.y + terminal.height / 2);
	await page.mouse.wheel(0, -300);
	const said = await page
		.waitForSelector('.drop-notice', { timeout: 1500 })
		.then((el) => el.textContent(), () => null);
	say('with no page to follow, a terminal in full screen says nothing', said === null, said?.trim());
	await page.evaluate(() => window.__push({ kind: 'output', key: 'k2', data: btoa('\x1b[?1049l') }));

	const frame = page.frames().find((f) => f.url().includes('/embed/pending?session='));
	await frame.waitForFunction(() => typeof window.__pinch === 'function');
	const at = (state) =>
		page
			.waitForFunction((v) => document.querySelector('.overview')?.dataset.view === v, state, { timeout: 8000 })
			.then(() => true, () => false);
	await frame.evaluate(() => {
		window.__pinch('start', 1);
		window.__pinch('change', 0.4);
	});
	await page.waitForTimeout(300);
	await frame.evaluate(() => window.__pinch('end', 0.4));
	say('a pinch over the reading opens every card', await at('all'));
	await page.keyboard.press('Escape');
	say('and Esc comes back', await at('work'));
	say('no page error with a reading page', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

/**
 * On a page of its own, the duck-os up: the tabs of the column (his call of 06/11), a row of their
 * own under the switch, there only while the chosen session has one. Opened from a link in the
 * column's page, as the duck-os page opens a file; captures with two tabs, under a lens, and many.
 */
async function tabs(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: LINK_FRAME })
	);
	// The shell sends a Markdown file to the reader, as `argos_core::link` does on this Mac.
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__readOf = (l) => (l.kind === 'path' && l.path.endsWith('.md') ? l.path : null);${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');

	const reader = (path) => `/embed/wiki/open?path=${encodeURIComponent(path)}`;
	/** The column's page once it is at `part` and can open a link. */
	const frameAt = async (part) => {
		for (let i = 0; i < 80; i++) {
			const f = page.frames().find((x) => x.url().includes(part));
			if (f && (await f.evaluate(() => typeof window.__open === 'function').catch(() => false))) return f;
			await page.waitForTimeout(100);
		}
		return null;
	};
	const onSrc = (part) =>
		page
			.waitForFunction((p) => document.querySelector('section.column iframe')?.getAttribute('src')?.includes(p), part, { timeout: 5000 })
			.then(() => true, () => false);
	/** Opens a file from the page the column shows now, at `from`. */
	const open = async (from, path) => {
		const f = await frameAt(from);
		await f?.evaluate((p) => window.__open(p), path);
		return onSrc(reader(path));
	};
	const row = () =>
		page.evaluate(() => {
			const tabs = [...document.querySelectorAll('section.column .tabs .tab')];
			return {
				names: tabs.map((t) => t.querySelector('.name').textContent.trim()),
				on: tabs.findIndex((t) => t.classList.contains('on')),
				pressed: tabs.map((t) => t.querySelector('.name').getAttribute('aria-pressed'))
			};
		});
	/** The lens marked in the switch: its word, or none, and whether the thumb is drawn. */
	const lensOn = () =>
		page.evaluate(() => ({
			lens: document.querySelector('.sheet-head .switch button.on')?.textContent.trim() ?? null,
			thumb: !!document.querySelector('.sheet-head .switch .thumb')
		}));
	const tabNamed = (n) => page.locator('section.column .tabs .tab').nth(n);

	await onSrc('/embed/pending?session=');
	say('with no document there is no tab row', (await page.locator('section.column .tabs').count()) === 0);

	const first = await open('/embed/pending?session=', PLAN);
	const titled = await page
		.waitForFunction((t) => document.querySelector('section.column .tabs .tab.on .name')?.textContent.trim() === t, TITLES[PLAN], { timeout: 3000 })
		.then(() => true, () => false);
	const one = await row();
	say('a document opens in a tab, on screen', first && one.names.length === 1 && one.on === 0 && one.pressed[0] === 'true', JSON.stringify(one));
	say('the tab says the title the page says', titled, one.names[0]);
	const place = await page.evaluate(() => {
		const head = document.querySelector('.sheet-head').getBoundingClientRect();
		const tabs = document.querySelector('section.column .tabs').getBoundingClientRect();
		const frame = document.querySelector('section.column iframe').getBoundingClientRect();
		const column = document.querySelector('section.column').getBoundingClientRect();
		return { under: tabs.top >= head.bottom - 1 && frame.top >= tabs.bottom - 1, width: Math.abs(tabs.width - column.width) < 1, at: `${head.bottom} ${tabs.top}-${tabs.bottom} ${frame.top}` };
	});
	say('the tabs are a row of their own under the switch, over the page', place.under && place.width, place.at);
	const marked = await lensOn();
	say('while a tab is on screen no lens is marked', marked.lens === null && !marked.thumb, JSON.stringify(marked));

	const second = await open(reader(PLAN), SPEC);
	const two = await row();
	say('a new document is added at the end and shown', second && two.names.length === 2 && two.on === 1, JSON.stringify(two));
	const cut = await tabNamed(1).locator('.name').evaluate((el) => ({ cut: el.scrollWidth > el.clientWidth, overflow: getComputedStyle(el).textOverflow }));
	say('a long title ends in an ellipsis', cut.cut && cut.overflow === 'ellipsis', JSON.stringify(cut));
	const named = await open(reader(SPEC), NOTES);
	const three = await row();
	say('the file name names a tab until the page says a title', named && three.names[2] === 'notas-soltas.md', three.names[2]);
	const again = await open(reader(NOTES), PLAN);
	const back = await row();
	say('a document already open shows its tab, and no new one comes', again && back.names.length === 3 && back.on === 0, JSON.stringify(back));
	await page.waitForTimeout(400);
	await page.screenshot({ path: `${OUT}/app-${name}-tabs.png` });

	await page.click('.sheet-head .switch button:has-text("Pendências")');
	const lens = await onSrc('/embed/pending?session=');
	const under = await row();
	const pendings = await lensOn();
	say('a lens shows over the tabs, which stay with none marked', lens && under.names.length === 3 && under.on === -1 && pendings.lens === 'Pendências', `${JSON.stringify(under)} ${JSON.stringify(pendings)}`);
	await page.waitForTimeout(400);
	await page.screenshot({ path: `${OUT}/app-${name}-tabs-lens.png` });
	await tabNamed(1).locator('.name').click();
	const picked = await onSrc(reader(SPEC));
	say('a click on a tab shows it', picked && (await row()).on === 1, JSON.stringify(await row()));

	await tabNamed(1).locator('.close').click();
	const right = await onSrc(reader(NOTES));
	const afterRight = await row();
	say('closing the tab on screen shows its right neighbour', right && afterRight.names.length === 2 && afterRight.on === 1, JSON.stringify(afterRight));
	await tabNamed(1).locator('.close').click();
	const left = await onSrc(reader(PLAN));
	const afterLeft = await row();
	say('with none to its right, its left one', left && afterLeft.names.length === 1 && afterLeft.on === 0, JSON.stringify(afterLeft));
	await tabNamed(0).locator('.close').click();
	const lensBack = await onSrc('/embed/pending?session=');
	const gone = await page.locator('section.column .tabs').count();
	say('the last tab closed gives the column back to the lens he was on before', lensBack && gone === 0 && (await lensOn()).lens === 'Pendências', `row ${gone}, ${JSON.stringify(await lensOn())}`);
	// Hoje left the switch on 24/11 (his ask that day: Panorama, Pendências and Terminal). The other
	// lens a closed tab gives back is the Terminal: a tab shown again over it, then closed.
	await open('/embed/pending?session=', NOTE_DOC);
	await page.click('.sheet-head .switch button:has-text("Terminal")');
	await tabNamed(0).locator('.name').click();
	await onSrc(reader(NOTE_DOC));
	await tabNamed(0).locator('.close').click();
	await page.waitForTimeout(300);
	const terminalBack = (await lensOn()).lens === 'Terminal' && (await page.locator('section.column .tabs').count()) === 0;
	say('a tab shown over the Terminal gives the Terminal back when it closes', terminalBack, JSON.stringify(await lensOn()));

	// Each session its own row, kept while the window lives; the one chosen comes back to the tab it showed.
	await page.click('.sheet-head .switch button:has-text("Pendências")');
	await open('/embed/pending?session=', PLAN);
	await page.click('.list .row[data-key="k3"] .pick');
	const other = await onSrc('/embed/pending?session=00000000-0000-4000-8000-000000000003');
	say('another session has its own row: none here', other && (await page.locator('section.column .tabs').count()) === 0);
	await page.click('.list .row[data-key="k2"] .pick');
	const kept = await onSrc(reader(PLAN));
	const keptRow = await row();
	say('coming back, the session has its tabs, with the one it showed', kept && keptRow.names.length === 1 && keptRow.on === 0, JSON.stringify(keptRow));

	// Many: they shrink as a browser's, then the row scrolls sideways, on one line.
	let from = reader(PLAN);
	const width = () => page.evaluate(() => [...document.querySelectorAll('section.column .tabs .tab')].map((t) => t.getBoundingClientRect().width));
	for (let i = 1; i <= 3; i++) {
		const path = `${DOCS}/rascunho-${i}.md`;
		await open(from, path);
		from = reader(path);
	}
	const shrunk = await width();
	const roomy = await page.evaluate(() => {
		const r = document.querySelector('section.column .tabs');
		return r.scrollWidth <= r.clientWidth + 1;
	});
	say('a few more tabs shrink before the row scrolls', roomy && shrunk.every((w) => w < 200 && w > 104), shrunk.map((w) => w.toFixed(0)).join(' '));
	for (let i = 4; i <= 11; i++) {
		const path = `${DOCS}/rascunho-${i}.md`;
		await open(from, path);
		from = reader(path);
	}
	await page.waitForTimeout(300);
	const many = await page.evaluate(() => {
		const r = document.querySelector('section.column .tabs');
		const box = r.getBoundingClientRect();
		const tabs = [...r.querySelectorAll('.tab')];
		const on = r.querySelector('.tab.on').getBoundingClientRect();
		return {
			count: tabs.length,
			scrolls: r.scrollWidth > r.clientWidth,
			oneLine: new Set(tabs.map((t) => Math.round(t.getBoundingClientRect().top))).size === 1,
			floor: Math.min(...tabs.map((t) => t.getBoundingClientRect().width)),
			inView: on.left >= box.left - 1 && on.right <= box.right + 1
		};
	});
	say('many tabs stop at their floor and the row scrolls sideways, on one line', many.count === 12 && many.scrolls && many.oneLine && Math.abs(many.floor - 104) < 1, JSON.stringify(many));
	say('the tab on screen stays in view', many.inView, JSON.stringify(many));
	await page.screenshot({ path: `${OUT}/app-${name}-tabs-many.png` });
	say('no page error with tabs', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

/** Chromium's measure of a page, after a collection: its JS heap in MB, and its DOM nodes. */
async function heap(page) {
	const cdp = await page.context().newCDPSession(page);
	await cdp.send('HeapProfiler.collectGarbage');
	await cdp.send('Performance.enable');
	const { metrics } = await cdp.send('Performance.getMetrics');
	await cdp.detach();
	const m = Object.fromEntries(metrics.map((x) => [x.name, x.value]));
	return `${(m.JSHeapUsedSize / 1048576).toFixed(1)} MB of JS heap, ${m.Nodes} DOM nodes`;
}

/**
 * On a page of its own, the duck-os up: the Terminal, the fourth lens (spec 2026-11-10). It is the
 * row's shell, drawn by the window, not a duck-os page: it opens at its xterm's size the first time
 * the row shows it, draws the screen the stub gives back, takes the keys, and is the lens the row
 * comes back to. In Chromium, the page's memory with no shell, with one open and with it closed.
 */
async function terminal(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({ content: `window.__duckosUp = true;${STUB}` });
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');
	const onSrc = (part) =>
		page
			.waitForFunction((p) => document.querySelector('section.column iframe')?.getAttribute('src')?.includes(p), part, { timeout: 5000 })
			.then(() => true, () => false);
	await onSrc('/embed/pending?session=');
	const opens = (key) => page.evaluate((k) => window.__calls.filter((c) => c.op === 'terminal_open' && c.key === k), key);
	const typed = (key) =>
		page.evaluate((k) => window.__calls.filter((c) => c.op === 'terminal_input' && c.key === k).map((c) => atob(c.data)).join(''), key);
	const shown = 'section.shell .host.shown';
	/** The text of the chosen row's shell, as its DOM rows draw it. */
	const shellText = () => page.evaluate((sel) => document.querySelector(`${sel} .xterm-rows`)?.textContent ?? null, shown);
	const shows = (text) =>
		page
			.waitForFunction(([sel, t]) => document.querySelector(`${sel} .xterm-rows`)?.textContent.includes(t), [shown, text], { timeout: 5000 })
			.then(() => true, () => false);
	const lensOn = () => page.evaluate(() => document.querySelector('.sheet-head .switch button.on')?.textContent.trim() ?? null);
	say('a row that never showed its Terminal has no shell', (await opens('k2')).length === 0, JSON.stringify(await opens('k2')));
	await page.waitForTimeout(500);
	const noShell = name === 'chromium' ? await heap(page) : null;

	await page.click('.sheet-head .switch button:has-text("Terminal")');
	say('the Terminal draws the screen of the row\'s shell', await shows('canteiros'), await shellText());
	const asked = await opens('k2');
	say('the row\'s shell opens once, at its xterm\'s size', asked.length === 1 && asked[0].cols > 0 && asked[0].rows > 0, JSON.stringify(asked));
	const pane = await page.evaluate(() => ({
		shell: getComputedStyle(document.querySelector('section.column .shell-pane')).visibility,
		lens: document.querySelector('.sheet-head .switch button.on')?.textContent.trim()
	}));
	say('the shell is on screen, with Terminal marked in the switch', pane.shell === 'visible' && pane.lens === 'Terminal', JSON.stringify(pane));
	const under = await thumbUnder(page);
	say('the thumb lies over the Terminal', !under, under);
	const keys = await page
		.waitForFunction(() => !!document.activeElement?.closest('section.shell') && document.activeElement.classList.contains('xterm-helper-textarea'), null, { timeout: 3000 })
		.then(() => true, () => false);
	say('the Terminal takes the keys', keys, await page.evaluate(() => document.activeElement?.className ?? 'none'));
	const sessionInputs = () => page.evaluate(() => window.__calls.filter((c) => c.op === 'input').length);
	const before = await sessionInputs();
	await page.keyboard.type('pwd');
	const echoed = await shows('pwd');
	say('what he types goes to the row\'s shell, and none of it to the session', (await typed('k2')) === 'pwd' && (await sessionInputs()) === before && echoed, JSON.stringify(await typed('k2')));
	await page.waitForTimeout(500);
	await page.screenshot({ path: `${OUT}/app-${name}-terminal.png` });
	const oneShell = name === 'chromium' ? await heap(page) : null;

	await page.click('.list .row[data-key="k3"] .pick');
	const other = await onSrc('/embed/pending?session=00000000-0000-4000-8000-000000000003');
	say('a row that left no Terminal comes back to its Pendências, and no shell opens for it', other && (await lensOn()) === 'Pendências' && (await opens('k3')).length === 0, `${await lensOn()} ${JSON.stringify(await opens('k3'))}`);
	await page.click('.list .row[data-key="k2"] .pick');
	const back = await page
		.waitForFunction(() => document.querySelector('.sheet-head .switch button.on')?.textContent.trim() === 'Terminal', null, { timeout: 3000 })
		.then(() => true, () => false);
	say('the row comes back to its Terminal, with the same shell', back && (await shows('pwd')) && (await opens('k2')).length === 1, `${await lensOn()} ${(await opens('k2')).length} opens`);

	// The shell exits (he typed exit): argosd's list says so, the pane says it, and his next key opens another.
	await page.evaluate(() => {
		window.__sessions.find((s) => s.key === 'k2').terminal = { open: false, busy: false };
		window.__publish();
	});
	const closed = await page
		.waitForFunction(() => document.querySelector('section.shell .said')?.textContent.trim() === 'O terminal fechou. Uma tecla abre outro.', null, { timeout: 3000 })
		.then(() => true, () => false);
	say('a shell that closed says so', closed, await page.evaluate(() => document.querySelector('section.shell .said')?.textContent.trim() ?? 'nothing said'));
	await page.waitForTimeout(500);
	const closedShell = name === 'chromium' ? await heap(page) : null;
	await page.click(shown);
	await page.keyboard.press('a');
	const again = await page
		.waitForFunction(() => window.__calls.filter((c) => c.op === 'terminal_open' && c.key === 'k2').length === 2, null, { timeout: 3000 })
		.then(() => true, () => false);
	const said = await page
		.waitForFunction(() => !document.querySelector('section.shell .said'), null, { timeout: 3000 })
		.then(() => true, () => false);
	say('his next key opens another shell, and goes nowhere itself', again && said && (await typed('k2')) === 'pwd', `${(await opens('k2')).length} opens, typed ${JSON.stringify(await typed('k2'))}`);
	if (noShell) console.log(`mem  ${name} the page with no shell: ${noShell}; with one shell open: ${oneShell}; with that shell closed: ${closedShell}`);
	say('no page error with the Terminal', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

// An answer with one command alone in its paragraph, in a color as Claude Code paints inline code (invented).
const TAKE_SCREEN = '⏺ Para rodar a suíte da horta:\r\n\r\n  \x1b[38;5;153mmake test\x1b[39m\r\n\r\n';

/**
 * On a page of its own, the duck-os up: the terminal's word of a command in an answer (slice C).
 * With the column there it shows beside copiar; a click shows the row's Terminal and places the
 * line at its shell's prompt, once and with no Enter, read back from the stub's shell, and the
 * shell takes the keys.
 */
async function takeToShell(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	// The row, by what it is and not by its name: the first of the stub's rail list (no central, on
	// its plate) with a terminal and at rest, since the pieces wait while a session works.
	const takeRow = `window.__takeRow = () => window.__sessions.find((s) => s.terminal && !s.central && s.open && s.activity !== 'working');`;
	await page.addInitScript({
		content: `window.__duckosUp = true; ${takeRow} window.__screenOf = (s) => (s.key === window.__takeRow()?.key ? ${JSON.stringify(TAKE_SCREEN)} : null);${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	const key = await page.evaluate(() => window.__takeRow()?.key ?? null);
	say('the stub has a row at rest with a terminal', key !== null, String(key));
	await page.click(`.list .row[data-key="${key}"] .pick`);
	const word = 'section.terminal.takes .host.shown .piece-command .copy.take';
	const shows = await page.waitForSelector(word, { state: 'visible', timeout: 10000 }).then(() => true, () => false);
	say('with the column there, a command has the word terminal beside copiar', shows, await page.evaluate(() => document.querySelector('section.terminal')?.className ?? 'no terminal'));
	await page.screenshot({ path: `${OUT}/app-${name}-take.png` });
	await page.click(word);
	const placed = await page
		.waitForFunction(() => window.__placed.length > 0, null, { timeout: 8000 })
		.then(() => true, () => false);
	const calls = await page.evaluate(() => window.__calls.filter((c) => c.op === 'terminal_place'));
	say('a click places the command once, as the button was built', placed && calls.length === 1 && calls[0].key === key && calls[0].text === 'make test', JSON.stringify(calls));
	const back = await page
		.waitForFunction(() => document.querySelector('section.shell .host.shown .xterm-rows')?.textContent.includes('make test'), null, { timeout: 5000 })
		.then(() => true, () => false);
	const lens = await page.evaluate(() => document.querySelector('.sheet-head .switch button.on')?.textContent.trim() ?? null);
	say('the line is read back at the prompt of the row\'s shell, on the Terminal', back && lens === 'Terminal', `${lens} ${JSON.stringify(await page.evaluate(() => window.__placed))}`);
	const keys = await page
		.waitForFunction(() => !!document.activeElement?.closest('section.shell') && document.activeElement.classList.contains('xterm-helper-textarea'), null, { timeout: 3000 })
		.then(() => true, () => false);
	say('the shell takes the keys once the line is there', keys, await page.evaluate(() => document.activeElement?.className ?? 'none'));
	const typed = await page.evaluate(() => window.__calls.filter((c) => c.op === 'terminal_input' || c.op === 'input').map((c) => atob(c.data)));
	say('nothing runs: no Enter went to the shell or the session', typed.every((d) => !d.includes('\r')), JSON.stringify(typed));
	await page.waitForTimeout(400);
	await page.screenshot({ path: `${OUT}/app-${name}-taken.png` });
	say('no page error with the terminal word', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

/**
 * On a page of its own: a stopped session whose screen is the recorded Claude Code, so its pieces
 * are painted (spec 2026-11-04). Captures as it is, with a selection over the callout, and after the
 * width changed; where the terminal has DOM rows, no decoration sits on a row that is no piece.
 */
async function pieces(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.addInitScript({
		content: `window.__duckosUp = false; window.__screenOf = (s) => (s.name === 'forja' ? ${JSON.stringify(PIECES_SCREEN)} : null);${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	// Since #108 (24/11), a Mac with no duck-os shows the Argos's own Pendências in the column, so the
	// terminal is narrower than the one this screen was recorded on (the whole width), and the answer
	// would wrap where Claude Code did not. The window grows by the column before the session opens.
	await page.waitForSelector('section.column', { timeout: 8000 }).catch(() => null);
	const column = await page.locator('section.column').boundingBox();
	if (column) {
		await page.setViewportSize({ width: viewport.width + Math.ceil(column.width), height: viewport.height });
		await page.waitForTimeout(600);
	}
	await page.click('.list .row[data-key="k4"] .pick');
	const shown = 'section.terminal .host.shown .xterm-screen';
	// Painted in place (slices 0 and 2) or drawn over their rows (slices 1, 3 and 4).
	const drawn = () => page.locator(`${shown} .xterm-decoration, ${shown} .pieces-overlay-item`).count();
	const painted = await page
		.waitForFunction(
			(sel) => document.querySelectorAll(`${sel} .xterm-decoration, ${sel} .pieces-overlay-item`).length >= 4,
			shown,
			{ timeout: 10000 }
		)
		.then(() => true, () => false);
	say('the recorded pieces are painted', painted, `${await drawn()} decorations and drawings`);
	// The WebGL glyphs come a moment after the decorations.
	await page.waitForTimeout(800);
	await page.screenshot({ path: `${OUT}/pieces-${name}.png` });
	// Every decoration on a row whose text belongs to a piece, where the rows are in the DOM.
	const offRows = () =>
		page.evaluate((sel) => {
			const screen = document.querySelector(sel);
			const rows = screen?.querySelectorAll('.xterm-rows > div');
			if (!screen || !rows?.length) return null;
			const box = screen.getBoundingClientRect();
			const height = box.height / rows.length;
			const piece = /▎|\[(feito|aberto|bloqueado)\]|·/;
			return [...screen.querySelectorAll('.xterm-decoration')].filter((d) => {
				const r = d.getBoundingClientRect();
				if (r.height === 0) return false;
				const row = Math.round((r.top - box.top) / height);
				return !piece.test(rows[row]?.textContent ?? '');
			}).length;
		}, shown);
	const before = await offRows();
	say('no decoration on a row that is no piece', before === null || before === 0, before === null ? 'canvas rows: not checked' : String(before));
	const box = await page.locator(shown).boundingBox();
	// A drag over the first rows, where the recorded callout sits: the selection shows over it.
	if (box) {
		await page.mouse.move(box.x + 30, box.y + 10);
		await page.mouse.down();
		await page.mouse.move(box.x + 600, box.y + 130, { steps: 5 });
		await page.mouse.up();
	}
	await page.waitForTimeout(800);
	await page.screenshot({ path: `${OUT}/pieces-${name}-selection.png` });
	await figures(page, shown, say);
	await prose(page, shown, say);
	await page.setViewportSize({ width: 1300, height: 960 });
	await page.waitForTimeout(1200);
	const after = await offRows();
	say('after the width changed, no decoration on a row that is no piece', after === null || after === 0, after === null ? 'canvas rows: not checked' : String(after));
	const again = await page
		.waitForFunction((sel) => document.querySelectorAll(`${sel} .xterm-decoration`).length >= 4, shown, { timeout: 5000 })
		.then(() => true, () => false);
	say('after the width changed, the pieces are painted again', again, String(await drawn()));
	await page.waitForTimeout(800);
	await page.screenshot({ path: `${OUT}/pieces-${name}-narrow.png` });
	say('no page error with pieces', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

/**
 * On a page of its own: a seal whose text took three rows of the terminal and needs two lines of its
 * own letters (05/11). Its text sits in the middle of its rows, and its word stands on the first line.
 */
async function sealMiddle(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.addInitScript({
		content: `window.__duckosUp = false; window.__screenOf = (s) => (s.name === 'forja' ? '\\u23fa Uma resposta curta.\\r\\n' : null);${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load' });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k4"] .pick');
	const shown = 'section.terminal .host.shown .xterm-screen';
	await page.waitForTimeout(800);
	// Words as wide as a line and a half of the seal's letters, in three rows of the terminal.
	const rows = await page.evaluate(async (sel) => {
		const screen = document.querySelector(sel);
		const cols = [...window.__calls].reverse().find((c) => c.key === 'k4' && c.cols)?.cols;
		if (!screen || !cols) return null;
		const cell = screen.clientWidth / cols;
		// The text's width in a drawn seal: the screen less its margin, the seal and the gap (app.scss).
		const width = screen.clientWidth - 2 * cell - 84 - 12;
		const probe = document.createElement('span');
		probe.style.cssText = 'position:absolute;visibility:hidden;white-space:nowrap;font-family:var(--read);font-size:16.5px';
		probe.textContent = 'o selo';
		document.body.append(probe);
		probe.getBoundingClientRect();
		await document.fonts.ready;
		const words = 'o selo de teste fica no meio das suas linhas quando a letra da leitura pede menos linhas que o terminal'.split(' ');
		const said = [];
		while (probe.getBoundingClientRect().width < width * 1.5) {
			said.push(words[said.length % words.length]);
			probe.textContent = said.join(' ');
		}
		probe.remove();
		const third = Math.ceil(said.length / 3);
		const parts = [said.slice(0, third), said.slice(third, 2 * third), said.slice(2 * third)].map((p) => p.join(' '));
		const lines = [`  - [aberto] ${parts[0]}`, `    ${parts[1]}`, `    ${parts[2]}`];
		return lines.every((l) => l.length <= cols) ? lines : null;
	}, shown);
	if (rows) {
		const bytes = `\r\n${rows.join('\r\n')}\r\n\r\n`;
		await page.evaluate((data) => window.__push({ kind: 'output', key: 'k4', data: btoa(unescape(encodeURIComponent(data))) }), bytes);
	}
	await page.waitForSelector(`${shown} .piece-seal .seal-i`, { timeout: 5000 }).catch(() => null);
	await page.waitForTimeout(400);
	const m = await page.evaluate((sel) => {
		const item = document.querySelector(`${sel} .piece-seal .seal-i`);
		const inner = item?.querySelector('.in');
		const word = item?.querySelector('.seal');
		if (!item || !inner || !word) return null;
		const row = parseFloat(getComputedStyle(item).lineHeight);
		const [a, b, w] = [item, inner, word].map((el) => el.getBoundingClientRect());
		const r = (n) => Math.round(n * 10) / 10;
		return { rows: r(a.height / row), lines: r(b.height / row), above: r(b.top - a.top), below: r(a.bottom - b.bottom), word: r(w.top + w.height / 2 - b.top), row: r(row) };
	}, shown);
	const two = !!m && Math.round(m.rows) === 3 && Math.round(m.lines) === 2;
	say('a seal of two lines over three rows has its text in the middle of them', two && Math.abs(m.above - m.below) <= 2, rows ? JSON.stringify(m) : 'no rows fit');
	say('and its word stands on the first line of its text', two && m.word > 0 && m.word < m.row, JSON.stringify(m));
	await page.screenshot({ path: `${OUT}/pieces-${name}-seal-middle.png` });
	// Text taller than its rows still starts at its first row: it never covers the row above.
	const tall = await page.evaluate((sel) => {
		const item = document.querySelector(`${sel} .piece-seal .seal-i`);
		const inner = item?.querySelector('.in');
		const text = item?.querySelector('.text');
		if (!item || !inner || !text) return null;
		text.style.fontSize = '48px';
		const [a, b] = [item, inner].map((el) => el.getBoundingClientRect());
		text.style.fontSize = '';
		return { taller: b.height > a.height, above: Math.round((b.top - a.top) * 10) / 10 };
	}, shown);
	say('a seal taller than its rows starts at its first row', !!tall?.taller && Math.abs(tall.above) <= 0.5, JSON.stringify(tall));
	say('no page error with a seal in the middle', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

/**
 * The recorded tables and charts (slice 3): drawn over their rows, a drag inside a table marks its
 * text in the piece's own highlight and a copy writes it, the keys stay with the terminal, and a
 * Cmd+click on a path in a cell opens it.
 */
async function figures(page, shown, say) {
	const box = await page.locator(shown).boundingBox();
	const count = (cls) => page.locator(`${shown} .pieces-overlay-item.${cls}`).count();
	// A drawing is made the first time it shows: scroll up through the recorded answer.
	for (let i = 0; i < 40 && (await count('piece-table')) < 3; i++) {
		await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
		await page.mouse.wheel(0, -120);
		await page.waitForTimeout(120);
	}
	say('the recorded tables and charts are drawn', (await count('piece-table')) === 3 && (await count('piece-chart')) === 2,
		`${await count('piece-table')} tables, ${await count('piece-chart')} charts`);
	// A part of a drawing whole inside the terminal's screen, scrolling to it: visible to Playwright
	// is not enough, since the layer clips a drawing at the screen's edge.
	const onScreen = async (part) => {
		for (let i = 0; i < 30; i++) {
			const at = await part.boundingBox();
			if (at && at.y >= box.y && at.y + at.height <= box.y + box.height) return at;
			await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
			await page.mouse.wheel(0, !at || at.y < box.y ? -60 : 60);
			await page.waitForTimeout(120);
		}
		return null;
	};
	// The comparison's cell "R$ 40 por mês".
	const cell = page.locator(`${shown} .piece-table td`, { hasText: 'R$ 40 por mês' }).first();
	const c = await onScreen(cell);
	const marked = () =>
		page.evaluate(() => {
			const h = globalThis.CSS?.highlights?.get('piece-selection');
			return h ? [...h].map((r) => r.toString()).join('') : null;
		});
	if (c) {
		await page.mouse.move(c.x + 4, c.y + c.height / 2);
		await page.mouse.down();
		await page.mouse.move(c.x + c.width - 4, c.y + c.height / 2, { steps: 6 });
		await page.mouse.up();
	}
	const text = await marked();
	const copied = await page.evaluate(() => {
		const data = new DataTransfer();
		const e = new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true });
		(document.activeElement ?? document.body).dispatchEvent(e);
		return data.getData('text/plain');
	});
	say('a drag inside a table marks its text and copy writes it', !!text && text.includes('40 por m') && copied === text.trim(),
		`marked ${JSON.stringify(text)}, copied ${JSON.stringify(copied)}`);
	say('the keyboard stays with the terminal after the drag',
		await page.evaluate(() => document.activeElement?.classList.contains('xterm-helper-textarea') ?? false),
		await page.evaluate(() => document.activeElement?.className ?? 'none'));
	const table = page.locator(`${shown} .piece-table`, { hasText: 'Hetzner' }).first();
	const t = await table.boundingBox();
	if (c && t) {
		await page.mouse.move(c.x + 4, c.y + c.height / 2);
		await page.mouse.down();
		await page.mouse.move(t.x + t.width / 2, t.y + t.height + 120, { steps: 6 });
		await page.mouse.up();
	}
	const leaving = await marked();
	const inside = await table.textContent();
	say('a selection that leaves the table stops at its edge', !!leaving && (inside ?? '').includes(leaving.replace(/\s+$/, '')),
		JSON.stringify(leaving));
	const rows = await page.evaluate(() => {
		const data = new DataTransfer();
		(document.activeElement ?? document.body).dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }));
		return data.getData('text/plain');
	});
	say('a copy of rows keeps a tab between cells and a line between rows', rows.includes('mês\tR$ 30') && rows.includes('\nDisco\t'), JSON.stringify(rows));
	const copyNow = () =>
		page.evaluate(() => {
			const data = new DataTransfer();
			(document.activeElement ?? document.body).dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }));
			return data.getData('text/plain');
		});
	const drag = async (a, b) => {
		await page.mouse.move(a.x, a.y);
		await page.mouse.down();
		await page.mouse.move(b.x, b.y, { steps: 6 });
		await page.mouse.up();
	};
	const td = (text) => page.locator(`${shown} .piece-table td`, { hasText: text }).first().boundingBox();
	const next = await td('R$ 30 por mês');
	if (c && next) await drag({ x: c.x + 4, y: c.y + c.height / 2 }, { x: next.x + next.width - 4, y: next.y + next.height / 2 });
	const across = await copyNow();
	say('a copy across the cells of one row keeps a tab between them', across === 'R$ 40 por mês\tR$ 30 por mês', JSON.stringify(across));
	await page.evaluate(() => document.activeElement?.blur?.());
	if (c) await drag({ x: c.x + 4, y: c.y + c.height / 2 }, { x: c.x + c.width - 4, y: c.y + c.height / 2 });
	say('a drag in a drawing gives the keyboard to the terminal',
		await page.evaluate(() => document.activeElement?.classList.contains('xterm-helper-textarea') ?? false),
		await page.evaluate(() => document.activeElement?.className ?? 'none'));
	const outside = await page.evaluate(() => {
		const input = document.createElement('input');
		input.value = 'um nome';
		document.body.append(input);
		input.focus();
		input.select();
		const data = new DataTransfer();
		input.dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }));
		input.remove();
		return data.getData('text/plain');
	});
	say('a copy from outside the terminal is not taken by a mark', outside === '', JSON.stringify(outside));
	const last = await td('160 GB');
	if (last && t) await drag({ x: last.x + last.width - 4, y: last.y + last.height / 2 }, { x: t.x + 10, y: t.y - 40 });
	const whole = await copyNow();
	say('a copy of the whole table keeps its empty head cell', whole.startsWith('\tOVH\tHetzner\n') && whole.endsWith('\t160 GB'), JSON.stringify(whole));
	const b = await onScreen(page.locator(`${shown} .piece-chart .bar-i`, { hasText: 'interface' }).first());
	if (b) await drag({ x: b.x + 1, y: b.y + b.height / 2 }, { x: b.x + b.width - 2, y: b.y + b.height / 2 });
	const barText = await copyNow();
	say('a copy across a bar keeps its label and its value apart', barText === 'interface\t395', JSON.stringify(barText));
	await page.mouse.click(box.x + 10, box.y + box.height - 10);
	const p = await onScreen(page.locator(`${shown} .piece-table td`, { hasText: 'monca-app' }).first());
	const before = await page.evaluate(() => window.__calls.length);
	if (p) {
		await page.keyboard.down(await linkMod(page));
		await page.mouse.click(p.x + 40, p.y + p.height / 2);
		await page.keyboard.up(await linkMod(page));
	}
	await page.waitForTimeout(300);
	const opened = await page.evaluate((n) => window.__calls.slice(n).filter((c) => c.op === 'open_link'), before);
	say('Cmd+click on a path in a cell opens it', opened.some((o) => JSON.stringify(o.link).includes('monca-app')), JSON.stringify(opened));
	await page.screenshot({ path: `${OUT}/pieces-figures.png` });
	// Back to the end, where the checks after this one look.
	for (let i = 0; i < 60; i++) await page.mouse.wheel(0, 240);
	await page.waitForTimeout(300);
}

/**
 * The reading pieces of slice 4: drawn over their rows, none taller than its room, a timeline row
 * copied as he reads it, the copy button of a drawn Para você, and Cmd+click inside a callout.
 */
async function prose(page, shown, say) {
	const box = await page.locator(shown).boundingBox();
	const KINDS = ['timeline', 'seal', 'strip', 'callout', 'state'];
	const wheel = async (dy) => {
		await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
		await page.mouse.wheel(0, dy);
		await page.waitForTimeout(90);
	};
	const overflowing = () =>
		page.evaluate((kinds) => {
			const out = [];
			for (const k of kinds)
				for (const el of document.querySelectorAll(`.pieces-overlay-item.piece-${k}`)) {
					if (el.style.display === 'none') continue;
					for (const part of [el, el.firstElementChild])
						if (part && part.scrollHeight > part.clientHeight + 1) out.push(`${k} ${el.querySelector('.lbl')?.textContent ?? ''} ${part.scrollHeight}>${part.clientHeight}`.replace('  ', ' '));
				}
			return out;
		}, KINDS);
	// A drawing is made the first time it shows: from the top of the answer down to its end.
	for (let i = 0; i < 80; i++) await wheel(-240);
	const over = new Set();
	for (let i = 0; i < 80; i++) {
		for (const o of await overflowing()) over.add(o);
		await wheel(60);
	}
	const counts = {};
	for (const k of KINDS) counts[k] = await page.locator(`${shown} .pieces-overlay-item.piece-${k}`).count();
	say('the recorded timeline, seals, strip, callouts and Estado are drawn',
		JSON.stringify(counts) === JSON.stringify({ timeline: 1, seal: 1, strip: 1, callout: 6, state: 1 }), JSON.stringify(counts));
	say('no drawing of a reading piece is taller than its rows and room', over.size === 0, [...over].join(', '));
	// A drawing off the screen has no box, so no way to say where it is: from the top down until it
	// shows, then by how far it is, as each engine scrolls its own amount per wheel.
	const onScreen = async (part) => {
		if (!(await part.boundingBox())) {
			for (let i = 0; i < 80; i++) await wheel(-240);
			for (let i = 0; i < 120 && !(await part.boundingBox()); i++) await wheel(120);
		}
		for (let i = 0; i < 20; i++) {
			const at = await part.boundingBox();
			if (!at) return null;
			if (at.y >= box.y && at.y + at.height <= box.y + box.height) return at;
			await wheel(at.y < box.y ? at.y - box.y - 40 : at.y + at.height - box.y - box.height + 40);
		}
		return null;
	};
	const row = await onScreen(page.locator(`${shown} .piece-timeline .tl-i`).first());
	if (row) {
		await page.mouse.move(row.x + 2, row.y + row.height / 2);
		await page.mouse.down();
		await page.mouse.move(row.x + row.width - 2, row.y + row.height / 2, { steps: 6 });
		await page.mouse.up();
	}
	const copied = await page.evaluate(() => {
		const data = new DataTransfer();
		(document.activeElement ?? document.body).dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }));
		return data.getData('text/plain');
	});
	const markedRow = await page.evaluate(() => {
		const h = globalThis.CSS?.highlights?.get('piece-selection');
		return h ? [...h].map((r) => r.toString()).join('') : null;
	});
	say('a drag over a timeline row copies it as he reads it', copied === '10:37 a primeira coisa aconteceu',
		`${JSON.stringify(copied)}, marked ${JSON.stringify(markedRow)}, row ${row ? `${Math.round(row.y)}+${Math.round(row.height)} in ${Math.round(box.y)}+${Math.round(box.height)}` : 'not on screen'}`);
	const copyNow = () =>
		page.evaluate(() => {
			const data = new DataTransfer();
			(document.activeElement ?? document.body).dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }));
			return data.getData('text/plain');
		});
	const dragOver = async (from, to) => {
		await page.mouse.move(from.x, from.y);
		await page.mouse.down();
		await page.mouse.move(to.x, to.y, { steps: 6 });
		await page.mouse.up();
	};
	// Across the list of seals, one drawing (05/11): every item, its word and its text, a line each.
	const seals = page.locator(`${shown} .piece-seal`).first();
	const firstWord = await onScreen(seals.locator('.seal').first());
	const sealsBox = await seals.boundingBox();
	if (firstWord && sealsBox) await dragOver({ x: firstWord.x + 1, y: firstWord.y + firstWord.height / 2 }, { x: sealsBox.x + sealsBox.width + 20, y: sealsBox.y + sealsBox.height + 20 });
	const sealsText = await copyNow();
	say('a drag across the seals copies every one, a line each',
		sealsText === 'feito a primeira coisa\naberto a segunda coisa\nbloqueado a terceira coisa\naberto Merge do PR: espera você, com texto bastante para quebrar numa segunda linha do terminal de teste de cento e dez colunas',
		JSON.stringify(sealsText));
	// Across a whole drawn callout: its label, title and command, one per line, no button.
	const hub = page.locator(`${shown} .piece-callout`, { hasText: 'mcp-hub' }).first();
	const label = await onScreen(hub.locator('.lbl'));
	const hubBox = await hub.boundingBox();
	if (label && hubBox) await dragOver({ x: label.x + 1, y: label.y + label.height / 2 }, { x: hubBox.x + hubBox.width + 20, y: hubBox.y + hubBox.height + 20 });
	const calloutText = await copyNow();
	say('a copy across a drawn callout gives its label, title and command, a line each',
		calloutText === 'Para você\nReiniciar o hub do MCP.\nmake -C ~/workspace/infra/mcp-hub restart', JSON.stringify(calloutText));
	// Across the strip: its parts as he wrote them.
	const values = page.locator(`${shown} .piece-strip b`);
	const one = await onScreen(values.nth(0));
	const two = one && (await page.locator(`${shown} .piece-strip span`).nth(1).boundingBox());
	if (one && two) await dragOver({ x: one.x + 1, y: one.y + one.height / 2 }, { x: two.x + two.width - 1, y: two.y + two.height / 2 });
	const stripText = await copyNow();
	say('a copy across the strip keeps its parts as written', stripText === '1609 testes · 3,5 s de suíte', JSON.stringify(stripText));
	// Across Estado: its label, word and fields, as one line.
	const state = page.locator(`${shown} .piece-state .state-line`).first();
	const k = await onScreen(state.locator('.k'));
	const line = k && (await state.boundingBox());
	if (k && line) await dragOver({ x: k.x + 1, y: k.y + k.height / 2 }, { x: line.x + line.width + 20, y: k.y + k.height / 2 });
	const stateText = await copyNow();
	say('a copy across Estado gives it as one line', stateText === 'Estado esperando frente: teste · próximo: nada · espera: ele · prova: vi', JSON.stringify(stateText));
	await page.evaluate(() => {
		window.__copied = null;
		Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t) => void (window.__copied = t) } });
	});
	const callout = page.locator(`${shown} .piece-callout`, { hasText: 'mcp-hub' }).first();
	// Since #45 (11/11) the word "terminal" sits before "copiar" with the classes `copy act take`: the
	// copy button is the one that is no act.
	const button = await onScreen(callout.locator('button.copy:not(.act)'));
	if (button) await page.mouse.click(button.x + button.width / 2, button.y + button.height / 2);
	await page.waitForTimeout(200);
	say('the copy button of a drawn Para você writes its command whole',
		(await page.evaluate(() => window.__copied)) === 'make -C ~/workspace/infra/mcp-hub restart', JSON.stringify(await page.evaluate(() => window.__copied)));
	say('the keys stay with the terminal after the copy button',
		await page.evaluate(() => document.activeElement?.classList.contains('xterm-helper-textarea') ?? false),
		await page.evaluate(() => document.activeElement?.className ?? 'none'));
	const path = await onScreen(callout.locator('.w-path').first());
	const before = await page.evaluate(() => window.__calls.length);
	if (path) {
		await page.keyboard.down(await linkMod(page));
		await page.mouse.click(path.x + 20, path.y + path.height / 2);
		await page.keyboard.up(await linkMod(page));
	}
	await page.waitForTimeout(300);
	const opened = await page.evaluate((n) => window.__calls.slice(n).filter((c) => c.op === 'open_link'), before);
	say('Cmd+click on a path inside a drawn callout opens it', opened.some((o) => JSON.stringify(o.link).includes('infra/mcp-hub')), JSON.stringify(opened));
	await page.screenshot({ path: `${OUT}/pieces-prose.png` });
	for (let i = 0; i < 60; i++) await page.mouse.wheel(0, 240);
	await page.waitForTimeout(300);
}

// The company map (slice 3.5, part D), beside the sample he approved on 22/11. The company, the rail
// and every line are invented; `company-map-sample.html` is the approved sample's own style with the
// same invented company. One difference is meant: a bench session is no task, and says no "tarefa".
const COMPANY_SAMPLE = 'file:///harness/company-map-sample.html';
const COMPANY_RAIL = `(session) => [
	session({ number: 1, name: 'central', central: true, activity: 'working' }),
	session({ number: 2, name: 'horta-loja' }),
	session({ number: 3, name: 'canteiro-de-ervas' }),
	session({ number: 4, name: 'rega-automatica' }),
	session({ number: 5, name: 'fornada-de-domingo' }),
	session({ number: 6, name: 'massa-madre', activity: 'working' }),
	session({ number: 7, name: 'balcao-inventado' }),
	session({ number: 8, name: 'revisao-inventada' }),
	session({ number: 9, name: 'estudo-de-solo', activity: 'working' })
]`;
const COMPANY_OF = `(profile) => {
	if (profile !== 'workspace') return null;
	const post = (name, role, label, holder = null, tasks = []) => ({ name, role, label, holder, tasks });
	const ago = (minutes) => Math.floor(Date.now() / 1000) - minutes * 60;
	const line = (word, at, front, next = null, wait = null) => ({ word, front, next, wait, at: ago(at) });
	return {
		company: {
			sectors: [
				{ id: 'horta', label: 'horta', sessions: 3, waiting: 1, stuck: 0, to_hire: 3, posts: [
					post('horta-chefe', 'chefe', 'chefe'),
					post('horta-codigo', 'codigo', 'código', null, ['k3', 'k4']),
					post('horta-loja', 'loja', 'loja', 'k2'),
					post('horta-conteudo', 'conteudo', 'conteúdo')
				] },
				{ id: 'padaria', label: 'padaria', sessions: 2, waiting: 0, stuck: 1, to_hire: 3, posts: [
					post('padaria-chefe', 'chefe', 'chefe'),
					post('padaria-forno', 'forno', 'forno', null, ['k5', 'k6']),
					post('padaria-entregas', 'entregas', 'entregas')
				] }
			],
			services: [post('balcao-inventado', 'servico', 'balcão', 'k7'), post('revisao-inventada', 'servico', 'revisão', 'k8')],
			bench: ['k1', 'k9'],
			waiting: ['k3', 'k7'],
			stuck: ['k5'],
			done: ['k4']
		},
		lines: {
			k2: line('andando', 4, 'banca de sábado', 'a lista de preços'),
			k3: line('esperando', 12, 'canteiro de ervas', 'a resposta dele sobre o adubo', 'ele'),
			k4: line('feito', 40, 'rega automática'),
			k6: line('esperando', 7, 'fermento novo', 'o sim da central', 'central'),
			k7: line('esperando', 25, 'pedido de sementes', 'ele escolher o fornecedor', 'ele'),
			k8: line('livre', 180, 'revisões'),
			k9: line('andando', 2, 'análise do solo', 'medir o canteiro 3')
		}
	};
}`;

/** On a page of its own: the map over the window, its colors, its way back, and nothing of a terminal touched. */
async function companyMap(browser, name, say) {
	const tall = { width: 1680, height: 1100 };
	const mock = await browser.newPage({ viewport: tall, deviceScaleFactor: 1 });
	await mock.goto(COMPANY_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(600);
	await mock.screenshot({ path: `${OUT}/mock-${name}-company-map.png` });
	await mock.close();

	const page = await browser.newPage({ viewport: tall, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__rail = ${COMPANY_RAIL}; window.__companyOf = ${COMPANY_OF};${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.waitForSelector('.company-switch', { timeout: 15000 });
	await page.click('.list .row[data-key="k3"] .pick');
	await page.waitForTimeout(600);
	const state = () =>
		page.evaluate(() => ({
			xterms: document.querySelectorAll('.xterm-screen').length,
			sized: window.__calls.filter((c) => c.op === 'resize' || c.op === 'terminal_resize').length,
			inert: document.querySelector('.window').hasAttribute('inert'),
			chosen: document.querySelector('.rail .chosen')?.dataset.key ?? null,
			map: document.querySelector('.company-map') !== null
		}));
	const before = await state();
	// His yes of 24/11: the Central rail lists no task of a post, unless it waits on him or is the
	// session on screen; the Empresa view lists them all. The stuck task k5 is left out too.
	const listed = () => page.evaluate(() => [...document.querySelectorAll('.rail .list .row[data-key]')].map((r) => r.dataset.key));
	const central = await listed();
	const railBox = await page.evaluate(() => {
		const r = document.querySelector('.rail').getBoundingClientRect();
		return { x: r.x, y: r.y, width: r.width, height: r.height };
	});
	await page.screenshot({ path: `${OUT}/app-${name}-company-rail-central.png`, clip: railBox });
	await page.click('.company-switch button[aria-pressed="false"]');
	await page.waitForTimeout(300);
	const company = await listed();
	await page.screenshot({ path: `${OUT}/app-${name}-company-rail-empresa.png`, clip: railBox });
	await page.click('.company-switch button[aria-pressed="false"]');
	await page.waitForTimeout(300);
	say(
		'the Central rail leaves out the tasks that need nothing of him, and the Empresa view lists every session',
		central.join() === 'k2,k3,k7,k8,k9' && ['k2', 'k3', 'k4', 'k5', 'k6', 'k7', 'k8', 'k9'].every((k) => company.includes(k)),
		JSON.stringify({ central, company })
	);
	await page.keyboard.press(await chord(page, 'Meta+Shift+M'));
	await page.waitForSelector('.company-map', { state: 'visible' });
	await page.waitForTimeout(500);
	const drawn = await page.evaluate(() => {
		const map = document.querySelector('.company-map');
		const has = (key, tone) => map.querySelector(`[data-key="${key}"]`)?.classList.contains(tone) ?? false;
		const text = (key) => map.querySelector(`[data-key="${key}"]`)?.textContent.replace(/\s+/g, ' ').trim() ?? '';
		return {
			// Seen in the first capture with his rail: the map had opened behind the window.
			onTop: [[200, 300], [840, 500], [1500, 900]].every(([x, y]) => document.elementFromPoint(x, y)?.closest('.company-map')),
			hire: [...map.querySelectorAll('[data-hire]')].map((b) => b.dataset.hire),
			off: map.querySelectorAll('.chief .seat .off').length,
			power: [...map.querySelectorAll('.chief .power')].map((b) => b.textContent.trim()),
			sessions: map.querySelectorAll('.s[data-key]').length,
			wires: map.querySelectorAll('svg.wires path').length,
			tones: [has('k3', 'you'), has('k7', 'you'), has('k5', 'stuck'), has('k2', 'moving'), has('k4', 'quiet'), has('k3', 'chosen')],
			done: text('k4'),
			stuck: text('k5'),
			loose: text('k9'),
			tally: [...map.querySelectorAll('.tally div')].map((d) => d.textContent.replace(/\s+/g, ' ').trim()).join(', ')
		};
	});
	const during = await state();
	say('the company map lies over the whole window', drawn.onTop && during.inert, JSON.stringify([drawn.onTop, during.inert]));
	say(
		'the map draws every post, held or to hire, and every session once',
		drawn.hire.join() === 'horta-codigo,horta-conteudo,padaria-forno,padaria-entregas' && drawn.sessions === 9,
		`${drawn.hire.join()} · ${drawn.sessions}`
	);
	// Part E: each sector has its switch, and a chief's empty seat in a sector that is off says so.
	say(
		'each sector has Ligar, and its chief, off, says "desligado"',
		drawn.power.join() === 'Ligar,Ligar' && drawn.off === 2,
		`${drawn.power.join()} · ${drawn.off}`
	);
	say('gold is who waits on him, terracotta who is stuck, and the session on screen is marked', drawn.tones.every(Boolean), drawn.tones.join());
	say('a finished task says "feito, pode fechar"', drawn.done.includes('feito, pode fechar') && drawn.done.includes('há 40 min'), drawn.done);
	say('a stuck session says why', drawn.stuck.includes('sem linha de Estado'), drawn.stuck);
	say('a bench session is not called a task', !drawn.loose.includes('tarefa'), drawn.loose);
	say(
		'the numbers on top count what is drawn',
		drawn.tally === '9postos, 3ocupados, 6a contratar, 4tarefas abertas, 2esperando você, 1travadas',
		drawn.tally
	);
	say('the tree has its wires, from him to each sector and to each post', drawn.wires === 4 + 8, String(drawn.wires));
	await page.screenshot({ path: `${OUT}/app-${name}-company-map.png` });
	await page.keyboard.press('Escape');
	await page.waitForSelector('.company-map', { state: 'detached' });
	const back = await state();
	say(
		'Esc comes back to the session of before, with no terminal made, unmade or told a size',
		back.chosen === 'k3' && !back.inert && back.xterms === before.xterms && during.xterms === before.xterms && back.sized === before.sized,
		JSON.stringify({ before, during, back })
	);
	await page.click('.company-switch button.map');
	await page.waitForSelector('.company-map', { state: 'visible' });
	await page.click('.company-map [data-key="k7"]');
	await page.waitForSelector('.company-map', { state: 'detached' });
	const picked = await state();
	say('a click on a session chooses it and leaves the map', picked.chosen === 'k7' && !picked.inert, JSON.stringify(picked));
	// The review of #105, seen in this scene: with the map open a pinch opened Ver todas under it,
	// the two wrote the same `inert` on the window, and the key typed next reached a session.
	await page.keyboard.press(await chord(page, 'Meta+Shift+M'));
	await page.waitForSelector('.company-map', { state: 'visible' });
	await page.waitForTimeout(300);
	const typed = () => page.evaluate(() => window.__calls.filter((c) => c.op === 'input').length);
	const under = () =>
		page.evaluate(() => ({
			view: document.querySelector('.overview')?.dataset.view ?? null,
			cards: document.querySelectorAll('.overview .card').length,
			onTop: [[200, 300], [840, 500], [1500, 900]].every(([x, y]) => document.elementFromPoint(x, y)?.closest('.company-map')),
			inert: document.querySelector('.window').hasAttribute('inert'),
			focus: document.activeElement?.closest('.overview, .window') === null
		}));
	const typedBefore = await typed();
	// A wide pinch, as the window's own engine sends it.
	await page.evaluate(() => {
		const fire = (kind, scale) => {
			const e = new Event(kind, { cancelable: true });
			e.scale = scale;
			window.dispatchEvent(e);
		};
		fire('gesturestart', 1);
		fire('gesturechange', 0.3);
		fire('gestureend', 0.3);
	});
	await page.waitForTimeout(900);
	const wide = await under();
	// A small one that turns back, as the engine that sends a wheel with Ctrl does.
	await page.evaluate(() => window.dispatchEvent(new WheelEvent('wheel', { ctrlKey: true, deltaY: 6, cancelable: true })));
	await page.waitForTimeout(900);
	const small = await under();
	await page.keyboard.press('x');
	await page.waitForTimeout(200);
	const reached = (await typed()) - typedBefore;
	const quiet = (u) => u.view === 'work' && u.cards === 0 && u.onTop && u.inert && u.focus;
	say(
		'a pinch with the map open opens no card under it, and a key typed after reaches no session',
		quiet(wide) && quiet(small) && reached === 0,
		JSON.stringify({ wide, small, reached })
	);
	await page.keyboard.press('Escape');
	await page.waitForSelector('.company-map', { state: 'detached' });
	const after = await state();
	const left = await under();
	say('and Esc still leaves the map for the session of before', after.chosen === 'k7' && !after.inert && left.view === 'work', JSON.stringify({ after, left }));
	say('the company map raises no page error', errors.length === 0, errors.slice(0, 2).join(' | '));
	await page.close();
}

// His ok for a company action a session asked through the MCP, beside
// the sample he approved with #125 (`confirm-sample.html`, its names invented): the dialog alone,
// then over the company map, with the window still under it. The stub speaks for argosd: the
// `confirm` message, and `confirm_gone` once he answers.
const ASK_SAMPLE = 'file:///harness/confirm-sample.html';
const confirmOf = (ask, over = {}) => ({
	kind: 'confirm',
	ask,
	profile: 'workspace',
	title: 'Ligar o setor padaria?',
	what: 'O chefe padaria-chefe abre em ~/padaria e começa a trabalhar.',
	verb: 'Ligar',
	by: 'central',
	reason: 'A fornada de domingo está travada desde ontem e o setor está desligado; o chefe junta as duas tarefas dela.',
	secs: 120,
	...over
});

async function companyAsk(browser, name, say) {
	const tall = { width: 1680, height: 1100 };
	const mock = await browser.newPage({ viewport: { width: 1600, height: 1900 }, deviceScaleFactor: 1 });
	await mock.goto(ASK_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(600);
	await mock.screenshot({ path: `${OUT}/mock-${name}-company-ask.png`, fullPage: true });
	await mock.close();

	const page = await browser.newPage({ viewport: tall, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__rail = ${COMPANY_RAIL}; window.__companyOf = ${COMPANY_OF};${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.waitForSelector('.company-switch', { timeout: 15000 });
	await page.waitForTimeout(400);
	const listened = await page.evaluate(() => window.__calls.filter((c) => c.op === 'confirm_listen').length);
	say('the window tells argosd it shows confirmations', listened >= 1, String(listened));
	const looks = () =>
		page.evaluate(() => {
			const d = document.querySelector('dialog.ask[open]');
			if (!d) return null;
			const r = d.getBoundingClientRect();
			return {
				box: { x: r.x - 24, y: r.y - 24, width: r.width + 48, height: r.height + 48 },
				title: d.querySelector('h2')?.textContent,
				codes: [...d.querySelectorAll('.what code')].map((c) => c.textContent),
				who: d.querySelector('.who')?.textContent,
				left: d.querySelector('.left')?.textContent,
				held: d.querySelector('button.go')?.disabled,
				keys: d.contains(document.activeElement),
				onTop: document.elementFromPoint(r.x + r.width / 2, r.y + 40)?.closest('dialog') === d,
				note: d.querySelector('.profile')?.textContent?.trim() ?? null
			};
		});
	const asked = (op) => page.evaluate((op) => window.__calls.filter((c) => c.op === op), op);

	// 1. An ask comes with the window behind another app: the Dock bounces once, and the dialog is
	// over the window, the verb held for its first second.
	await page.evaluate(() => {
		window.__focus = document.hasFocus;
		document.hasFocus = () => false;
	});
	await page.evaluate((m) => ((window.__ask = m.ask), window.__push(m)), confirmOf(1));
	await page.waitForSelector('dialog.ask[open]', { state: 'visible' });
	const bounced = await page.evaluate(() => {
		document.hasFocus = window.__focus;
		return window.__attention ?? 0;
	});
	say('with the window behind, the Dock bounces once', bounced === 1, String(bounced));
	const first = await looks();
	say(
		'the dialog lies over the window, has the keys and holds the verb for a second',
		first?.onTop && first.keys && first.held && first.title === 'Ligar o setor padaria?',
		JSON.stringify(first)
	);
	say("a session's name and a folder are code, and who asked is said", JSON.stringify(first?.codes) === '["padaria-chefe","~/padaria"]' && first.who === 'Pedido de central', JSON.stringify(first));
	await page.screenshot({ path: `${OUT}/app-${name}-company-ask-first.png`, clip: first.box });
	await page.waitForTimeout(1200);
	const ready = await looks();
	say('a second later the verb takes a click', ready && !ready.held, JSON.stringify(ready));
	await page.screenshot({ path: `${OUT}/app-${name}-company-ask.png`, clip: ready.box });
	// Enter, space and a letter answer nothing and reach no session.
	const inputs = (await asked('input')).length;
	await page.keyboard.press('Enter');
	await page.keyboard.press('Space');
	await page.keyboard.type('ls');
	await page.waitForTimeout(200);
	const after = await looks();
	say(
		'Enter, space and letters answer nothing and reach no session',
		after && (await asked('confirm_answer')).length === 0 && (await asked('input')).length === inputs,
		JSON.stringify({ after, answers: await asked('confirm_answer') })
	);
	// Esc is "Agora não", once: argosd takes the ask off before it replies, so the dialog goes with
	// the reply. A second Esc right after it sends nothing more and leaves no key held with no
	// dialog on screen (review of #136); the keys are the terminal's again.
	await page.keyboard.press('Escape');
	await page.keyboard.press('Escape');
	await page.waitForSelector('dialog.ask[open]', { state: 'detached', timeout: 5000 });
	await page.waitForTimeout(200);
	const once = await asked('confirm_answer');
	const back = await page.evaluate(() => !!document.activeElement?.closest('section.terminal'));
	say(
		'two Esc answer no once, the dialog goes, and the keys go back to the terminal',
		JSON.stringify(once) === '[{"op":"confirm_answer","ask":1,"yes":false}]' && back,
		JSON.stringify({ once, back })
	);

	// 2. Over the company map, an ask of a profile not on screen.
	await page.keyboard.press(await chord(page, 'Meta+Shift+M'));
	await page.waitForSelector('.company-map', { timeout: 5000 });
	await page.waitForTimeout(400);
	await page.evaluate(
		(m) => ((window.__ask = m.ask), window.__push(m)),
		confirmOf(2, { profile: 'oficina', title: 'Desligar o setor ateliê?', what: 'O chefe atelie-chefe escreve a mesa e fecha; as tarefas ficam.', verb: 'Desligar', reason: 'As frentes do ateliê acabaram hoje, e nada novo entra até segunda.' })
	);
	await page.waitForSelector('dialog.ask[open]', { state: 'visible' });
	await page.waitForTimeout(1200);
	const over = await looks();
	say(
		'over the map the dialog is on top and says the other profile',
		over?.onTop && over.keys && over.note === '· perfil Oficina, que não está à mostra',
		JSON.stringify(over)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-company-ask-over-map.png` });
	// Esc answers the dialog, not the map: the map stays.
	await page.keyboard.press('Escape');
	await page.waitForSelector('dialog.ask[open]', { state: 'detached' });
	const mapStays = await page.evaluate(() => document.querySelector('.company-map') !== null);
	say("Esc with the dialog over the map answers the dialog and leaves the map", mapStays, String(mapStays));
	// A click of the pointer on the verb is the yes.
	await page.evaluate((m) => ((window.__ask = m.ask), window.__push(m)), confirmOf(3));
	await page.waitForSelector('dialog.ask[open] button.go:not([disabled])', { timeout: 5000 });
	await page.click('dialog.ask[open] button.go');
	await page.waitForSelector('dialog.ask[open]', { state: 'detached' });
	const yes = (await asked('confirm_answer')).at(-1);
	say('a click on the verb answers yes', JSON.stringify(yes) === '{"op":"confirm_answer","ask":3,"yes":true}', JSON.stringify(yes));
	// 3. Hiring a post (slice 4), as the third card of the sample: its own icon, by the ask's action.
	await page.keyboard.press('Escape');
	await page.evaluate(
		(m) => ((window.__ask = m.ask), window.__push(m)),
		confirmOf(4, {
			action: 'hire',
			title: 'Contratar o posto horta-codigo (código)?',
			what: 'A sessão horta-codigo abre em ~/horta.',
			verb: 'Contratar',
			reason: 'Duas tarefas de código esperam um ocupante fixo no posto, e a rega automática volta na semana que vem.'
		})
	);
	await page.waitForSelector('dialog.ask[open] button.go:not([disabled])', { timeout: 5000 });
	const hiring = await looks();
	const icon = await page.evaluate(() => document.querySelector('dialog.ask[open] .top svg')?.classList.contains('hire'));
	say(
		'hiring a post draws its own icon and verb',
		icon === true && hiring?.title === 'Contratar o posto horta-codigo (código)?' && JSON.stringify(hiring.codes) === '["horta-codigo","~/horta"]',
		JSON.stringify({ icon, hiring })
	);
	await page.screenshot({ path: `${OUT}/app-${name}-company-ask-hire.png`, clip: hiring.box });
	await page.click('dialog.ask[open] button.go');
	await page.waitForSelector('dialog.ask[open]', { state: 'detached' });
	say('no page error in the company ask', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

// His phone's asks, beside the
// sample `key-sample.html`: a key to save, with the 6 digits he compares, and a sector the phone
// asked. A session's ask and the phone's take turns of their own, so both may be on at once: the
// window shows the oldest, and the other when it goes.
const KEY_SAMPLE = 'file:///harness/key-sample.html';

async function remoteKey(browser, name, say) {
	const tall = { width: 1680, height: 1100 };
	const mock = await browser.newPage({ viewport: { width: 1200, height: 760 }, deviceScaleFactor: 1 });
	await mock.goto(KEY_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(600);
	await mock.screenshot({ path: `${OUT}/mock-${name}-remote-key.png`, fullPage: true });
	await mock.close();

	const page = await browser.newPage({ viewport: tall, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__rail = ${COMPANY_RAIL}; window.__companyOf = ${COMPANY_OF};${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.waitForTimeout(400);
	const looks = () =>
		page.evaluate(() => {
			const d = document.querySelector('dialog.ask[open]');
			if (!d) return null;
			const r = d.getBoundingClientRect();
			return {
				box: { x: r.x - 24, y: r.y - 24, width: r.width + 48, height: r.height + 48 },
				title: d.querySelector('h2')?.textContent,
				digits: [...d.querySelectorAll('.digits span')].map((s) => s.textContent),
				who: d.querySelector('.who')?.textContent ?? null,
				icon: d.querySelector('.top svg')?.classList[0],
				held: d.querySelector('button.go')?.disabled,
				note: d.querySelector('.profile')?.textContent?.trim() ?? null
			};
		});
	const asked = (op) => page.evaluate((op) => window.__calls.filter((c) => c.op === op), op);

	// 1. A key to save: the code in two groups, no session, the verb held for a second.
	const key = confirmOf(11, {
		action: 'key',
		profile: '',
		by: 'celular',
		reason: '',
		title: 'Cadastrar este celular?',
		what: 'O celular "iPhone de teste" passa a ligar e desligar os setores com Face ID. Confira se ele mostra o mesmo código.',
		verb: 'Cadastrar',
		code: '482019'
	});
	await page.evaluate((m) => ((window.__ask = m.ask), window.__push(m)), key);
	await page.waitForSelector('dialog.ask[open]', { state: 'visible' });
	const first = await looks();
	say(
		'a key shows the code he compares, its own icon, no profile and the verb held',
		first?.title === 'Cadastrar este celular?' && JSON.stringify(first.digits) === '["482","019"]' && first.icon === 'key' && first.who === null && first.note === null && first.held,
		JSON.stringify(first)
	);
	await page.waitForTimeout(1200);
	const ready = await looks();
	await page.screenshot({ path: `${OUT}/app-${name}-remote-key.png`, clip: ready.box });
	await page.click('dialog.ask[open] button.go');
	await page.waitForSelector('dialog.ask[open]', { state: 'detached' });
	const yes = (await asked('confirm_answer')).at(-1);
	say('a click on Cadastrar is the window\'s yes', JSON.stringify(yes) === '{"op":"confirm_answer","ask":11,"yes":true}', JSON.stringify(yes));

	// 2. The central's ask and the phone's at once: the oldest first, then the other.
	await page.evaluate((m) => window.__push(m), confirmOf(12));
	await page.evaluate((m) => window.__push(m), confirmOf(13, { by: 'celular', reason: '' }));
	await page.waitForSelector('dialog.ask[open]', { state: 'visible' });
	const central = await looks();
	say("with two asks on, the window shows the central's first", central?.who === 'Pedido de central', JSON.stringify(central));
	await page.evaluate(() => window.__push({ kind: 'confirm_gone', ask: 12 }));
	await page.waitForFunction(() => document.querySelector('dialog.ask[open] .who')?.textContent?.startsWith('Pedido do celular'));
	await page.waitForTimeout(1200);
	const phone = await looks();
	say(
		"when it goes, the phone's ask comes, saying he may confirm on the phone",
		phone?.who === 'Pedido do celular. Você também pode confirmar lá, com Face ID.' && phone.icon === 'power',
		JSON.stringify(phone)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-remote-power.png`, clip: phone.box });
	// The phone answered first: the dialog goes with argosd's confirm_gone.
	await page.evaluate(() => window.__push({ kind: 'confirm_gone', ask: 13 }));
	await page.waitForSelector('dialog.ask[open]', { state: 'detached' });
	// A key with no valid code is no ask the window draws.
	await page.evaluate((m) => window.__push(m), { ...key, ask: 14, code: '12ab56' });
	await page.waitForTimeout(400);
	say('a key with no 6-digit code is not drawn', (await looks()) === null, '');
	say('no page error in the phone asks', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

// "Novo perfil" (slice 3, part D), beside the sample he approved on 24/11 (`new-profile-sample.html`,
// its names and folders invented, the home the stub's). The dialog in its three states: ready with a
// new account, a refusal of argosd that holds the button, and an account another profile has too.
const PROFILE_SAMPLE = 'file:///harness/new-profile-sample.html';
const PROFILE_TABLE = `[
	{ id: 'workspace', root: '/Users/v/workspace', label: 'Pessoal', account: '/Users/v/.claude' },
	{ id: 'casa', root: '/Users/v/casa', label: 'Casa', account: '/Users/v/.claude-casa' }
]`;

async function newProfile(browser, name, say) {
	const tall = { width: 1680, height: 1100 };
	const mock = await browser.newPage({ viewport: tall, deviceScaleFactor: 1 });
	await mock.goto(PROFILE_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(400);
	await mock.screenshot({ path: `${OUT}/mock-${name}-new-profile.png` });
	await mock.close();

	const page = await browser.newPage({ viewport: tall, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({ content: `window.__duckosUp = true; window.__profiles = ${PROFILE_TABLE};${STUB}` });
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	// The title's menu ends with the line, and the app's Perfis menu sends the same id.
	await page.click('.profiles .title');
	const line = await page.evaluate(() => document.querySelector('#profile-menu .new')?.textContent.trim() ?? null);
	say('the title\'s menu ends with "Novo perfil…"', line === 'Novo perfil…', String(line));
	await page.click('#profile-menu .new');
	await page.waitForSelector('dialog[open]', { state: 'visible' });
	const sheet = () =>
		page.evaluate(() => {
			const d = document.querySelector('dialog[open]');
			const r = d.getBoundingClientRect();
			return {
				box: { x: r.x, y: r.y, width: r.width, height: r.height },
				title: d.querySelector('h2')?.textContent,
				keys: d.contains(document.activeElement),
				onTop: document.elementFromPoint(r.x + r.width / 2, r.y + 30)?.closest('dialog') === d,
				account: d.querySelector('#new-profile-account')?.value,
				hint: d.querySelector('#new-profile-account-hint')?.textContent.trim(),
				error: d.querySelector('#new-profile-error')?.textContent.trim(),
				held: d.querySelector('button.go')?.disabled
			};
		});
	await page.fill('#new-profile-name', 'estudio');
	await page.fill('#new-profile-folder', '/Users/v/estudio');
	const ready = await sheet();
	say('the dialog lies over the window and has the keys', ready.onTop && ready.keys && ready.title === 'Novo perfil', JSON.stringify(ready));
	say('a new account is the folder of the name', ready.account === '/Users/v/.claude-estudio' && !ready.held, JSON.stringify(ready));
	await page.screenshot({ path: `${OUT}/app-${name}-new-profile-ready.png`, clip: ready.box });
	await page.fill('#new-profile-folder', '/Users/v/casa');
	await page.click('dialog[open] button.go');
	await page.waitForTimeout(200);
	const refused = await sheet();
	say(
		"argosd's refusal is said, holds the button, and leaves the keys in the dialog",
		refused.error === 'A pasta /Users/v/casa já é do perfil casa.' && refused.held && refused.keys,
		JSON.stringify(refused)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-new-profile-refused.png`, clip: refused.box });
	await page.fill('#new-profile-folder', '/Users/v/estudio');
	await page.check('input[value="existing"]');
	await page.fill('#new-profile-account', '~/.claude-casa');
	const shared = await sheet();
	say(
		'an account another profile has is said, and the button is free again',
		shared.hint === 'Esta conta também é do perfil casa: os dois dividem memória e regras.' && !shared.held && !shared.error,
		JSON.stringify(shared)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-new-profile-shared.png`, clip: shared.box });
	await page.click('dialog[open] footer button.word');
	await page.waitForSelector('dialog[open]', { state: 'detached' });
	const asked = await page.evaluate(() => window.__calls.filter((c) => c.op === 'profile_create').length);
	say('Cancelar asks nothing more of argosd', asked === 1, String(asked));
	say('no page error in Novo perfil', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

// The native Panorama, beside its sample with
// invented names (`panorama-sample.html`): one card per front stopped on him, drawn by the window
// from what the shell built, with no frame of the duck-os. PANORAMA_JSON names a file mounted from
// outside the repository with another read (the capture of his own data, never committed).
const PANORAMA_SAMPLE = 'file:///harness/panorama-sample.html';
const pask = (id, short, over = {}) => ({ id, short, title: short, decision: true, recommendation: null, command: null, times: 1, from: 'site-novo', asked: 'há 40 min', ...over });
const PANORAMA_DAY = {
	read_at: '15:52',
	title: '5 frentes estão paradas em você. 4 andam sozinhas.',
	unread: [],
	fronts: [
		{ front: 'a vitrine nova na loja', waited: '2', unit: 'h', session: 'site-novo', next: null, asks: [
			pask('a1', 'Juntar o vitrine #21', { title: 'Juntar o vitrine #21?', recommendation: 'Recomendo juntar, porque a revisão passou.' })
		] },
		{ front: 'o texto de dezembro', waited: '54', unit: 'min', session: 'blog', next: null, asks: [
			pask('a2', 'Mandar à revisora o texto e as fotos', { decision: false, from: 'blog', command: 'open ~/textos/dezembro.md' }),
			pask('a3', 'No dia 02/12, a turma lê o texto na sala…', { title: 'No dia 02/12, a turma lê o texto na sala ou em casa?', from: 'blog', recommendation: 'Recomendo na sala, porque a leitura junta a turma.' })
		] },
		{ front: 'a loja na App Store', waited: '38', unit: 'min', session: 'loja-chefe', next: null, asks: [
			pask('a4', 'Pôr o acesso do revisor na produção', { decision: false, from: 'loja-chefe', command: 'sh /tmp/acesso-revisor.sh' }),
			pask('a5', 'Abrir agora o posto loja-codigo', { title: 'Abrir agora o posto loja-codigo, para cuidar dos seis PRs sem dono?', from: 'loja-chefe', times: 2 })
		] },
		{ front: 'as chaves da horta', waited: '5', unit: 'min', session: 'jardim', next: 'o ok dele para trocar a chave', asks: [] },
		{ front: 'obras-app, sem frente escrita', waited: '3', unit: 'min', session: 'reforma', next: null, asks: [] }
	],
	moving: [
		{ name: 'galeria', title: 'as fotos novas', front: 'as fotos novas', next: 'subir as fotos', wait: null, age: 'há 4 min' },
		{ name: 'arquivo-velho', title: 'acervo-app, sem frente escrita', front: null, next: null, wait: 'espera fora: o acervo', age: 'há 8 min' },
		{ name: 'revisao-vitrine', title: 'a revisão do vitrine #21', front: 'a revisão do vitrine #21', next: 'ler o delta', wait: 'espera vitrine', age: 'há 12 min' },
		{ name: 'tesouraria', title: 'a conversa com o banco', front: 'a conversa com o banco', next: 'a resposta do banco', wait: 'espera fora: o banco', age: 'há 1 h' }
	],
	others: [
		pask('o1', 'Guardar os códigos de recuperação', { decision: false, from: 'central', asked: 'há 20 dias', command: 'open -R ~/Downloads/codigos.txt' }),
		pask('o2', 'Trocar a chave do painel', { from: 'central', asked: 'há 4 dias', recommendation: 'Recomendo trocar quando voltar ao Mac.' })
	]
};

// The board of the fronts (the Panorama do todo), beside its sample with invented names
// (`board-sample.html`): under the Panorama's title, a block per front of each sector, with the
// state of the session that matters, where it is, what moved, what is next, his items and the numbers.
const BOARD_SAMPLE = 'file:///harness/board-sample.html';
// The board is the very message argosd sends, pinned by core's test of the wire (`board::wire`).
const BOARD_DAY = JSON.parse(readFileSync('/harness/board-message.json', 'utf8')).board;
// The read carries every open ask, the merged line's second and the one a done line hid too.
const BOARD_READ = { ...PANORAMA_DAY, open_ids: ['a1', 'a2', 'a3', 'a4', 'a5', 'a5b', 'o1', 'o2', 'h1'] };
// The profile takes his Pendências from the duck-os: only then does the window vouch for the list.
const BOARD_PROFILES = JSON.stringify([
	{ id: 'workspace', root: '/Users/v/workspace', label: 'Pessoal', pending: 'duck-os' },
	{ id: 'estudio', root: '/Users/v/estudio', label: 'Estudio' }
]);

async function board(browser, name, say) {
	const mock = await browser.newPage({ viewport: { width: 530, height: 1000 }, deviceScaleFactor: 2 });
	await mock.goto(BOARD_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(400);
	await mock.screenshot({ path: `${OUT}/mock-${name}-board.png`, fullPage: true });
	await mock.close();

	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 }, deviceScaleFactor: 2 });
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__profiles = ${BOARD_PROFILES}; window.__panoramaOf = () => (${JSON.stringify(BOARD_READ)}); window.__boardOf = () => (${JSON.stringify(BOARD_DAY)});${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.locator('.sheet-head .switch button', { hasText: 'Panorama' }).click();
	await page.waitForSelector('section.column .panorama .board', { state: 'visible' });
	await page.waitForTimeout(500);
	const seen = await page.evaluate(() => ({
		sectors: [...document.querySelectorAll('section.column .board h2')].map((h) => h.firstChild?.textContent ?? ''),
		fronts: [...document.querySelectorAll('section.column .board .front h3')].map((h) => h.textContent),
		states: [...document.querySelectorAll('section.column .board .front .state')].map((s) => s.textContent?.trim()),
		gone: [...document.querySelectorAll('section.column .board .his .mark')].map((m) => m.textContent),
		asked: window.__calls.filter((c) => c.op === 'board')
	}));
	say(
		'the board comes under the Panorama\'s title: each sector, a block per front, its state on the right',
		JSON.stringify(seen.sectors) === JSON.stringify(['A loja', 'A horta']) &&
			JSON.stringify(seen.fronts) === JSON.stringify(['A vitrine nova', 'A loja na App Store', 'As chaves da horta']) &&
			JSON.stringify(seen.states) === JSON.stringify(['espera você, sessão site-novo', 'sem sessão', 'andando, sessão jardim']),
		JSON.stringify(seen)
	);
	// The day has a line drawn for two asks (times 2) and an ask a done line hid: the read's open ids
	// carry them all, and the window passes every one.
	say(
		'the board is asked after the read, with every open id the read brought',
		seen.asked.length >= 1 && seen.asked.every((c) => JSON.stringify(c.open) === JSON.stringify(BOARD_READ.open_ids)),
		JSON.stringify(seen.asked)
	);
	say('an item argosd says left the open list is marked so', JSON.stringify(seen.gone) === JSON.stringify(['saiu da lista']), JSON.stringify(seen.gone));
	const order = await page.evaluate(() => {
		const b = document.querySelector('section.column .board');
		const c = document.querySelector('section.column .panorama .card');
		return !!b && !!c && !!(b.compareDocumentPosition(c) & Node.DOCUMENT_POSITION_FOLLOWING);
	});
	say('the board comes before the cards of today', order, String(order));
	const column = await page.locator('section.column').boundingBox();
	await page.screenshot({ path: `${OUT}/app-${name}-board.png`, clip: column });
	await page.close();
}

// The board in the column at its narrowest (READING_MIN, where his divider stands), in a normal
// window and in a full screen one. On 01/12 a front whose state named a long session kept a letter
// per line for its title, and each block became a strip as tall as the screen: the state, on one line,
// took the header's row. The title keeps room for its words, and nothing runs out of the column.
// BOARD_JSON names a file mounted from outside the repository with another board message (the
// capture of his own day, never committed); without it, the sample's board with long session names.
const BOARD_NARROW = [
	['normal', { width: 1680, height: 1050 }],
	['cheia', { width: 2560, height: 1440 }]
];
const longNames = (board) => ({
	...board,
	sectors: board.sectors.map((s) => ({
		...s,
		fronts: s.fronts.map((f) => ({ ...f, sessions: f.sessions.map((x) => ({ ...x, name: `${x.name}-com-um-nome-de-sessao-comprido` })) }))
	}))
});

async function boardNarrow(browser, name, say) {
	const day = process.env.BOARD_JSON ? JSON.parse(readFileSync(process.env.BOARD_JSON, 'utf8')).board : longNames(BOARD_DAY);
	for (const [size, viewport] of BOARD_NARROW) {
		const page = await browser.newPage({ viewport, deviceScaleFactor: 2 });
		page.setDefaultTimeout(8000);
		await page.route('http://localhost:3200/**', (route) =>
			route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
		);
		await page.addInitScript({
			content: `localStorage.setItem('argos.layout', JSON.stringify({ railHidden: false, terminalShare: 0.95 })); window.__duckosUp = true; window.__profiles = ${BOARD_PROFILES}; window.__panoramaOf = () => (${JSON.stringify(BOARD_READ)}); window.__boardOf = () => (${JSON.stringify(day)});${STUB}`
		});
		await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
		await page.waitForSelector('.xterm-screen', { timeout: 60000 });
		await page.locator('.sheet-head .switch button', { hasText: 'Panorama' }).click();
		await page.waitForSelector('section.column .panorama .board', { state: 'visible' });
		await page.waitForTimeout(500);
		const seen = await page.evaluate(() => {
			const column = document.querySelector('section.column').getBoundingClientRect();
			const fronts = [...document.querySelectorAll('section.column .board .front')];
			return {
				column: Math.round(column.width),
				// A title narrower than this many pixels breaks its words letter by letter.
				narrow: fronts
					.map((f) => ({ title: f.querySelector('h3').textContent, width: Math.round(f.querySelector('h3').getBoundingClientRect().width) }))
					.filter((t) => t.width < 160),
				out: fronts
					.filter((f) => [...f.querySelectorAll('header, header > *')].some((e) => e.getBoundingClientRect().right > column.right + 1))
					.map((f) => f.querySelector('h3').textContent)
			};
		});
		say(`${size}: the column is at its narrowest`, seen.column <= 420, String(seen.column));
		say(`${size}: every front's title keeps room for its words`, seen.narrow.length === 0, JSON.stringify(seen.narrow));
		say(`${size}: no front's header runs out of the column`, seen.out.length === 0, JSON.stringify(seen.out));
		const column = await page.locator('section.column').boundingBox();
		await page.screenshot({ path: `${OUT}/app-${name}-board-narrow-${size}.png`, clip: column });
		await page.locator('section.column .board .front').nth(1).scrollIntoViewIfNeeded();
		await page.waitForTimeout(200);
		await page.screenshot({ path: `${OUT}/app-${name}-board-narrow-${size}-second.png`, clip: column });
		await page.close();
	}
}

async function panorama(browser, name, say) {
	const mock = await browser.newPage({ viewport: { width: 530, height: 1000 }, deviceScaleFactor: 2 });
	await mock.goto(PANORAMA_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(400);
	await mock.screenshot({ path: `${OUT}/mock-${name}-panorama.png`, fullPage: true });
	await mock.close();

	const day = process.env.PANORAMA_JSON ? readFileSync(process.env.PANORAMA_JSON, 'utf8') : JSON.stringify(PANORAMA_DAY);
	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 }, deviceScaleFactor: 2 });
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({ content: `window.__duckosUp = true; window.__panoramaOf = () => (${day});${STUB}` });
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.locator('.sheet-head .switch button', { hasText: 'Panorama' }).click();
	await page.waitForSelector('section.column .panorama', { state: 'visible' });
	await page.waitForTimeout(500);
	const seen = await page.evaluate(() => ({
		frames: document.querySelectorAll('section.column iframe').length,
		title: document.querySelector('section.column .panorama h1')?.textContent ?? null,
		cards: [...document.querySelectorAll('section.column .panorama .card h3')].map((h) => h.textContent),
		asked: window.__calls.filter((c) => c.op === 'panorama').length
	}));
	const want = JSON.parse(day);
	say(
		'the Panorama is the window\'s own: no frame of the duck-os, the sentence and one card per front stopped on him',
		seen.frames === 0 && seen.title === want.title && JSON.stringify(seen.cards) === JSON.stringify(want.fronts.map((f) => f.front)) && seen.asked >= 1,
		JSON.stringify(seen)
	);
	// The second defect of sample C: no session's name on a card, only in an ask's detail.
	const named = await page.evaluate((sessions) => {
		const cards = [...document.querySelectorAll('section.column .panorama .card')];
		return cards.map((c, i) => {
			const shown = [c.querySelector('h3'), ...c.querySelectorAll('summary')].map((x) => x?.textContent ?? '').join(' ');
			return shown.includes(sessions[i]);
		});
	}, want.fronts.map((f) => f.session));
	say('no card says its session\'s name, only the front in words', named.every((n) => !n), JSON.stringify(named));
	// Review of #141: a line with no front is titled by its project, never by its name, here too.
	const movingNamed = await page.evaluate((names) => {
		const shown = document.querySelector('section.column .panorama .moving')?.textContent ?? '';
		return names.filter((n) => shown.includes(n));
	}, want.moving.map((m) => m.name));
	say('no line of what moves says its session\'s name', movingNamed.length === 0, JSON.stringify(movingNamed));
	const column = await page.locator('section.column').boundingBox();
	await page.screenshot({ path: `${OUT}/app-${name}-panorama.png`, clip: column });
	// One ask opened: its words, what the session recommends, who asked.
	await page.locator('section.column .panorama .card summary').first().click();
	await page.waitForTimeout(200);
	const opened = await page.evaluate(() => document.querySelector('section.column .panorama .card details[open] .detail')?.textContent?.replace(/\s+/g, ' ').trim() ?? '');
	say('an ask opens to its words and who asked it', opened.includes('Pedido por'), opened.slice(0, 120));
	await page.screenshot({ path: `${OUT}/app-${name}-panorama-open.png`, clip: column });
	// What moves without him, and the asks no session waits on, folded.
	const under = await page.evaluate(() => {
		const lens = document.querySelector('section.column .panorama');
		lens.scrollTop = lens.scrollHeight;
		return {
			moving: lens.querySelectorAll('.moving li').length,
			folded: lens.querySelector('details.others')?.open === false,
			others: lens.querySelectorAll('details.others .ask').length
		};
	});
	say(
		'what moves without him is drawn one line each, and the asks no session waits on come folded',
		under.moving === want.moving.length && (want.others.length ? under.folded && under.others === want.others.length : true),
		JSON.stringify(under)
	);
	await page.waitForTimeout(200);
	await page.screenshot({ path: `${OUT}/app-${name}-panorama-under.png`, clip: column });
	await page.close();
}

// The Volta lens (livro de pedidos), beside its sample with invented text (`volta-sample.html`),
// the twin of the screen he approved on 26/11: the answers he has not seen under his question in a
// small line, then what still waits, five at most and "mais N", the seen ones folded. Drawn by the
// window from what argosd sent, with no frame of the duck-os and no session name.
const VOLTA_SAMPLE = 'file:///harness/volta-sample.html';
const vitem = (id, key, hour, question, over = {}) => ({ id, key, hour, question, label: null, lead: null, waiting: null, ...over });
const VOLTA_ITEMS = [
	vitem('v1', 'k3', '22:43', 'sim', { label: 'Decisão sua', lead: 'A horta nova se chama canteiro? Recomendo esse nome, porque diz onde as mudas esperam a vez de ir para a terra.' }),
	vitem('v2', 'k8', '21:59', 'continue', { lead: 'A revisão de fora do vitrine #21 passou, sem defeito que bloqueie. O comentário está no pedido, com as duas notas que ficaram para depois.' }),
	vitem('v3', 'k6', '17:00', 'pode seguir com o plano da estufa e o desenho das prateleiras, e me avise quando o revisor terminar', { lead: 'O desenho completo da estufa está escrito. Um revisor está lendo agora como quem vai construir, para achar o que falta antes da primeira tábua.' }),
	vitem('v4', 'k11', '16:14', 'vamos ficar só com o fim do mês, já temos uma noção do quanto entra', { label: 'Para você', lead: 'Rode o roteiro da planilha da feira quando voltar, ele junta os meses e deixa só o saldo do fim de cada um.' }),
	vitem('v5', 'k9', '11:31', 'sim', { label: 'Atenção', lead: 'A fornecedora de sementes não respondeu ao e-mail de ontem. As duas buscas no e-mail, feitas às 12:03, voltaram vazias.' }),
	vitem('w1', 'k12', '10:40', 'e as fotos do canteiro, já subiram?', { waiting: 'Sem resposta há 2 h' }),
	vitem('w2', 'k10', '12:02', 'confere o preço do adubo antes de fechar', { waiting: 'Sem resposta há 40 min' }),
	vitem('w3', 'k5', '12:30', 'abre o desenho da horta', { waiting: 'Sem resposta há 12 min' })
];
const VOLTA = {
	title_count: VOLTA_ITEMS.length,
	items: VOLTA_ITEMS,
	seen: [
		vitem('s1', 'k2', '09:12', 'olha o regador', { lead: 'O regador novo chegou e está na bancada, com a nota.' }),
		vitem('s2', 'k3', '08:55', 'bom dia', { lead: 'Bom dia. A noite andou sem nada parado em você.' }),
		vitem('s3', 'k6', '08:40', 'e a estufa?', { label: 'Para você', lead: 'Confira as medidas da porta antes de pedir a madeira.' }),
		vitem('s4', 'k8', '08:31', 'segue', { lead: 'Segui com a lista das mudas, na ordem do canteiro.' })
	]
};

// The old pages on scroll-up (his words, 26/11: "todo chat que se respeita no mundo, whatsapp,
// etc, só carrega mensagens antigas quando voce rola para cima, e faz paginacao"), beside the sample
// he approved on 27/11 (`old-pages-sample.html`): a wheel up at the top of the terminal's lines
// opens the band, each wheel up at its top brings the page before, three stay, the fourth lets the
// newest go, and a wheel down at its bottom closes it. The conversation is invented.
const OLD_PAGES_SAMPLE = 'file:///harness/old-pages-sample.html';
const PAGE_TOPICS = [
	['o teste do cadastro de canteiros', 'O teste de cadastro passou depois de trocar a data fixa por uma data relativa. A suíte inteira ficou verde no nó.'],
	['a tela de colheita', 'A tela de colheita agora agrupa por semana. Deixei a amostra com três semanas inventadas para você ver antes do resto.'],
	['o aviso de rega', 'O aviso de rega sai às 7h e às 18h. Ele só vai quando o sensor diz menos de 30% de umidade.'],
	['a exportação em planilha', 'A exportação leva as colunas que você pediu, na ordem do painel. O arquivo sai em UTF-8, com `make export`.'],
	['o login por e-mail', 'O link do login vale 15 minutos e uma vez só. O segundo clique mostra a frase de **link vencido**.']
];
const PAGES_LAST = 40;
const pagesOf = `(key, before) => {
	const topics = ${JSON.stringify(PAGE_TOPICS)};
	const end = before === null ? ${PAGES_LAST} : before - 1;
	const start = Math.max(1, end - 7);
	const entries = [];
	for (let n = start; n <= end; n++) {
		const t = topics[Math.floor(n / 2) % topics.length];
		entries.push({ n, at: 1795000000 + n * 1500, who: n % 2 ? 'him' : 'answer', text: n % 2 ? 'Como ficou ' + t[0] + '?' : t[1] });
	}
	return { conversation: '0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d', entries, older: start > 1 ? start : null };
}`;

async function oldPages(browser, name, say) {
	const mock = await browser.newPage({ viewport: { width: 960, height: 760 }, deviceScaleFactor: 2 });
	await mock.goto(OLD_PAGES_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.evaluate(() => {
		const term = document.getElementById('term');
		term.scrollTop = 0;
		term.dispatchEvent(new WheelEvent('wheel', { deltaY: -60 }));
	});
	await mock.waitForTimeout(900);
	await mock.screenshot({ path: `${OUT}/mock-${name}-old-pages.png` });
	await mock.close();

	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 }, deviceScaleFactor: 2 });
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({ content: `window.__duckosUp = true; window.__pagesOf = ${pagesOf};${STUB}` });
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	const terminal = await page.locator('section.terminal').boundingBox();
	await page.mouse.move(terminal.x + terminal.width / 2, terminal.y + terminal.height / 2);
	// Up to the top of the terminal's lines, then once more: the band opens on the newest page.
	for (let i = 0; i < 12 && !(await page.locator('.old-pages').count()); i++) {
		await page.mouse.wheel(0, -600);
		await page.waitForTimeout(150);
	}
	await page.waitForSelector('.old-pages .page', { state: 'visible' });
	await page.waitForTimeout(300);
	const opened = await page.evaluate(() => ({
		pages: document.querySelectorAll('.old-pages .page').length,
		title: document.querySelector('.old-pages .page .head b')?.textContent ?? null,
		who: [...document.querySelectorAll('.old-pages .turn .who')].slice(0, 2).map((e) => e.textContent),
		asked: window.__calls.filter((c) => c.op === 'pages').map((c) => c.before ?? null),
		atBottom: (() => {
			const b = document.querySelector('.old-pages');
			return b.scrollTop + b.clientHeight >= b.scrollHeight - 2;
		})()
	}));
	say(
		'a wheel up at the top opens the band on the newest page, at its bottom, his message and the answer named',
		opened.pages === 1 && opened.title === 'Mensagens antigas, página 1' && opened.who.join() === 'você,a sessão' && opened.asked.join() === '' && opened.atBottom,
		JSON.stringify(opened)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-old-pages.png`, clip: terminal });
	// Three wheels up at the band's top: the fourth page lets the newest go from the window.
	for (let k = 0; k < 3; k++) {
		await page.evaluate(() => (document.querySelector('.old-pages').scrollTop = 0));
		await page.mouse.wheel(0, -200);
		await page.waitForTimeout(400);
	}
	const four = await page.evaluate(() => ({
		titles: [...document.querySelectorAll('.old-pages .page .head b')].map((e) => e.textContent),
		gone: [...document.querySelectorAll('.old-pages .gone')].map((e) => e.textContent.trim()),
		asked: window.__calls.filter((c) => c.op === 'pages').map((c) => c.before ?? null)
	}));
	say(
		'each wheel up at its top brings the page before; three stay, and the newest leaves the window',
		four.titles.join('|') === 'Mensagens antigas, página 4|Mensagens antigas, página 3|Mensagens antigas, página 2' &&
			four.gone.length === 1 &&
			four.gone[0].startsWith('A página 1 saiu da memória da janela.') &&
			four.asked.join() === ',33,25,17',
		JSON.stringify(four)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-old-pages-four.png`, clip: terminal });
	// No key went anywhere: the terminal keeps them, and the band never takes the focus.
	const focus = await page.evaluate(() => !!document.activeElement?.closest('.old-pages'));
	say('the band never takes the keys', !focus, String(focus));
	// Down to the page that left: it comes back by its cursor, and the one farthest from it goes.
	const bottom = () =>
		page.evaluate(() => {
			const b = document.querySelector('.old-pages');
			b.scrollTop = b.scrollHeight;
		});
	await bottom();
	// WebKit hands the scroll event over a frame or more later: wait for the page to come back.
	await page
		.waitForFunction(() => [...document.querySelectorAll('.old-pages .page .head b')].some((e) => e.textContent.endsWith('página 1')), null, { timeout: 4000 })
		.catch(() => {});
	await page.waitForTimeout(300);
	const back = await page.evaluate(() => ({
		titles: [...document.querySelectorAll('.old-pages .page .head b')].map((e) => e.textContent),
		gone: [...document.querySelectorAll('.old-pages .gone')].map((e) => e.textContent.trim().slice(0, 9)),
		asked: window.__calls.filter((c) => c.op === 'pages').map((c) => c.before ?? null),
		box: (() => {
			const b = document.querySelector('.old-pages');
			const v = b.getBoundingClientRect();
			const g = b.querySelector('.gone')?.getBoundingClientRect();
			return { top: Math.round(b.scrollTop), client: b.clientHeight, height: b.scrollHeight, view: [Math.round(v.top), Math.round(v.bottom)], gone: g ? [Math.round(g.top), Math.round(g.bottom)] : null };
		})()
	}));
	say(
		'scrolled back to it, the page that left comes again, and the one farthest away leaves',
		back.titles.join('|') === 'Mensagens antigas, página 3|Mensagens antigas, página 2|Mensagens antigas, página 1' &&
			back.gone.join() === 'A página ' &&
			back.asked.join() === ',33,25,17,',
		JSON.stringify(back)
	);
	// The band's own scroll, as it keeps what he reads in place (`placed`), is never his: however
	// late WebKit hands it over, no page comes back by it and nothing more is asked.
	await page.waitForTimeout(800);
	const still = await page.evaluate(() => window.__calls.filter((c) => c.op === 'pages').map((c) => c.before ?? null));
	say('the band moving its own scroll asks nothing more', still.join() === back.asked.join(), JSON.stringify(still));
	// At its bottom, one more wheel down: the band closes, and the pages go with it.
	await bottom();
	await page.waitForTimeout(600);
	await bottom();
	await page.waitForTimeout(300);
	await page.mouse.wheel(0, 200);
	await page.waitForTimeout(300);
	const left = await page.evaluate(() => {
		const b = document.querySelector('.old-pages');
		return b ? { top: Math.round(b.scrollTop), client: b.clientHeight, height: b.scrollHeight } : null;
	});
	say('a wheel down at its bottom closes the band', left === null, JSON.stringify(left));

	// Open again. The session turns on the focus reports (mode 1004, as Claude Code does): xterm
	// answers a focus that goes and comes back by itself, and that is no key of his.
	const reopen = async () => {
		for (let i = 0; i < 12 && !(await page.locator('.old-pages .page').count()); i++) {
			await page.mouse.wheel(0, -600);
			await page.waitForTimeout(150);
		}
		await page.waitForSelector('.old-pages .page', { state: 'visible' });
	};
	await reopen();
	await page.evaluate(() => {
		const key = document.querySelector('.terminal .host.shown')?.dataset.key;
		window.__push({ kind: 'output', key, data: btoa('\x1b[?1004h') });
	});
	await page.waitForTimeout(200);
	await page.evaluate(() => {
		const t = document.querySelector('.terminal .host.shown .xterm-helper-textarea');
		t.blur();
		t.focus();
	});
	await page.waitForTimeout(200);
	say('the focus that goes and comes back (xterm answers it by itself) leaves the band open', (await page.locator('.old-pages').count()) === 1);
	// A click in its text that selects nothing gives the keys back to the terminal.
	await page.locator('.old-pages .turn p:not(.who)').first().click();
	await page.waitForTimeout(150);
	const keys = await page.evaluate(() => !!document.activeElement?.closest('.terminal .host.shown'));
	say('a click in the band that selects nothing gives the keys back to the terminal', keys, String(keys));
	// And a key of his then closes it, the key going to the session.
	const sent = await page.evaluate(() => window.__calls.filter((c) => c.op === 'input').length);
	await page.keyboard.press('x');
	await page.waitForTimeout(200);
	const after = await page.evaluate(() => window.__calls.filter((c) => c.op === 'input').length);
	say('a key of his closes the band and goes to the session', (await page.locator('.old-pages').count()) === 0 && after > sent, `${sent} → ${after}`);
	await page.close();
}

async function volta(browser, name, say) {
	const mock = await browser.newPage({ viewport: { width: 530, height: 1000 }, deviceScaleFactor: 2 });
	await mock.goto(VOLTA_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(400);
	await mock.screenshot({ path: `${OUT}/mock-${name}-volta.png`, fullPage: true });
	await mock.close();

	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 }, deviceScaleFactor: 2 });
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({ content: `window.__duckosUp = true; window.__voltaOf = () => (${JSON.stringify(VOLTA)});${STUB}` });
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	const lenses = await page.evaluate(() => [...document.querySelectorAll('.sheet-head .switch button')].map((b) => b.textContent.trim()));
	say('the switch is Hoje, Panorama, Volta, Pendências and Terminal', JSON.stringify(lenses) === JSON.stringify(['Hoje', 'Panorama', 'Volta', 'Pendências', 'Terminal']), JSON.stringify(lenses));
	await page.locator('.sheet-head .switch button', { hasText: 'Volta' }).click();
	await page.waitForSelector('section.column .volta', { state: 'visible' });
	await page.waitForTimeout(500);
	const seen = await page.evaluate(() => ({
		frames: document.querySelectorAll('section.column iframe').length,
		title: document.querySelector('section.column .volta h1')?.textContent ?? null,
		items: document.querySelectorAll('section.column .volta .items:not(.seen) .item').length,
		more: document.querySelector('section.column .volta .more')?.textContent?.trim() ?? null,
		folded: document.querySelector('section.column .volta .folded')?.textContent?.trim() ?? null,
		asked: window.__calls.filter((c) => c.op === 'asks').length
	}));
	say(
		'the Volta is the window\'s own: no frame, the title with the count, five items, "mais 3" and the fold',
		seen.frames === 0 && seen.title === 'RESPOSTAS PARA VOCÊ (8)' && seen.items === 5 && seen.more === 'mais 3' && seen.folded === 'Já vistas (4)' && seen.asked >= 1,
		JSON.stringify(seen)
	);
	// The anti-goal of the first fold: no session's name, id or key.
	const named = await page.evaluate(() => {
		const text = document.querySelector('section.column .volta')?.textContent ?? '';
		const names = window.__sessions.map((s) => s.name).filter((n) => n.length > 3);
		return names.filter((n) => new RegExp(`\\b${n}\\b`).test(text)).concat(/\bk\d+\b|\bv\d\b/.test(text) ? ['key or id'] : []);
	});
	say('no session name, key or id on the first fold', named.length === 0, JSON.stringify(named));
	// Two lines at most for a lead, one line for his question.
	const lines = await page.evaluate(() => {
		const first = document.querySelector('section.column .volta .item');
		const lh = (el) => parseFloat(getComputedStyle(el).lineHeight);
		const ask = first.querySelector('.ask');
		const lead = first.querySelector('.answer');
		return { ask: Math.round(ask.getBoundingClientRect().height / lh(ask)), lead: Math.round(lead.getBoundingClientRect().height / lh(lead)) };
	});
	say('his question is one line and the lead two at most', lines.ask === 1 && lines.lead <= 2, JSON.stringify(lines));
	const column = await page.locator('section.column').boundingBox();
	await page.screenshot({ path: `${OUT}/app-${name}-volta.png`, clip: column });
	await page.locator('section.column .volta .more').click();
	await page.locator('section.column .volta .folded').click();
	await page.waitForTimeout(200);
	const opened = await page.evaluate(() => ({
		items: document.querySelectorAll('section.column .volta .items:not(.seen) .item').length,
		seen: document.querySelectorAll('section.column .volta .seen .item').length,
		waiting: [...document.querySelectorAll('section.column .volta .none')].map((n) => n.textContent.replace(/\s+/g, ' ').trim())
	}));
	say(
		'"mais" shows the rest in place, the fold opens the seen ones, and what waits says how long',
		opened.items === 8 && opened.seen === 4 && opened.waiting[0] === 'Sem resposta há 2 h · “e as fotos do canteiro, já subiram?”',
		JSON.stringify(opened)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-volta-open.png`, clip: column });
	// A click chooses the item's row, as the rail does.
	await page.locator('section.column .volta .item').first().click();
	await page.waitForTimeout(300);
	const chosen = await page.evaluate(() => document.querySelector('.sheet-head .name')?.textContent ?? null);
	const want = await page.evaluate(() => window.__sessions.find((s) => s.key === 'k3')?.name ?? null);
	say('a click on an item chooses its row', chosen === want, `${chosen} / ${want}`);
	await page.close();
}

// The Hoje lens, block "É com você", beside its sample with invented text (`today-sample.html`),
// the twin of the screen he approved on 01/12: what has an hour first, by the hour, then the rest
// from the oldest, one line per front, the screen as the ceiling with "mais N". Drawn by the window
// from what argosd sent, with no frame of the duck-os and no id.
const TODAY_SAMPLE = 'file:///harness/today-sample.html';
const day = (h, m, back = 0) => Math.floor(new Date(2026, 11, 1 - back, h, m).getTime() / 1000);
// The scenes' clock: their day is 01/12, so the page's now is 01/12 too, whatever the date of the
// run (on the real clock, every hour of that day read as a date once the run's own day turned).
// Only Date is fixed: the timers run.
const TODAY_NOW = day(18, 0) * 1000;
const tentry = (id, key, kind, title, commands = []) => ({ id, key, kind, title, commands, asked_at: day(9, 0) });
const tgroup = (front, who, since, entries, hour = null) => ({ front, who, hour, since, entries });
const TODAY = {
	timed: [
		// His reminder (`argos_remind` with dele), past its hour by more than an hour (the scene's clock
		// is 18:00) with no proof. It takes the line a third hour took, so the column's room is the same.
		{ ...tgroup('a estufa', { kind: 'reminder', due: day(11, 0) }, day(9, 0), [tentry('t0', 'k3', 'task', 'Ligar para o vidraceiro')], '11:00'), expired: '11:00' },
		tgroup('a estufa', { kind: 'session', name: 'estufa' }, day(9, 0), [tentry('t1', 'k3', 'decision', 'Escolher a lona da estufa às 15:30')], '15:30'),
		tgroup('o app da feira', { kind: 'central', name: 'feira-app' }, day(9, 10), [tentry('t2', 'k8', 'task', 'Reiniciar o app da feira às 17:30', ['bash ~/linhas/feira-reinicio.sh'])], '17:30')
	],
	untimed: [
		tgroup('Posto da horta', { kind: 'chief', sector: 'horta', at: day(13, 26) }, day(22, 55, 2), [tentry('u1', 'k11', 'decision', 'Contratar o posto de crescimento da horta?')]),
		tgroup('Divulgação da feira', { kind: 'chief', sector: 'feira', at: day(5, 1) }, day(12, 7, 1), [tentry('u2', 'k9', 'decision', 'O post do fórum saiu no domingo?')]),
		tgroup('Alarmes do regador', { kind: 'chief', sector: 'horta', at: day(13, 26) }, day(12, 9, 1), [tentry('u3', 'k11', 'decision', 'Os limites do alarme do regador'), tentry('u4', 'k11', 'task', 'Criar o token do regador')]),
		tgroup('a compra de teste', { kind: 'session', name: 'compra' }, day(15, 58, 1), [tentry('u5', 'k12', 'task', 'Uma compra de teste no cartão, pela folha')]),
		tgroup('Os PRs da vitrine', { kind: 'chief', sector: 'vitrine', at: day(6, 48) }, day(20, 5, 1), [tentry('u6', 'k10', 'task', 'Rodar a linha a dos PRs da vitrine', ['bash ~/linhas/vitrine-a.sh']), tentry('u7', 'k10', 'decision', 'A amostra das recomendações serve?')]),
		...Array.from({ length: 9 }, (_, n) => tgroup(`frente ${n + 1} da oficina`, { kind: 'session', name: 'oficina' }, day(1 + n, 0), [tentry(`x${n}`, 'k5', 'task', `Ver o passo ${n + 1} da oficina`)]))
	],
	tally: { open: 322, waiting: 36, answered: 106, replaced: 21, repeated: 46, nobody: 113 }
};
// What left since his look (08:00 of the day), with its proofs.
const TODAY_LEFT = {
	since: day(8, 0),
	left: [
		{ entry: tentry('l1', 'k3', 'task', 'Abrir a janela da estufa'), exit: { by: 'answered', at: day(11, 40) } },
		{ entry: tentry('l2', 'k8', 'task', 'Trocar o cabo da feira'), exit: { by: 'replaced', at: day(10, 5), name: 'feira-app' } }
	],
	news: [
		{ front: 'a estufa', text: 'A lona chegou e foi medida na parede norte.', at: day(13, 2), by: { kind: 'answer', key: 'k3' } },
		{ front: 'Alarmes do regador', text: 'O sensor do regador ligou de novo.', at: day(12, 40), by: { kind: 'board', sector: 'horta' } }
	],
	// The fronts moving without him, by sector, and the count of the rest.
	fronts: {
		moving: [
			{ sector_id: 'horta', id: 'estufa', sector: 'A horta', front: 'A estufa nova', short: 'lona medida → comprar os ganchos', key: 'k3' },
			{ sector_id: 'horta', id: 'regador', sector: 'A horta', front: 'O regador', short: 'sensor trocado → ler a semana', key: null },
			{ sector_id: 'feira', id: 'banca', sector: 'A feira', front: 'A banca de sábado', short: 'fotos prontas → a placa', key: 'k10' },
			{ sector_id: 'feira', id: 'planilha', sector: 'A feira', front: 'A planilha', short: 'somar as notas de novembro', key: null }
		],
		stopped: 12,
		closed: 2
	}
};

// His real day, for the capture a slice is done by (never in the repository): TODAY_JSON names a
// file mounted from outside with the `today` message argosd built from a read-only copy (its `mine`, or
// the whole message with the cut, what left and what happened), TODAY_RAIL one with
// the rail's rows, TODAY_SIZE the window (`2560x1440`) and TODAY_SHARE the terminal's share of it.
// The scene then only draws the window and says whether the lens fits, with no check of its own.
async function todayReal(browser, name, say) {
	const [width, height] = (process.env.TODAY_SIZE ?? '2560x1440').split('x').map(Number);
	// The `today` message's fields: its `mine`, and its cut with what left and happened after it.
	const real = JSON.parse(readFileSync(process.env.TODAY_JSON, 'utf8'));
	const mine = JSON.stringify(real.mine ?? real);
	const cut = JSON.stringify({ since: real.since ?? null, left: real.left ?? [], news: real.news ?? [], fronts: real.fronts });
	const rail = process.env.TODAY_RAIL ? readFileSync(process.env.TODAY_RAIL, 'utf8') : 'null';
	const share = Number(process.env.TODAY_SHARE ?? '0.74');
	// His clock, not the node's: the ages on the lens are read in the page's time zone.
	const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2, timezoneId: process.env.TODAY_TZ ?? 'America/Bahia' });
	page.setDefaultTimeout(20000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html', body: '<!doctype html><title>duck-os</title>' })
	);
	const rows = `(session) => { const r = ${rail}; return r ? r.map((o) => session(o)) : null; }`;
	await page.addInitScript({
		content: `localStorage.setItem('argos.layout', JSON.stringify({ railHidden: false, terminalShare: ${share} })); window.__duckosUp = true; window.__rail = ${rows}; window.__todayOf = () => (${mine}); window.__todayLeftOf = () => (${cut});${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.locator('.sheet-head .switch button', { hasText: 'Hoje' }).click();
	await page.waitForSelector('section.column .today', { state: 'visible' });
	await page.waitForTimeout(800);
	const fit = await page.evaluate(() => {
		const t = document.querySelector('section.column .today');
		const c = document.querySelector('section.column');
		return { over: t.scrollHeight - t.clientHeight, column: Math.round(c.getBoundingClientRect().width), height: t.clientHeight };
	});
	say(`his day fits the screen (column ${fit.column} px wide)`, fit.over <= 0, JSON.stringify(fit));
	await page.screenshot({ path: `${OUT}/real-${name}-today-${width}x${height}.png` });
	// "mais N" open: the rest scrolls inside the column, with "mostrar menos" on screen.
	if (await page.locator('section.column .today .more').count()) {
		await page.locator('section.column .today .more').click();
		await page.waitForTimeout(300);
		const open = await page.evaluate(() => {
			const t = document.querySelector('section.column .today');
			const box = t.getBoundingClientRect();
			const f = t.querySelector('.more').getBoundingClientRect();
			return { over: t.scrollHeight - t.clientHeight, fewer: f.top >= box.top && f.bottom <= box.bottom + 1 };
		});
		say('open, his day still fits, with "mostrar menos" on screen', open.over <= 0 && open.fewer, JSON.stringify(open));
		await page.screenshot({ path: `${OUT}/real-${name}-today-${width}x${height}-open.png` });
	}
	await page.close();
}

// A notebook's column with five fronts that moved since his look: what is his comes first, and the
// room it leaves under it goes to what happened, so no gap stays between the two blocks.
const TODAY_LEFT_FIVE = {
	...TODAY_LEFT,
	news: [
		...TODAY_LEFT.news,
		{ front: 'a vitrine', text: 'As fotos novas da vitrine subiram.', at: day(12, 20), by: { kind: 'board', sector: 'vitrine' } },
		{ front: 'a compra de teste', text: 'A compra no cartão passou.', at: day(11, 5), by: { kind: 'answer', key: 'k12' } },
		{ front: 'o posto da horta', text: 'O chefe da horta escreveu o quadro.', at: day(9, 30), by: { kind: 'board', sector: 'horta' } }
	]
};

async function todayNotebook(browser, say, mine = TODAY, label = 'many') {
	const page = await browser.newPage({ viewport: { width: 1512, height: 945 }, deviceScaleFactor: 2 });
	await page.clock.setFixedTime(TODAY_NOW);
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html', body: '<!doctype html><title>duck-os</title>' })
	);
	await page.addInitScript({
		content: `localStorage.setItem('argos.layout', JSON.stringify({ railHidden: false, terminalShare: 0.74 })); window.__duckosUp = true; window.__todayOf = () => (${JSON.stringify(mine)}); window.__todayLeftOf = () => (${JSON.stringify(TODAY_LEFT_FIVE)});${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.locator('.sheet-head .switch button', { hasText: 'Hoje' }).click();
	await page.waitForSelector('section.column .today .left .news', { state: 'visible' });
	await page.waitForTimeout(800);
	const seen = await page.evaluate(() => {
		const t = document.querySelector('section.column .today');
		const mine = t.querySelector('section:not(.left):not(.fronts)').getBoundingClientRect();
		const left = t.querySelector('section.left').getBoundingClientRect();
		const lines = [...t.querySelectorAll('section.left .news li')].map((n) => n.getBoundingClientRect().height);
		return {
			over: t.scrollHeight - t.clientHeight,
			column: Math.round(t.getBoundingClientRect().width),
			gap: Math.round(left.top - mine.bottom),
			lines: lines.length,
			line: Math.round(Math.min(...lines)),
			moreMine: t.querySelector('section:not(.left):not(.fronts) .more')?.textContent?.trim() ?? null,
			moreNews: t.querySelector('section.left .news + .word')?.textContent?.trim() ?? null
		};
	});
	if (label === 'few') {
		// Two fronts of his leave most of the column: what happened grows to all five, in any engine.
		say(
			'on a notebook with little of his, what happened grows into the room up to five lines',
			seen.over <= 0 && seen.lines === 5 && seen.moreNews === null,
			JSON.stringify(seen)
		);
		await page.close();
		return;
	}
	say(
		'on a notebook, what happened takes the room his list leaves: no gap between the two blocks',
		seen.over <= 0 && seen.moreMine !== null && seen.lines >= 2 && (seen.moreNews === null || seen.gap < seen.line),
		JSON.stringify(seen)
	);
	await page.screenshot({ path: `${OUT}/notebook-today-1512x945.png` });
	// "mais N desde que você olhou" open: his list stays as it was, the rest scrolls inside the block,
	// and "mostrar menos" closes it.
	const mineOf = () =>
		page.evaluate(() => {
			const t = document.querySelector('section.column .today');
			return {
				untimed: t.querySelectorAll('section:not(.left):not(.fronts) li.untimed').length,
				more: t.querySelector('section:not(.left):not(.fronts) .more')?.textContent?.trim() ?? null,
				over: t.scrollHeight - t.clientHeight,
				news: t.querySelectorAll('section.left .news li').length,
				word: t.querySelector('section.left .news + .word')?.textContent?.trim() ?? null
			};
		});
	const closed = await mineOf();
	await page.locator('section.column .today section.left .news + .word').click();
	await page.waitForTimeout(400);
	const opened = await mineOf();
	say(
		'"mais N desde que você olhou" open keeps his list on screen, and "mostrar menos" is there',
		opened.untimed === closed.untimed && opened.more === closed.more && opened.over <= 0 && opened.news === 5 && opened.word === 'mostrar menos',
		JSON.stringify({ closed, opened })
	);
	await page.locator('section.column .today section.left .news + .word').click();
	await page.waitForTimeout(400);
	const again = await mineOf();
	say('"mostrar menos" closes what happened again', JSON.stringify(again) === JSON.stringify(closed), JSON.stringify(again));
	// The fronts moving without him come after what happened: on a notebook, "mais N andando" opens
	// them in place, his list stays, and what happened steps aside.
	const frontsOf = () =>
		page.evaluate(() => {
			const t = document.querySelector('section.column .today');
			return {
				untimed: t.querySelectorAll('section:not(.left):not(.fronts) li.untimed').length,
				more: t.querySelector('section:not(.left):not(.fronts) .more')?.textContent?.trim() ?? null,
				lines: t.querySelectorAll('section.fronts li').length,
				head: Math.round(t.querySelector('section.fronts h2')?.getBoundingClientRect().height ?? 0),
				foot: t.querySelector('section.fronts .foot')?.textContent?.replace(/\s+/g, ' ').trim() ?? null,
				left: t.querySelector('section.left') !== null,
				over: t.scrollHeight - t.clientHeight
			};
		});
	const shut = await frontsOf();
	const hidden = 4 - shut.lines;
	say(
		'on a notebook, the fronts moving without him get what is left, and the rest is "mais N andando"',
		shut.over <= 0 && hidden > 0 && shut.head > 0 && shut.head < 20 && shut.foot === `mais ${hidden} andando · 12 paradas · 2 fecharam hoje`,
		JSON.stringify(shut)
	);
	await page.locator('section.column .today section.fronts .foot .word').click();
	await page.waitForTimeout(400);
	const wide = await frontsOf();
	say(
		'"mais N andando" open keeps his list, what happened steps aside, and "mostrar menos" is there',
		wide.lines === 4 &&
			wide.untimed === shut.untimed &&
			wide.more === shut.more &&
			!wide.left &&
			wide.over <= 0 &&
			wide.foot === 'mostrar menos · 12 paradas · 2 fecharam hoje',
		JSON.stringify(wide)
	);
	await page.locator('section.column .today section.fronts .foot .word').click();
	await page.waitForTimeout(400);
	const back = await frontsOf();
	say('"mostrar menos" closes the fronts again', JSON.stringify(back) === JSON.stringify(shut), JSON.stringify(back));
	await page.close();
}

async function today(browser, name, say) {
	if (process.env.TODAY_JSON) return todayReal(browser, name, say);
	const mock = await browser.newPage({ viewport: { width: 640, height: 1000 }, deviceScaleFactor: 2 });
	await mock.goto(TODAY_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(400);
	await mock.screenshot({ path: `${OUT}/mock-${name}-today.png`, fullPage: true });
	await mock.close();

	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 }, deviceScaleFactor: 2 });
	await page.clock.setFixedTime(TODAY_NOW);
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html', body: '<!doctype html><title>duck-os</title>' })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__todayOf = () => (${JSON.stringify(TODAY)}); window.__todayLeftOf = () => (${JSON.stringify(TODAY_LEFT)});${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	const lenses = await page.evaluate(() => [...document.querySelectorAll('.sheet-head .switch button')].map((b) => b.textContent.trim()));
	say('the Hoje comes first in the switch', lenses[0] === 'Hoje', JSON.stringify(lenses));
	await page.locator('.sheet-head .switch button', { hasText: 'Hoje' }).click();
	await page.waitForSelector('section.column .today', { state: 'visible' });
	await page.waitForTimeout(600);
	const seen = await page.evaluate(() => ({
		frames: document.querySelectorAll('section.column iframe').length,
		timed: [...document.querySelectorAll('section.column .today li.timed .when')].map((n) => n.textContent.trim()),
		untimed: [...document.querySelectorAll('section.column .today li.untimed .what')].map((n) => n.textContent.replace(/\s+/g, ' ').trim()),
		more: document.querySelector('section.column .today .more')?.textContent?.trim() ?? null,
		over: (() => {
			const t = document.querySelector('section.column .today');
			return t.scrollHeight - t.clientHeight;
		})()
	}));
	say('no frame of the duck-os', seen.frames === 0, String(seen.frames));
	say('what has an hour first, by the hour', JSON.stringify(seen.timed) === JSON.stringify(['11:00', '15:30', '17:30']), JSON.stringify(seen.timed));
	const reminder = await page.evaluate(() => {
		const li = document.querySelector('section.column .today li.timed');
		const late = li?.querySelector('.expired');
		return {
			late: late?.textContent?.trim() ?? null,
			color: late ? getComputedStyle(late).color : null,
			who: li?.querySelector('.sub')?.textContent?.replace(/\s+/g, ' ').trim() ?? null
		};
	});
	say(
		'his reminder past its hour says it expired, in terracotta',
		reminder.late === 'venceu às 11:00' && reminder.color === 'rgb(217, 139, 95)' && reminder.who === 'a estufa · lembrete seu',
		JSON.stringify(reminder)
	);
	say('the rest from the oldest', seen.untimed[0]?.includes('posto de crescimento') && seen.untimed[1]?.includes('fórum'), JSON.stringify(seen.untimed.slice(0, 3)));
	say('two requests of one front are one line', seen.untimed.some((t) => t.includes('(+1)')), JSON.stringify(seen.untimed));
	say('the screen is the ceiling: nothing below the fold, and "mais N" for the rest', seen.over <= 0 && /^mais \d+ esperando você$/.test(seen.more ?? ''), `${seen.over} ${seen.more}`);
	const named = await page.evaluate(() => {
		const text = document.querySelector('section.column .today')?.textContent ?? '';
		return /\b(k\d+|t\d|u\d|x\d)\b/.test(text) ? ['key or id'] : [];
	});
	say('no key or id on screen', named.length === 0, JSON.stringify(named));
	const column = await page.locator('section.column').boundingBox();
	await page.screenshot({ path: `${OUT}/app-${name}-today.png`, clip: column });
	await page.locator('section.column .today .more').click();
	await page.waitForTimeout(200);
	// Open, every line is reachable on screen: the list scrolls inside the column, the last line
	// scrolls into it, and "mostrar menos" stays in the column, not below its edge.
	const placed = await page.evaluate(() => {
		const today = document.querySelector('section.column .today');
		const box = today.getBoundingClientRect();
		const rows = [...today.querySelectorAll('li.untimed')];
		const last = rows[rows.length - 1];
		last.scrollIntoView({ block: 'nearest' });
		const r = last.getBoundingClientRect();
		const fewer = today.querySelector('.more');
		const f = fewer.getBoundingClientRect();
		const inside = (q) => q.top >= box.top - 1 && q.bottom <= box.bottom + 1 && q.height > 0;
		return {
			lines: rows.length,
			last: inside(r),
			fewer: fewer.textContent.trim(),
			fewerInside: inside(f),
			over: today.scrollHeight - today.clientHeight,
			window: r.bottom <= window.innerHeight
		};
	});
	say(
		'"mais" opens the rest in place, every line on screen',
		placed.lines === TODAY_UNTIMED && placed.last && placed.window && placed.fewer === 'mostrar menos' && placed.fewerInside && placed.over <= 0,
		JSON.stringify(placed)
	);
	const aside = await page.evaluate(() => document.querySelector('section.column .today .left') === null);
	say('open, what happened steps aside for the list', aside, String(aside));
	await page.locator('section.column .today .more').click();
	await page.waitForTimeout(300);
	const closed = await page.evaluate(() => document.querySelector('section.column .today .more')?.textContent?.trim() ?? null);
	say('"mostrar menos" closes it again', /^mais \d+ esperando você$/.test(closed ?? ''), String(closed));
	await page.locator('section.column .today li.timed .what').first().click();
	await page.waitForTimeout(300);
	const chosen = await page.evaluate(() => document.querySelector('.sheet-head .name')?.textContent ?? null);
	const want = await page.evaluate(() => window.__sessions.find((s) => s.key === 'k3')?.name ?? null);
	say('a click on a line chooses the row that asked', chosen === want, `${chosen} / ${want}`);
	// What left since his look: one line, and "ver" opens each exit with its proof and "desfazer".
	await page.locator('.sheet-head .switch button', { hasText: 'Hoje' }).click();
	await page.waitForSelector('section.column .today .left', { state: 'visible' });
	const since = await page.evaluate(() => ({
		title: document.querySelector('section.column .today .left h2')?.textContent?.replace(/\s+/g, ' ').trim() ?? null,
		news: [...document.querySelectorAll('section.column .today .left .news li')].map((n) => n.textContent.replace(/\s+/g, ' ').trim()),
		head: document.querySelector('section.column .today .left .head span')?.textContent?.trim() ?? null
	}));
	say(
		'what happened since his look, one line per front, and what left in one line',
		since.title === 'Desde que você olhou às 08:00' &&
			JSON.stringify(since.news) ===
				JSON.stringify(['13:02a estufa A lona chegou e foi medida na parede norte.', '12:40Alarmes do regador O sensor do regador ligou de novo.']) &&
			since.head === '2 saíram',
		JSON.stringify(since)
	);
	// The fronts moving without him: a sector's label once, each front in one line, and the rest counted.
	const fronts = () =>
		page.evaluate(() => {
			const s = document.querySelector('section.column .today .fronts');
			const t = document.querySelector('section.column .today');
			return {
				title: s?.querySelector('h2')?.textContent?.replace(/\s+/g, ' ').trim() ?? null,
				lines: [...(s?.querySelectorAll('li') ?? [])].map((li) => [
					li.querySelector('.sector')?.textContent?.trim() ?? '',
					li.querySelector('.said')?.textContent?.replace(/\s+/g, ' ').trim() ?? ''
				]),
				foot: s?.querySelector('.foot')?.textContent?.replace(/\s+/g, ' ').trim() ?? null,
				one: [...(s?.querySelectorAll('.said') ?? [])].every((n) => n.getBoundingClientRect().height < 24),
				left: document.querySelector('section.column .today .left') !== null,
				over: t.scrollHeight - t.clientHeight
			};
		});
	const seenFronts = await fronts();
	say(
		'the fronts moving without him, one line each by sector, and the rest counted',
		seenFronts.title === 'Frentes andando sem você onde está → o que vem' &&
			seenFronts.lines.length >= 3 &&
			JSON.stringify(seenFronts.lines.slice(0, 3)) ===
				JSON.stringify([
					['A horta', 'A estufa nova · lona medida → comprar os ganchos'],
					['', 'O regador · sensor trocado → ler a semana'],
					['A feira', 'A banca de sábado · fotos prontas → a placa']
				]) &&
			seenFronts.foot.endsWith('12 paradas · 2 fecharam hoje') &&
			seenFronts.one &&
			seenFronts.over <= 0,
		JSON.stringify(seenFronts)
	);
	if (seenFronts.lines.length < 4) {
		await page.locator('section.column .today .fronts .foot .word').click();
		await page.waitForTimeout(300);
		const opened = await fronts();
		say(
			'"mais N andando" opens the rest in place, and what happened steps aside',
			opened.lines.length === 4 && !opened.left && opened.over <= 0 && opened.foot.startsWith('mostrar menos'),
			JSON.stringify(opened)
		);
		await page.locator('section.column .today .fronts .foot .word').click();
		await page.waitForTimeout(300);
		const shut = await fronts();
		say('"mostrar menos" closes the fronts again', JSON.stringify(shut) === JSON.stringify(seenFronts), JSON.stringify(shut));
	}
	await page.locator('section.column .today .left .head .word').click();
	await page.waitForTimeout(200);
	const proofs = await page.evaluate(() =>
		[...document.querySelectorAll('section.column .today .left li .sub')].map((n) => n.textContent.replace(/\s+/g, ' ').trim())
	);
	say(
		'"ver" shows each exit with its proof',
		proofs[0] === 'você respondeu às 11:40 · desfazer' && proofs[1] === 'a feira-app disse que acabou, às 10:05 · desfazer',
		JSON.stringify(proofs)
	);
	const over = await page.evaluate(() => {
		const t = document.querySelector('section.column .today');
		return t.scrollHeight - t.clientHeight;
	});
	say('open, it still fits the screen', over <= 0, String(over));
	await page.locator('section.column .today .left li .word').first().click();
	await page.waitForTimeout(300);
	const kept = await page.evaluate(() => ({
		sent: window.__todayKept ?? [],
		titles: [...document.querySelectorAll('section.column .today .left li .title')].map((n) => n.textContent.trim())
	}));
	say(
		'"desfazer" keeps it his, and it leaves the list',
		JSON.stringify(kept.sent) === '["l1"]' && JSON.stringify(kept.titles) === '["Trocar o cabo da feira"]',
		JSON.stringify(kept)
	);
	await page.bringToFront();
	await page.waitForTimeout(3500);
	const looked = await page.evaluate(() => window.__todaySeen ?? []);
	say('in front for a while, it counts as his look', looked.length >= 1, JSON.stringify(looked));
	// The first click of the scene chose k3: the banca's row is another.
	await page.locator('section.column .today .fronts button.said', { hasText: 'A banca de sábado' }).click();
	await page.waitForTimeout(300);
	const picked = await page.evaluate(() => document.querySelector('.sheet-head .name')?.textContent ?? null);
	const wanted = await page.evaluate(() => window.__sessions.find((s) => s.key === 'k10')?.name ?? null);
	say('a click on a front chooses its row', !!wanted && picked === wanted, `${picked} / ${wanted}`);
	await page.close();
	await todayNotebook(browser, say);
	await todayNotebook(browser, say, { ...TODAY, timed: [], untimed: TODAY.untimed.slice(0, 2) }, 'few');
}
const TODAY_UNTIMED = TODAY.untimed.length;

// The pause (approved sample of 28/11, `pause-sample.html`, with invented names): the button at the
// right of the rail's foot, the band at the top of the rail, the seal of each row and the veil over a
// frozen chosen session, in the three moments of the sample (before, paused, resuming). The stub
// pauses as argosd does: what rests closes, the rest freezes, and the band is argosd's words.
const PAUSE_SAMPLE = 'file:///harness/pause-sample.html';
const PAUSE_RAIL = `(session) => [
	session({ number: 1, name: 'central', central: true, activity: 'working' }),
	session({ number: 2, name: 'estufa-prateleiras', activity: 'working' }),
	session({ number: 3, name: 'feira-planilha', activity: 'waiting', reason: 'question' }),
	session({ number: 4, name: 'canteiro-mudas' }),
	session({ number: 5, name: 'sementes-fornecedora' }),
	session({ number: 6, name: 'vitrine-revisao', activity: 'working' }),
	session({ number: 7, name: 'regador-sensor' }),
	session({ number: 8, name: 'composteira', open: false, activity: null, closed_at: 1, pid: null, asleep: true })
].map((s) => ({ ...s, cwd: '/Users/v/oficina/estufa' }))`;
const PAUSE_SCREEN = `(s) => s.name === 'estufa-prateleiras' ? '\\x1b[2m❯ monta o desenho das prateleiras com as medidas da parede norte\\x1b[0m\\r\\n\\r\\n\\x1b[36m●\\x1b[0m Bash(python3 medidas.py --parede norte)\\r\\n  \\x1b[2m⎿  lendo 14 medidas…\\x1b[0m\\r\\n\\r\\n\\x1b[36m✶\\x1b[0m Medindo… (2m 14s · ↓ 3.1k tokens)\\r\\n' : null`;

async function pause(browser, name, say) {
	const mock = await browser.newPage({ viewport: { width: 1000, height: 1700 }, deviceScaleFactor: 2 });
	await mock.goto(PAUSE_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(400);
	const moments = ['before', 'paused', 'resuming'];
	const sections = mock.locator('section');
	for (let i = 0; i < moments.length; i++) await sections.nth(i).screenshot({ path: `${OUT}/mock-${name}-pause-${moments[i]}.png` });
	await mock.close();

	const page = await browser.newPage({ viewport: { width: 1200, height: 720 }, deviceScaleFactor: 2 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__keepAcrossReload = true; window.__rail = ${PAUSE_RAIL}; window.__screenOf = ${PAUSE_SCREEN}; window.__profiles = [{ id: 'workspace', root: '/Users/v/oficina', label: 'Oficina' }];${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');
	await page.waitForTimeout(600);
	const mac = !(await offMac(page));
	const foot = () =>
		page.evaluate(() => {
			const footer = document.querySelector('.rail footer');
			const button = footer?.querySelector('button.pause');
			const boxes = [...(footer?.querySelectorAll('button') ?? [])].map((b) => b.getBoundingClientRect());
			const box = footer?.getBoundingClientRect();
			return {
				buttons: boxes.length,
				title: button?.title ?? null,
				on: !!button?.classList.contains('on'),
				oneLine: boxes.every((b) => Math.abs(b.top - boxes[0].top) < 2),
				inside: !!box && boxes.every((b) => b.left >= box.left - 0.5 && b.right <= box.right + 0.5),
				atRight: !!button && !!box && box.right - button.getBoundingClientRect().right < 6
			};
		});
	const before = await foot();
	const tip = mac ? 'Pausar todas as sessões (⇧⌘.)' : 'Pausar todas as sessões';
	say(
		'before: the pause is an icon at the right of the rail\'s foot, on one line with the two words',
		before.buttons === 3 && before.title === tip && !before.on && before.oneLine && before.inside && before.atRight,
		JSON.stringify(before)
	);
	// A key in the chosen terminal goes, before the pause: the check after it means something.
	const focusTerminal = () => page.evaluate(() => document.querySelector('.host.shown .xterm-helper-textarea')?.focus());
	await focusTerminal();
	await page.keyboard.type('a');
	await page.waitForTimeout(200);
	const typedBefore = await page.evaluate(() => window.__calls.filter((c) => c.op === 'input' && c.key === 'k2').length);
	say('before: a key in the chosen terminal reaches its session', typedBefore >= 1, String(typedBefore));
	await page.screenshot({ path: `${OUT}/app-${name}-pause-before.png` });

	await page.click('.rail footer button.pause');
	await page.waitForSelector('.rail .band:not(.going)');
	await page.waitForTimeout(400);
	const held = await page.evaluate(() => ({
		shown: [...document.querySelectorAll('.rail .row.paused .why span')].filter((s) => s.getBoundingClientRect().height > 10).length,
		asked: window.__calls.filter((c) => c.op === 'pause').length,
		dialog: !!document.querySelector('dialog[open]'),
		band: document.querySelector('.rail .band p')?.textContent?.replace(/\s+/g, ' ').trim() ?? null,
		lead: document.querySelector('.rail .band b')?.textContent ?? null,
		retomar: document.querySelector('.rail .band button')?.textContent?.trim() ?? null,
		seals: Object.fromEntries([...document.querySelectorAll('.rail .row[data-key]')].map((r) => [r.dataset.key, r.classList.contains('paused') ? r.querySelector('.why span')?.textContent : null])),
		dots: document.querySelectorAll('.rail .row .dot.paused').length,
		plate: document.querySelector('.plate .line')?.textContent?.trim() ?? null,
		pane: document.querySelector('.sheet-head .state')?.textContent?.trim() ?? null,
		veil: document.querySelector('section.terminal .veil h2')?.textContent?.trim() ?? null,
		veilLine: document.querySelector('section.terminal .veil p')?.textContent?.trim() ?? null,
		others: document.querySelector('section.terminal .veil .acts span')?.textContent?.trim() ?? null
	}));
	say('paused: one click, no dialog, the pause asked of argosd', held.asked === 1 && !held.dialog, JSON.stringify(held));
	say(
		'paused: the band at the top of the rail says argosd\'s words, the first sentence in bold, with Retomar',
		/^Pausado desde \d\d:\d\d\. 4 congeladas, 3 fechadas sem perda\.$/.test(held.band ?? '') && /^Pausado desde \d\d:\d\d\.$/.test(held.lead ?? '') && held.retomar === 'Retomar',
		`${held.band} / ${held.lead} / ${held.retomar}`
	);
	say(
		'paused: each row in the pause has the seal in place of its state, the asleep one keeps its own',
		held.seals.k2 === 'pausada, congelada no meio do turno' && held.seals.k3 === 'pausada, congelada' && held.seals.k4 === 'pausada, fechada sem perda' && held.seals.k6 === 'pausada, congelada no meio do turno' && held.seals.k8 === null && held.dots === 6 && held.shown === 6,
		JSON.stringify({ ...held.seals, shown: held.shown })
	);
	say('paused: the central\'s plate and the pane say pausada', held.plate === 'pausada' && held.pane === 'pausada', `${held.plate} / ${held.pane}`);
	say(
		'paused: the veil over the frozen chosen terminal, with "retomar esta" and the others staying',
		held.veil === 'Esta sessão está pausada.' && held.veilLine === 'O que ela fazia continua de onde parou quando você retomar.' && held.others === 'As outras seguem pausadas.',
		JSON.stringify([held.veil, held.veilLine, held.others])
	);
	const pausedFoot = await foot();
	const resumeTip = mac ? 'Retomar as sessões pausadas (⇧⌘.)' : 'Retomar as sessões pausadas';
	say('paused: the button is the triangle in gold, saying it resumes', pausedFoot.on && pausedFoot.title === resumeTip, JSON.stringify(pausedFoot));
	const sentBefore = await page.evaluate(() => window.__calls.length);
	await focusTerminal();
	await page.keyboard.type('xyz');
	await page.waitForTimeout(300);
	const leaked = await page.evaluate((from) => window.__calls.slice(from).filter((c) => c.op === 'input' && c.key === 'k2').length, sentBefore);
	say('paused: a key in the frozen terminal never leaves the page', leaked === 0, String(leaked));
	await page.screenshot({ path: `${OUT}/app-${name}-pause-paused.png` });

	// The page reloads with the pause held (a crash of its renderer, a reload): no new hello, so
	// argosd says no pause; the shell's copy (the Hub) does, and the band and the button stay.
	await page.reload({ waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');
	await page.waitForTimeout(600);
	const reloaded = await page.evaluate(() => ({
		band: document.querySelector('.rail .band:not(.going) p')?.textContent?.replace(/\s+/g, ' ').trim() ?? null,
		retomar: !!document.querySelector('.rail .band button'),
		veil: !!document.querySelector('section.terminal .veil'),
		seals: document.querySelectorAll('.rail .row.paused').length
	}));
	const reloadedFoot = await foot();
	say(
		'reloaded with the pause held: the band, its Retomar, the veil and the button that resumes are still there',
		/^Pausado desde \d\d:\d\d\./.test(reloaded.band ?? '') && reloaded.retomar && reloaded.veil && reloaded.seals === 6 && reloadedFoot.on && reloadedFoot.title === resumeTip,
		JSON.stringify({ ...reloaded, foot: reloadedFoot })
	);

	await page.click('.rail .band button');
	await page.waitForSelector('.rail .band.going');
	// The seals fold back under the names (0.36 s).
	await page.waitForTimeout(900);
	const going = await page.evaluate(() => ({
		asked: window.__calls.filter((c) => c.op === 'pause_resume').length,
		band: document.querySelector('.rail .band p')?.textContent?.replace(/\s+/g, ' ').trim() ?? null,
		button: !!document.querySelector('.rail .band button'),
		paused: document.querySelectorAll('.rail .row.paused').length,
		queued: [...document.querySelectorAll('.rail .row[data-key]')].filter((r) => r.querySelector('.pick')?.title === 'na fila').length,
		veil: !!document.querySelector('section.terminal .veil')
	}));
	say(
		'resuming: the band says who came back and who waits the waves, with no button, and nothing stays paused',
		going.asked === 1 && going.band === 'Retomando: 4 voltaram, 3 na fila das ondas.' && !going.button && going.paused === 0 && going.queued === 3 && !going.veil,
		JSON.stringify(going)
	);
	const resumedFoot = await foot();
	say('resuming: the button pauses again', !resumedFoot.on && resumedFoot.title === tip, JSON.stringify(resumedFoot));
	await page.screenshot({ path: `${OUT}/app-${name}-pause-resuming.png` });
	await page.waitForTimeout(9500);
	const gone = await page.evaluate(() => !!document.querySelector('.rail .band'));
	say('resuming: the band goes 10 s after the resume', !gone);

	// "retomar esta": that one row only, by its key.
	await page.click('.rail footer button.pause');
	await page.waitForSelector('section.terminal .veil');
	await page.click('section.terminal .veil .acts button');
	await page.waitForSelector('section.terminal .veil', { state: 'detached' });
	await page.waitForTimeout(300);
	const one = await page.evaluate(() => ({
		asked: window.__calls.filter((c) => c.op === 'pause_resume_one').map((c) => c.key),
		still: document.querySelectorAll('.rail .row.paused').length,
		band: !!document.querySelector('.rail .band:not(.going)'),
		// The button went with the veil: the keys are back in the session's terminal, not on the body.
		focus: !!document.activeElement?.closest?.('section.terminal .host.shown')
	}));
	say('"retomar esta" takes that row out, and the others stay paused', JSON.stringify(one.asked) === '["k2"]' && one.still > 0 && one.band, JSON.stringify(one));
	const typedFrom = await page.evaluate(() => window.__calls.length);
	await page.keyboard.type('q');
	await page.waitForTimeout(300);
	const after = await page.evaluate((from) => window.__calls.slice(from).filter((c) => c.op === 'input' && c.key === 'k2').map((c) => atob(c.data)), typedFrom);
	say('after "retomar esta" the keys are the session terminal\'s: the next key typed reaches it', one.focus && after.join('') === 'q', JSON.stringify({ focus: one.focus, after }));
	say('no page error in the pause', errors.length === 0, errors.slice(0, 3).join(' | '));
	await page.close();
}

// The native document tab (step 5 of the accelerated order), beside the sample he chose on 28/11
// (`doc-tab-sample.html`, direction B, invented text): a note the shell reads, drawn by the window
// with no frame, the body in Newsreader. The stub hands the blocks the core would give
// (`window.__noteOf`); a note it refuses as out of the folders goes to the duck-os page, as before.
const DOC_SAMPLE = 'file:///harness/doc-tab-sample.html';
const NOTE_PATH = '/Users/v/oficina/cerebro/projetos/estufa-do-quintal.md';
const BIG_PATH = '/Users/v/oficina/notas/diario-2025.md';
const noteText = (text) => ({ kind: 'text', text });
const noteLinkTo = (to, words) => ({ kind: 'link', to, spans: [noteText(words)] });
const noteWiki = (name) => noteLinkTo({ kind: 'wiki', name }, name);
const notePara = (...spans) => ({ kind: 'paragraph', spans });
const noteItem = (task, ...spans) => ({ task, blocks: [notePara(...spans)] });
const NOTE = {
	title: 'Estufa do quintal',
	blocks: [
		{ kind: 'heading', level: 1, id: 'estufa-do-quintal', spans: [noteText('Estufa do quintal')] },
		notePara(
			noteText('A estufa fica encostada no muro do fundo, onde o sol bate das '),
			{ kind: 'strong', spans: [noteText('8h às 14h')] },
			noteText('. As mudas saem do '),
			noteWiki('canteiro'),
			noteText(' quando passam de quatro folhas, e o verniz das tábuas é o '),
			{ kind: 'code', text: 'marítimo fosco' },
			noteText(', comprado na '),
			noteLinkTo({ kind: 'web', url: 'https://exemplo.com/feira' }, 'feira de sábado'),
			noteText('. '),
			{ kind: 'emphasis', spans: [noteText('Nada de plástico no telhado')] },
			noteText(': esquenta demais em janeiro.')
		),
		{ kind: 'heading', level: 2, id: 'o-que-falta', spans: [noteText('O que falta')] },
		{
			kind: 'list',
			start: null,
			items: [
				noteItem(true, noteText('Medir o muro e o portão')),
				noteItem(true, noteText('Comprar as tábuas de pinus')),
				noteItem(false, noteText('Passar duas demãos de verniz, com um dia entre elas')),
				noteItem(false, noteText('Montar as prateleiras, pelo '), noteLinkTo({ kind: 'note', path: 'prateleiras.md', anchor: null }, 'plano das prateleiras'))
			]
		},
		{ kind: 'callout', tone: 'sea', label: 'Lembrete', blocks: [notePara(noteText('O verniz precisa de dois dias secando antes de qualquer vaso subir na prateleira.'))] },
		{ kind: 'heading', level: 3, id: 'rega', spans: [noteText('Rega')] },
		{
			kind: 'list',
			start: 1,
			items: [
				noteItem(null, noteText('De manhã, antes do sol chegar ao muro.')),
				noteItem(null, noteText('Só a zona norte nos dias nublados.')),
				noteItem(null, noteText('Nunca nas folhas das '), noteWiki('mudas-de-inverno'), noteText('.'))
			]
		},
		{ kind: 'code', lang: 'shell', text: 'rega --zona norte --minutos 12\n# o timer desliga sozinho\n' },
		{ kind: 'quote', blocks: [notePara(noteText('Estufa boa é a que você esquece aberta e nada morre.'))] },
		{
			kind: 'table',
			align: ['none', 'none', 'right'],
			head: [[noteText('Planta')], [noteText('Água')], [noteText('Sol')]],
			rows: [
				[[noteText('Manjericão')], [noteText('todo dia')], [noteText('6 h')]],
				[[noteText('Tomate-cereja')], [noteText('dia sim, dia não')], [noteText('8 h')]],
				[[noteText('Alecrim')], [noteText('uma vez por semana')], [noteText('6 h')]]
			]
		},
		{ kind: 'callout', tone: 'call', label: 'Atenção', blocks: [notePara(noteText('A tomada do quintal não tem aterramento; o timer da rega vai na de dentro.'))] },
		{ kind: 'rule' },
		notePara(noteText('Veja também: '), noteWiki('canteiro'), noteText(', '), noteWiki('compostagem'), noteText('.'))
	],
	// Where the shell found each wikilink in the vault: one in another folder, one with no note.
	wikis: {
		canteiro: '/Users/v/oficina/cerebro/hortas/canteiro.md',
		compostagem: '/Users/v/oficina/cerebro/projetos/compostagem.md',
		'mudas-de-inverno': null
	}
};

async function docTab(browser, name, say) {
	const mock = await browser.newPage({ viewport: { width: 1140, height: 900 }, deviceScaleFactor: 2 });
	await mock.goto(DOC_SAMPLE, { waitUntil: 'load', timeout: 30000 });
	await mock.waitForTimeout(400);
	await mock.screenshot({ path: `${OUT}/mock-${name}-doc-tab.png`, fullPage: true });
	await mock.close();

	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 }, deviceScaleFactor: 2 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	let asked = 0;
	await page.route('http://localhost:3200/**', (route) => {
		if (route.request().url().includes('/embed/wiki/open')) asked++;
		return route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: LINK_FRAME });
	});
	await page.addInitScript({
		content: `window.__duckosUp = true;
window.__readOf = (l) => (l.kind === 'path' && l.path.endsWith('.md') ? l.path : null);
window.__noteOf = (p) => (p === ${JSON.stringify(NOTE_PATH)} ? ${JSON.stringify(NOTE)} : p === ${JSON.stringify(BIG_PATH)} ? 'O documento passa de 2 MB.' : undefined);${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');
	const pending = async () => {
		for (let i = 0; i < 80; i++) {
			const f = page.frames().find((x) => x.url().includes('/embed/pending?session='));
			if (f && (await f.evaluate(() => typeof window.__open === 'function').catch(() => false))) return f;
			await page.waitForTimeout(100);
		}
		return null;
	};
	await (await pending())?.evaluate((p) => window.__open(p), NOTE_PATH);
	await page.waitForSelector('section.column .note h1', { state: 'visible' });
	await page.waitForTimeout(400);
	const seen = await page.evaluate(() => {
		const note = document.querySelector('section.column .note');
		const style = (el) => (el ? getComputedStyle(el).fontFamily : null);
		return {
			frames: document.querySelectorAll('section.column iframe').length,
			tab: document.querySelector('section.column .tabs .tab.on .name')?.textContent.trim() ?? null,
			h1: note.querySelector('h1')?.textContent ?? null,
			body: style(note.querySelector('p')),
			tasks: note.querySelectorAll('li.task').length,
			done: note.querySelectorAll('li.task.done').length,
			wikis: note.querySelectorAll('a.wiki').length,
			missing: [...note.querySelectorAll('a.missing')].map((a) => a.textContent),
			// No link of the note carries an address out of the page.
			hrefs: [...note.querySelectorAll('a')].every((a) => !a.hasAttribute('href')),
			web: note.querySelectorAll('a.web svg').length,
			// By the tone's own class: Svelte adds a class of its own to every scoped element.
			callouts: [...note.querySelectorAll('.callout')].map((c) => ['sea', 'call', 'gold', 'plain'].find((t) => c.classList.contains(t)) ?? null),
			cells: note.querySelectorAll('td').length,
			copy: note.querySelector('.code .bar button')?.textContent ?? null,
			html: note.innerHTML.includes('<script')
		};
	});
	say(
		'the note is drawn by the window: no frame, the tab says its title, the body in Newsreader',
		seen.frames === 0 && seen.tab === 'Estufa do quintal' && seen.h1 === 'Estufa do quintal' && /Newsreader/.test(seen.body ?? ''),
		JSON.stringify(seen)
	);
	say(
		'tasks, wikilinks, the web mark, the callouts by tone, the table and "copiar" are there',
		seen.tasks === 4 && seen.done === 2 && seen.wikis === 4 && seen.web === 1 && JSON.stringify(seen.callouts) === '["sea","call"]' && seen.cells === 9 && seen.copy === 'copiar',
		JSON.stringify(seen)
	);
	say('the duck-os was asked for no note', asked === 0, String(asked));
	const column = await page.locator('section.column').boundingBox();
	await page.screenshot({ path: `${OUT}/app-${name}-doc-tab.png`, clip: column });

	// A wikilink opens the note the shell found by its name in the vault; one with no note is dimmed
	// and opens nothing.
	say('a wikilink with no note is dimmed, and no link carries an address', JSON.stringify(seen.missing) === '["mudas-de-inverno"]' && seen.hrefs, JSON.stringify(seen));
	const before = await page.evaluate(() => window.__calls.filter((c) => c.op === 'open_link').length);
	await page.locator('section.column .note a.missing').click();
	await page.waitForTimeout(300);
	const after = await page.evaluate(() => window.__calls.filter((c) => c.op === 'open_link').length);
	say('a wikilink with no note opens nothing', after === before, `${before} -> ${after}`);
	// A link to another note asks the window, from the note's folder (it opens in a tab of its own).
	await page.locator('section.column .note a', { hasText: 'plano das prateleiras' }).click();
	await page.waitForTimeout(300);
	const followed = await page.evaluate(() => window.__calls.filter((c) => c.op === 'open_link').map((c) => c.link?.path ?? c.link?.url).pop());
	say('a link to another note opens from the note folder', followed === '/Users/v/oficina/cerebro/projetos/prateleiras.md', String(followed));
	await page.locator('section.column .tabs .tab', { hasText: 'Estufa do quintal' }).click();
	await page.waitForSelector('section.column .note h1', { state: 'visible' });
	await page.locator('section.column .note a.wiki', { hasText: 'canteiro' }).first().click();
	await page.waitForTimeout(300);
	const wiki = await page.evaluate(() => window.__calls.filter((c) => c.op === 'open_link').map((c) => c.link?.path ?? c.link?.url).pop());
	say('a wikilink opens the note found elsewhere in the vault', wiki === '/Users/v/oficina/cerebro/hortas/canteiro.md', String(wiki));
	// A refusal other than "out of the folders" is said in the tab.
	await page.locator('.sheet-head .switch button', { hasText: 'Pendências' }).click();
	await (await pending())?.evaluate((p) => window.__open(p), BIG_PATH);
	const big = await page
		.waitForFunction(() => document.querySelector('section.column .pane .line')?.textContent === 'O documento passa de 2 MB.', null, { timeout: 4000 })
		.then(() => true, () => false);
	say('a note too big says so in its tab', big);
	say('no error on the page', errors.length === 0, errors.join(' | '));
	await page.close();
}

// The Fila lens (his "sim" to the sample of 01/12): the queue of the whole Mac, every text invented.
const FILA = {
	classes: [
		{ class: 'sessao', slots: 3, held: [], waiting: [{ id: 1, key: 'r1', urgency: 'his', secs: 9180, late: true }, { id: 2, key: 'r2', urgency: 'his', secs: 9000, late: true }], why: 'awake' },
		{ class: 'fundo', slots: 1, held: [{ id: 3, key: 'derivar.oficina', pid: 40, secs: 240 }], waiting: [] },
		{ class: 'local', slots: 2, held: [{ id: 4, key: null, pid: 41, secs: 65, label: 'pytest', who: 'canteiro-mudas', profile: 'oficina' }], waiting: [{ id: 7, key: null, urgency: 'normal', secs: 20, late: false, label: 'cargo', who: 'estufa-prateleiras', profile: 'oficina' }], why: 'full' },
		{ class: 'leve', slots: 0, held: [
			{ id: 5, key: null, pid: 42, secs: 3, label: 'ls', who: 'vitrine-revisao', profile: 'oficina' },
			{ id: 6, key: null, pid: 43, secs: 492, label: 'python3', who: 'feira-planilha', profile: 'casa' },
			{ id: 8, key: null, pid: 44, secs: 61, label: 'ssh', who: 'sementes-fornecedora', profile: 'casa' }
		], waiting: [] }
	],
	bare: { count: 3, first: 1, last: 9 }
};

// The clouds' slide in the engine itself (the review of 02/12: two copies drawn at a fractional
// step met mid-pixel, and WebKit left that column with 113 of a uniform 128). With the sky.ts the
// page runs, a uniform layer slid wherever the step falls keeps its whole cover at every column.
async function cloudSeam(browser, name, say) {
	const page = await browser.newPage({ viewport, deviceScaleFactor: 2 });
	page.setDefaultTimeout(8000);
	await page.addInitScript({ content: STUB });
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	const low = await page.evaluate(async () => {
		const { fillDouble, paintClouds } = await import('/src/lib/sky.ts');
		const width = 350;
		const height = 8;
		const pixels = new Uint8ClampedArray(width * height * 4).map((_, i) => (i % 4 === 3 ? 128 : 255));
		const doubled = Object.assign(document.createElement('canvas'), { width: 2 * width, height });
		fillDouble(doubled.getContext('2d'), new ImageData(pixels, width, height));
		const out = Object.assign(document.createElement('canvas'), { width, height });
		const context = out.getContext('2d', { willReadFrequently: true });
		let least = 255;
		for (const x of [70, 70.35, 70.5, 70.7, 279.9]) {
			paintClouds(context, doubled, width, height, x);
			const row = context.getImageData(0, height >> 1, width, 1).data;
			for (let i = 3; i < row.length; i += 4) least = Math.min(least, row[i]);
		}
		return least;
	});
	say('the slid clouds keep their whole cover at every column, wherever the step falls', low >= 126, String(low));
	await page.close();
}

// The rail's glass (his word of 02/12: the three choices in the settings, so "sem vidro" can be
// measured on his Mac). There is no approved sample, only the probe's capture side by side: the scene
// opens the window once per choice, as kept in its layout, and says what the rail draws with it.
const GLASS_EXPECTED = {
	blur: (g) => g.filter.includes('blur(34px)') && g.background.includes('0.46'),
	clear: (g) => g.filter === 'none' && g.background.includes('0.46'),
	none: (g) => g.filter === 'none' && g.background.includes('rgb(23, 24, 29)')
};

async function glass(browser, name, say) {
	for (const choice of Object.keys(GLASS_EXPECTED)) {
		const page = await browser.newPage({ viewport, deviceScaleFactor: 2 });
		page.setDefaultTimeout(8000);
		const kept = JSON.stringify({ railHidden: false, terminalShare: null, glass: choice });
		await page.addInitScript({ content: `localStorage.setItem('argos.layout', ${JSON.stringify(kept)});${STUB}` });
		await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
		await page.waitForSelector('.xterm-screen', { timeout: 60000 });
		await page.waitForTimeout(600);
		const seen = await page.evaluate(() => {
			const rail = document.querySelector('nav.rail');
			const style = rail ? getComputedStyle(rail) : null;
			return {
				mark: rail?.dataset.glass ?? null,
				filter: style ? style.backdropFilter || style.webkitBackdropFilter || 'none' : null,
				background: style?.backgroundImage ?? ''
			};
		});
		say(`the rail's glass "${choice}" kept in the layout is the one drawn`, seen.mark === choice && GLASS_EXPECTED[choice](seen), JSON.stringify(seen));
		const rail = await page.locator('nav.rail').boundingBox();
		await page.screenshot({ path: `${OUT}/app-${name}-glass-${choice}.png`, clip: rail });
		await page.close();
	}
}

async function fila(browser, name, say) {
	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 }, deviceScaleFactor: 2 });
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html', body: '<!doctype html><title>duck-os</title>' })
	);
	await page.addInitScript({ content: `window.__duckosUp = true; window.__queue = ${JSON.stringify(FILA)};${STUB}` });
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	const lenses = await page.evaluate(() => [...document.querySelectorAll('.sheet-head .switch button')].map((b) => b.textContent.trim()));
	say('the Fila sits between the Pendências and the Terminal', JSON.stringify(lenses.slice(-3)) === JSON.stringify(['Pendências', 'Fila', 'Terminal']), JSON.stringify(lenses));
	await page.locator('.sheet-head .switch button', { hasText: 'Fila' }).click();
	await page.waitForSelector('section.column .queue tbody tr', { state: 'visible' });
	await page.waitForTimeout(400);
	const seen = await page.evaluate(() => ({
		frames: document.querySelectorAll('section.column iframe').length,
		nums: [...document.querySelectorAll('section.column .queue .nums b')].map((n) => n.textContent.trim()),
		first: [...document.querySelectorAll('section.column .queue tbody tr:first-child td')].map((n) => n.textContent.replace(/\s+/g, ' ').trim()),
		text: document.querySelector('section.column .queue')?.textContent ?? '',
		over: (() => {
			const q = document.querySelector('section.column .queue');
			return q.scrollWidth - q.clientWidth;
		})()
	}));
	say('no frame of the duck-os', seen.frames === 0, String(seen.frames));
	say('the numbers: running, waiting, with no queue', JSON.stringify(seen.nums) === JSON.stringify(['5', '3', '3']), JSON.stringify(seen.nums));
	say('the longest first, with session, profile and program', seen.first.join(' ') === 'feira-planilha casa python3 leve 8 min', JSON.stringify(seen.first));
	say('the sessions wait as one line', seen.text.includes('2 sessões suas'), seen.text.slice(0, 200));
	// Every key of the scene's data, and the word pid: none of them reaches the screen.
	const keys = FILA.classes.flatMap((c) => [...c.held, ...c.waiting]).map((j) => j.key).filter(Boolean);
	const shownKeys = keys.filter((k) => seen.text.includes(k));
	say('no key or pid on screen', shownKeys.length === 0 && !/\bpid\b/.test(seen.text), JSON.stringify(shownKeys));
	say('a routine with no label says so', seen.text.includes('rotina'), '');
	say('the sessions class reads as sessões', seen.text.includes('sessões20 acordadas') || seen.text.includes('sessões 20 acordadas'), '');
	say('nothing wider than the column', seen.over <= 0, String(seen.over));
	const column = await page.locator('section.column').boundingBox();
	await page.screenshot({ path: `${OUT}/app-${name}-fila.png`, clip: column });
	await page.close();
}

// His report of 03/12: a profile whose rail held only the central's plate scrolled on and on into an
// empty glass. The rail's list never scrolls past its last row, and with nothing to scroll not at all,
// whatever row was chosen before (the highlight a chosen row leaves behind is drawn, not content).
const LONG_RAIL = `(session) => [
	session({ number: 1, name: 'central', central: true, activity: 'working' }),
	...Array.from({ length: 30 }, (_, i) => session({ number: i + 2, name: 'canteiro-' + (i + 2) }))
].map((s) => ({ ...s, cwd: '/Users/v/oficina/estufa' }))`;

async function railScroll(browser, name, say) {
	const page = await browser.newPage({ viewport: { width: 1200, height: 720 }, deviceScaleFactor: 2 });
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__rail = ${LONG_RAIL}; window.__profiles = [{ id: 'workspace', root: '/Users/v/oficina', label: 'Oficina' }];${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	const measure = () =>
		page.evaluate(() => {
			const list = document.querySelector('nav.rail .list');
			const rail = document.querySelector('nav.rail');
			list.scrollTop = 1e6;
			const rows = [...list.querySelectorAll('.row[data-key]')];
			// The list ends at its last child: "Novo grupo" sits under the last row.
			const last = rows.length ? list.lastElementChild : null;
			return {
				rows: rows.length,
				scroll: list.scrollHeight,
				client: list.clientHeight,
				top: list.scrollTop,
				// How far the end of the scroll lies below the list's last child.
				past: last ? Math.round(list.getBoundingClientRect().bottom - last.getBoundingClientRect().bottom) : null,
				rail: rail.scrollHeight - rail.clientHeight
			};
		});
	// Many rows: the last one chosen, the list scrolled to its end stops at that row.
	await page.click('.list .row[data-key="k31"] .pick');
	await page.waitForTimeout(800);
	const full = await measure();
	say('a long rail scrolls to its last row and no further', full.rows === 30 && full.scroll > full.client && full.past !== null && full.past <= 8 && full.rail === 0, JSON.stringify(full));
	const box = await page.locator('nav.rail').boundingBox();
	await page.screenshot({ path: `${OUT}/app-${name}-rail-scroll-long.png`, clip: box });
	// Every row ends but the central, and the central is chosen: nothing is left to scroll.
	await page.evaluate(() => {
		window.__sessions.splice(1);
		window.__publish();
	});
	await page.waitForTimeout(300);
	await page.click('nav.rail .plate button.head');
	await page.waitForTimeout(900);
	const alone = await measure();
	say('a rail with only the central does not scroll', alone.rows === 0 && alone.scroll === alone.client && alone.top === 0 && alone.rail === 0, JSON.stringify(alone));
	await page.screenshot({ path: `${OUT}/app-${name}-rail-scroll-alone.png`, clip: box });
	await page.close();
}

// The groups of the rail and the title a group's "+" waits for: two groups, each a header with its
// "+", "Sem grupo" with the rest and "Novo grupo" under the list; a row born by a "+" shows the title
// Claude Code gave its conversation, in the rail and in the sheet's header; and "Novo grupo" takes
// several folders at once. Sessions, folders and titles are invented.
const GROUPS = `[
	{ id: 'g1', profile: 'workspace', label: 'loja-online', folder: '/Users/v/workspace/loja-online' },
	{ id: 'g2', profile: 'workspace', label: 'app-entregas', folder: '/Users/v/workspace/app-entregas', folders: ['/Users/v/workspace/api-entregas'] }
]`;
const GROUPS_RAIL = `(session) => [
	session({ number: 1, name: 'central', central: true, activity: 'working' }),
	session({ number: 2, name: 'corrigir-login-no-safari', title: 'Corrigir login no Safari', activity: 'working', cwd: '/Users/v/workspace/loja-online', group: 'g1' }),
	session({ number: 3, name: 'vitrine-de-natal', cwd: '/Users/v/workspace/loja-online', group: 'g1' }),
	session({ number: 4, name: 'rotas-com-chuva', title: 'Rotas do dia com chuva', activity: 'waiting', reason: 'question', cwd: '/Users/v/workspace/app-entregas', group: 'g2' }),
	session({ number: 5, name: 'mapa-offline', cwd: '/Users/v/workspace/app-entregas', group: 'g2' }),
	session({ number: 6, name: 'horta-planilha' }),
	session({ number: 7, name: 'estudo-de-solo', open: false, activity: null, closed_at: 1, pid: null })
]`;
const GROUPS_SCREEN = `(s) => s.name === 'corrigir-login-no-safari' ? '\\x1b[2m❯ o login no Safari volta para a tela de entrada depois de 5 min\\x1b[0m\\r\\n\\r\\n\\x1b[36m●\\x1b[0m Read(src/auth/sessao.ts)\\r\\n  \\x1b[2m⎿  Read 84 lines\\x1b[0m\\r\\n\\r\\n\\x1b[36m✶\\x1b[0m Lendo o cookie da sessão… (41s)\\r\\n' : null`;

async function groups(browser, name, say) {
	const page = await browser.newPage({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.setDefaultTimeout(8000);
	await page.route('http://localhost:3200/**', (route) =>
		route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: BLANK })
	);
	await page.addInitScript({
		content: `window.__duckosUp = true; window.__rail = ${GROUPS_RAIL}; window.__groups = ${GROUPS}; window.__screenOf = ${GROUPS_SCREEN}; window.__profiles = [{ id: 'workspace', root: '/Users/v/workspace', label: 'Pessoal' }];${STUB}`
	});
	await page.goto(APP, { waitUntil: 'load', timeout: 30000 });
	await page.waitForSelector('.xterm-screen', { timeout: 60000 });
	await page.click('.list .row[data-key="k2"] .pick');
	await page.waitForTimeout(900);
	const seen = await page.evaluate(() => ({
		headers: [...document.querySelectorAll('.list h2.company-group')].map((h) => h.textContent.trim()),
		adds: [...document.querySelectorAll('.list .folder-group button.add')].map((b) => b.getAttribute('aria-label')),
		newGroup: [...document.querySelectorAll('.rail button')].some((b) => b.textContent.trim() === 'Novo grupo'),
		row: document.querySelector('.list .row[data-key="k2"] .name')?.textContent.trim() ?? null,
		header: document.querySelector('h1.name')?.textContent.trim() ?? null
	}));
	say(
		'two groups, each with its "+", then "Sem grupo", and "Novo grupo" under the list',
		JSON.stringify(seen.headers) === JSON.stringify(['loja-online', 'app-entregas', 'Sem grupo']) &&
			JSON.stringify(seen.adds) === JSON.stringify(['Nova sessão em loja-online', 'Nova sessão em app-entregas']) &&
			seen.newGroup,
		JSON.stringify(seen)
	);
	say(
		'a row born by a "+" shows its title in the rail and in the header',
		seen.row === 'Corrigir login no Safari' && seen.header === 'Corrigir login no Safari',
		JSON.stringify(seen)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-groups-window.png` });
	await page.locator('nav.rail').screenshot({ path: `${OUT}/app-${name}-groups-rail.png` });

	// "Novo grupo": the picker brings three folders at once; the first is the group's.
	await page.evaluate(() => {
		window.__picks = [['/Users/v/workspace/feira', '/Users/v/workspace/feira-api', '/Users/v/workspace/feira-docs']];
	});
	await page.locator('nav.rail button', { hasText: 'Novo grupo' }).click();
	await page.waitForSelector('dialog[open]', { state: 'visible' });
	await page.locator('dialog[open] button', { hasText: 'Escolher…' }).click();
	await page.waitForTimeout(400);
	const sheet = await page.evaluate(() => ({
		folder: document.querySelector('#group-folder')?.value,
		label: document.querySelector('#group-label')?.value,
		more: [...document.querySelectorAll('dialog[open] .more .path')].map((p) => p.textContent)
	}));
	say(
		'"Novo grupo" takes several folders: the first is the group\'s, the name follows it',
		sheet.folder === '/Users/v/workspace/feira' && sheet.label === 'feira' && sheet.more.length === 2,
		JSON.stringify(sheet)
	);
	await page.screenshot({ path: `${OUT}/app-${name}-groups-new.png` });
	say('the groups scene throws nothing', errors.length === 0, errors[0] ?? '');
	await page.close();
}

for (const [name, type] of [
	['webkit', webkit],
	['chromium', chromium]
]) {
	const browser = await type.launch();
	// ONLY=<scene> runs one of the scenes that have a page of their own, and nothing else.
	if (process.env.ONLY) {
		const alone = { reading, tabs, terminal, 'terminal-word': takeToShell, 'no-duckos': noDuckos, answer, pieces, 'seal-middle': sealMiddle, 'company-map': companyMap, 'company-ask': companyAsk, 'remote-key': remoteKey, 'new-profile': newProfile, groups, panorama, board, 'board-narrow': boardNarrow, volta, today, fila, 'old-pages': oldPages, pause, 'doc-tab': docTab, 'cloud-seam': cloudSeam, glass, 'rail-scroll': railScroll };
		const scene = alone[process.env.ONLY];
		const say = (what, ok, detail) => check(name, what, ok, detail);
		try {
			if (!scene) throw new Error(`no scene ${process.env.ONLY}: ${Object.keys(alone).join(', ')}`);
			await scene(browser, name, say);
		} catch (e) {
			say(process.env.ONLY, false, why(e));
		}
		await browser.close();
		continue;
	}
	const mock = await open(browser, MOCK, false);
	await mock.waitForTimeout(1500);
	await mock.screenshot({ path: `${OUT}/mock-${name}-work.png` });
	const mockSpine = await mock.locator('#spine').boundingBox();
	const mockTick = await mock.evaluate(() => document.querySelectorAll('#spine .tick')[3]?.getBoundingClientRect().top);
	await mock.mouse.move(mockSpine.x + 26, mockTick);
	await mock.waitForTimeout(400);
	await mock.screenshot({ path: `${OUT}/mock-${name}-spine.png`, clip: spineClip(mockSpine) });
	await mock.click('#allbtn');
	await mock.waitForTimeout(3000);
	await mock.screenshot({ path: `${OUT}/mock-${name}-all.png` });
	await mock.close();
	const page = await open(browser, APP, true);
	page.engine = name;
	const say = (what, ok, detail) => check(name, what, ok, detail);
	for (const scene of scenes) {
		try {
			await scene(page, say, name);
		} catch (e) {
			say(scene.name || 'scene', false, why(e));
		}
	}
	say('no page error', page.errors.length === 0, page.errors.slice(0, 3).join(' | '));
	try {
		await reading(browser, name, say);
	} catch (e) {
		say('reading', false, why(e));
	}
	try {
		await tabs(browser, name, say);
	} catch (e) {
		say('tabs', false, why(e));
	}
	try {
		await terminal(browser, name, say);
	} catch (e) {
		say('terminal', false, why(e));
	}
	try {
		await takeToShell(browser, name, say);
	} catch (e) {
		say('terminal word', false, why(e));
	}
	try {
		await noDuckos(browser, name, say);
	} catch (e) {
		say('no duck-os', false, why(e));
	}
	try {
		await answer(browser, name, say);
	} catch (e) {
		say('answer', false, why(e));
	}
	try {
		await pieces(browser, name, say);
	} catch (e) {
		say('pieces', false, why(e));
	}
	try {
		await sealMiddle(browser, name, say);
	} catch (e) {
		say('seal in the middle', false, why(e));
	}
	try {
		await companyMap(browser, name, say);
	} catch (e) {
		say('company map', false, why(e));
	}
	try {
		await companyAsk(browser, name, say);
	} catch (e) {
		say('company ask', false, why(e));
	}
	try {
		await remoteKey(browser, name, say);
	} catch (e) {
		say('remote key', false, why(e));
	}
	try {
		await newProfile(browser, name, say);
	} catch (e) {
		say('new profile', false, why(e));
	}
	try {
		await pause(browser, name, say);
	} catch (e) {
		say('pause', false, why(e));
	}
	try {
		await groups(browser, name, say);
	} catch (e) {
		say('groups', false, why(e));
	}
	try {
		await cloudSeam(browser, name, say);
	} catch (e) {
		say('cloud seam', false, why(e));
	}
	try {
		await glass(browser, name, say);
	} catch (e) {
		say('glass', false, why(e));
	}
	const bare = await browser.newPage({ viewport, deviceScaleFactor: 1 });
	const bareErrors = [];
	bare.on('pageerror', (e) => bareErrors.push(String(e)));
	await bare.addInitScript({ content: `delete window.Worker;${STUB}` });
	await bare.goto(APP, { waitUntil: 'load' });
	await bare.waitForTimeout(1500);
	const painted = await bare.evaluate(() => document.querySelector('.sky').style.backgroundImage);
	say('with no worker the hour still paints', painted.includes('gradient') && bareErrors.length === 0, bareErrors[0] ?? '');
	await bare.close();
	await browser.close();
}
process.exit(failed ? 1 : 0);
