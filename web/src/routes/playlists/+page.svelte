<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Empty from '$lib/components/ui/empty';
	import { messages } from '$lib/i18n/index.svelte';
	import {
		apiRequest,
		authStore,
		type Playlist,
		type Podcast,
		type SavedSearch,
		type SmartPlaylist,
		type Tag
	} from '$lib/api/client.svelte';
	import SmartPlaylistDialog from '$lib/components/SmartPlaylistDialog.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import { withBase } from '$lib/api/base';
	import { onSync } from '$lib/realtime.svelte';

	const t = $derived(messages());

	let playlists = $state.raw<Playlist[]>([]);
	let savedSearches = $state.raw<SavedSearch[]>([]);
	let smartPlaylists = $state.raw<SmartPlaylist[]>([]);
	let podcasts = $state.raw<Podcast[]>([]);
	let tags = $state.raw<Tag[]>([]);
	let name = $state('');
	let smartOpen = $state(false);
	let editingSmart = $state<SmartPlaylist | null>(null);
	let smartDialog = $state<ReturnType<typeof SmartPlaylistDialog> | null>(null);

	async function load() {
		if (!authStore.token) return;
		const [nextPlaylists, nextSaved, nextSmart, nextPodcasts, nextTags] = await Promise.all([
			apiRequest<Playlist[]>('/api/v1/playlists'),
			apiRequest<SavedSearch[]>('/api/v1/saved-searches'),
			apiRequest<SmartPlaylist[]>('/api/v1/smart-playlists'),
			apiRequest<Podcast[]>('/api/v1/podcasts'),
			apiRequest<Tag[]>('/api/v1/tags')
		]);
		playlists = nextPlaylists;
		savedSearches = nextSaved;
		smartPlaylists = nextSmart;
		podcasts = nextPodcasts;
		tags = nextTags;
	}

	async function queueSmart(id: number) {
		await apiRequest(`/api/v1/smart-playlists/${id}/queue`, {
			method: 'POST',
			body: JSON.stringify({ mode: 'append' })
		});
	}

	async function removeSmart(id: number) {
		await apiRequest(`/api/v1/smart-playlists/${id}`, { method: 'DELETE' });
		smartPlaylists = smartPlaylists.filter((item) => item.id !== id);
	}

	function openSmartCreate() {
		editingSmart = null;
		smartOpen = true;
		smartDialog?.resetForm(null);
	}

	function openSmartEdit(playlist: SmartPlaylist) {
		editingSmart = playlist;
		smartOpen = true;
		smartDialog?.resetForm(playlist);
	}

	async function queueSavedSearch(id: number) {
		await apiRequest(`/api/v1/saved-searches/${id}/queue`, {
			method: 'POST',
			body: JSON.stringify({ mode: 'append' })
		});
	}

	async function removeSavedSearch(id: number) {
		await apiRequest(`/api/v1/saved-searches/${id}`, { method: 'DELETE' });
		savedSearches = savedSearches.filter((item) => item.id !== id);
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

	onMount(() => {
		void load();
		return onSync((kind) => {
			if (kind === 'playlists') void load();
		});
	});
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
		<Empty.Root class="p-4">
			<Empty.Header>
				<Empty.Title>{t.playlists.empty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else}
		<div class="grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3">
			{#each playlists as playlist (playlist.id)}
				<Card.Root>
					<Card.Header>
						<Card.Title class="truncate text-base">
							<a href={withBase(`/playlists/${playlist.id}`)} class="hover:underline">{playlist.name}</a>
						</Card.Title>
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

	<section class="flex flex-col gap-3">
		<div class="flex items-center justify-between gap-4">
			<h2 class="text-lg font-medium">{t.smart.title}</h2>
			<Button size="sm" variant="outline" onclick={openSmartCreate}>
				<PlusIcon data-icon="inline-start" />
				{t.smart.create}
			</Button>
		</div>
		{#if smartPlaylists.length === 0}
			<Empty.Root class="p-4">
				<Empty.Header>
					<Empty.Title>{t.smart.empty}</Empty.Title>
				</Empty.Header>
			</Empty.Root>
		{:else}
			<div class="flex flex-col divide-y divide-border border-y border-border">
				{#each smartPlaylists as smart (smart.id)}
					<div class="flex items-center justify-between gap-4 py-3">
						<div class="flex min-w-0 flex-col">
							<a href={withBase(`/smart-playlists/${smart.id}`)} class="truncate text-sm font-medium hover:underline">
								{smart.name}
							</a>
							{#if smart.filters.query}
								<span class="truncate text-xs text-muted-foreground">{smart.filters.query}</span>
							{/if}
						</div>
						<div class="flex shrink-0 items-center gap-2">
							<Button size="sm" variant="secondary" onclick={() => void queueSmart(smart.id)}>
								<ListStartIcon data-icon="inline-start" />
								{t.playlists.enqueueAll}
							</Button>
							<Button
								size="icon-sm"
								variant="ghost"
								onclick={() => openSmartEdit(smart)}
								aria-label={t.smart.edit}
							>
								<PencilIcon />
							</Button>
							<Button
								size="icon-sm"
								variant="ghost"
								onclick={() => void removeSmart(smart.id)}
								aria-label={t.common.delete}
							>
								<Trash2Icon />
							</Button>
						</div>
					</div>
				{/each}
			</div>
		{/if}
	</section>

	<SmartPlaylistDialog
		bind:this={smartDialog}
		bind:open={smartOpen}
		playlist={editingSmart}
		{podcasts}
		{tags}
		onSaved={load}
	/>

	<section class="flex flex-col gap-3">
		<h2 class="text-lg font-medium">{t.playlists.savedTitle}</h2>
		{#if savedSearches.length === 0}
			<Empty.Root class="p-4">
				<Empty.Header>
					<Empty.Title>{t.playlists.savedEmpty}</Empty.Title>
				</Empty.Header>
			</Empty.Root>
		{:else}
			<div class="flex flex-col divide-y divide-border border-y border-border">
				{#each savedSearches as saved (saved.id)}
					<div class="flex items-center justify-between gap-4 py-3">
						<div class="flex min-w-0 flex-col">
							<span class="truncate text-sm font-medium">{saved.name}</span>
							<span class="truncate text-xs text-muted-foreground">{saved.term}</span>
						</div>
						<div class="flex shrink-0 items-center gap-2">
							<Button size="sm" variant="secondary" onclick={() => void queueSavedSearch(saved.id)}>
								<ListStartIcon data-icon="inline-start" />
								{t.playlists.queueSaved}
							</Button>
							<Button
								size="icon-sm"
								variant="ghost"
								onclick={() => void removeSavedSearch(saved.id)}
								aria-label={t.common.delete}
							>
								<Trash2Icon />
							</Button>
						</div>
					</div>
				{/each}
			</div>
		{/if}
	</section>
</div>
