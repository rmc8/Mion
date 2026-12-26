<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';
	import { authStore } from '$lib/api/client.svelte';
	import LogOutIcon from '@lucide/svelte/icons/log-out';
	import SettingsConfirmDialog from './SettingsConfirmDialog.svelte';
	import SettingsMfaSection from './SettingsMfaSection.svelte';
	import SettingsPasskeysSection from './SettingsPasskeysSection.svelte';
	import SettingsPasswordForm from './SettingsPasswordForm.svelte';

	let { onSignOut }: { onSignOut: () => Promise<void> } = $props();

	const t = $derived(messages());
	let confirmSignOutOpen = $state(false);
	let signingOut = $state(false);

	async function confirmSignOut() {
		signingOut = true;
		try {
			await onSignOut();
		} finally {
			signingOut = false;
			confirmSignOutOpen = false;
		}
	}
</script>

<section class="divide-y divide-border rounded-xl border border-border bg-card">
	<SettingsPasswordForm />

	<div class="flex items-center justify-between gap-4 px-4 py-3">
		<span class="truncate text-sm text-muted-foreground">
			{authStore.user?.email ?? t.auth.signedInAs}
		</span>
		<Button variant="outline" size="sm" onclick={() => (confirmSignOutOpen = true)}>
			<LogOutIcon class="size-3.5" />
			{t.auth.signOut}
		</Button>
	</div>

	<SettingsMfaSection />
	<SettingsPasskeysSection />
</section>

<SettingsConfirmDialog
	open={confirmSignOutOpen}
	title={t.auth.signOut}
	confirmLabel={t.auth.signOut}
	loading={signingOut}
	onConfirm={confirmSignOut}
	onCancel={() => (confirmSignOutOpen = false)}
/>
