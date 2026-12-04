<script lang="ts">
	// "Novo grupo" and "Editar grupo": a group is a folder with a label, and every session the
	// rail shows under it works in that folder. Like the Nova sessão, "Escolher…" takes several
	// folders at once: the first is the group's own, in the field, where its "+" opens a session,
	// and the others (Claude Code's --add-dir) go each on a line under it, with "principal" to be
	// the group's own instead and "tirar". The label follows the folder's name until he writes one
	// of his own. An edit keeps the group's own folder, which says which sessions are in it, and
	// changes the label and the others. The refusal is argosd's, said under the fields.
	import { onMount } from 'svelte';
	import { open as pickFolder } from '@tauri-apps/plugin-dialog';

	import { GROUP_FOLDERS_TOO_MANY, groupLabel } from '$lib/groupRail';
	import { FOLDERS_MAX, expandFolder, extraFolders } from '$lib/newSession';
	import type { Group } from '$lib/types';

	interface Props {
		home: string;
		/** The group to edit; none for a new one. */
		group?: Group | null;
		/** Where the folder field of a new one starts. */
		folder?: string;
		/** A new one: argosd's refusal, or null once it is made. */
		onCreate?: (label: string, folder: string, folders: string[]) => Promise<string | null>;
		/** An edit: argosd's refusal, or null. */
		onEdit?: (label: string, folders: string[]) => Promise<string | null>;
		onClose: () => void;
	}

	let { home, group = null, folder: startFolder = '', onCreate, onEdit, onClose }: Props = $props();

	let dialog: HTMLDialogElement | undefined = $state();
	let labelField: HTMLInputElement | undefined = $state();
	let folder = $state('');
	/** The folders beyond the group's own, as he picked them. */
	let more: string[] = $state([]);
	let label = $state('');
	let error: string | null = $state(null);
	let busy = $state(false);

	onMount(() => {
		folder = group ? group.folder : startFolder;
		more = group ? [...(group.folders ?? [])] : [];
		label = group ? group.label : groupLabel(expandFolder(startFolder, home));
		dialog?.showModal();
		labelField?.focus();
		labelField?.select();
	});

	/** A new folder brings its name, unless he already wrote a label of his own. */
	function folderChanged(next: string) {
		const before = groupLabel(expandFolder(folder, home));
		folder = next;
		if (label === before || label === '') label = groupLabel(expandFolder(next, home));
		error = null;
	}

	/** One picker for every folder: a new group's first is its own; an edit's all go beyond it. */
	async function choose() {
		const picked = await pickFolder({
			directory: true,
			multiple: true,
			defaultPath: expandFolder(folder, home) || home || undefined,
			title: 'Pastas do grupo'
		});
		const list = typeof picked === 'string' ? [picked] : Array.isArray(picked) ? picked : [];
		if (list.length && group) {
			more = extraFolders(group.folder, [...more, ...list]);
			error = null;
		} else if (list.length) {
			folderChanged(list[0]);
			more = extraFolders(list[0], list.slice(1));
		}
		labelField?.focus();
	}

	function drop(path: string) {
		more = more.filter((f) => f !== path);
		error = null;
	}

	/** The group is in `path`, and the folder it was in before goes with it. */
	function lead(path: string) {
		const before = expandFolder(folder, home);
		folderChanged(path);
		more = extraFolders(path, more.map((f) => (f === path ? before : f)));
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		const own = group ? group.folder : expandFolder(folder, home);
		const extra = extraFolders(own, more);
		if (extra.length > FOLDERS_MAX) {
			error = GROUP_FOLDERS_TOO_MANY;
			return;
		}
		busy = true;
		error = group ? await onEdit!(label, extra) : await onCreate!(label, own, extra);
		busy = false;
		if (!error) dialog?.close();
	}
</script>

<dialog class="sheet" bind:this={dialog} onclose={onClose} aria-labelledby="group-title">
	<form onsubmit={submit}>
		<h2 id="group-title">{group ? `Editar o grupo ${group.label}` : 'Novo grupo'}</h2>
		<label for="group-folder">Pastas</label>
		<div class="folder">
			<input
				id="group-folder"
				value={folder}
				oninput={(e) => folderChanged(e.currentTarget.value)}
				readonly={!!group}
				spellcheck="false"
				autocomplete="off"
				aria-describedby="group-hint"
			/>
			<button type="button" class="word" onclick={choose}>Escolher…</button>
		</div>
		{#if more.length}
			<ul class="more" aria-label="Pastas a mais">
				{#each more as path (path)}
					<li>
						<span class="path" title={path}>{path}</span>
						{#if !group}
							<button type="button" class="word" onclick={() => lead(path)} aria-label="Tornar {path} a principal"
								>principal</button
							>
						{/if}
						<button type="button" class="word" onclick={() => drop(path)} aria-label="Tirar {path}">tirar</button>
					</li>
				{/each}
			</ul>
		{/if}
		<p class="hint" id="group-hint">
			{group
				? 'A primeira pasta é a do grupo e fica. As outras vão junto com toda sessão aberta pelo + dele.'
				: 'Escolha uma pasta ou várias de uma vez: toda sessão aberta pelo + do grupo nasce na primeira e trabalha também nas outras.'}
		</p>
		<label for="group-label">Nome</label>
		<input
			id="group-label"
			bind:this={labelField}
			bind:value={label}
			oninput={() => (error = null)}
			spellcheck="false"
			autocomplete="off"
			aria-invalid={error ? 'true' : undefined}
			aria-describedby="group-error"
		/>
		<p class="error" id="group-error" role="alert">{error ?? ''}</p>
		<footer>
			<button type="button" class="word" onclick={() => dialog?.close()}>Cancelar</button>
			<button type="submit" class="go" disabled={busy}>{group ? 'Salvar' : 'Criar o grupo'}</button>
		</footer>
	</form>
</dialog>
