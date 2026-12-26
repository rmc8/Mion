<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { apiRequest, authStore, setAuthToken, type User } from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import SettingsAboutSection from './components/SettingsAboutSection.svelte';
	import SettingsAccountSection from './components/SettingsAccountSection.svelte';
	import SettingsAdvancedDetails from './components/SettingsAdvancedDetails.svelte';
	import SettingsAutomationSection from './components/SettingsAutomationSection.svelte';
	import SettingsDiagnosticsSection from './components/SettingsDiagnosticsSection.svelte';
	import SettingsGeneralSection from './components/SettingsGeneralSection.svelte';
	import SettingsNav from './components/SettingsNav.svelte';
	import SettingsNotificationsSection from './components/SettingsNotificationsSection.svelte';
	import SettingsPlaybackSection from './components/SettingsPlaybackSection.svelte';
	import SettingsSearch from './components/SettingsSearch.svelte';
	import SettingsStorageSection from './components/SettingsStorageSection.svelte';
	import SettingsApiKeysSection from './components/SettingsApiKeysSection.svelte';
	import SettingsUsersSection from './components/SettingsUsersSection.svelte';
	import { serverSettings } from './server-settings.svelte';
	import { buildSettingsSections, resolveSectionParam, type SectionId } from './settings-sections';

	const t = $derived(messages());
	const isAdmin = $derived(authStore.user?.role === 'admin');
	const sections = $derived(buildSettingsSections(t, Boolean(authStore.token), isAdmin));

	let activeSection = $state<SectionId>('basic');

	function selectSection(id: SectionId) {
		activeSection = id;
	}

	const lastSavedLabel = $derived(
		serverSettings.lastSavedAt
			? new Intl.DateTimeFormat(i18n.locale === 'ja' ? 'ja-JP' : i18n.locale, {
					timeStyle: 'short'
				}).format(new Date(serverSettings.lastSavedAt))
			: null
	);

	const projectLinks = $derived([
		{ label: t.settings.website, href: 'https://mion.rmc-8.com/' },
		{ label: t.settings.sourceCode, href: 'https://github.com/rmc8/Mion' },
		{ label: t.settings.sponsorGithub, href: 'https://github.com/sponsors/rmc8' },
		{ label: t.settings.buyMeACoffee, href: 'https://buymeacoffee.com/rmc8' },
		{ label: t.settings.ofuse, href: 'https://ofuse.me/rmc8' }
	]);

	async function signOut() {
		await apiRequest('/api/v1/auth/logout', { method: 'POST' }).catch(() => {});
		setAuthToken(null, null);
		activeSection = 'basic';
		await goto(withBase('/'));
	}

	onMount(() => {
		void (async () => {
			if (authStore.token && !authStore.user) {
				try {
					authStore.user = await apiRequest<User>('/api/v1/auth/me');
				} catch {
					// ignore
				}
			}
			const requested = resolveSectionParam(
				page.url.searchParams.get('section'),
				Boolean(authStore.token),
				authStore.user?.role === 'admin'
			);
			if (requested) activeSection = requested;
			if (authStore.token && authStore.user?.role === 'admin') {
				await serverSettings.loadAccountData();
			}
		})();
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-wrap items-end justify-between gap-3 border-b border-border pb-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-medium tracking-tight">{t.settings.title}</h1>
			<p class="text-sm text-muted-foreground">{t.settings.subtitle}</p>
		</div>
		{#if serverSettings.saving}
			<span class="text-xs text-muted-foreground">{t.settings.saveStatusSaving}</span>
		{:else if lastSavedLabel}
			<span class="text-xs text-muted-foreground">
				{t.settings.saveStatusSaved} · {lastSavedLabel}
			</span>
		{/if}
	</header>

	<div class="grid grid-cols-1 gap-6 md:grid-cols-[240px_minmax(0,1fr)] lg:gap-8">
		<SettingsNav {sections} {activeSection} onSelect={selectSection} />

		<div class="flex min-w-0 flex-col gap-4">
			<SettingsSearch {sections} onSelect={selectSection}>
				{#if activeSection === 'basic'}
					<SettingsGeneralSection />
				{:else if activeSection === 'playback'}
					<SettingsPlaybackSection />
				{:else if activeSection === 'notifications'}
					<SettingsNotificationsSection />
				{:else if activeSection === 'automation' && isAdmin}
					<SettingsAutomationSection />
				{:else if activeSection === 'storage' && authStore.token}
					<SettingsStorageSection />
				{:else if activeSection === 'system'}
					<div class="flex flex-col gap-4">
						{#if authStore.token && isAdmin}
							<SettingsAdvancedDetails>
								<SettingsDiagnosticsSection />
							</SettingsAdvancedDetails>
						{/if}
						<SettingsAboutSection title={t.settings.sectionAbout} links={projectLinks} />
					</div>
				{:else if activeSection === 'account' && authStore.token}
					<SettingsAccountSection onSignOut={signOut} />
				{:else if activeSection === 'api' && authStore.token}
					<div class="flex flex-col gap-4">
						<h2 class="text-base font-medium">{t.settings.groupApi}</h2>
						<SettingsApiKeysSection />
					</div>
				{:else if activeSection === 'users' && authStore.token && isAdmin}
					<div class="flex flex-col gap-4">
						<h2 class="text-base font-medium">{t.settings.groupUsers}</h2>
						<SettingsUsersSection />
					</div>
				{:else}
					<SettingsGeneralSection />
				{/if}
			</SettingsSearch>
		</div>
	</div>
</div>
