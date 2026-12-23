<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import * as Tabs from '$lib/components/ui/tabs';
	import { Button } from '$lib/components/ui/button';
	import PodcastSettingsTab from './components/PodcastSettingsTab.svelte';
	import PodcastEpisodesTab from './components/PodcastEpisodesTab.svelte';
	import { Badge } from '$lib/components/ui/badge';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type Podcast,
		type PodcastDetailResponse,
		type PodcastPerson,
		type PodcastSetting
	} from '$lib/api/client.svelte';
	import {
		followPerson,
		isPersonFollowed,
		loadPersonFollows,
		unfollowPersonKey
	} from '$lib/stores/personFollows.svelte';
	import { personKey } from '$lib/utils/persons';
	import { withBase } from '$lib/api/base';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import PodcastMetadataDialog from '$lib/components/PodcastMetadataDialog.svelte';

	const t = $derived(messages());
	const podcastId = $derived(Number(page.params.id));

	let podcast = $state<Podcast | null>(null);
	let podcastFavorited = $state(false);
	let setting = $state<PodcastSetting>({
		auto_download: false,
		auto_queue_mode: 'none',
		auto_cleanup_days: null,
		keep_latest: null,
		min_duration_seconds: null,
		max_duration_seconds: null,
		exclude_keywords: null,
		playback_speed: 1,
		skip_intro_seconds: 0,
		skip_outro_seconds: 0,
		resume_rewind_seconds: 3
	});
	let showEpisodeCount = $state(0);
	let episodesRefreshKey = $state(0);
	let loading = $state(true);
	let refreshing = $state(false);
	let sharingBusy = $state(false);
	let rescanning = $state(false);
	let savedNotice = $state(false);
	let error = $state<string | null>(null);
	let descriptionExpanded = $state(false);

	const canManageLibrary = $derived(
		authStore.user?.role === 'admin' || authStore.user?.role === 'manager'
	);
	const isSubscribed = $derived(podcast?.subscribed !== false);
	const canToggleDescription = $derived(
		Boolean(
			podcast?.description_plain &&
				(podcast.description_plain.length > 140 || podcast.description_plain.includes('\n'))
		)
	);
	const autoQueueOptions = $derived([
		{ value: 'none', label: 'OFF' },
		{ value: 'play_next', label: t.home.playNext },
		{ value: 'append', label: t.home.addToQueue }
	]);
	const autoQueueLabel = $derived(
		autoQueueOptions.find((o) => o.value === setting.auto_queue_mode)?.label ?? 'OFF'
	);

	async function load(silent = false) {
		if (!authStore.token || !Number.isFinite(podcastId)) {
			loading = false;
			return;
		}
		if (!silent) loading = true;
		error = null;
		try {
			const detail = await apiRequest<PodcastDetailResponse>(`/api/v1/podcasts/${podcastId}`);
			podcast = detail.podcast;
			setting = detail.settings;
			podcastFavorited = Boolean(detail.is_favorited);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			if (!silent) loading = false;
		}
	}

	async function rescanLocal() {
		if (rescanning) return;
		rescanning = true;
		error = null;
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/local/rescan`, { method: 'POST' });
			await load(true);
			episodesRefreshKey += 1;
			toast(t.local.rescanDone);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			rescanning = false;
		}
	}

	async function refreshFeed() {
		refreshing = true;
		error = null;
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/refresh`, { method: 'POST' });
			await load(true);
			episodesRefreshKey += 1;
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			refreshing = false;
		}
	}

	async function togglePodcastFavorite() {
		const next = !podcastFavorited;
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/favorite`, {
				method: next ? 'POST' : 'DELETE'
			});
			podcastFavorited = next;
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function toggleShared(next: boolean) {
		if (sharingBusy) return;
		sharingBusy = true;
		try {
			const updated = await apiRequest<{ id: number; is_shared: boolean }>(
				`/api/v1/podcasts/${podcastId}/sharing`,
				{ method: 'PATCH', body: JSON.stringify({ shared: next }) }
			);
			if (podcast) {
				podcast = { ...podcast, is_shared: updated.is_shared };
			}
			toast(t.podcasts.shareUpdated);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			sharingBusy = false;
		}
	}

	let unsubscribeOpen = $state(false);
	let subscribeBusy = $state(false);

	async function confirmUnsubscribe() {
		const target = podcast;
		if (!target) return;
		unsubscribeOpen = false;
		error = null;
		try {
			await apiRequest(`/api/v1/subscriptions/${podcastId}`, { method: 'DELETE' });
			podcast = { ...target, subscribed: false };
			toast(target.title, { description: t.podcasts.unsubscribed });
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function resubscribePodcast() {
		const target = podcast;
		if (!target || subscribeBusy) return;
		subscribeBusy = true;
		error = null;
		try {
			await apiRequest('/api/v1/podcasts', {
				method: 'POST',
				body: JSON.stringify({ rss_url: target.rss_url })
			});
			podcast = { ...target, subscribed: true };
			toast(target.title, { description: t.podcasts.subscribed });
			await load(true);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			subscribeBusy = false;
		}
	}

	async function saveSettings(event: SubmitEvent) {
		event.preventDefault();
		savedNotice = false;
		error = null;
		try {
			const updated = await apiRequest<PodcastSetting>(`/api/v1/podcasts/${podcastId}/settings`, {
				method: 'PATCH',
				body: JSON.stringify(setting)
			});
			setting = updated;
			savedNotice = true;
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function togglePersonFollow(person: PodcastPerson) {
		try {
			if (isPersonFollowed(person)) {
				await unfollowPersonKey(personKey(person.name, person.href));
				toast(t.hosts.unfollowed);
			} else {
				await followPerson(person);
				toast(t.hosts.followed);
			}
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	onMount(() => {
		void load();
		void loadPersonFollows();
	});
</script>

<div class="flex flex-col gap-6">
	<a
		href={withBase('/podcasts')}
		class="inline-flex w-fit items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground"
	>
		<ArrowLeftIcon class="cn-rtl-flip size-4" />
		<span>{t.podcasts.backToList}</span>
	</a>

	{#if loading}
		<div class="flex flex-col gap-6">
			<div class="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row">
				<Skeleton class="size-24 rounded-md sm:size-28" />
				<div class="flex flex-1 flex-col gap-2">
					<Skeleton class="h-7 w-1/2" />
					<Skeleton class="h-4 w-32" />
					<Skeleton class="h-4 w-full max-w-xl" />
				</div>
			</div>
			<div class="flex flex-col divide-y divide-border border-y border-border">
				{#each [0, 1, 2, 3, 4] as row (row)}
					<div class="flex items-center gap-3 py-3">
						<Skeleton class="h-4 w-3/5" />
						<Skeleton class="ms-auto h-4 w-16" />
					</div>
				{/each}
			</div>
		</div>
	{:else if error && !podcast}
		<p class="text-sm text-destructive">{error}</p>
	{:else if podcast}
		<div class="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row sm:items-start">
			{#if podcast.image_url}
				<img
					src={podcast.image_url}
					alt=""
					decoding="async"
					fetchpriority="high"
					class="size-24 shrink-0 rounded-md object-cover sm:size-28"
				/>
			{:else}
				<div class="size-24 shrink-0 rounded-md bg-secondary sm:size-28"></div>
			{/if}

			<div class="flex min-w-0 flex-1 flex-col gap-2">
				<div class="flex flex-wrap items-start justify-between gap-2">
					<div class="flex min-w-0 flex-col gap-0.5">
						<h1 class="text-2xl font-semibold tracking-tight">{podcast.title}</h1>
						{#if podcast.author}
							<p class="text-sm text-muted-foreground">{podcast.author}</p>
						{/if}
					</div>
					<div class="flex flex-wrap items-center gap-1 sm:gap-1.5">
						{#if podcast.is_local}
							<Badge variant="secondary">{t.local.localBadge}</Badge>
						{/if}
						{#if podcast.is_shared}
							<Badge variant="secondary">{t.podcasts.shared}</Badge>
						{/if}
						{#if canManageLibrary}
							<PodcastMetadataDialog podcast={podcast} onSaved={() => load(true)} />
							<Button
								size="sm"
								variant={podcast.is_shared ? 'secondary' : 'outline'}
								disabled={sharingBusy}
								aria-pressed={Boolean(podcast?.is_shared)}
								onclick={() => void toggleShared(!podcast?.is_shared)}
							>
								{podcast.is_shared ? t.podcasts.unshare : t.podcasts.shareWithAll}
							</Button>
						{/if}
						<Button
							size="sm"
							variant={podcastFavorited ? 'secondary' : 'outline'}
							onclick={() => void togglePodcastFavorite()}
							aria-pressed={podcastFavorited}
						>
							<HeartIcon data-icon="inline-start" class={podcastFavorited ? 'fill-current' : ''} />
							{podcastFavorited ? t.podcasts.unfavorite : t.podcasts.favorite}
						</Button>
						{#if podcast.is_local}
							{#if canManageLibrary}
								<Button size="sm" variant="outline" disabled={rescanning} onclick={() => void rescanLocal()}>
									<RefreshCwIcon data-icon="inline-start" class={rescanning ? 'animate-spin' : ''} />
									{t.local.rescan}
								</Button>
							{/if}
						{:else if isSubscribed || canManageLibrary}
							<Button size="sm" variant="outline" disabled={refreshing} onclick={refreshFeed}>
								<RefreshCwIcon data-icon="inline-start" class={refreshing ? 'animate-spin' : ''} />
								{t.podcasts.refreshAll}
							</Button>
						{/if}
						{#if isSubscribed}
							<Button size="sm" variant="ghost" onclick={() => (unsubscribeOpen = true)}>
								{t.podcasts.unsubscribe}
							</Button>
						{:else if !podcast.is_local}
							<Button size="sm" disabled={subscribeBusy} onclick={() => void resubscribePodcast()}>
								{t.podcasts.addButton}
							</Button>
						{/if}
					</div>
				</div>

				{#if podcast.description_plain}
					<div class="flex flex-col items-start gap-1">
						<p
							class={descriptionExpanded
								? 'whitespace-pre-wrap text-sm leading-relaxed text-muted-foreground'
								: 'line-clamp-3 text-sm leading-relaxed text-muted-foreground'}
						>
							{podcast.description_plain}
						</p>
						{#if canToggleDescription}
							<Button
								size="sm"
								variant="link"
								class="h-auto p-0 text-xs"
								aria-expanded={descriptionExpanded}
								onclick={() => (descriptionExpanded = !descriptionExpanded)}
							>
								{descriptionExpanded ? t.podcasts.showLess : t.podcasts.showMore}
							</Button>
						{/if}
					</div>
				{/if}
				{#if (podcast.live_items?.length ?? 0) > 0 || (podcast.persons?.length ?? 0) > 0 || (podcast.funding?.length ?? 0) > 0 || (podcast.value?.recipients.length ?? 0) > 0}
					<div class="flex max-w-2xl flex-col gap-3 text-xs text-muted-foreground">
						{#each podcast.live_items ?? [] as live (live.guid + (live.start ?? ''))}
							{#if live.status === 'live'}
								<div class="flex flex-wrap items-center gap-2 text-sm">
									<span class="size-2 shrink-0 rounded-full bg-destructive" aria-hidden="true"></span>
									<span class="font-medium text-foreground">{live.title ?? live.guid}</span>
									{#if live.content_link}
										<a
											href={live.content_link}
											target="_blank"
											rel="noopener noreferrer"
											class="text-xs underline decoration-primary/40 underline-offset-2 hover:text-foreground"
										>
											{t.common.play}
										</a>
									{/if}
								</div>
							{/if}
						{/each}
						{#if (podcast.persons?.length ?? 0) > 0}
							<div class="flex flex-col gap-1.5">
								<span>{t.local.hosts}</span>
								<ul class="flex max-w-sm flex-col gap-1">
									{#each podcast.persons ?? [] as person (person.name + (person.href ?? ''))}
										<li class="flex items-center gap-2">
											{#if person.href}
												<a
													href={person.href}
													target="_blank"
													rel="noopener noreferrer"
													class="truncate text-sm font-medium text-foreground hover:underline"
												>
													{person.name}
												</a>
											{:else}
												<span class="truncate text-sm font-medium text-foreground">{person.name}</span>
											{/if}
											{#if person.role}
												<span class="font-mono text-xs">{person.role}</span>
											{/if}
											<Button
												size="xs"
												variant={isPersonFollowed(person) ? 'ghost' : 'outline'}
												class="ms-auto"
												aria-pressed={isPersonFollowed(person)}
												onclick={() => void togglePersonFollow(person)}
											>
												{isPersonFollowed(person) ? t.hosts.following : t.hosts.follow}
											</Button>
										</li>
									{/each}
								</ul>
							</div>
						{/if}
						{#if (podcast.funding?.length ?? 0) > 0 || (podcast.value?.recipients.length ?? 0) > 0}
							<div class="flex flex-col gap-1.5">
								<span>{t.local.funding}</span>
								<div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
									{#each podcast.funding ?? [] as item}
										<a
											href={item.url}
											target="_blank"
											rel="noopener noreferrer"
											class="underline decoration-primary/40 underline-offset-2 hover:text-foreground"
										>
											{item.message || item.url}
										</a>
									{/each}
									{#each podcast.value?.recipients ?? [] as recipient}
										<span class="text-muted-foreground" title={recipient.address ?? undefined}>
											{recipient.name ?? recipient.address ?? ''}
										</span>
									{/each}
								</div>
							</div>
						{/if}
					</div>
				{/if}
			</div>
		</div>

		{#if error}
			<p class="text-sm text-destructive">{error}</p>
		{/if}

		<Tabs.Root value="episodes" class="flex flex-col gap-4">
			<Tabs.List class="w-fit">
				<Tabs.Trigger value="episodes">
					{t.podcasts.tabEpisodes}
					<span class="ms-1.5 font-mono text-xs text-muted-foreground tabular-nums">
						{i18n.locale === 'ja' ? `${showEpisodeCount}${t.common.episodes}` : `${showEpisodeCount} ${t.common.episodes}`}
					</span>
				</Tabs.Trigger>
				<Tabs.Trigger value="settings">{t.podcasts.tabSettings}</Tabs.Trigger>
			</Tabs.List>

			<Tabs.Content value="episodes" class="flex flex-col gap-4">
				<PodcastEpisodesTab
					{podcastId}
					refreshKey={episodesRefreshKey}
					onError={(message) => (error = message)}
					onTotalChange={(total) => (showEpisodeCount = total)}
				/>
			</Tabs.Content>

			<Tabs.Content value="settings">
				<PodcastSettingsTab
					bind:setting
					{autoQueueOptions}
					{autoQueueLabel}
					{savedNotice}
					onSave={saveSettings}
				/>
			</Tabs.Content>
		</Tabs.Root>
	{/if}

	<Dialog.Root bind:open={unsubscribeOpen}>
		<Dialog.Content class="sm:max-w-md">
			<Dialog.Header>
				<Dialog.Title>{t.podcasts.unsubscribe}</Dialog.Title>
				<Dialog.Description>{t.podcasts.unsubscribeConfirmTitle}</Dialog.Description>
			</Dialog.Header>
			<div class="flex flex-col gap-2 text-sm text-muted-foreground">
				<p>{t.podcasts.unsubscribeConfirmDescription}</p>
			</div>
			<Dialog.Footer>
				<Button variant="outline" onclick={() => (unsubscribeOpen = false)}>
					{t.common.cancel}
				</Button>
				<Button variant="destructive" onclick={() => void confirmUnsubscribe()}>
					{t.podcasts.unsubscribe}
				</Button>
			</Dialog.Footer>
		</Dialog.Content>
	</Dialog.Root>
</div>
