<script lang="ts">
	import '@fontsource-variable/inter';
	import '@fontsource-variable/jetbrains-mono';
	import '../app.css';
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { Button } from '$lib/components/ui/button';
	import * as Dialog from '$lib/components/ui/dialog';
	import * as Sheet from '$lib/components/ui/sheet';
	import { Toaster } from '$lib/components/ui/sonner';
	import type { Component } from 'svelte';
	import ShortcutsDialog from '$lib/components/ShortcutsDialog.svelte';
	import PlaybackErrorDialog from '$lib/components/PlaybackErrorDialog.svelte';
	import AppSidebar from '$lib/components/layout/AppSidebar.svelte';
	import AppHeader from '$lib/components/layout/AppHeader.svelte';
	import MobileBottomNav from '$lib/components/layout/MobileBottomNav.svelte';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { recordDiagnosticError } from '$lib/diagnostics.svelte';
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
	import LogOutIcon from '@lucide/svelte/icons/log-out';
	import { withBase } from '$lib/api/base';
	import { isVideoMediaType } from '$lib/media';
	import { buildNavItems, isNavActive } from '$lib/navigation';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import type { InstallPromptEvent } from '$lib/pwa';
	import { startRealtime } from '$lib/realtime.svelte';
	import { requestQuickBookmark } from '$lib/stores/bookmarkQuickAdd.svelte';
	import { cn } from '$lib/utils';

	let { children } = $props();
	let mediaEl = $state<HTMLVideoElement>();
	let mobileNavOpen = $state(false);
	let signOutOpen = $state(false);
	let shortcutsOpen = $state(false);
	let sidebarCollapsed = $state(false);
	let compactHeader = $state(false);
	let PlayerBarComponent = $state<Component | null>(null);

	$effect(() => {
		if (typeof document === 'undefined') return;
		document.documentElement.style.setProperty(
			'--mion-sidebar-width',
			sidebarCollapsed ? '3.5rem' : '14rem'
		);
	});

	let installPrompt = $state<InstallPromptEvent | null>(null);

	async function installApp() {
		const prompt = installPrompt;
		if (!prompt) return;
		await prompt.prompt();
		try {
			await prompt.userChoice;
		} finally {
			installPrompt = null;
		}
	}

	const isVideoEpisode = $derived(player.current ? isVideoMediaType(player.current.media_type) : false);
	const t = $derived(messages());
	const navItems = $derived(buildNavItems(t));

	function toggleSidebar() {
		sidebarCollapsed = !sidebarCollapsed;
		try {
			localStorage.setItem('mion-sidebar-collapsed', sidebarCollapsed ? '1' : '0');
		} catch {
			// ignore storage errors
		}
	}

	function isTypingTarget(target: EventTarget | null): boolean {
		if (!(target instanceof HTMLElement)) return false;
		const tag = target.tagName;
		return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
	}

	function handleGlobalKeydown(event: KeyboardEvent) {
		if (isTypingTarget(event.target)) return;
		if (event.metaKey || event.ctrlKey || event.altKey) return;
		if (event.key === '?') {
			event.preventDefault();
			shortcutsOpen = true;
			return;
		}
		if (event.key === '/') {
			event.preventDefault();
			void goto(withBase('/discover'));
			return;
		}
		if (event.key === 'h' || event.key === 'H') {
			event.preventDefault();
			void goto(withBase('/hosts'));
			return;
		}
		if (!player.current) return;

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
			case 'b':
			case 'B':
				event.preventDefault();
				requestQuickBookmark();
				break;
		}
	}


	function handleScroll(): void {
		compactHeader = window.scrollY > 24;
	}

	function handleOnline(): void {
		if (authStore.token) {
			void syncOfflineProgress();
		}
	}

	function handlePageHide(): void {
		void flushProgress(false);
	}

	function handleWindowError(event: Event): void {
		const errorEvent = event instanceof ErrorEvent ? event : null;
		recordDiagnosticError({
			source: 'window',
			message:
				errorEvent?.message ||
				(errorEvent?.error instanceof Error ? errorEvent.error.message : 'Unknown error')
		});
	}

	function handleUnhandledRejection(event: PromiseRejectionEvent): void {
		const reason = event.reason;
		recordDiagnosticError({
			source: 'promise',
			message: reason instanceof Error ? reason.message : String(reason)
		});
	}

	function toggleTheme() {
		const currentlyDark =
			themeState.mode === 'dark' ||
			(themeState.mode === 'system' &&
				typeof window !== 'undefined' &&
				document.documentElement.classList.contains('dark'));
		applyTheme(currentlyDark ? 'light' : 'dark');
	}

	async function signOut() {
		signOutOpen = false;
		await apiRequest('/api/v1/auth/logout', { method: 'POST' }).catch(() => {});
		setAuthToken(null, null);
		await goto(withBase('/'));
	}

	let stopRealtime: (() => void) | null = null;

	$effect(() => {
		if (authStore.token) {
			stopRealtime ??= startRealtime();
		} else if (stopRealtime) {
			stopRealtime();
			stopRealtime = null;
		}
	});

	onMount(() => {
		document.documentElement.lang = i18n.locale;
		void import('$lib/components/PlayerBar.svelte').then((module) => {
			PlayerBarComponent = module.default;
		});
		if (mediaEl) attachAudio(mediaEl);
		try {
			sidebarCollapsed = localStorage.getItem('mion-sidebar-collapsed') === '1';
		} catch {
			sidebarCollapsed = false;
		}
		compactHeader = window.scrollY > 24;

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

		const onBeforeInstall = (event: Event) => {
			event.preventDefault();
			installPrompt = event as InstallPromptEvent;
		};
		const onInstalled = () => {
			installPrompt = null;
		};
		window.addEventListener('beforeinstallprompt', onBeforeInstall);
		window.addEventListener('appinstalled', onInstalled);
		return () => {
			window.removeEventListener('beforeinstallprompt', onBeforeInstall);
			window.removeEventListener('appinstalled', onInstalled);
		};
	});
