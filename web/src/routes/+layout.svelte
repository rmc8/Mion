<script lang="ts">
	import '../app.css';
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Separator } from '$lib/components/ui/separator';
	import { Button } from '$lib/components/ui/button';
	import { Slider } from '$lib/components/ui/slider';
	import { Toaster } from '$lib/components/ui/sonner';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { applyTheme, themeState } from '$lib/theme.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		setAuthToken,
		type User
	} from '$lib/api/client.svelte';
	import {
		attachAudio,
		flushProgress,
		handleEnded,
		handleTimeUpdate,
		player,
		seekTo,
		setSpeed,
		skipBy,
		syncOfflineProgress,
		togglePlay
	} from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import SunIcon from '@lucide/svelte/icons/sun';
	import MoonIcon from '@lucide/svelte/icons/moon';

	let { children } = $props();
	let audioEl = $state<HTMLAudioElement>();
	const t = $derived(messages());

	const navItems = $derived([
		{ href: '/', label: t.nav.home },
		{ href: '/podcasts', label: t.nav.podcasts },
		{ href: '/discover', label: t.nav.discover },
		{ href: '/queue', label: t.nav.queue },
		{ href: '/playlists', label: t.nav.playlists },
		{ href: '/stats', label: t.nav.stats },
		{ href: '/settings', label: t.nav.settings }
	]);

	function isActive(href: string): boolean {
		const path = page.url.pathname;
		return href === '/' ? path === '/' : path.startsWith(href);
	}

	function cycleSpeed() {
		const rates = [1, 1.25, 1.5, 2];
		const idx = rates.indexOf(player.speed);
		setSpeed(rates[(idx + 1) % rates.length]);
	}

	function toggleTheme() {
		const currentlyDark =
			themeState.mode === 'dark' ||
			(themeState.mode === 'system' &&
				typeof window !== 'undefined' &&
				document.documentElement.classList.contains('dark'));
		applyTheme(currentlyDark ? 'light' : 'dark');
	}

	onMount(() => {
		document.documentElement.lang = i18n.locale;
		if (audioEl) attachAudio(audioEl);

		if ('serviceWorker' in navigator && window.isSecureContext) {
			void navigator.serviceWorker.register('/service-worker.js').catch(() => {
				// ignore registration failure on unsupported/dev origins
			});
		}

		if (authStore.token) {
			void syncOfflineProgress();
			apiRequest<User>('/api/v1/auth/me')
				.then((user) => {
					authStore.user = user;
				})
				.catch((err) => {
					// Only clear token on explicit 401; preserve session when offline.
					if (err instanceof ApiClientError && err.status === 401) {
						setAuthToken(null, null);
					}
				});
		}

		const onOnline = () => {
			if (authStore.token) {
				void syncOfflineProgress();
			}
		};
		const onPageHide = () => {
			void flushProgress(false);
		};
		window.addEventListener('online', onOnline);
		window.addEventListener('pagehide', onPageHide);
		return () => {
			window.removeEventListener('online', onOnline);
			window.removeEventListener('pagehide', onPageHide);
		};
	});
</script>

<audio
	bind:this={audioEl}
	preload="metadata"
	onplay={() => (player.playing = true)}
	onpause={() => (player.playing = false)}
	ontimeupdate={handleTimeUpdate}
	onended={() => void handleEnded()}
></audio>

<div class="flex min-h-screen flex-col">
	<header class="sticky top-0 z-10 bg-background/95 backdrop-blur">
		<div class="mx-auto flex h-14 max-w-6xl items-center justify-between gap-4 px-4 sm:px-6">
			<a class="inline-flex shrink-0 items-center gap-2 font-semibold tracking-tight" href="/">
				<img class="brand-logo size-6" src="/mion.svg" alt="" width="24" height="24" />
				<span>Mion</span>
			</a>

			<div class="flex min-w-0 items-center gap-3 sm:gap-5">
				<nav class="flex items-center gap-3 overflow-x-auto text-sm sm:gap-5">
					{#each navItems as item (item.href)}
						<a
							class="whitespace-nowrap transition-colors {isActive(item.href)
								? 'font-medium text-foreground'
								: 'text-muted-foreground hover:text-foreground'}"
							href={item.href}
						>
							{item.label}
						</a>
					{/each}
				</nav>

				<Button
					variant="ghost"
					size="icon-sm"
					onclick={toggleTheme}
					aria-label={t.settings.toggleTheme}
				>
					<SunIcon class="hidden dark:block" />
					<MoonIcon class="block dark:hidden" />
				</Button>
			</div>
		</div>
		<Separator />
	</header>

	<main class="mx-auto w-full max-w-6xl flex-1 px-4 pt-6 pb-24 sm:px-6">
		{@render children()}
	</main>

	<footer class="fixed inset-x-0 bottom-0 bg-background/95 backdrop-blur">
		<Separator />
		<div class="mx-auto flex h-16 max-w-6xl items-center justify-between gap-4 px-4 sm:px-6">
			<div class="flex min-w-0 flex-1 items-center gap-3">
				{#if player.current}
					<span
						class="size-2 shrink-0 rounded-full {player.playing ? 'bg-primary' : 'bg-muted-foreground/40'}"
						aria-hidden="true"
					></span>
					{#if player.current.image_url}
						<img src={player.current.image_url} alt="" class="size-9 shrink-0 rounded object-cover" />
					{/if}
					<div class="flex min-w-0 flex-col">
						<span class="truncate text-sm font-medium">{player.current.title}</span>
						<span class="font-mono text-xs text-muted-foreground tabular-nums">
							{formatDuration(player.position)} / {formatDuration(player.duration)}
						</span>
					</div>
				{:else}
					<span class="text-sm text-muted-foreground">{t.player.ready}</span>
				{/if}
			</div>

			{#if player.current}
				<div class="hidden w-48 items-center md:flex">
					<Slider
						type="single"
						value={player.position}
						min={0}
						max={Math.max(player.duration, 1)}
						step={1}
						onValueChange={(value) => seekTo(value)}
						aria-label="Seek"
					/>
				</div>

				<div class="flex shrink-0 items-center gap-1">
					<Button variant="ghost" size="icon-sm" onclick={() => skipBy(-15)} aria-label="-15s">
						<RotateCcwIcon />
					</Button>
					<Button
						variant="default"
						size="icon-sm"
						onclick={togglePlay}
						aria-label={player.playing ? t.common.pause : t.common.play}
					>
						{#if player.playing}
							<PauseIcon />
						{:else}
							<PlayIcon />
						{/if}
					</Button>
					<Button variant="ghost" size="icon-sm" onclick={() => skipBy(30)} aria-label="+30s">
						<RotateCwIcon />
					</Button>
					<Button variant="outline" size="sm" onclick={cycleSpeed} class="font-mono tabular-nums">
						{player.speed}x
					</Button>
				</div>
			{/if}
		</div>
	</footer>
</div>

<Toaster />

<style>
	:global(.dark) .brand-logo {
		filter: invert(1);
	}
</style>
