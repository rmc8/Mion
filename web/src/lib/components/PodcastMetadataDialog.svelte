<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Textarea } from '$lib/components/ui/textarea';
	import { apiRequest, type Podcast } from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';

	let {
		podcast,
		onSaved
	}: {
		podcast: Podcast;
		onSaved: () => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
	let open = $state(false);
	let saving = $state(false);
	let title = $state('');
	let author = $state('');
	let description = $state('');
	let imageUrl = $state('');

	function resetForm(): void {
		title = podcast.title ?? '';
		author = podcast.author ?? '';
		description = podcast.description_plain ?? '';
		imageUrl = podcast.image_url ?? '';
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!title.trim() || saving) return;
		const payload: Record<string, string> = {};
		if (title.trim() !== (podcast.title ?? '')) payload.title = title.trim();
		if (author.trim() !== (podcast.author ?? '')) payload.author = author.trim();
		if (description.trim() !== (podcast.description_plain ?? '')) {
			payload.description_plain = description.trim();
		}
		if (imageUrl.trim() !== (podcast.image_url ?? '')) payload.image_url = imageUrl.trim();
		if (Object.keys(payload).length === 0) {
			open = false;
			return;
		}
		saving = true;
		try {
			await apiRequest(`/api/v1/podcasts/${podcast.id}/metadata`, {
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

	async function reset() {
		if (saving) return;
		saving = true;
		try {
			await apiRequest(`/api/v1/podcasts/${podcast.id}/metadata`, { method: 'DELETE' });
			await onSaved();
			toast(t.metadata.resetDone);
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
		{t.metadata.editPodcast}
	</Button>
	<Dialog.Content class="max-h-[90vh] overflow-y-auto sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>{t.metadata.editPodcast}</Dialog.Title>
		</Dialog.Header>
		<form class="flex flex-col gap-3" onsubmit={submit}>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.metadata.title}
				<Input bind:value={title} required />
			</label>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.metadata.author}
				<Input bind:value={author} />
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
				<Button type="button" variant="ghost" disabled={saving} onclick={() => void reset()}>
					<RotateCcwIcon data-icon="inline-start" />
					{t.metadata.resetToFeed}
				</Button>
				<Button type="button" variant="outline" onclick={() => (open = false)}>{t.common.cancel}</Button>
				<Button type="submit" disabled={saving || !title.trim()}>
					{saving ? t.common.loading : t.common.save}
				</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
