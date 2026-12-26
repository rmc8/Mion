<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Empty from '$lib/components/ui/empty';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		type Episode,
		type HostFeedResponse,
		type PersonFollow,
		type PersonFollowDetailResponse,
		type PersonSuggestion
	} from '$lib/api/client.svelte';
	import {
		followPerson,
		loadPersonFollows,
		personFollowsStore,
		unfollowPersonById
	} from '$lib/stores/personFollows.svelte';
	import { withBase } from '$lib/api/base';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import HostFeed from './components/HostFeed.svelte';

	const t = $derived(messages());
	let expandedId = $state<number | null>(null);
	let details = $state<Record<number, PersonFollowDetailResponse>>({});
	let detailLoading = $state<number | null>(null);
	let error = $state<string | null>(null);
	const expandedDetail = $derived(expandedId !== null ? details[expandedId] : undefined);
	let brokenImages = $state<Record<string | number, boolean>>({});
	let suggestions = $state.raw<PersonSuggestion[]>([]);
	let suggestionsLoading = $state(true);
	let followBusy = $state<string | null>(null);
	let feed = $state.raw<Episode[]>([]);
	let feedLoading = $state(true);

	async function loadFeed() {
		feedLoading = true;
		try {
			const res = await apiRequest<HostFeedResponse>('/api/v1/person-follows/episodes?limit=20');
			feed = res.items;
		} catch {
			feed = [];
		} finally {
			feedLoading = false;
		}
	}

	function markImageBroken(id: string | number) {
		brokenImages = { ...brokenImages, [id]: true };
	}

	async function loadSuggestions() {
		suggestionsLoading = true;
		try {
			suggestions = await apiRequest<PersonSuggestion[]>('/api/v1/person-follows/suggestions');
		} catch {
			// keep the previous list when offline or unauthorized
		} finally {
			suggestionsLoading = false;
		}
	}

	async function followFromSuggestion(person: PersonSuggestion) {
		if (followBusy) return;
		error = null;
		followBusy = person.key;
		try {
			await followPerson(person);
			toast(t.hosts.followed);
			await loadSuggestions();
			await loadFeed();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			followBusy = null;
		}
	}

	async function toggleEpisodes(id: number) {
		if (expandedId === id) {
			expandedId = null;
			return;
		}
		expandedId = id;
		error = null;
		if (details[id]) return;
		detailLoading = id;
		try {
			const detail = await apiRequest<PersonFollowDetailResponse>(
				`/api/v1/person-follows/${id}/episodes`
			);
			details = { ...details, [id]: detail };
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			if (detailLoading === id) detailLoading = null;
		}
	}

	async function removeFollow(follow: PersonFollow) {
		error = null;
		try {
			await unfollowPersonById(follow.id);
			if (expandedId === follow.id) expandedId = null;
			toast(t.hosts.unfollowed);
			await loadSuggestions();
			await loadFeed();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	onMount(() => {
		void loadPersonFollows(true);
		void loadSuggestions();
		void loadFeed();
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.hosts.title}</h1>
		<p class="text-sm text-muted-foreground">{t.hosts.subtitle}</p>
	</header>

	{#if error}
		<p class="text-sm text-destructive">{error}</p>
	{/if}

	<HostFeed {feed} loading={feedLoading} />

	{#if personFollowsStore.follows.length === 0}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.hosts.empty}</Empty.Title>
			</Empty.Header>
			<Empty.Content class="flex-row justify-center gap-2">
				<Button href={withBase('/podcasts')} size="sm" variant="outline">{t.nav.podcasts}</Button>
			</Empty.Content>
		</Empty.Root>
	{:else}
		<ul class="divide-y divide-border border-y border-border">
			{#each personFollowsStore.follows as follow (follow.id)}
				<li class="flex flex-col gap-3 py-4">
					<div class="flex flex-wrap items-center justify-between gap-3">
						<div class="flex min-w-0 items-center gap-3">
							{#if follow.img && !brokenImages[follow.id]}
								<img
									src={follow.img}
									alt=""
									loading="lazy"
									decoding="async"
									onerror={() => markImageBroken(follow.id)}
									class="size-10 shrink-0 rounded-full object-cover"
								/>
							{:else}
								<div
									class="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary text-sm font-medium text-secondary-foreground"
								>
									{follow.name.slice(0, 1).toUpperCase()}
								</div>
							{/if}
							<div class="flex min-w-0 flex-col">
								{#if follow.href}
									<a
										href={follow.href}
										target="_blank"
										rel="noopener noreferrer"
										class="truncate text-sm font-medium hover:underline"
									>
										{follow.name}
									</a>
								{:else}
									<span class="truncate text-sm font-medium">{follow.name}</span>
								{/if}
								{#if follow.role || follow.group}
									<span class="truncate font-mono text-xs text-muted-foreground">
										{[follow.role, follow.group].filter(Boolean).join(' · ')}
									</span>
								{/if}
							</div>
						</div>
						<div class="flex items-center gap-2">
							<Button size="sm" variant="outline" onclick={() => void toggleEpisodes(follow.id)}>
								{expandedId === follow.id ? t.hosts.hideEpisodes : t.hosts.showEpisodes}
							</Button>
							<Button size="sm" variant="ghost" onclick={() => void removeFollow(follow)}>
								{t.hosts.unfollow}
							</Button>
						</div>
					</div>

					{#if expandedId === follow.id}
						{#if detailLoading === follow.id}
							<p class="text-sm text-muted-foreground">{t.common.loading}</p>
						{:else if expandedDetail}
							{#if expandedDetail.podcasts.length > 0}
								<div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
									<span class="font-medium">{t.hosts.appearsIn}:</span>
									{#each expandedDetail.podcasts as podcast (podcast.id)}
										<a
											href={withBase(`/podcasts/${podcast.id}`)}
											class="underline underline-offset-2 hover:text-foreground"
										>
											{podcast.title}
										</a>
									{/each}
								</div>
							{/if}
							{#if expandedDetail.episodes.length > 0}
								<ul class="divide-y divide-border border-y border-border">
									{#each expandedDetail.episodes as episode (episode.id)}
										<li>
											<a
												href={withBase(`/episodes/${episode.id}`)}
												class="flex items-center justify-between gap-4 py-3 text-sm hover:bg-muted/40"
											>
												<span class="min-w-0 truncate">{episode.title}</span>
												<span class="flex shrink-0 items-center gap-2 text-xs text-muted-foreground">
													{#if episode.podcast_title}
														<span class="max-w-40 truncate">{episode.podcast_title}</span>
													{/if}
													{#if episode.duration_seconds}
														<span class="font-mono tabular-nums">
															{formatDuration(episode.duration_seconds)}
														</span>
													{/if}
													{#if episode.published_at}
														<span class="tabular-nums">
															{formatDate(episode.published_at, i18n.locale)}
														</span>
													{/if}
												</span>
											</a>
										</li>
									{/each}
								</ul>
							{:else}
								<p class="text-sm text-muted-foreground">{t.hosts.noEpisodes}</p>
							{/if}
						{/if}
					{/if}
				</li>
			{/each}
		</ul>
	{/if}

	{#if suggestions.length > 0 || suggestionsLoading}
		<section class="flex flex-col gap-3">
			<h2 class="text-lg font-semibold tracking-tight">{t.hosts.discoverTitle}</h2>
			{#if suggestionsLoading}
				<p class="text-sm text-muted-foreground">{t.common.loading}</p>
			{:else}
				<ul class="divide-y divide-border border-y border-border">
					{#each suggestions as person (person.key)}
						<li class="flex flex-wrap items-center justify-between gap-3 py-3">
							<div class="flex min-w-0 items-center gap-3">
								{#if person.img && !brokenImages[person.key]}
									<img
										src={person.img}
										alt=""
										loading="lazy"
										decoding="async"
										onerror={() => markImageBroken(person.key)}
										class="size-10 shrink-0 rounded-full object-cover"
									/>
								{:else}
									<div
										class="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary text-sm font-medium text-secondary-foreground"
									>
										{person.name.slice(0, 1).toUpperCase()}
									</div>
								{/if}
								<div class="flex min-w-0 flex-col">
									{#if person.href}
										<a
											href={person.href}
											target="_blank"
											rel="noopener noreferrer"
											class="truncate text-sm font-medium hover:underline"
										>
											{person.name}
										</a>
									{:else}
										<span class="truncate text-sm font-medium">{person.name}</span>
									{/if}
									{#if person.role || person.group}
										<span class="truncate font-mono text-xs text-muted-foreground">
											{[person.role, person.group].filter(Boolean).join(' · ')}
										</span>
									{/if}
								</div>
							</div>
							<Button
								size="sm"
								variant="outline"
								disabled={followBusy === person.key}
								onclick={() => void followFromSuggestion(person)}
							>
								{t.hosts.follow}
							</Button>
						</li>
					{/each}
				</ul>
			{/if}
		</section>
	{/if}
</div>
