<script lang="ts">
	import '@fontsource-variable/inter';
	import '@fontsource-variable/noto-sans-jp';
	import '@fontsource-variable/noto-sans-sc';
	import '@fontsource-variable/noto-sans-tc';
	import '@fontsource-variable/noto-sans-kr';
	import '@fontsource-variable/jetbrains-mono';
	import '../app.css';
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Separator } from '$lib/components/ui/separator';
	import { Button } from '$lib/components/ui/button';
	import { Toaster } from '$lib/components/ui/sonner';
	import PlayerBar from '$lib/components/PlayerBar.svelte';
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
		skipBy,
		stepSpeed,
		syncOfflineProgress,
		toggleMute,
		togglePlay
	} from '$lib/stores/player.svelte';
	import SunIcon from '@lucide/svelte/icons/sun';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import { withBase } from '$lib/api/base';

	let { children } = $props();
	let audioEl = $state<HTMLAudioElement>();
	const t = $derived(messages());

	const navItems = $derived([
		{ href: '/', label: t.nav.home },
		{ href: '/podcasts', label: t.nav.podcasts },
		{ href: '/discover', label: t.nav.discover },
		{ href: '/search', label: t.nav.search },
		{ href: '/queue', label: t.nav.queue },
		{ href: '/playlists', label: t.nav.playlists },
		{ href: '/stats', label: t.nav.stats },
		{ href: '/settings', label: t.nav.settings }
	]);

	function isActive(href: string): boolean {
		const path = page.url.pathname;
		const target = withBase(href);
		return href === '/' ? path === target || path === `${target}/` : path.startsWith(target);
	}

	function isTypingTarget(target: EventTarget | null): boolean {
		if (!(target instanceof HTMLElement)) return false;
		const tag = target.tagName;
		return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
	}

	function handleGlobalKeydown(event: KeyboardEvent) {
		if (!player.current || isTypingTarget(event.target)) return;
		if (event.metaKey || event.ctrlKey || event.altKey) return;

		switch (event.key) {
			case ' ':
			case 'k':
			case 'K':
				event.preventDefault();
				togglePlay();
				break;
			case 'ArrowLeft':
			case 'j':
			case 'J':
				event.preventDefault();
				skipBy(-player.skipBackSeconds);
				break;
			case 'ArrowRight':
			case 'l':
			case 'L':
				event.preventDefault();
				skipBy(player.skipForwardSeconds);
				break;
			case 'm':
			case 'M':
				event.preventDefault();
				toggleMute();
				break;
			case '[':
				event.preventDefault();
				stepSpeed(-1);
				break;
			case ']':
				event.preventDefault();
				stepSpeed(1);
				break;
		}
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
		if (window.location.hash.startsWith('#oidc_token=')) {
			const token = decodeURIComponent(window.location.hash.slice('#oidc_token='.length));
			if (token) {
				setAuthToken(token);
			}
			history.replaceState(null, '', window.location.pathname + window.location.search);
		} else if (window.location.hash.startsWith('#oidc_error=')) {
			history.replaceState(null, '', window.location.pathname + window.location.search);
		}
		if (audioEl) attachAudio(audioEl);

		if ('serviceWorker' in navigator && window.isSecureContext) {
			void navigator.serviceWorker.register(withBase('/service-worker.js')).catch(() => {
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

<svelte:window onkeydown={handleGlobalKeydown} />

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
			<a class="inline-flex shrink-0 items-center gap-2 font-semibold tracking-tight" href={withBase('/')}>
				<img class="brand-logo size-6" src={withBase('/mion.svg')} alt="" width="24" height="24" />
				<span>Mion</span>
			</a>

			<div class="flex min-w-0 items-center gap-3 sm:gap-5">
				<nav class="flex items-center gap-3 overflow-x-auto text-sm sm:gap-5">
					{#each navItems as item (item.href)}
						<a
							class="whitespace-nowrap transition-colors {isActive(item.href)
								? 'font-medium text-foreground'
								: 'text-muted-foreground hover:text-foreground'}"
							href={withBase(item.href)}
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

	<main class="mx-auto w-full max-w-6xl flex-1 px-4 pt-6 pb-28 sm:px-6">
		{@render children()}
	</main>

	<PlayerBar />
</div>

<Toaster />

<style>
	:global(.dark) .brand-logo {
		filter: invert(1);
	}
</style>
