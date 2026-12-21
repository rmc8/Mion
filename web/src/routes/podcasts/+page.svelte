<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore, type Podcast } from '$lib/api/client';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import PlusIcon from '@lucide/svelte/icons/plus';

	const t = $derived(messages());

	let podcasts = $state<Podcast[]>([]);
	let rssUrl = $state('');
	let loading = $state(false);
	let error = $state<string | null>(null);

	async function load() {
		if (!authStore.token) return;
		loading = true;
		try {
			podcasts = await apiRequest<Podcast[]>('/api/v1/podcasts');
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			loading = false;
		}
	}

	async function subscribe(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		try {
			await apiRequest<Podcast>('/api/v1/podcasts', {
				method: 'POST',
				body: JSON.stringify({ rss_url: rssUrl })
			});
			rssUrl = '';
			await load();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function refresh(id: number) {
		error = null;
		try {
			await apiRequest(`/api/v1/podcasts/${id}/refresh`, { method: 'POST' });
			await load();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function unsubscribe(id: number) {
		try {
			await apiRequest(`/api/v1/subscriptions/${id}`, { method: 'DELETE' });
			podcasts = podcasts.filter((p) => p.id !== id);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	onMount(load);
</script>

<div class="flex flex-col gap-6">
	<div class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.podcasts.title}</h1>
		<p class="text-sm text-muted-foreground">{t.podcasts.subtitle}</p>
	</div>

	<form class="flex max-w-xl items-center gap-2" onsubmit={subscribe}>
		<Input bind:value={rssUrl} placeholder={t.podcasts.addPlaceholder} required />
		<Button type="submit">
			<PlusIcon data-icon="inline-start" />
			{t.podcasts.addButton}
		</Button>
	</form>

	{#if error}
		<p class="text-sm text-destructive">{error}</p>
	{/if}

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if podcasts.length === 0}
		<p class="text-sm text-muted-foreground">{t.podcasts.empty}</p>
	{:else}
		<div class="grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3">
			{#each podcasts as podcast (podcast.id)}
				<Card.Root>
					<Card.Header class="flex flex-row items-start gap-3">
						{#if podcast.image_url}
							<img
								src={podcast.image_url}
								alt=""
								class="size-14 shrink-0 rounded-md object-cover"
							/>
						{:else}
							<div class="size-14 shrink-0 rounded-md bg-secondary"></div>
						{/if}
						<div class="flex min-w-0 flex-1 flex-col gap-1">
							<Card.Title class="truncate text-base">{podcast.title}</Card.Title>
							<Card.Description class="truncate">{podcast.author ?? podcast.rss_url}</Card.Description>
						</div>
					</Card.Header>
					<Card.Content class="flex flex-col gap-3">
						{#if podcast.consecutive_failures > 0}
							<Badge variant="destructive">{t.podcasts.feedError}</Badge>
						{/if}
						<div class="flex items-center gap-2">
							<Button size="sm" variant="outline" onclick={() => void refresh(podcast.id)}>
								<RefreshCwIcon data-icon="inline-start" />
								{t.podcasts.refreshAll}
							</Button>
							<Button size="sm" variant="ghost" onclick={() => void unsubscribe(podcast.id)}>
								{t.podcasts.unsubscribe}
							</Button>
						</div>
					</Card.Content>
				</Card.Root>
			{/each}
		</div>
	{/if}
</div>
