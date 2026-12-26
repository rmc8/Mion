<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { ApiClientError, apiRequest, type Playlist } from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { broadcastSync } from '$lib/realtime.svelte';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import PlusIcon from '@lucide/svelte/icons/plus';

	let { episodeId, compact = false }: { episodeId: number; compact?: boolean } = $props();
	const t = $derived(messages());
	let playlists = $state.raw<Playlist[]>([]);
	let createOpen = $state(false);
	let newPlaylistName = $state('');
	let creating = $state(false);

	async function load() {
		try {
			playlists = await apiRequest<Playlist[]>('/api/v1/playlists');
		} catch {
			playlists = [];
		}
	}

	async function add(playlistId: number) {
		try {
			await apiRequest(`/api/v1/playlists/${playlistId}/items`, {
				method: 'POST',
				body: JSON.stringify({ episode_id: episodeId })
			});
			broadcastSync('playlists');
			toast(t.playlistPage.added);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	function openCreate() {
		newPlaylistName = '';
		setTimeout(() => (createOpen = true), 0);
	}

	async function createAndAdd(event: SubmitEvent) {
		event.preventDefault();
		const name = newPlaylistName.trim();
		if (!name || creating) return;
		creating = true;
		try {
			const playlist = await apiRequest<Playlist>('/api/v1/playlists', {
				method: 'POST',
				body: JSON.stringify({ name })
			});
			await apiRequest(`/api/v1/playlists/${playlist.id}/items`, {
				method: 'POST',
				body: JSON.stringify({ episode_id: episodeId })
			});
			playlists = [playlist, ...playlists];
			broadcastSync('playlists');
			toast(t.playlistPage.added);
			createOpen = false;
			newPlaylistName = '';
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			creating = false;
		}
	}

	onMount(load);
</script>

<DropdownMenu.Root>
	<DropdownMenu.Trigger>
		{#if compact}
			<Button variant="ghost" size="icon-sm" aria-label={t.playlistPage.addToPlaylist} title={t.playlistPage.addToPlaylist}>
				<ListPlusIcon />
			</Button>
		{:else}
			<Button variant="outline" size="sm">
				<ListPlusIcon data-icon="inline-start" />
				{t.playlistPage.addToPlaylist}
			</Button>
		{/if}
	</DropdownMenu.Trigger>
	<DropdownMenu.Content align="end" class="w-56">
		<DropdownMenu.Group>
			<DropdownMenu.Item onSelect={openCreate}>
				<PlusIcon />
				{t.playlists.newPlaylist}
			</DropdownMenu.Item>
		</DropdownMenu.Group>
		{#if playlists.length > 0}
			<DropdownMenu.Separator />
			<DropdownMenu.Group>
				{#each playlists as playlist (playlist.id)}
					<DropdownMenu.Item onSelect={() => void add(playlist.id)}>
						<span class="truncate">{playlist.name}</span>
					</DropdownMenu.Item>
				{/each}
			</DropdownMenu.Group>
		{:else}
			<DropdownMenu.Group>
				<DropdownMenu.Item disabled>{t.playlistPage.noPlaylists}</DropdownMenu.Item>
			</DropdownMenu.Group>
		{/if}
	</DropdownMenu.Content>
</DropdownMenu.Root>

<Dialog.Root bind:open={createOpen}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>{t.playlists.newPlaylist}</Dialog.Title>
			<Dialog.Description class="sr-only">{t.playlists.subtitle}</Dialog.Description>
		</Dialog.Header>
		<form class="flex flex-col gap-3" onsubmit={createAndAdd}>
			<Input
				bind:value={newPlaylistName}
				placeholder={t.playlists.namePlaceholder}
				aria-label={t.playlists.namePlaceholder}
				required
			/>
			<Dialog.Footer>
				<Button type="button" variant="outline" onclick={() => (createOpen = false)}>
					{t.common.cancel}
				</Button>
				<Button type="submit" disabled={creating || !newPlaylistName.trim()}>
					{creating ? t.common.loading : t.playlists.create}
				</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
