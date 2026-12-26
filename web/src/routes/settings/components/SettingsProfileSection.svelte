<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Avatar from '$lib/components/ui/avatar';
	import * as Card from '$lib/components/ui/card';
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

<Card.Root class="flex-row items-center justify-between gap-4 px-4 py-4">
	<div class="flex items-center gap-4">
		<Avatar.Root size="lg" class="size-16">
			{#if authStore.user?.avatar}
				<Avatar.Image src={avatarSrc(authStore.user.avatar)} alt="" />
			{/if}
			<Avatar.Fallback class="text-lg">
				{(authStore.user?.name || authStore.user?.email || '?')
					.slice(0, 1)
					.toUpperCase()}
			</Avatar.Fallback>
		</Avatar.Root>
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
</Card.Root>
