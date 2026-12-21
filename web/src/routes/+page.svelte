<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Label } from '$lib/components/ui/label';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		setAuthToken,
		type Episode,
		type User
	} from '$lib/api/client';
	import { player, playEpisode } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';

	const t = $derived(messages());

	let apiVersion = $state<string | null>(null);
	let statusError = $state<string | null>(null);
	let needsSetup = $state(false);
	let episodes = $state<Episode[]>([]);
	let authError = $state<string | null>(null);
	let name = $state('');
	let email = $state('');
	let password = $state('');
	let submitting = $state(false);

	async function loadHome() {
		try {
			const res = await fetch('/api/v1/version');
			if (!res.ok) throw new Error(`HTTP ${res.status}`);
			const data = await res.json();
			apiVersion = data.laravel ?? 'ok';
		} catch (err) {
			statusError = err instanceof Error ? err.message : t.home.unavailable;
		}

		try {
			const setup = await apiRequest<{ needs_setup: boolean }>('/api/v1/setup/status');
			needsSetup = setup.needs_setup;
		} catch {
			// ignore when server unreachable
		}

		if (authStore.token) {
			try {
				episodes = await apiRequest<Episode[]>('/api/v1/episodes?limit=20');
			} catch {
				episodes = [];
			}
		}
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
				setAuthToken(res.plaintext_key, res.user);
				needsSetup = false;
			} else {
				const res = await apiRequest<{ user: User; plaintext_key: string }>('/api/v1/auth/login', {
					method: 'POST',
					body: JSON.stringify({ email, password, device_name: 'Web' })
				});
				setAuthToken(res.plaintext_key, res.user);
			}
			password = '';
			episodes = await apiRequest<Episode[]>('/api/v1/episodes?limit=20');
		} catch (err) {
			authError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			submitting = false;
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

	onMount(loadHome);
</script>

<div class="flex flex-col gap-8">
	<div class="flex flex-wrap items-end justify-between gap-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">Mion</h1>
			<p class="text-sm text-muted-foreground">{t.home.subtitle}</p>
		</div>

		<div class="flex items-center gap-2">
			{#if apiVersion}
				<Badge variant="secondary">{t.home.connected}</Badge>
				<span class="font-mono text-xs text-muted-foreground tabular-nums">{apiVersion}</span>
			{:else if statusError}
				<Badge variant="destructive">{t.home.unavailable}</Badge>
			{/if}
		</div>
	</div>

	{#if !authStore.token}
		<Card.Root class="max-w-md">
			<Card.Header>
				<Card.Title>{needsSetup ? t.auth.setupTitle : t.auth.loginTitle}</Card.Title>
				<Card.Description>
					{needsSetup ? t.auth.setupDescription : t.auth.loginDescription}
				</Card.Description>
			</Card.Header>
			<Card.Content>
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
						<Input id="auth-password" type="password" bind:value={password} required />
					</div>
					{#if authError}
						<p class="text-sm text-destructive">{authError}</p>
					{/if}
					<Button type="submit" disabled={submitting}>
						{needsSetup ? t.auth.createAdmin : t.auth.signIn}
					</Button>
				</form>
			</Card.Content>
		</Card.Root>
	{:else}
		<section class="flex flex-col gap-4">
			<h2 class="text-base font-medium">{t.home.recentEpisodes}</h2>

			{#if episodes.length === 0}
				<p class="text-sm text-muted-foreground">{t.home.noEpisodes}</p>
			{:else}
				<div class="flex flex-col gap-2">
					{#each episodes as episode (episode.id)}
						<Card.Root class="py-3">
							<Card.Content class="flex items-center justify-between gap-4 px-4">
								<div class="flex min-w-0 items-center gap-3">
									<span
										class="size-2 shrink-0 rounded-full {player.current?.id === episode.id
											? 'bg-primary'
											: 'bg-transparent'}"
										aria-hidden="true"
									></span>
									<div class="flex min-w-0 flex-col">
										<span class="truncate text-sm font-medium">{episode.title}</span>
										{#if episode.duration_seconds}
											<span class="font-mono text-xs text-muted-foreground tabular-nums">
												{formatDuration(episode.duration_seconds)}
											</span>
										{/if}
									</div>
								</div>
								<div class="flex shrink-0 items-center gap-1">
									<Button size="sm" variant="secondary" onclick={() => playEpisode(episode)}>
										<PlayIcon data-icon="inline-start" />
										{t.common.play}
									</Button>
									<Button
										size="icon-sm"
										variant="ghost"
										onclick={() => void enqueue(episode.id, 'play_next')}
										aria-label={t.home.playNext}
									>
										<ListPlusIcon />
									</Button>
								</div>
							</Card.Content>
						</Card.Root>
					{/each}
				</div>
			{/if}
		</section>
	{/if}
</div>