</script>

<svelte:window
	onkeydown={handleGlobalKeydown}
	onscroll={handleScroll}
	ononline={handleOnline}
	onpagehide={handlePageHide}
	onerror={handleWindowError}
	onunhandledrejection={handleUnhandledRejection}
/>

<div
	class={isVideoEpisode
		? 'fixed end-4 bottom-24 z-20 w-56 overflow-hidden rounded-lg border border-border bg-black shadow-lg sm:w-72'
		: 'hidden'}
>
	<video
		bind:this={mediaEl}
		preload="metadata"
		playsinline
		poster={player.current?.image_url ?? undefined}
		onplay={() => (player.playing = true)}
		onpause={() => (player.playing = false)}
		ontimeupdate={handleTimeUpdate}
		onended={() => void handleEnded()}
	></video>
</div>

{#if authStore.token}
	<AppSidebar collapsed={sidebarCollapsed} {compactHeader} onToggle={toggleSidebar} />
{/if}

<div
	class={cn(
		'flex min-h-screen flex-col transition-[padding] duration-200',
		authStore.token && (sidebarCollapsed ? 'lg:ps-14' : 'lg:ps-56')
	)}
>
	<AppHeader
		{compactHeader}
		{installPrompt}
		onInstall={() => void installApp()}
		onShortcuts={() => (shortcutsOpen = true)}
		onMobileMenu={() => (mobileNavOpen = true)}
		onSignOut={() => (signOutOpen = true)}
		onToggleTheme={toggleTheme}
	/>

	<main class="mx-auto w-full max-w-6xl flex-1 px-4 pt-6 pb-40 sm:px-6 sm:pb-28">
		{@render children()}
	</main>

	{#if PlayerBarComponent}
		<PlayerBarComponent />
	{/if}
	{#if authStore.token}
		<MobileBottomNav />
	{/if}
</div>

<Sheet.Root bind:open={mobileNavOpen}>
	<Sheet.Content side={i18n.locale === 'ar' ? 'right' : 'left'} class="w-64">
		<Sheet.Header>
			<Sheet.Title class="flex items-center gap-2 font-semibold tracking-tight">
				<img class="brand-logo size-6" src={withBase('/mion.svg')} alt="" width="24" height="24" />
				<span>Mion</span>
			</Sheet.Title>
			<Sheet.Description class="sr-only">{t.nav.menu}</Sheet.Description>
		</Sheet.Header>
		<nav class="flex flex-col gap-1 px-3 pb-4">
			{#each navItems as item (item.href)}
				<a
					class={cn(
						'rounded-md px-3 py-2 text-sm transition-colors',
						isNavActive(page.url.pathname, withBase(item.href))
							? 'bg-secondary font-medium text-foreground'
							: 'text-muted-foreground hover:bg-secondary/60 hover:text-foreground'
					)}
					href={withBase(item.href)}
					onclick={() => (mobileNavOpen = false)}
				>
					{item.label}
				</a>
			{/each}
			<div class="mt-2 border-t border-border pt-2">
				<a
					class={cn(
						'flex items-center gap-2.5 rounded-md px-3 py-2 text-sm transition-colors',
						isNavActive(page.url.pathname, withBase('/settings'))
							? 'bg-secondary font-medium text-foreground'
							: 'text-muted-foreground hover:bg-secondary/60 hover:text-foreground'
					)}
					href={withBase('/settings')}
					aria-current={isNavActive(page.url.pathname, withBase('/settings')) ? 'page' : undefined}
					onclick={() => (mobileNavOpen = false)}
				>
					<SettingsIcon class="size-4 shrink-0" />
					<span>{t.nav.settings}</span>
				</a>
			</div>
		</nav>
	</Sheet.Content>
</Sheet.Root>

<Dialog.Root bind:open={signOutOpen}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>{t.auth.signOut}</Dialog.Title>
			<Dialog.Description>{authStore.user?.email ?? t.auth.signedInAs}</Dialog.Description>
		</Dialog.Header>
		<Dialog.Footer>
			<Button variant="outline" onclick={() => (signOutOpen = false)}>
				{t.common.cancel}
			</Button>
			<Button variant="destructive" onclick={() => void signOut()}>
				<LogOutIcon data-icon="inline-start" />
				{t.auth.signOut}
			</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>

<ShortcutsDialog bind:open={shortcutsOpen} />
<PlaybackErrorDialog />

<Toaster />

<style>
	:global(.dark) .brand-logo {
		filter: invert(1);
	}
</style>
