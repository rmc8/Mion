<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import * as Select from '$lib/components/ui/select';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Switch } from '$lib/components/ui/switch';
	import {
		apiRequest,
		type Podcast,
		type SmartPlaylist,
		type SmartPlaylistFilters,
		type Tag
	} from '$lib/api/client.svelte';
	import { messages, i18n } from '$lib/i18n/index.svelte';

	let {
		open = $bindable(false),
		playlist = null,
		podcasts,
		tags,
		onSaved
	}: {
		open?: boolean;
		playlist?: SmartPlaylist | null;
		podcasts: Podcast[];
		tags: Tag[];
		onSaved: () => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
	const isJa = $derived(i18n.locale === 'ja');

	let name = $state('');
	let query = $state('');
	let queryIsRegex = $state(false);
	let podcastIds = $state<number[]>([]);
	let podcastSearch = $state('');
	let tagIds = $state<number[]>([]);
	let status = $state<'any' | 'unplayed' | 'in_progress' | 'completed'>('any');
	let favorite = $state(false);
	let minDuration = $state('');
	let maxDuration = $state('');
	let publishedAfter = $state('');
	let publishedBefore = $state('');
	let sort = $state<'newest' | 'oldest' | 'longest' | 'shortest' | 'title'>('newest');
	let saving = $state(false);

	const filteredPodcasts = $derived.by(() => {
		const q = podcastSearch.trim().toLowerCase();
		if (!q) return podcasts;
		return podcasts.filter((podcast) => podcast.title.toLowerCase().includes(q));
	});

	$effect(() => {
		if (!open) return;
		const filters = playlist?.filters;
		name = playlist?.name ?? '';
		query = filters?.query ?? '';
		queryIsRegex = Boolean(filters?.query_is_regex);
		podcastIds = [...(filters?.podcast_ids ?? [])];
		podcastSearch = '';
		tagIds = [...(filters?.tag_ids ?? [])];
		status = filters?.status ?? 'any';
		favorite = Boolean(filters?.favorite);
		minDuration = filters?.min_duration_seconds != null ? String(filters.min_duration_seconds) : '';
		maxDuration = filters?.max_duration_seconds != null ? String(filters.max_duration_seconds) : '';
		publishedAfter = filters?.published_after ?? '';
		publishedBefore = filters?.published_before ?? '';
		sort = filters?.sort ?? 'newest';
	});

	function toggle(list: number[], id: number, checked: boolean): number[] {
		return checked ? [...new Set([...list, id])] : list.filter((item) => item !== id);
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!name.trim() || saving) return;
		if (queryIsRegex && query.trim()) {
			try {
				new RegExp(query.trim());
			} catch (err) {
				toast.error(
					err instanceof Error
						? isJa
							? `正規表現が無効です: ${err.message}`
							: `Invalid regular expression: ${err.message}`
						: isJa
							? '正規表現が無効です'
							: 'Invalid regular expression'
				);
				return;
			}
		}
		saving = true;
		const filters: SmartPlaylistFilters = {
			query: query.trim() || null,
			query_is_regex: queryIsRegex,
			podcast_ids: podcastIds,
			tag_ids: tagIds,
			status: status === 'any' ? null : status,
			favorite,
			min_duration_seconds: minDuration.trim() ? Number(minDuration) : null,
			max_duration_seconds: maxDuration.trim() ? Number(maxDuration) : null,
			published_after: publishedAfter || null,
			published_before: publishedBefore || null,
			sort
		};
		try {
			if (playlist) {
				await apiRequest(`/api/v1/smart-playlists/${playlist.id}`, {
					method: 'PATCH',
					body: JSON.stringify({ name: name.trim(), filters })
				});
			} else {
				await apiRequest('/api/v1/smart-playlists', {
					method: 'POST',
					body: JSON.stringify({ name: name.trim(), filters })
				});
			}
			await onSaved();
			open = false;
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			saving = false;
		}
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="max-h-[90vh] w-[95vw] overflow-y-auto sm:max-w-3xl">
		<Dialog.Header>
			<Dialog.Title>{playlist ? t.smart.edit : t.smart.create}</Dialog.Title>
		</Dialog.Header>

		<form class="flex flex-col gap-4" onsubmit={submit}>
			<Input bind:value={name} placeholder={t.smart.namePlaceholder} required />
			<div class="flex flex-col gap-2">
				<Input
					bind:value={query}
					placeholder={queryIsRegex
						? isJa
							? '正規表現（タイトルまたは説明）…'
							: 'Regex for title or description…'
						: t.smart.queryPlaceholder}
					class={queryIsRegex ? 'font-mono text-sm' : ''}
				/>
				<label class="flex items-center justify-between gap-4 text-xs text-muted-foreground">
					<span>{isJa ? '正規表現を使用（大文字・小文字を区別しない）' : 'Use regular expression (case-insensitive)'}</span>
					<Switch bind:checked={queryIsRegex} />
				</label>
			</div>

			<div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
				<div class="flex flex-col gap-1 text-xs text-muted-foreground">
					<span>{t.smart.status}</span>
					<Select.Root type="single" value={status} onValueChange={(v) => (status = v as typeof status)}>
						<Select.Trigger class="w-full text-foreground">
							{status === 'unplayed'
								? t.episode.statusUnplayed
								: status === 'in_progress'
									? t.episode.statusInProgress
									: status === 'completed'
										? t.episode.statusCompleted
										: t.podcasts.all}
						</Select.Trigger>
						<Select.Content>
							<Select.Group>
								<Select.Item value="any" label={t.podcasts.all} />
								<Select.Item value="unplayed" label={t.episode.statusUnplayed} />
								<Select.Item value="in_progress" label={t.episode.statusInProgress} />
								<Select.Item value="completed" label={t.episode.statusCompleted} />
							</Select.Group>
						</Select.Content>
					</Select.Root>
				</div>
				<div class="flex flex-col gap-1 text-xs text-muted-foreground">
					<span>{t.smart.sort}</span>
					<Select.Root type="single" value={sort} onValueChange={(v) => (sort = v as typeof sort)}>
						<Select.Trigger class="w-full text-foreground">
							{sort === 'oldest'
								? t.podcasts.sortOldest
								: sort === 'longest'
									? t.podcasts.sortLongest
									: sort === 'shortest'
										? t.podcasts.sortShortest
										: sort === 'title'
											? t.podcasts.sortTitle
											: t.podcasts.sortNewest}
						</Select.Trigger>
						<Select.Content>
							<Select.Group>
								<Select.Item value="newest" label={t.podcasts.sortNewest} />
								<Select.Item value="oldest" label={t.podcasts.sortOldest} />
								<Select.Item value="longest" label={t.podcasts.sortLongest} />
								<Select.Item value="shortest" label={t.podcasts.sortShortest} />
								<Select.Item value="title" label={t.podcasts.sortTitle} />
							</Select.Group>
						</Select.Content>
					</Select.Root>
				</div>
			</div>

			<div class="flex items-center justify-between gap-4">
				<span class="text-sm font-medium">{t.podcasts.favorites}</span>
				<Switch bind:checked={favorite} />
			</div>

			<div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
				<label class="flex flex-col gap-1 text-xs text-muted-foreground">
					{t.podcasts.minDuration}
					<Input type="number" min="0" bind:value={minDuration} />
				</label>
				<label class="flex flex-col gap-1 text-xs text-muted-foreground">
					{t.podcasts.maxDuration}
					<Input type="number" min="0" bind:value={maxDuration} />
				</label>
				<label class="flex flex-col gap-1 text-xs text-muted-foreground">
					{t.smart.publishedAfter}
					<Input type="date" bind:value={publishedAfter} />
				</label>
				<label class="flex flex-col gap-1 text-xs text-muted-foreground">
					{t.smart.publishedBefore}
					<Input type="date" bind:value={publishedBefore} />
				</label>
			</div>

			{#if podcasts.length > 0}
				<div class="flex flex-col gap-1.5">
					<div class="flex items-center justify-between gap-2">
						<span class="text-xs text-muted-foreground">
							{t.search.podcasts}
							{#if podcastIds.length > 0}
								<span class="ml-1 font-medium text-foreground">
									({isJa ? `${podcastIds.length}件選択中` : `${podcastIds.length} selected`})
								</span>
							{/if}
						</span>
						{#if podcastIds.length > 0}
							<button
								type="button"
								class="text-xs text-muted-foreground hover:text-foreground"
								onclick={() => (podcastIds = [])}
							>
								{isJa ? '選択を解除' : 'Clear'}
							</button>
						{/if}
					</div>
					<Input
						bind:value={podcastSearch}
						placeholder={isJa ? '番組名で絞り込み…' : 'Filter podcasts…'}
						class="h-8 text-sm"
					/>
					<div class="grid max-h-48 grid-cols-1 gap-1.5 overflow-y-auto rounded-md border border-border p-2 sm:grid-cols-2">
						{#each filteredPodcasts as podcast (podcast.id)}
							<label class="flex items-center gap-2 rounded px-1 py-0.5 text-sm hover:bg-muted/50">
								<input
									type="checkbox"
									checked={podcastIds.includes(podcast.id)}
									onchange={(event) =>
										(podcastIds = toggle(
											podcastIds,
											podcast.id,
											(event.currentTarget as HTMLInputElement).checked
										))}
								/>
								<span class="truncate">{podcast.title}</span>
							</label>
						{:else}
							<p class="col-span-full py-2 text-center text-xs text-muted-foreground">
								{isJa ? '一致する番組がありません' : 'No matching podcasts'}
							</p>
						{/each}
					</div>
				</div>
			{/if}

			{#if tags.length > 0}
				<div class="flex flex-col gap-1">
					<span class="text-xs text-muted-foreground">{t.podcasts.tags}</span>
					<div class="flex max-h-28 flex-col gap-1 overflow-y-auto rounded-md border border-border p-2">
						{#each tags as tag (tag.id)}
							<label class="flex items-center gap-2 text-sm">
								<input
									type="checkbox"
									checked={tagIds.includes(tag.id)}
									onchange={(event) =>
										(tagIds = toggle(
											tagIds,
											tag.id,
											(event.currentTarget as HTMLInputElement).checked
										))}
								/>
								<span class="truncate">{tag.name}</span>
							</label>
						{/each}
					</div>
				</div>
			{/if}

			<Dialog.Footer>
				<Button type="button" variant="outline" onclick={() => (open = false)}>{t.common.cancel}</Button>
				<Button type="submit" disabled={saving || !name.trim()}>
					{saving ? t.common.loading : t.common.save}
				</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
