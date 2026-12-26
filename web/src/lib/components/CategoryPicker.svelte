<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import { Button } from '$lib/components/ui/button';
	import { apiRequest, type FavoriteCategory } from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';
	import TagsIcon from '@lucide/svelte/icons/tags';

	let {
		itemType,
		itemId,
		categories,
		onChanged
	}: {
		itemType: 'podcast' | 'episode';
		itemId: number;
		categories: FavoriteCategory[];
		onChanged: () => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
	const assignedIds = $derived(
		new Set(
			categories
				.filter((category) =>
					(itemType === 'podcast' ? category.podcast_ids : category.episode_ids).includes(itemId)
				)
				.map((category) => category.id)
		)
	);

	async function toggle(category: FavoriteCategory, assigned: boolean) {
		try {
			if (assigned) {
				await apiRequest(
					`/api/v1/favorite-categories/${category.id}/items/${itemType}/${itemId}`,
					{ method: 'DELETE' }
				);
			} else {
				await apiRequest(`/api/v1/favorite-categories/${category.id}/items`, {
					method: 'POST',
					body: JSON.stringify({ item_type: itemType, item_id: itemId })
				});
			}
			await onChanged();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}
</script>

<DropdownMenu.Root>
	<DropdownMenu.Trigger>
		<Button variant="ghost" size="icon-sm" aria-label={t.favorites.categories}>
			<TagsIcon />
		</Button>
	</DropdownMenu.Trigger>
	<DropdownMenu.Content align="end" class="w-56">
		<DropdownMenu.Group>
			{#if categories.length === 0}
				<DropdownMenu.Item disabled>{t.favorites.empty}</DropdownMenu.Item>
			{:else}
				{#each categories as category (category.id)}
					<DropdownMenu.Item
						onSelect={() => void toggle(category, assignedIds.has(category.id))}
					>
						<CheckIcon class={assignedIds.has(category.id) ? undefined : 'opacity-0'} />
						<span class="truncate">{category.name}</span>
					</DropdownMenu.Item>
				{/each}
			{/if}
		</DropdownMenu.Group>
	</DropdownMenu.Content>
</DropdownMenu.Root>
