<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore, type User } from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { resizeAvatar } from '$lib/utils/avatar';

	const t = $derived(messages());
	let avatarBusy = $state(false);
	let avatarInputEl = $state<HTMLInputElement | null>(null);

	function avatarSrc(value?: string | null): string | null {
		return value ? (value.startsWith('/') ? withBase(value) : value) : null;
	}

	async function saveAvatar(avatar: string) {
		avatarBusy = true;
		try {
			const updated = await apiRequest<User>('/api/v1/auth/profile', {
				method: 'PATCH',
				body: JSON.stringify({ avatar })
			});
			authStore.user = updated;
			toast(t.settings.profileUpdated);
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR
			);
		} finally {
			avatarBusy = false;
		}
	}

	async function onAvatarSelected(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		try {
			await saveAvatar(await resizeAvatar(file));
		} catch {
			toast.error(t.settings.profileIconInvalid);
		} finally {
			input.value = '';
		}
	}
</script>

<div class="flex flex-col gap-4 rounded-xl border border-border bg-card px-4 py-4 sm:flex-row sm:items-center sm:justify-between">
	<div class="flex items-center gap-4">
		<div
			class="flex size-16 shrink-0 items-center justify-center overflow-hidden rounded-full border border-border bg-secondary text-lg font-medium text-secondary-foreground"
		>
			{#if authStore.user?.avatar}
				<img src={avatarSrc(authStore.user.avatar)} alt="" class="size-full object-cover" />
			{:else}
				{(authStore.user?.name || authStore.user?.email || '?')
					.slice(0, 1)
					.toUpperCase()}
			{/if}
		</div>
		<div class="flex min-w-0 flex-col gap-0.5">
			<span class="text-sm font-medium">{t.settings.profileIcon}</span>
			<span class="text-xs text-muted-foreground">{t.settings.profileIconHint}</span>
		</div>
	</div>
	<div class="flex flex-wrap items-center gap-2">
		<input
			bind:this={avatarInputEl}
			type="file"
			accept="image/png,image/jpeg,image/webp,image/gif"
			class="hidden"
			onchange={onAvatarSelected}
		/>
		<Button
			type="button"
			variant="outline"
			size="sm"
			disabled={avatarBusy}
			onclick={() => avatarInputEl?.click()}
		>
			{t.settings.uploadIcon}
		</Button>
		{#if authStore.user?.avatar}
			<Button
				type="button"
				variant="ghost"
				size="sm"
				disabled={avatarBusy}
				onclick={() => void saveAvatar('')}
			>
				{t.settings.removeIcon}
			</Button>
		{/if}
	</div>
</div>
