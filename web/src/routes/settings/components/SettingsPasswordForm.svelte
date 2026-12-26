<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Field from '$lib/components/ui/field';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		SESSION_TOKEN,
		setAuthToken
	} from '$lib/api/client.svelte';

	const t = $derived(messages());
	let currentPassword = $state('');
	let newPassword = $state('');
	let passwordBusy = $state(false);

	async function changePassword(event: SubmitEvent) {
		event.preventDefault();
		passwordBusy = true;
		try {
			await apiRequest('/api/v1/auth/password', {
				method: 'PATCH',
				body: JSON.stringify({
					current_password: currentPassword,
					new_password: newPassword
				})
			});
			setAuthToken(SESSION_TOKEN, authStore.user);
			currentPassword = '';
			newPassword = '';
			toast(t.settings.passwordUpdated);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			passwordBusy = false;
		}
	}
</script>

<div class="flex flex-col gap-3 px-4 py-4">
	<span class="text-sm font-medium">{t.settings.changePassword}</span>
	<form onsubmit={changePassword}>
		<Field.FieldGroup class="max-w-xl">
			<Field.Field orientation="responsive" class="items-end gap-2">
				<Field.FieldLabel for="current-password" class="sr-only">
					{t.settings.currentPassword}
				</Field.FieldLabel>
				<Input
					id="current-password"
					type="password"
					autocomplete="current-password"
					bind:value={currentPassword}
					placeholder={t.settings.currentPassword}
					required
				/>
				<Field.FieldLabel for="new-password" class="sr-only">
					{t.settings.newPassword}
				</Field.FieldLabel>
				<Input
					id="new-password"
					type="password"
					autocomplete="new-password"
					bind:value={newPassword}
					placeholder={t.settings.newPassword}
					required
				/>
				<Button type="submit" variant="outline" disabled={passwordBusy}>
					{t.common.save}
				</Button>
			</Field.Field>
		</Field.FieldGroup>
	</form>
</div>
