<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { messages } from '$lib/i18n/index.svelte';
	import { apiRequest, authStore, type Playlist } from '$lib/api/client.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';

	const t = $derived(messages());

	let playlists = $state<Playlist[]>([]);
	let name = $state('');

	async function load() {
		if (!authStore.token) return;
		playlists = await apiRequest<Playlist[]>('/api/v1/playlists');
	}

	async function createPlaylist(event: SubmitEvent) {
		event.preventDefault();
		if (!name.trim()) return;
		await apiRequest('/api/v1/playlists', {
			method: 'POST',
			body: JSON.stringify({ name: name.trim() })
		});
		name = '';
		await load();
	}

	async function enqueueAll(id: number) {
		await apiRequest(`/api/v1/playlists/${id}/queue`, {
			method: 'POST',
			body: JSON.stringify({ mode: 'append' })
		});
	}

	async function remove(id: number) {
		await apiRequest(`/api/v1/playlists/${id}`, { method: 'DELETE' });
		playlists = playlists.filter((p) => p.id !== id);
	}

	onMount(load);
</script>

<div class="flex flex-col gap-6">
	<div class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.playlists.title}</h1>
		<p class="text-sm text-muted-foreground">{t.playlists.subtitle}</p>
	</div>

	<form class="flex max-w-md items-center gap-2" onsubmit={createPlaylist}>
		<Input bind:value={name} placeholder={t.playlists.namePlaceholder} required />
		<Button type="submit">
			<PlusIcon data-icon="inline-start" />
			{t.playlists.create}
		</Button>
	</form>

	{#if playlists.length === 0}
		<p class="text-sm text-muted-foreground">{t.playlists.empty}</p>
	{:else}
		<div class="grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3">
			{#each playlists as playlist (playlist.id)}
				<Card.Root>
					<Card.Header>
						<Card.Title class="truncate text-base">{playlist.name}</Card.Title>
						{#if playlist.description}
							<Card.Description class="truncate">{playlist.description}</Card.Description>
						{/if}
					</Card.Header>
					<Card.Content class="flex items-center gap-2">
						<Button size="sm" variant="secondary" onclick={() => void enqueueAll(playlist.id)}>
							<ListStartIcon data-icon="inline-start" />
							{t.playlists.enqueueAll}
						</Button>
						<Button size="icon-sm" variant="ghost" onclick={() => void remove(playlist.id)} aria-label={t.common.delete}>
							<Trash2Icon />
						</Button>
					</Card.Content>
				</Card.Root>
			{/each}
		</div>
	{/if}
</div>
