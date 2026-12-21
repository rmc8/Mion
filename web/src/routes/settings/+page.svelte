<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import * as ToggleGroup from '$lib/components/ui/toggle-group';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { Switch } from '$lib/components/ui/switch';
	import { i18n, LOCALES, messages, setLocale, translateError, type Locale } from '$lib/i18n/index.svelte';
	import { applyTheme, themeState, type ThemeMode } from '$lib/theme.svelte';
	import {
		player,
		setSpeed,
		toggleAutoPlay,
		toggleShowRemaining,
		toggleVoiceBoost
	} from '$lib/stores/player.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		setAuthToken,
		type ApiKeyInfo,
		type StorageUsage
	} from '$lib/api/client.svelte';
	import { formatBytes } from '$lib/utils/format';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';

	type SettingsSection = 'general' | 'playback' | 'account' | 'data' | 'about';

	const t = $derived(messages());
	const projectLinks = $derived([
		{ label: t.settings.sourceCode, href: 'https://github.com/rmc8/Mion', detail: 'github.com/rmc8/Mion' },
		{ label: t.settings.sponsorGithub, href: 'https://github.com/sponsors/rmc8', detail: 'github.com/sponsors/rmc8' },
		{ label: t.settings.buyMeACoffee, href: 'https://buymeacoffee.com/rmc8', detail: 'buymeacoffee.com/rmc8' },
		{ label: t.settings.ofuse, href: 'https://ofuse.me/rmc8', detail: 'ofuse.me/rmc8' }
	]);
	const themes: { mode: ThemeMode; label: string }[] = $derived([
		{ mode: 'light', label: t.settings.themeLight },
		{ mode: 'dark', label: t.settings.themeDark },
		{ mode: 'system', label: t.settings.themeSystem }
	]);
	const speeds = [0.75, 1, 1.25, 1.5, 1.75, 2];

	const navSections = $derived<{ id: SettingsSection; label: string }[]>(
		[
			{ id: 'general' as const, label: t.settings.sectionGeneral },
			{ id: 'playback' as const, label: t.settings.sectionPlayback },
			...(authStore.token
				? [
						{ id: 'account' as const, label: t.settings.sectionAccount },
						{ id: 'data' as const, label: t.settings.sectionStorage }
					]
				: []),
			{ id: 'about' as const, label: t.settings.sectionAbout }
		]
	);
	const currentLocaleLabel = $derived(
		LOCALES.find((l) => l.code === i18n.locale)?.label ?? i18n.locale
	);

	let activeSection = $state<SettingsSection>('general');
	let apiKeys = $state<ApiKeyInfo[]>([]);
	let storage = $state<StorageUsage | null>(null);
	let keyName = $state('');
	let newPlaintextKey = $state<string | null>(null);
	let keyError = $state<string | null>(null);
	let opmlBusy = $state(false);
	let maintenanceBusy = $state(false);
	let opmlInputEl = $state<HTMLInputElement | null>(null);

	function isCurrentKey(key: ApiKeyInfo): boolean {
		return Boolean(authStore.token && key.key_prefix && authStore.token.startsWith(key.key_prefix));
	}

	async function exportOpml() {
		if (!authStore.token) return;
		opmlBusy = true;
		try {
			const res = await fetch('/api/v1/opml/export', {
				headers: { 'X-API-Key': authStore.token }
			});
			if (!res.ok) throw new Error('export failed');
			const blob = await res.blob();
			const url = URL.createObjectURL(blob);
			const anchor = document.createElement('a');
			anchor.href = url;
			anchor.download = 'mion-subscriptions.opml';
			document.body.appendChild(anchor);
			anchor.click();
			anchor.remove();
			URL.revokeObjectURL(url);
		} catch {
			toast.error(t.settings.opmlFailed);
		} finally {
			opmlBusy = false;
		}
	}

	async function handleOpmlFile(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		opmlBusy = true;
		try {
			const opml = await file.text();
			const res = await apiRequest<{
				total: number;
				imported: number;
				already_subscribed: number;
				failed: { rss_url: string; error: string }[];
			}>('/api/v1/opml/import', {
				method: 'POST',
				body: JSON.stringify({ opml })
			});
			toast(t.settings.opmlImported, {
				description: `+${res.imported} / ${res.total} (skip ${res.already_subscribed}, err ${res.failed.length})`
			});
		} catch {
			toast.error(t.settings.opmlFailed);
		} finally {
			input.value = '';
			opmlBusy = false;
		}
	}

	async function runMaintenance() {
		maintenanceBusy = true;
		try {
			const res = await apiRequest<{
				refreshed: number;
				added_episodes: number;
				downloaded: number;
				cleaned_up: number;
				errors: number;
			}>('/api/v1/maintenance/run', { method: 'POST' });
			toast(t.settings.maintenanceDone, {
				description: `feed ${res.refreshed} (+${res.added_episodes}), DL ${res.downloaded}, clean ${res.cleaned_up}, err ${res.errors}`
			});
			await load();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			maintenanceBusy = false;
		}
	}

	async function load() {
		if (!authStore.token) return;
		apiKeys = await apiRequest<ApiKeyInfo[]>('/api/v1/api-keys');
		storage = await apiRequest<StorageUsage>('/api/v1/storage/usage');
	}

	async function createKey(event: SubmitEvent) {
		event.preventDefault();
		if (!keyName.trim()) return;
		const res = await apiRequest<{ api_key: ApiKeyInfo; plaintext_key: string }>('/api/v1/api-keys', {
			method: 'POST',
			body: JSON.stringify({ name: keyName.trim() })
		});
		newPlaintextKey = res.plaintext_key;
		keyName = '';
		await load();
	}

	async function revokeKey(id: number) {
		keyError = null;
		try {
			await apiRequest(`/api/v1/api-keys/${id}`, { method: 'DELETE' });
			await load();
		} catch (err) {
			keyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	function signOut() {
		setAuthToken(null, null);
		apiKeys = [];
		storage = null;
		activeSection = 'general';
	}

	onMount(load);
</script>

<div class="flex flex-col gap-6">
	<div class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-semibold tracking-tight">{t.settings.title}</h1>
		<p class="text-sm text-muted-foreground">{t.settings.subtitle}</p>
	</div>

	<div class="grid grid-cols-1 gap-8 md:grid-cols-12">
		<!-- Settings navigation menu -->
		<nav class="flex gap-1 overflow-x-auto pb-1 md:col-span-3 md:flex-col md:overflow-visible">
			{#each navSections as item (item.id)}
				<Button
					variant={activeSection === item.id ? 'secondary' : 'ghost'}
					size="sm"
					class="shrink-0 justify-start"
					onclick={() => (activeSection = item.id)}
				>
					{item.label}
				</Button>
			{/each}
		</nav>

		<!-- Active section content -->
		<div class="min-w-0 md:col-span-9">
			{#if activeSection === 'general'}
				<section class="flex flex-col gap-2">
					<h2 class="text-sm font-medium text-muted-foreground">{t.settings.sectionGeneral}</h2>
					<div class="divide-y divide-border border-y border-border">
						<div class="flex flex-col justify-between gap-3 py-4 sm:flex-row sm:items-center">
							<span class="text-sm font-medium">{t.settings.appearance}</span>
							<ToggleGroup.Root
								type="single"
								variant="outline"
								size="sm"
								value={themeState.mode}
								onValueChange={(value) => {
									if (value) applyTheme(value as ThemeMode);
								}}
								aria-label={t.settings.appearance}
							>
								{#each themes as item (item.mode)}
									<ToggleGroup.Item value={item.mode}>{item.label}</ToggleGroup.Item>
								{/each}
							</ToggleGroup.Root>
						</div>

						<div class="flex flex-col justify-between gap-3 py-4 sm:flex-row sm:items-center">
							<span class="text-sm font-medium">{t.settings.language}</span>
							<Select.Root
								type="single"
								value={i18n.locale}
								onValueChange={(value) => setLocale(value as Locale)}
							>
								<Select.Trigger class="w-44" aria-label={t.settings.language}>
									{currentLocaleLabel}
								</Select.Trigger>
								<Select.Content>
									<Select.Group>
										{#each LOCALES as locale (locale.code)}
											<Select.Item value={locale.code} label={locale.label} />
										{/each}
									</Select.Group>
								</Select.Content>
							</Select.Root>
						</div>
					</div>
				</section>
			{:else if activeSection === 'playback'}
				<section class="flex flex-col gap-2">
					<h2 class="text-sm font-medium text-muted-foreground">{t.settings.sectionPlayback}</h2>
					<div class="divide-y divide-border border-y border-border">
						<div class="flex flex-col justify-between gap-3 py-4 sm:flex-row sm:items-center">
							<span class="text-sm font-medium">{t.settings.playbackSpeed}</span>
							<ToggleGroup.Root
								type="single"
								variant="outline"
								size="sm"
								class="flex-wrap"
								value={String(player.speed)}
								onValueChange={(value) => {
									if (value) setSpeed(Number(value));
								}}
								aria-label={t.settings.playbackSpeed}
							>
								{#each speeds as rate (rate)}
									<ToggleGroup.Item value={String(rate)} class="font-mono tabular-nums">
										{rate}x
									</ToggleGroup.Item>
								{/each}
							</ToggleGroup.Root>
						</div>

						<div class="flex items-center justify-between gap-4 py-4">
							<span class="text-sm font-medium">{t.settings.autoPlayNext}</span>
							<Switch checked={player.autoPlay} onCheckedChange={toggleAutoPlay} />
						</div>

						<div class="flex items-center justify-between gap-4 py-4">
							<span class="text-sm font-medium">{t.player.voiceBoost}</span>
							<Switch
								checked={player.voiceBoost}
								onCheckedChange={() => {
									if (!toggleVoiceBoost()) {
										toast(t.player.voiceBoostRequiresLocal);
									}
								}}
							/>
						</div>

						<div class="flex items-center justify-between gap-4 py-4">
							<span class="text-sm font-medium">{t.queue.remaining}</span>
							<Switch checked={player.showRemaining} onCheckedChange={toggleShowRemaining} />
						</div>
					</div>
				</section>
			{:else if activeSection === 'account' && authStore.token}
				<section class="flex flex-col gap-3">
					<div class="flex flex-col gap-0.5">
						<h2 class="text-sm font-medium text-muted-foreground">{t.settings.sectionAccount}</h2>
						<p class="text-xs text-muted-foreground">{t.settings.apiKeysDescription}</p>
					</div>

					<div class="divide-y divide-border border-y border-border">
						<div class="py-4">
							<form class="flex max-w-md items-center gap-2" onsubmit={createKey}>
								<Input bind:value={keyName} placeholder={t.settings.keyNamePlaceholder} required />
								<Button type="submit">{t.settings.createKey}</Button>
							</form>

							{#if newPlaintextKey}
								<div class="mt-3 border-l-2 border-primary bg-muted/50 px-3 py-2">
									<p class="mb-1 text-xs text-muted-foreground">{t.settings.copyOnceNotice}</p>
									<code class="break-all font-mono text-xs">{newPlaintextKey}</code>
								</div>
							{/if}
						</div>

						{#if keyError}
							<p class="py-2 text-sm text-destructive">{keyError}</p>
						{/if}

						{#if apiKeys.length === 0}
							<p class="py-4 text-sm text-muted-foreground">{t.settings.noKeys}</p>
						{:else}
							{#each apiKeys as key (key.id)}
								<div class="flex items-center justify-between gap-4 py-3">
									<div class="flex min-w-0 flex-col">
										<span class="truncate text-sm font-medium">{key.name}</span>
										<span class="font-mono text-xs text-muted-foreground">{key.key_prefix}…</span>
									</div>
									{#if key.revoked_at}
										<Badge variant="secondary">{t.settings.revoked}</Badge>
									{:else if isCurrentKey(key)}
										<Badge variant="outline">{t.settings.currentKey}</Badge>
									{:else}
										<Button size="sm" variant="ghost" onclick={() => void revokeKey(key.id)}>
											{t.settings.revoke}
										</Button>
									{/if}
								</div>
							{/each}
						{/if}

						<div class="flex items-center justify-between py-4">
							<span class="text-sm text-muted-foreground">
								{authStore.user?.email ?? t.auth.signedInAs}
							</span>
							<Button variant="outline" size="sm" onclick={signOut}>{t.auth.signOut}</Button>
						</div>

						<div class="flex flex-col gap-3 py-4">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<span class="text-sm font-medium">API &amp; MCP</span>
								<div class="flex items-center gap-3 font-mono text-xs text-muted-foreground">
									<a href="/api/v1/openapi.json" target="_blank" rel="noreferrer" class="hover:underline">
										/api/v1/openapi.json
									</a>
									<a href="/api/v1/mcp" target="_blank" rel="noreferrer" class="hover:underline">
										/api/v1/mcp
									</a>
								</div>
							</div>
							<pre class="overflow-x-auto rounded-md bg-muted/60 p-3 font-mono text-xs text-foreground">{JSON.stringify({
	mcpServers: {
		mion: {
			url: typeof window !== 'undefined' ? `${window.location.origin}/api/v1/mcp` : '/api/v1/mcp',
			headers: { 'X-API-Key': '<YOUR_API_KEY>' }
		}
	}
}, null, 2)}</pre>
						</div>
					</div>
				</section>
			{:else if activeSection === 'data' && authStore.token}
				<div class="flex flex-col gap-8">
					<section class="flex flex-col gap-2">
						<h2 class="text-sm font-medium text-muted-foreground">{t.settings.sectionStorage}</h2>
						<div class="divide-y divide-border border-y border-border">
							<div class="flex items-center justify-between gap-4 py-4">
								<span class="text-sm font-medium">{t.settings.opml}</span>
								<div class="flex items-center gap-2">
									<input
										bind:this={opmlInputEl}
										type="file"
										accept=".opml,.xml,application/xml,text/xml"
										class="hidden"
										onchange={handleOpmlFile}
									/>
									<Button size="sm" variant="outline" disabled={opmlBusy} onclick={() => opmlInputEl?.click()}>
										{t.settings.opmlImport}
									</Button>
									<Button size="sm" variant="outline" disabled={opmlBusy} onclick={() => void exportOpml()}>
										{t.settings.opmlExport}
									</Button>
								</div>
							</div>

							{#if authStore.user?.role === 'admin'}
								<div class="flex items-center justify-between gap-4 py-4">
									<span class="text-sm font-medium">{t.settings.maintenance}</span>
									<Button size="sm" variant="outline" disabled={maintenanceBusy} onclick={() => void runMaintenance()}>
										{t.settings.maintenanceRun}
									</Button>
								</div>
							{/if}
						</div>
					</section>

					{#if storage}
						<section class="flex flex-col gap-2">
							<div class="flex items-baseline justify-between">
								<h2 class="text-sm font-medium text-muted-foreground">{t.settings.storage}</h2>
								<span class="font-mono text-xs text-muted-foreground tabular-nums">
									{t.settings.totalUsed}: {formatBytes(storage.total_bytes)}
								</span>
							</div>
							<div class="divide-y divide-border border-y border-border">
								{#each storage.podcasts as item (item.podcast_id)}
									<div class="flex items-center justify-between py-3 text-sm">
										<a href="/podcasts/{item.podcast_id}" class="truncate hover:underline">
											{item.title}
										</a>
										<span class="font-mono text-xs text-muted-foreground tabular-nums">
											{formatBytes(item.bytes)}
										</span>
									</div>
								{:else}
									<p class="py-4 text-sm text-muted-foreground">0 B</p>
								{/each}
							</div>
						</section>
					{/if}
				</div>
			{:else if activeSection === 'about'}
				<section class="flex flex-col gap-2">
					<h2 class="text-sm font-medium text-muted-foreground">{t.settings.sectionAbout}</h2>
					<div class="divide-y divide-border border-y border-border">
						{#each projectLinks as link (link.href)}
							<a
								href={link.href}
								target="_blank"
								rel="noopener noreferrer"
								class="flex items-center justify-between gap-4 py-3 text-sm transition-colors hover:bg-muted/40"
							>
								<div class="flex min-w-0 flex-col">
									<span class="font-medium">{link.label}</span>
									<span class="truncate text-xs text-muted-foreground">{link.detail}</span>
								</div>
								<ExternalLinkIcon class="size-4 shrink-0 text-muted-foreground" />
							</a>
						{/each}
					</div>
				</section>
			{/if}
		</div>
	</div>
</div>
