// The Aparência section of the settings: the rail's glass, three choices with words, the one in use
// marked, and a pick handed up at once (the window keeps it in its layout).
import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

import SettingsLook from '../src/lib/components/SettingsLook.svelte';
import type { Glass } from '../src/lib/layout';

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
	if (component) unmount(component);
	component = null;
	document.body.replaceChildren();
});

function look(glass: Glass) {
	const picked: Glass[] = [];
	const target = document.createElement('div');
	document.body.append(target);
	const props = $state({ glass, onGlass: (g: Glass) => picked.push(g) });
	component = mount(SettingsLook, { target, props });
	flushSync();
	return { picked, props };
}

const radios = () => [...document.querySelectorAll<HTMLInputElement>('input[type="radio"]')];
const words = () => radios().map((r) => r.closest('label')?.textContent?.replace(/\s+/g, ' ').trim());

describe('the Aparência section', () => {
	test('the rail glass has three choices, in words', () => {
		look('blur');
		expect(document.querySelector('h1')?.textContent).toBe('Aparência');
		expect(document.body.textContent).toContain('Vidro do trilho');
		expect(words().map((w) => w?.split(' · ')[0])).toEqual(['com desfoque', 'sem desfoque', 'sem vidro']);
		expect(radios().map((r) => r.value)).toEqual(['blur', 'clear', 'none']);
	});

	test('the choice in use is the one marked', () => {
		const { props } = look('clear');
		expect(radios().map((r) => r.checked)).toEqual([false, true, false]);
		props.glass = 'none';
		flushSync();
		expect(radios().map((r) => r.checked)).toEqual([false, false, true]);
	});

	test('a pick is handed up at once', () => {
		const { picked } = look('blur');
		radios()[2].click();
		flushSync();
		expect(picked).toEqual(['none']);
	});

	test('it says what each choice costs, measured or not', () => {
		look('blur');
		expect(words()).toEqual([
			'com desfoque · o de hoje',
			'sem desfoque · cerca de 68 MB a menos na janela (sonda de 02/12)',
			'sem vidro · os mesmos 68 MB a menos; muda só a aparência'
		]);
	});
});
