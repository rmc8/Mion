<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';
	import { disablePush, enablePush, initPush, pushState, sendTestPush } from '$lib/push.svelte';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellOffIcon from '@lucide/svelte/icons/bell-off';

	const t = $derived(messages());

	onMount(() => {
		void initPush();
	});

	async function enable() {
		const ok = await enablePush();
		if (ok) {
			toast(t.notifications.enabled);
		} else if (pushState.permission === 'denied') {
			toast.error(t.notifications.blocked);
		}
	}

	async function disable() {
		await disablePush();
		toast(t.notifications.disabled);
	}

	async function test() {
		const sent = await sendTestPush();
		if (sent && sent > 0) toast(t.notifications.testSent);
		else toast.error(t.notifications.testFailed);
	}
</script>

<section class="divide-y divide-border rounded-xl border border-border bg-card">
	<div class="flex flex-col gap-3 px-4 py-4 sm:flex-row sm:items-center sm:justify-between">
		<div class="flex flex-col gap-1">
			<span class="text-sm font-medium">{t.notifications.title}</span>
			<span class="text-xs text-muted-foreground">{t.notifications.description}</span>
		</div>
		<div class="flex flex-wrap items-center gap-2">
			{#if pushState.supported}
				{#if pushState.subscribed}
					<Button size="sm" variant="outline" onclick={() => void test()}>
						<BellIcon data-icon="inline-start" />
						{t.notifications.test}
					</Button>
					<Button size="sm" variant="ghost" disabled={pushState.loading} onclick={() => void disable()}>
						<BellOffIcon data-icon="inline-start" />
						{t.notifications.disable}
					</Button>
				{:else}
					<Button size="sm" disabled={pushState.loading} onclick={() => void enable()}>
						<BellIcon data-icon="inline-start" />
						{t.notifications.enable}
					</Button>
				{/if}
			{:else}
				<span class="text-xs text-muted-foreground">{t.notifications.unsupported}</span>
			{/if}
		</div>
	</div>
</section>
