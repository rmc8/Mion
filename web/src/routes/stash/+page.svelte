<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { toast } from 'svelte-sonner';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import * as Card from '$lib/components/ui/card';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { messages } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore } from '$lib/api/client.svelte';
	import { formatBytes } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';

	interface StashItem {
		id: number;
		url: string;
		title: string;
		status: 'pending' | 'completed' | 'failed' | string;
		error: string | null;
		file_size_bytes: number;
		mime_type: string | null;
		has_media: boolean;
		created_at: string;
	}

	const t = $derived(messages());
	const labels = $derived({
		title: t.stash.title,
		subtitle: t.stash.subtitle,
		urlPlaceholder: t.stash.urlPlaceholder,
		titlePlaceholder: t.stash.titlePlaceholder,
		add: t.common.add,
		adding: t.stash.adding,
		empty: t.stash.empty,
		completed: t.stash.completed,
		failed: t.stash.failed,
		pending: t.stash.pending,
		retry: t.common.retry,
		delete: t.common.delete,
		bookmarklet: t.stash.bookmarklet,
		bookmarkletHint: t.stash.bookmarkletHint,
		copy: t.common.copy,
		copied: t.stash.copied,
		added: t.stash.added,
		deleted: t.stash.deleted
	});

	let items = $state.raw<StashItem[]>([]);
	let url = $state('');
	let title = $state('');
	let loading = $state(true);
	let adding = $state(false);
	let busyIds = $state<Record<number, boolean>>({});
	const origin = $derived(typeof window !== 'undefined' ? window.location.origin : '');
	const bookmarklet = $derived(
		`javascript:(()=>{window.open('${origin}${withBase('/stash')}?url='+encodeURIComponent(location.href),'_blank')})()`
	);

	async function load() {
		if (!authStore.token) {
			loading = false;
			return;
		}
		loading = true;
		try {
			items = await apiRequest<StashItem[]>('/api/v1/stash');
		} catch {
			items = [];
		} finally {
			loading = false;
		}
	}

	async function add() {
		if (!url.trim() || adding) return;
		adding = true;
		try {
			const item = await apiRequest<StashItem>('/api/v1/stash', {
				method: 'POST',
				body: JSON.stringify({ url: url.trim(), title: title.trim() || undefined })
			});
			items = [item, ...items];
			url = '';
			title = '';
			toast(item.status === 'failed' && item.error ? item.error : labels.added);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? err.message : t.stash.failed);
		} finally {
			adding = false;
		}
	}

	async function retry(item: StashItem) {
		busyIds[item.id] = true;
		try {
			const updated = await apiRequest<StashItem>(`/api/v1/stash/${item.id}/retry`, {
				method: 'POST'
			});
			items = items.map((existing) => (existing.id === item.id ? updated : existing));
			if (updated.status === 'failed' && updated.error) toast.error(updated.error);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? err.message : t.stash.failed);
		} finally {
			busyIds[item.id] = false;
		}
	}

	async function remove(item: StashItem) {
		busyIds[item.id] = true;
		try {
			await apiRequest(`/api/v1/stash/${item.id}`, { method: 'DELETE' });
			items = items.filter((existing) => existing.id !== item.id);
			toast(labels.deleted);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? err.message : t.stash.failed);
		} finally {
			busyIds[item.id] = false;
		}
	}

	async function copyBookmarklet() {
		try {
			await navigator.clipboard.writeText(bookmarklet);
			toast(labels.copied);
		} catch {
			// clipboard may be unavailable
		}
	}

	onMount(() => {
		const incoming = page.url.searchParams.get('url');
		if (incoming) url = incoming;
		void load();
	});
</script>

<div class="flex flex-col gap-8">
	<header class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-semibold tracking-tight">{labels.title}</h1>
		<p class="text-sm text-muted-foreground">{labels.subtitle}</p>
	</header>

	{#if authStore.token}
		<form
			class="flex flex-col gap-2 sm:flex-row"
			onsubmit={(event) => {
				event.preventDefault();
				void add();
			}}
		>
			<Input
				class="flex-1"
				type="url"
				required
				placeholder={labels.urlPlaceholder}
				bind:value={url}
			/>
			<Input class="sm:w-56" placeholder={labels.titlePlaceholder} bind:value={title} />
			<Button type="submit" disabled={adding}>
				{adding ? labels.adding : labels.add}
			</Button>
		</form>

		<Card.Root class="gap-2 p-4">
			<span class="text-sm font-medium">{labels.bookmarklet}</span>
			<span class="text-xs text-muted-foreground">{labels.bookmarkletHint}</span>
			<div class="flex flex-col gap-2 sm:flex-row">
				<Input class="font-mono text-xs" readonly value={bookmarklet} />
				<Button variant="outline" onclick={() => void copyBookmarklet()}>{labels.copy}</Button>
			</div>
		</Card.Root>

		{#if loading}
			<p class="text-sm text-muted-foreground">…</p>
		{:else if items.length === 0}
			<Empty.Root class="p-4">
				<Empty.Header>
					<Empty.Title>{labels.empty}</Empty.Title>
				</Empty.Header>
			</Empty.Root>
		{:else}
			<ul class="flex flex-col divide-y divide-border border-y border-border">
				{#each items as item (item.id)}
					<li class="flex flex-col gap-2 py-3">
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="flex min-w-0 flex-col gap-0.5">
								<span class="truncate text-sm font-medium">{item.title}</span>
								<a
									href={item.url}
									target="_blank"
									rel="noopener noreferrer"
									class="truncate text-xs text-muted-foreground hover:underline"
								>
									{item.url}
								</a>
							</div>
							<div class="flex items-center gap-2">
								<Badge
									variant={item.status === 'failed'
										? 'destructive'
										: item.status === 'completed'
											? 'secondary'
											: 'outline'}
								>
									{item.status === 'completed'
										? labels.completed
										: item.status === 'failed'
											? labels.failed
											: labels.pending}
								</Badge>
								{#if item.file_size_bytes > 0}
									<span class="font-mono text-xs text-muted-foreground tabular-nums">
										{formatBytes(item.file_size_bytes)}
									</span>
								{/if}
								{#if item.has_media}
									<audio
										class="h-8 max-w-56"
										controls
										preload="none"
										src={withBase(`/api/v1/stash/${item.id}/media`)}
									></audio>
								{/if}
								{#if item.status !== 'completed'}
									<Button
										size="sm"
										variant="outline"
										disabled={Boolean(busyIds[item.id])}
										onclick={() => void retry(item)}
									>
										{labels.retry}
									</Button>
								{/if}
								<Button
									size="sm"
									variant="ghost"
									disabled={Boolean(busyIds[item.id])}
									onclick={() => void remove(item)}
								>
									{labels.delete}
								</Button>
							</div>
						</div>
						{#if item.error}
							<p class="text-xs text-destructive">{item.error}</p>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
</div>
