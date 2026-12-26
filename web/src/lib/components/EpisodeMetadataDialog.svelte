<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Textarea } from '$lib/components/ui/textarea';
	import { apiRequest, type Episode } from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import PencilIcon from '@lucide/svelte/icons/pencil';

	let {
		episode,
		onSaved
	}: {
		episode: Episode;
		onSaved: () => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
	let open = $state(false);
	let saving = $state(false);
	let title = $state('');
	let description = $state('');
	let imageUrl = $state('');

	function resetForm(): void {
		title = episode.title ?? '';
		description = episode.description_plain ?? '';
		imageUrl = episode.image_url ?? '';
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!title.trim() || saving) return;
		const payload: Record<string, string> = {};
		if (title.trim() !== (episode.title ?? '')) payload.title = title.trim();
		if (description.trim() !== (episode.description_plain ?? '')) {
			payload.description_plain = description.trim();
		}
		if (imageUrl.trim() !== (episode.image_url ?? '')) payload.image_url = imageUrl.trim();
		if (Object.keys(payload).length === 0) {
			open = false;
			return;
		}
		saving = true;
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/metadata`, {
				method: 'PATCH',
				body: JSON.stringify(payload)
			});
			await onSaved();
			toast(t.metadata.saved);
			open = false;
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			saving = false;
		}
	}
</script>

<Dialog.Root bind:open>
	<Button
		variant="outline"
		size="sm"
		onclick={() => {
			resetForm();
			open = true;
		}}
	>
		<PencilIcon data-icon="inline-start" />
		{t.metadata.editEpisode}
	</Button>
	<Dialog.Content class="max-h-[90vh] overflow-y-auto sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>{t.metadata.editEpisode}</Dialog.Title>
		</Dialog.Header>
		<form class="flex flex-col gap-3" onsubmit={submit}>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.metadata.title}
				<Input bind:value={title} required />
			</label>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.metadata.description}
				<Textarea rows={4} bind:value={description} />
			</label>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.metadata.imageUrl}
				<Input bind:value={imageUrl} />
			</label>
			<Dialog.Footer>
				<Button type="button" variant="outline" onclick={() => (open = false)}>{t.common.cancel}</Button>
				<Button type="submit" disabled={saving || !title.trim()}>
					{saving ? t.common.loading : t.common.save}
				</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
