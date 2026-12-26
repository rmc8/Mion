<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Textarea } from '$lib/components/ui/textarea';
	import { apiRequest, type EpisodeBookmark } from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import { formatDuration, parseDurationInput } from '$lib/utils/format';

	let {
		open = $bindable(false),
		episodeId,
		defaultPosition = 0,
		onSaved
	}: {
		open?: boolean;
		episodeId: number;
		defaultPosition?: number;
		onSaved?: (bookmark: EpisodeBookmark) => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
	let positionInput = $state('');
	let note = $state('');
	let error = $state<string | null>(null);
	let saving = $state(false);

	export function resetForm(position: number = defaultPosition): void {
		positionInput = formatDuration(position);
		note = '';
		error = null;
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (saving) return;
		const position = parseDurationInput(positionInput);
		if (position === null) {
			error = t.bookmarks.invalidPosition;
			return;
		}
		error = null;
		saving = true;
		try {
			const bookmark = await apiRequest<EpisodeBookmark>(`/api/v1/episodes/${episodeId}/bookmarks`, {
				method: 'POST',
				body: JSON.stringify({ position_seconds: position, note: note.trim() || null })
			});
			toast(t.bookmarks.saved);
			await onSaved?.(bookmark);
			open = false;
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			saving = false;
		}
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>{t.bookmarks.add}</Dialog.Title>
			<Dialog.Description>{t.bookmarks.description}</Dialog.Description>
		</Dialog.Header>
		<form class="flex flex-col gap-3" onsubmit={submit}>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.bookmarks.position}
				<Input bind:value={positionInput} placeholder={t.bookmarks.positionPlaceholder} required />
			</label>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.bookmarks.note}
				<Textarea rows={3} bind:value={note} placeholder={t.bookmarks.notePlaceholder} />
			</label>
			{#if error}
				<p class="text-xs text-destructive">{error}</p>
			{/if}
			<Dialog.Footer>
				<Button type="button" variant="outline" onclick={() => (open = false)}>{t.common.cancel}</Button>
				<Button type="submit" disabled={saving}>
					{saving ? t.common.loading : t.common.save}
				</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
