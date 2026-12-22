<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import { Button } from '$lib/components/ui/button';
	import { ApiClientError, apiRequest, type Playlist } from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { broadcastSync } from '$lib/realtime.svelte';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';

	let { episodeId, compact = false }: { episodeId: number; compact?: boolean } = $props();
	const t = $derived(messages());
	let playlists = $state<Playlist[]>([]);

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

	onMount(load);
</script>

<DropdownMenu.Root>
	<DropdownMenu.Trigger>
		{#if compact}
			<Button variant="ghost" size="icon-sm" aria-label={t.playlistPage.addToPlaylist}>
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
		{#if playlists.length === 0}
			<DropdownMenu.Item disabled>{t.playlistPage.noPlaylists}</DropdownMenu.Item>
		{:else}
			{#each playlists as playlist (playlist.id)}
				<DropdownMenu.Item onSelect={() => void add(playlist.id)}>
					<span class="truncate">{playlist.name}</span>
				</DropdownMenu.Item>
			{/each}
		{/if}
	</DropdownMenu.Content>
</DropdownMenu.Root>
