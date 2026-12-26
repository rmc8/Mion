<script lang="ts">
	import '@fontsource-variable/inter';
	import '@fontsource-variable/jetbrains-mono';
	import '../app.css';
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { Button } from '$lib/components/ui/button';
	import * as Dialog from '$lib/components/ui/dialog';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import * as Sheet from '$lib/components/ui/sheet';
	import { Toaster } from '$lib/components/ui/sonner';
	import type { Component } from 'svelte';
	import ShortcutsDialog from '$lib/components/ShortcutsDialog.svelte';
	import PlaybackErrorDialog from '$lib/components/PlaybackErrorDialog.svelte';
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
	import SunIcon from '@lucide/svelte/icons/sun';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import UserIcon from '@lucide/svelte/icons/circle-user';
	import LogOutIcon from '@lucide/svelte/icons/log-out';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import MenuIcon from '@lucide/svelte/icons/menu';
	import HouseIcon from '@lucide/svelte/icons/house';
	import HeadphonesIcon from '@lucide/svelte/icons/headphones';
	import CompassIcon from '@lucide/svelte/icons/compass';
	import ListMusicIcon from '@lucide/svelte/icons/list-music';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import KeyboardIcon from '@lucide/svelte/icons/keyboard';
	import ClockIcon from '@lucide/svelte/icons/clock';
	import BookOpenIcon from '@lucide/svelte/icons/book-open';
	import BookmarkIcon from '@lucide/svelte/icons/bookmark';
	import ListVideoIcon from '@lucide/svelte/icons/list-video';
	import ChartColumnIcon from '@lucide/svelte/icons/chart-column';
	import PanelLeftCloseIcon from '@lucide/svelte/icons/panel-left-close';
	import PanelLeftOpenIcon from '@lucide/svelte/icons/panel-left-open';
	import { withBase } from '$lib/api/base';
	import { isVideoMediaType } from '$lib/media';
	import { startRealtime } from '$lib/realtime.svelte';
	import { requestQuickBookmark } from '$lib/stores/bookmarkQuickAdd.svelte';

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

	interface InstallPromptEvent extends Event {
		prompt: () => Promise<void>;
		userChoice: Promise<{ outcome: string }>;
	}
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
	const mobileTabs = $derived([
		{ href: '/', label: t.nav.home, icon: HouseIcon },
		{ href: '/podcasts', label: t.nav.podcasts, icon: HeadphonesIcon },
		{ href: '/discover', label: t.nav.discover, icon: CompassIcon },
		{ href: '/queue', label: t.nav.queue, icon: ListMusicIcon },
		{ href: '/settings', label: t.nav.settings, icon: SettingsIcon }
	]);

	const navItems = $derived([
		{ href: '/podcasts', label: t.nav.podcasts, icon: HeadphonesIcon },
		{ href: '/discover', label: t.nav.discover, icon: CompassIcon },
		{ href: '/history', label: t.nav.history, icon: ClockIcon },
		{ href: '/stash', label: i18n.locale === 'ja' ? 'あとで聴く' : 'Stash', icon: BookOpenIcon },
		{ href: '/hosts', label: t.nav.hosts, icon: UserIcon },
		{ href: '/bookmarks', label: t.nav.bookmarks, icon: BookmarkIcon },
		{ href: '/queue', label: t.nav.queue, icon: ListMusicIcon },
		{ href: '/playlists', label: t.nav.playlists, icon: ListVideoIcon },
		{ href: '/stats', label: t.nav.stats, icon: ChartColumnIcon }
	]);

	function toggleSidebar() {
		sidebarCollapsed = !sidebarCollapsed;
		try {
			localStorage.setItem('mion-sidebar-collapsed', sidebarCollapsed ? '1' : '0');
		} catch {
			// ignore storage errors
		}
	}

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

	function avatarSrc(value?: string | null): string | null {
		return value ? (value.startsWith('/') ? withBase(value) : value) : null;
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
		const onScroll = () => {
			compactHeader = window.scrollY > 24;
		};
		window.addEventListener('scroll', onScroll, { passive: true });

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
		const onWindowError = (event: ErrorEvent) => {
			recordDiagnosticError({
				source: 'window',
				message: event.message || (event.error instanceof Error ? event.error.message : 'Unknown error')
			});
		};
		const onUnhandledRejection = (event: PromiseRejectionEvent) => {
			const reason = event.reason;
			recordDiagnosticError({
				source: 'promise',
				message: reason instanceof Error ? reason.message : String(reason)
			});
		};
		const onBeforeInstall = (event: Event) => {
			event.preventDefault();
			installPrompt = event as InstallPromptEvent;
		};
		const onInstalled = () => {
			installPrompt = null;
		};
		window.addEventListener('beforeinstallprompt', onBeforeInstall);
		window.addEventListener('appinstalled', onInstalled);
		window.addEventListener('online', onOnline);
		window.addEventListener('pagehide', onPageHide);
		window.addEventListener('error', onWindowError);
		window.addEventListener('unhandledrejection', onUnhandledRejection);
		return () => {
			window.removeEventListener('scroll', onScroll);
			window.removeEventListener('beforeinstallprompt', onBeforeInstall);
			window.removeEventListener('appinstalled', onInstalled);
			window.removeEventListener('online', onOnline);
			window.removeEventListener('pagehide', onPageHide);
			window.removeEventListener('error', onWindowError);
			window.removeEventListener('unhandledrejection', onUnhandledRejection);
		};
	});
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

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
	<aside
		class="fixed inset-y-0 start-0 z-30 hidden flex-col border-e border-border bg-background transition-[width] duration-200 lg:flex {sidebarCollapsed
			? 'w-14'
			: 'w-56'}"
		aria-label={t.nav.menu}
	>
		<div
			class="flex shrink-0 items-center justify-end border-b border-border px-2 transition-[height] duration-200 {compactHeader
				? 'h-11'
				: 'h-14'}"
		>
			<Button
				variant="ghost"
				size="icon-sm"
				onclick={toggleSidebar}
				aria-label={i18n.locale === 'ja'
					? sidebarCollapsed
						? 'サイドバーを展開'
						: 'サイドバーを折りたたむ'
					: sidebarCollapsed
						? 'Expand sidebar'
						: 'Collapse sidebar'}
				title={i18n.locale === 'ja'
					? sidebarCollapsed
						? 'サイドバーを展開'
						: 'サイドバーを折りたたむ'
					: sidebarCollapsed
						? 'Expand sidebar'
						: 'Collapse sidebar'}
				aria-expanded={!sidebarCollapsed}
			>
				{#if sidebarCollapsed}
					<PanelLeftOpenIcon />
				{:else}
					<PanelLeftCloseIcon />
				{/if}
			</Button>
		</div>
		<nav class="flex flex-1 flex-col gap-1 overflow-y-auto px-2 py-3">
			{#each navItems as item (item.href)}
				<a
					href={withBase(item.href)}
					title={sidebarCollapsed ? item.label : undefined}
					aria-current={isActive(item.href) ? 'page' : undefined}
					class="flex min-h-10 items-center gap-3 rounded-md px-3 text-sm transition-colors {isActive(item.href)
						? 'bg-secondary font-medium text-foreground'
						: 'text-muted-foreground hover:bg-secondary/60 hover:text-foreground'}"
				>
					<item.icon class="size-4 shrink-0" />
					{#if !sidebarCollapsed}
						<span class="truncate">{item.label}</span>
					{/if}
				</a>
			{/each}
		</nav>
	</aside>
{/if}

<div
	class="flex min-h-screen flex-col transition-[padding] duration-200 {authStore.token
		? sidebarCollapsed
			? 'lg:ps-14'
			: 'lg:ps-56'
		: ''}"
>
	<header class="sticky top-0 z-10 border-b border-border bg-background/95 backdrop-blur">
		<div
			class="mx-auto flex max-w-6xl items-center justify-between gap-4 px-4 transition-[height] duration-200 sm:px-6 {compactHeader
				? 'h-11'
				: 'h-14'}"
		>
			<a class="inline-flex shrink-0 items-center gap-2 font-semibold tracking-tight" href={withBase('/')}>
				<img
					class="brand-logo transition-[width,height] duration-200 {compactHeader ? 'size-5' : 'size-6'}"
					src={withBase('/mion.svg')}
					alt=""
					width="24"
					height="24"
				/>
				<span>Mion</span>
			</a>

			<div class="flex min-w-0 items-center gap-3 sm:gap-5">
				<nav class="hidden items-center gap-5 text-sm sm:flex lg:hidden">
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
					class="hidden sm:inline-flex"
					onclick={() => (shortcutsOpen = true)}
					aria-label={t.shortcuts.title}
					title={t.shortcuts.title}
				>
					<KeyboardIcon />
				</Button>

				{#if installPrompt}
					<Button
						variant="ghost"
						size="icon-sm"
						class="hidden sm:inline-flex"
						onclick={() => void installApp()}
						aria-label={i18n.locale === 'ja' ? 'アプリをインストール' : 'Install app'}
						title={i18n.locale === 'ja' ? 'アプリをインストール' : 'Install app'}
					>
						<DownloadIcon />
					</Button>
				{/if}

				<Button
					variant="ghost"
					size="icon-sm"
					onclick={toggleTheme}
					aria-label={t.settings.toggleTheme}
				>
					<SunIcon class="hidden dark:block" />
					<MoonIcon class="block dark:hidden" />
				</Button>

				{#if authStore.token}
					<DropdownMenu.Root>
						<DropdownMenu.Trigger>
							<Button
								variant="ghost"
								size="icon-sm"
								aria-label={authStore.user?.name ?? t.settings.sectionAccount}
								class="overflow-hidden rounded-full"
							>
								{#if authStore.user?.avatar}
									<img
										src={avatarSrc(authStore.user.avatar)}
										alt=""
										class="size-full rounded-full object-cover"
									/>
								{:else}
									<UserIcon />
								{/if}
							</Button>
						</DropdownMenu.Trigger>
						<DropdownMenu.Content align="end" class="w-56">
							{#if authStore.user}
								<DropdownMenu.Label>
									<div class="flex items-center gap-2 py-1">
										<span
											class="flex size-8 shrink-0 items-center justify-center overflow-hidden rounded-full bg-secondary text-xs font-medium text-secondary-foreground"
										>
											{#if authStore.user.avatar}
												<img
													src={avatarSrc(authStore.user.avatar)}
													alt=""
													class="size-full object-cover"
												/>
											{:else}
												{(authStore.user.name || authStore.user.email || '?')
													.slice(0, 1)
													.toUpperCase()}
											{/if}
										</span>
										<span class="min-w-0">
											<span class="block truncate text-sm font-medium text-foreground">
												{authStore.user.name}
											</span>
											<span class="block truncate">{authStore.user.email}</span>
										</span>
									</div>
								</DropdownMenu.Label>
								<DropdownMenu.Separator />
							{/if}
							<DropdownMenu.Item class="min-h-10 gap-2.5 px-3 py-2.5" onSelect={() => goto(withBase('/settings'))}>
								<SettingsIcon />
								{t.nav.settings}
							</DropdownMenu.Item>
							<DropdownMenu.Separator class="my-1" />
							<DropdownMenu.Item variant="destructive" class="min-h-10 gap-2.5 px-3 py-2.5" onSelect={() => (signOutOpen = true)}>
								<LogOutIcon />
								{t.auth.signOut}
							</DropdownMenu.Item>
						</DropdownMenu.Content>
					</DropdownMenu.Root>
				{/if}

				<Button
					variant="ghost"
					size="icon-sm"
					class="sm:hidden"
					aria-label={t.nav.menu}
					onclick={() => (mobileNavOpen = true)}
				>
					<MenuIcon />
				</Button>
			</div>
		</div>
	</header>

	<main class="mx-auto w-full max-w-6xl flex-1 px-4 pt-6 pb-40 sm:px-6 sm:pb-28">
		{@render children()}
	</main>

	{#if PlayerBarComponent}
		<PlayerBarComponent />
	{/if}
	{#if authStore.token}
		<nav
			class="mobile-bottom-nav fixed inset-x-0 bottom-0 z-30 grid h-14 grid-cols-5 border-t border-border bg-background/95 backdrop-blur sm:hidden"
			aria-label={t.nav.menu}
		>
			{#each mobileTabs as tab (tab.href)}
				<a
					href={withBase(tab.href)}
					class="flex min-h-11 flex-col items-center justify-center gap-0.5 text-[11px] transition-colors {isActive(
						tab.href
					)
						? 'font-medium text-foreground'
						: 'text-muted-foreground'}"
					aria-current={isActive(tab.href) ? 'page' : undefined}
				>
					<tab.icon class="size-5" />
					<span>{tab.label}</span>
				</a>
			{/each}
		</nav>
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
					class="rounded-md px-3 py-2 text-sm transition-colors {isActive(item.href)
						? 'bg-secondary font-medium text-foreground'
						: 'text-muted-foreground hover:bg-secondary/60 hover:text-foreground'}"
					href={withBase(item.href)}
					onclick={() => (mobileNavOpen = false)}
				>
					{item.label}
				</a>
			{/each}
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
