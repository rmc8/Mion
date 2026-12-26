<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { Separator } from '$lib/components/ui/separator';
	import { Switch } from '$lib/components/ui/switch';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type PushHistoryItem,
		type PushPreferences
	} from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { disablePush, enablePush, initPush, pushState, sendTestPush } from '$lib/push.svelte';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellOffIcon from '@lucide/svelte/icons/bell-off';
	import NotificationHistoryList from './NotificationHistoryList.svelte';

	const t = $derived(messages());

	let preferences = $state<PushPreferences>({ subscribed_shows: true, followed_hosts: true });
	let savingPreferences = $state(false);
	let history = $state.raw<PushHistoryItem[]>([]);
	let historyLoading = $state(false);

	async function loadPreferences() {
		if (!authStore.token) return;
		try {
			preferences = await apiRequest<PushPreferences>('/api/v1/push/preferences');
		} catch {
			// keep defaults when offline
		}
	}

	async function loadHistory() {
		if (!authStore.token) return;
		historyLoading = true;
		try {
			const res = await apiRequest<{ items: PushHistoryItem[] }>('/api/v1/push/history');
			history = res.items;
		} catch {
			history = [];
		} finally {
			historyLoading = false;
		}
	}

	async function savePreferences(next: Partial<PushPreferences>) {
		if (savingPreferences) return;
		const previous = { ...preferences };
		preferences = { ...preferences, ...next };
		savingPreferences = true;
		try {
			preferences = await apiRequest<PushPreferences>('/api/v1/push/preferences', {
				method: 'PATCH',
				body: JSON.stringify(preferences)
			});
			toast(t.notifications.preferencesSaved);
		} catch (err) {
			preferences = previous;
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			savingPreferences = false;
		}
	}

	onMount(() => {
		void initPush();
		void loadPreferences();
		void loadHistory();
	});

	async function enable() {
		const ok = await enablePush();
		if (ok) {
			toast(t.notifications.enabled);
			await loadHistory();
		} else if (pushState.permission === 'denied') {
			toast.error(t.notifications.blocked);
		} else {
			toast.error(t.notifications.enableFailed);
		}
	}

	async function disable() {
		await disablePush();
		toast(t.notifications.disabled);
	}

	async function test() {
		const sent = await sendTestPush();
		if (sent && sent > 0) {
			toast(t.notifications.testSent);
			await loadHistory();
		} else {
			toast.error(t.notifications.testFailed);
		}
	}
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="px-4 py-4">
		<Card.Title>{t.notifications.title}</Card.Title>
		<Card.Description class="text-xs">{t.notifications.description}</Card.Description>
		<Card.Action class="flex flex-wrap items-center gap-2">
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
		</Card.Action>
	</Card.Header>
	<Separator />

	{#if authStore.token}
		<Card.Content class="flex flex-col gap-3 px-4 py-4">
			<span class="text-sm font-medium">{t.notifications.preferences}</span>
			<label class="flex items-center justify-between gap-4">
				<span class="text-sm text-muted-foreground">{t.notifications.subscribedShows}</span>
				<Switch
					checked={preferences.subscribed_shows}
					disabled={savingPreferences}
					onCheckedChange={(checked) => void savePreferences({ subscribed_shows: checked })}
				/>
			</label>
			<label class="flex items-center justify-between gap-4">
				<span class="text-sm text-muted-foreground">{t.notifications.followedHosts}</span>
				<Switch
					checked={preferences.followed_hosts}
					disabled={savingPreferences}
					onCheckedChange={(checked) => void savePreferences({ followed_hosts: checked })}
				/>
			</label>
		</Card.Content>
		<Separator />
		<Card.Content class="px-4 py-4">
			<NotificationHistoryList history={history} loading={historyLoading} />
		</Card.Content>
	{/if}
</Card.Root>
