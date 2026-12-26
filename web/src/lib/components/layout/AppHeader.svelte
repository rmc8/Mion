<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { Button } from '$lib/components/ui/button';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import type { InstallPromptEvent } from '$lib/pwa';
	import { buildNavItems, isNavActive } from '$lib/navigation';
	import { authStore } from '$lib/api/client.svelte';
	import SunIcon from '@lucide/svelte/icons/sun';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import UserIcon from '@lucide/svelte/icons/circle-user';
	import LogOutIcon from '@lucide/svelte/icons/log-out';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import MenuIcon from '@lucide/svelte/icons/menu';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import KeyboardIcon from '@lucide/svelte/icons/keyboard';

	let {
		compactHeader,
		installPrompt,
		onInstall,
		onShortcuts,
		onMobileMenu,
		onSignOut,
		onToggleTheme
	}: {
		compactHeader: boolean;
		installPrompt: InstallPromptEvent | null;
		onInstall: () => void;
		onShortcuts: () => void;
		onMobileMenu: () => void;
		onSignOut: () => void;
		onToggleTheme: () => void;
	} = $props();

	const t = $derived(messages());
	const navItems = $derived(buildNavItems(t));

	function avatarSrc(value?: string | null): string | null {
		return value ? (value.startsWith('/') ? withBase(value) : value) : null;
	}

	function active(href: string): boolean {
		return isNavActive(page.url.pathname, withBase(href));
	}
</script>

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
						class="whitespace-nowrap transition-colors {active(item.href)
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
				onclick={onShortcuts}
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
					onclick={onInstall}
					aria-label={t.nav.installApp}
					title={t.nav.installApp}
				>
					<DownloadIcon />
				</Button>
			{/if}

			<Button variant="ghost" size="icon-sm" onclick={onToggleTheme} aria-label={t.settings.toggleTheme}>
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
						<DropdownMenu.Item
							class="min-h-10 gap-2.5 px-3 py-2.5"
							onSelect={() => goto(withBase('/settings'))}
						>
							<SettingsIcon />
							{t.nav.settings}
						</DropdownMenu.Item>
						<DropdownMenu.Separator class="my-1" />
						<DropdownMenu.Item
							variant="destructive"
							class="min-h-10 gap-2.5 px-3 py-2.5"
							onSelect={onSignOut}
						>
							<LogOutIcon />
							{t.auth.signOut}
						</DropdownMenu.Item>
					</DropdownMenu.Content>
				</DropdownMenu.Root>
			{/if}

			<Button variant="ghost" size="icon-sm" class="sm:hidden" aria-label={t.nav.menu} onclick={onMobileMenu}>
				<MenuIcon />
			</Button>
		</div>
	</div>
</header>
