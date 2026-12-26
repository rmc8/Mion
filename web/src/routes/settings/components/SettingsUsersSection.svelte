<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import * as Card from '$lib/components/ui/card';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore } from '$lib/api/client.svelte';

	interface ManagedUser {
		id: number;
		name: string;
		email: string;
		role: string;
		disabled: boolean;
	}

	const t = $derived(messages());
	const isAdmin = $derived(authStore.user?.role === 'admin');
	const roleOptions = ['admin', 'manager', 'user', 'guest'];
	let inviteRole = $state('user');
	let inviteCode = $state<string | null>(null);
	let inviteBusy = $state(false);
	let managedUsers = $state.raw<ManagedUser[]>([]);

	async function loadUsers() {
		if (authStore.user?.role !== 'admin') return;
		try {
			managedUsers = await apiRequest<ManagedUser[]>('/api/v1/users');
		} catch {
			// ignore when not authorized or offline
		}
	}

	async function createInvite() {
		inviteBusy = true;
		inviteCode = null;
		try {
			const res = await apiRequest<{ code: string }>('/api/v1/invites', {
				method: 'POST',
				body: JSON.stringify({ role: inviteRole, expires_in_hours: 72 })
			});
			inviteCode = res.code;
			toast(t.settings.inviteCreated);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			inviteBusy = false;
		}
	}

	async function toggleUserDisabled(target: ManagedUser) {
		try {
			const updated = await apiRequest<ManagedUser>(`/api/v1/users/${target.id}`, {
				method: 'PATCH',
				body: JSON.stringify({ disabled: !target.disabled })
			});
			managedUsers = managedUsers.map((u) => (u.id === updated.id ? updated : u));
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	async function updateUserRole(target: ManagedUser, role: string) {
		try {
			const updated = await apiRequest<ManagedUser>(`/api/v1/users/${target.id}`, {
				method: 'PATCH',
				body: JSON.stringify({ role })
			});
			managedUsers = managedUsers.map((u) => (u.id === updated.id ? updated : u));
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	onMount(() => {
		void loadUsers();
	});
</script>

{#if isAdmin}
	<Card.Root class="gap-0 py-0">
		<Card.Header class="border-b px-4 py-3">
			<Card.Title class="text-sm">{t.settings.invitesUsers}</Card.Title>
		</Card.Header>
		<Card.Content class="flex flex-col gap-3 p-4">
			<div class="flex flex-wrap items-center gap-2">
				<Select.Root
					type="single"
					value={inviteRole}
					onValueChange={(v) => (inviteRole = v)}
				>
					<Select.Trigger class="w-28">{inviteRole}</Select.Trigger>
					<Select.Content>
						<Select.Group>
							{#each roleOptions as role (role)}
								<Select.Item value={role} label={role} />
							{/each}
						</Select.Group>
					</Select.Content>
				</Select.Root>
				<Button variant="outline" disabled={inviteBusy} onclick={() => void createInvite()}>
					{t.settings.createInvite}
				</Button>
			</div>
			{#if inviteCode}
				<code class="break-all rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-xs">{inviteCode}</code>
			{/if}
			<ul class="divide-y divide-border rounded-md border border-border">
				{#each managedUsers as u (u.id)}
					<li class="flex flex-wrap items-center justify-between gap-3 px-3 py-2">
						<div class="flex min-w-0 flex-col">
							<span class="truncate text-sm font-medium">{u.name}</span>
							<span class="truncate text-xs text-muted-foreground">{u.email}</span>
						</div>
						<div class="flex items-center gap-2">
							{#if u.disabled}
								<Badge variant="secondary">{t.settings.disabled}</Badge>
							{/if}
							{#if u.id === authStore.user?.id}
								<span class="font-mono text-xs text-muted-foreground">{u.role}</span>
							{:else}
								<Select.Root
									type="single"
									value={u.role}
									onValueChange={(v) => void updateUserRole(u, v)}
								>
									<Select.Trigger class="w-28" aria-label={t.settings.role}>{u.role}</Select.Trigger>
									<Select.Content>
										<Select.Group>
											{#each roleOptions as role (role)}
												<Select.Item value={role} label={role} />
											{/each}
										</Select.Group>
									</Select.Content>
								</Select.Root>
								<Button
									size="sm"
									variant="ghost"
									onclick={() => void toggleUserDisabled(u)}
								>
									{u.disabled ? t.settings.enable : t.settings.disable}
								</Button>
							{/if}
						</div>
					</li>
				{/each}
			</ul>
		</Card.Content>
	</Card.Root>
{/if}
