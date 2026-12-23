<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Badge } from '$lib/components/ui/badge';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Label } from '$lib/components/ui/label';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		SESSION_TOKEN,
		setAuthToken,
		type Episode,
		type User
	} from '$lib/api/client.svelte';
	import { player, playEpisode } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import MoreHorizontalIcon from '@lucide/svelte/icons/more-horizontal';
	import InfoIcon from '@lucide/svelte/icons/info';
	import CheckIcon from '@lucide/svelte/icons/check';

	const t = $derived(messages());

	let apiVersion = $state<string | null>(null);
	let statusError = $state<string | null>(null);
	let needsSetup = $state(false);
	let episodes = $state<Episode[]>([]);
	let episodesLoading = $state(false);
	let loadingMore = $state(false);
	let hasMore = $state(true);
	let sentinelEl = $state<HTMLDivElement | null>(null);
	const PAGE_SIZE = 30;
	const MAX_HOME_EPISODES = 200;
	let startingBatch = $state(false);

	const todayEpisodes = $derived.by(() => {
		const now = new Date();
		return episodes.filter((ep) => {
			if (!ep.published_at) return false;
			const date = new Date(ep.published_at);
			return (
				date.getFullYear() === now.getFullYear() &&
				date.getMonth() === now.getMonth() &&
				date.getDate() === now.getDate()
			);
		});
	});
	const batchEpisodes = $derived(
		todayEpisodes.length >= 5 ? todayEpisodes : episodes.slice(0, 5)
	);

	async function playBatch() {
		if (batchEpisodes.length === 0) return;
		startingBatch = true;
		try {
			await apiRequest('/api/v1/queue', { method: 'DELETE' });
			// Enqueue in order so the first episode plays first.
			for (const ep of batchEpisodes) {
				await apiRequest('/api/v1/queue', {
					method: 'POST',
					body: JSON.stringify({ episode_id: ep.id, mode: 'append' })
				});
			}
			playEpisode(batchEpisodes[0]);
			toast(
				`${batchEpisodes.length}${i18n.locale === 'ja' ? t.home.queuedTodayToast : ` ${t.home.queuedTodayToast}`}`
			);
		} catch {
			// ignore transient errors
		} finally {
			startingBatch = false;
		}
	}
	let authError = $state<string | null>(null);
	let name = $state('');
	let email = $state('');
	let password = $state('');
	let totpCode = $state('');
	let mfaRequired = $state(false);
	let submitting = $state(false);
	let oidcConfig = $state<{ enabled: boolean; provider_name: string; login_url: string | null }>({
		enabled: false,
		provider_name: 'SSO',
		login_url: null
	});

	async function loadHome() {
		void (async () => {
			try {
				const res = await fetch(withBase('/api/v1/auth/oidc/config'));
				if (res.ok) {
					oidcConfig = await res.json();
				}
			} catch {
				// ignore when OIDC config is unavailable
			}
		})();
		const versionTask = (async () => {
				try {
				const res = await fetch(withBase('/api/v1/version'));
				if (!res.ok) throw new Error(`HTTP ${res.status}`);
				const data = await res.json();
				if (typeof data.mion !== 'string' || !data.mion) throw new Error('missing mion version');
				apiVersion = data.mion;
			} catch (err) {
				statusError = err instanceof Error ? err.message : t.home.unavailable;
			}
		})();

		const episodesTask = authStore.token
			? (async () => {
					episodesLoading = true;
					try {
						const batch = await apiRequest<Episode[]>(
							`/api/v1/episodes?limit=${PAGE_SIZE}&offset=0`
						);
						episodes = batch;
						hasMore = batch.length === PAGE_SIZE && batch.length < MAX_HOME_EPISODES;
					} catch {
						episodes = [];
						hasMore = false;
					} finally {
						episodesLoading = false;
					}
				})()
			: (async () => {
					try {
						const setup = await apiRequest<{ needs_setup: boolean }>('/api/v1/setup/status');
						needsSetup = setup.needs_setup;
					} catch {
						// ignore when server unreachable
					}
				})();

		await Promise.all([versionTask, episodesTask]);
	}

	async function handleSubmit(event: SubmitEvent) {
		event.preventDefault();
		authError = null;
		submitting = true;
		try {
			if (needsSetup) {
				const res = await apiRequest<{ user: User; plaintext_key: string }>('/api/v1/setup', {
					method: 'POST',
					body: JSON.stringify({ name, email, password })
				});
				setAuthToken(SESSION_TOKEN, res.user);
				needsSetup = false;
			} else {
				const res = await apiRequest<{ user: User; plaintext_key: string }>('/api/v1/auth/login', {
					method: 'POST',
					body: JSON.stringify({
						email,
						password,
						device_name: 'Web',
						totp_code: mfaRequired ? totpCode : undefined
					})
				});
				setAuthToken(SESSION_TOKEN, res.user);
			}
			password = '';
			totpCode = '';
			mfaRequired = false;
			authError = null;
			episodes = await apiRequest<Episode[]>('/api/v1/episodes?limit=30');
		} catch (err) {
			if (err instanceof ApiClientError && err.code === 'MFA_REQUIRED') {
				mfaRequired = true;
				authError = t.errors.MFA_REQUIRED;
			} else {
				authError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			}
		} finally {
			submitting = false;
		}
	}

	async function toggleFavorite(episode: Episode) {
		const next = !episode.is_favorited;
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/favorite`, {
				method: next ? 'POST' : 'DELETE'
			});
			episodes = episodes.map((e) => (e.id === episode.id ? { ...e, is_favorited: next } : e));
		} catch {
			// ignore transient errors
		}
	}

	async function toggleCompleted(episode: Episode) {
		const nextCompleted = !episode.completed;
		const now = Date.now();
		const targetPosition = nextCompleted ? (episode.duration_seconds ?? episode.position_seconds ?? 0) : 0;
		try {
			await apiRequest('/api/v1/progress', {
				method: 'POST',
				body: JSON.stringify({
					sent_at: now,
					client: 'web',
					updates: [
						{
							episode_id: episode.id,
							position: targetPosition,
							at: now,
							listened: 0,
							duration: episode.duration_seconds ?? null,
							finished: nextCompleted
						}
					]
				})
			});
			episodes = episodes.map((e) =>
				e.id === episode.id ? { ...e, completed: nextCompleted, position_seconds: targetPosition } : e
			);
		} catch {
			// ignore transient errors
		}
	}

	async function enqueue(episodeId: number, mode: 'play_next' | 'append') {
		try {
			await apiRequest('/api/v1/queue', {
				method: 'POST',
				body: JSON.stringify({ episode_id: episodeId, mode })
			});
		} catch {
			// ignore transient errors
		}
	}

	async function loadMoreEpisodes() {
		if (!authStore.token || loadingMore || episodesLoading || !hasMore) return;
		if (episodes.length >= MAX_HOME_EPISODES) {
			hasMore = false;
			return;
		}
		loadingMore = true;
		try {
			const nextLimit = Math.min(PAGE_SIZE, MAX_HOME_EPISODES - episodes.length);
			const batch = await apiRequest<Episode[]>(
				`/api/v1/episodes?limit=${nextLimit}&offset=${episodes.length}`
			);
			const seen = new Set(episodes.map((ep) => ep.id));
			const fresh = batch.filter((ep) => !seen.has(ep.id));
			episodes = [...episodes, ...fresh];
			hasMore = batch.length === nextLimit && episodes.length < MAX_HOME_EPISODES;
		} catch {
			hasMore = false;
		} finally {
			loadingMore = false;
		}
	}

	$effect(() => {
		if (!sentinelEl || !hasMore || !authStore.token) return;
		const observer = new IntersectionObserver(
			(entries) => {
				if (entries.some((entry) => entry.isIntersecting)) {
					void loadMoreEpisodes();
				}
			},
			{ rootMargin: '200px' }
		);
		observer.observe(sentinelEl);
		return () => observer.disconnect();
	});

	onMount(loadHome);
</script>

<div class="flex flex-col gap-8">
	<div class="flex flex-wrap items-end justify-between gap-4 border-b border-border pb-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">Mion</h1>
			<p class="text-sm text-muted-foreground">{t.home.subtitle}</p>
		</div>

		<div class="flex items-center gap-2">
			{#if apiVersion}
				<Badge variant="secondary">{t.home.connected}</Badge>
				<span class="font-mono text-xs text-muted-foreground tabular-nums">Mion {apiVersion}</span>
			{:else if statusError}
				<Badge variant="destructive">{t.home.unavailable}</Badge>
			{/if}
		</div>
	</div>

	{#if !authStore.token}
		<section class="max-w-sm">
			<div class="mb-4 flex flex-col gap-1">
				<h2 class="text-lg font-medium">{needsSetup ? t.auth.setupTitle : t.auth.loginTitle}</h2>
				<p class="text-sm text-muted-foreground">
					{needsSetup ? t.auth.setupDescription : t.auth.loginDescription}
				</p>
			</div>

			<form class="flex flex-col gap-4" onsubmit={handleSubmit}>
				{#if needsSetup}
					<div class="flex flex-col gap-1.5">
						<Label for="setup-name">{t.auth.name}</Label>
						<Input id="setup-name" bind:value={name} required />
					</div>
				{/if}
				<div class="flex flex-col gap-1.5">
					<Label for="auth-email">{t.auth.email}</Label>
					<Input id="auth-email" type="email" bind:value={email} required />
				</div>
				<div class="flex flex-col gap-1.5">
					<Label for="auth-password">{t.auth.password}</Label>
					<Input id="auth-password" type="password" autocomplete="current-password" bind:value={password} required />
				</div>
				{#if mfaRequired}
					<div class="flex flex-col gap-1.5">
						<Label for="auth-mfa">{t.auth.mfaCode}</Label>
						<Input
							id="auth-mfa"
							inputmode="numeric"
							autocomplete="one-time-code"
							bind:value={totpCode}
							required
						/>
					</div>
				{/if}
				{#if authError}
					<p class="text-sm text-destructive">{authError}</p>
				{/if}
				<Button type="submit" disabled={submitting}>
					{needsSetup ? t.auth.createAdmin : t.auth.signIn}
				</Button>
				{#if !needsSetup && oidcConfig.enabled && oidcConfig.login_url}
					<div class="relative py-1 text-center">
						<div class="absolute inset-0 flex items-center">
							<span class="w-full border-t border-border"></span>
						</div>
						<span class="relative bg-background px-2 text-xs text-muted-foreground">
							{oidcConfig.provider_name}
						</span>
					</div>
					<Button variant="outline" href={oidcConfig.login_url}>
						{t.auth.signIn} ({oidcConfig.provider_name})
					</Button>
				{/if}
			</form>
		</section>
	{:else}
		<section class="flex flex-col gap-3">
			<div class="flex flex-wrap items-center justify-between gap-2">
				<h2 class="text-sm font-medium text-muted-foreground">{t.home.recentEpisodes}</h2>
				{#if batchEpisodes.length > 0}
					<Button size="sm" variant="outline" disabled={startingBatch} onclick={() => void playBatch()}>
						<PlayIcon data-icon="inline-start" />
						{todayEpisodes.length > 0 ? t.home.playToday : t.home.playLatest}
					</Button>
				{/if}
			</div>

			{#if episodesLoading}
				<div class="flex flex-col divide-y divide-border border-y border-border">
					{#each [0, 1, 2, 3, 4] as row (row)}
						<div class="flex items-center gap-3 py-3">
							<Skeleton class="size-12 shrink-0 rounded-md" />
							<div class="flex flex-1 flex-col gap-2">
								<Skeleton class="h-4 w-3/5" />
								<Skeleton class="h-3 w-1/3" />
							</div>
						</div>
					{/each}
				</div>
			{:else if episodes.length === 0}
				<p class="border-t border-border py-8 text-sm text-muted-foreground">{t.home.noEpisodes}</p>
			{:else}
				<ul class="divide-y divide-border border-y border-border">
					{#each episodes as episode (episode.id)}
						<li class="flex items-center justify-between gap-4 py-3 transition-colors hover:bg-muted/40">
							<div class="flex min-w-0 items-center gap-3">
								{#if episode.image_url}
									<a href={withBase(`/episodes/${episode.id}`)} class="shrink-0 hover:opacity-85">
										<img
											src={episode.image_url}
											alt=""
											loading="lazy"
											decoding="async"
											class="size-12 rounded-md object-cover"
										/>
									</a>
								{:else}
									<a href={withBase(`/episodes/${episode.id}`)} class="size-12 shrink-0 rounded-md bg-secondary hover:opacity-85" aria-label={episode.title}></a>
								{/if}

								<div class="flex min-w-0 flex-col gap-0.5">
									<div class="flex min-w-0 items-center gap-1.5">
										{#if player.current?.id === episode.id}
											<span class="size-2 shrink-0 rounded-full bg-primary" aria-hidden="true"></span>
										{/if}
										<a href={withBase(`/episodes/${episode.id}`)} class="truncate text-sm font-medium hover:underline">
											{episode.title}
										</a>
										{#if episode.is_favorited}
											<HeartIcon
												class="size-3 shrink-0 fill-current text-muted-foreground"
												aria-label={t.podcasts.favorites}
											/>
										{/if}
									</div>
									<div class="flex items-center gap-2 text-xs text-muted-foreground">
										{#if episode.podcast_title}
											<span class="truncate">{episode.podcast_title}</span>
										{/if}
										{#if episode.completed}
											<Badge variant="secondary" class="h-5 px-1.5 text-xs">
												{t.episode.statusCompleted}
											</Badge>
										{:else if episode.duration_seconds && (episode.position_seconds ?? 0) > 0}
											<span class="shrink-0 font-mono tabular-nums">
												{i18n.locale === 'ja'
													? `${t.episode.remainingPrefix} ${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))}`
													: `${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))} ${t.episode.remainingPrefix}`}
											</span>
										{:else if episode.duration_seconds}
											<span class="shrink-0 font-mono tabular-nums">
												{formatDuration(episode.duration_seconds)}
											</span>
										{/if}
									</div>
								</div>
							</div>

							<div class="flex shrink-0 items-center gap-1">
								<Button
									size="icon-sm"
									variant="ghost"
									onclick={() => playEpisode(episode)}
									aria-label={t.common.play}
								>
									<PlayIcon />
								</Button>
								<Button
									size="icon-sm"
									variant="ghost"
									onclick={() => void enqueue(episode.id, 'append')}
									aria-label={t.home.addToQueue}
									title={t.home.addToQueue}
								>
									<ListPlusIcon />
								</Button>
								<DropdownMenu.Root>
									<DropdownMenu.Trigger>
										{#snippet child({ props })}
											<Button
												{...props}
												size="icon-sm"
												variant="ghost"
												aria-label={t.episode.moreActions}
											>
												<MoreHorizontalIcon />
											</Button>
										{/snippet}
									</DropdownMenu.Trigger>
									<DropdownMenu.Content align="end" class="w-44">
										<DropdownMenu.Group>
											<DropdownMenu.Item onSelect={() => void enqueue(episode.id, 'play_next')}>
												<ListStartIcon />
												{t.home.playNext}
											</DropdownMenu.Item>
											<DropdownMenu.Item onSelect={() => void toggleCompleted(episode)}>
												<CheckIcon />
												{episode.completed ? t.episode.markUnplayed : t.episode.markCompleted}
											</DropdownMenu.Item>
											<DropdownMenu.Item onSelect={() => void toggleFavorite(episode)}>
												<HeartIcon class={episode.is_favorited ? 'fill-current' : ''} />
												{episode.is_favorited ? t.podcasts.unfavorite : t.podcasts.favorite}
											</DropdownMenu.Item>
											<DropdownMenu.Item>
												{#snippet child({ props })}
													<a {...props} href={withBase(`/episodes/${episode.id}`)}>
														<InfoIcon />
														{t.episode.viewDetails}
													</a>
												{/snippet}
											</DropdownMenu.Item>
										</DropdownMenu.Group>
									</DropdownMenu.Content>
								</DropdownMenu.Root>
							</div>
						</li>
					{/each}
				</ul>

				{#if loadingMore}
					<div class="flex items-center gap-3 py-3">
						<Skeleton class="size-12 shrink-0 rounded-md" />
						<div class="flex flex-1 flex-col gap-2">
							<Skeleton class="h-4 w-2/3" />
							<Skeleton class="h-3 w-1/3" />
						</div>
					</div>
				{/if}

				{#if hasMore}
					<div bind:this={sentinelEl} class="h-1" aria-hidden="true"></div>
				{/if}
			{/if}
		</section>
	{/if}
</div>
