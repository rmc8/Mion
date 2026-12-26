<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../server-settings.svelte';
	import SettingsFeatureStatusCard from './SettingsFeatureStatusCard.svelte';
	import AutomationEmbeddingCard from './automation/AutomationEmbeddingCard.svelte';
	import AutomationMaintenanceCard from './automation/AutomationMaintenanceCard.svelte';
	import AutomationRagCard from './automation/AutomationRagCard.svelte';
	import AutomationSmtpCard from './automation/AutomationSmtpCard.svelte';
	import AutomationTranscriptionCard from './automation/AutomationTranscriptionCard.svelte';
	import AutomationWebhookCard from './automation/AutomationWebhookCard.svelte';

	const t = $derived(messages());
</script>

<section class="flex flex-col gap-4">
	<h2 class="text-base font-medium">{t.settings.sectionAutomation}</h2>
	<SettingsFeatureStatusCard />
	<form class="flex flex-col gap-4" onsubmit={(event) => serverSettings.save(event)}>
		<AutomationMaintenanceCard />
		<AutomationWebhookCard />
		<AutomationSmtpCard />
		<AutomationTranscriptionCard />
		<AutomationEmbeddingCard />
		<AutomationRagCard />
		<div class="flex justify-end">
			<Button type="submit" disabled={serverSettings.saving}>{t.common.save}</Button>
		</div>
	</form>
</section>
