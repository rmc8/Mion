<script lang="ts">
	import { messages } from '$lib/i18n/index.svelte';
	import SettingsProfileSection from './SettingsProfileSection.svelte';
	import SettingsSecuritySection from './SettingsSecuritySection.svelte';

	let { onSignOut }: { onSignOut: () => Promise<void> } = $props();

	const t = $derived(messages());
</script>

<div class="flex flex-col gap-4">
	<h2 class="text-base font-medium">{t.settings.sectionAccount}</h2>
	<SettingsProfileSection />
	<SettingsSecuritySection {onSignOut} />
</div>
