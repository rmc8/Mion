<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { apiRequest, type ChaptersResponse } from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import XIcon from '@lucide/svelte/icons/x';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';

	let { episodeId }: { episodeId: number } = $props();
	const t = $derived(messages());

	let open = $state(false);
	let loading = $state(false);
	let saving = $state(false);
	let chapters = $state<{ start_time: number; title: string }[]>([]);

	async function load() {
		loading = true;
		try {
			const res = await apiRequest<ChaptersResponse>(`/api/v1/episodes/${episodeId}/chapters`);
			chapters = res.chapters.map((chapter) => ({
				start_time: chapter.start_time,
				title: chapter.title
			}));
		} catch {
			chapters = [];
		} finally {
			loading = false;
		}
	}

	function openDialog() {
		open = true;
		void load();
	}

	function addChapter() {
		chapters = [...chapters, { start_time: 0, title: '' }];
	}

	function removeChapter(index: number) {
		chapters = chapters.filter((_, idx) => idx !== index);
	}

	async function save() {
		if (saving) return;
		saving = true;
		try {
			await apiRequest(`/api/v1/episodes/${episodeId}/chapters`, {
				method: 'PUT',
				body: JSON.stringify({
					chapters: chapters.map((chapter) => ({
						start_time: Number(chapter.start_time) || 0,
						title: chapter.title
					}))
				})
			});
			toast(t.metadata.chaptersSaved);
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
			await apiRequest(`/api/v1/episodes/${episodeId}/chapters`, { method: 'DELETE' });
			await load();
			toast(t.metadata.resetDone);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			saving = false;
		}
	}
</script>

<Dialog.Root bind:open>
	<Button variant="outline" size="sm" onclick={openDialog}>
		<PencilIcon data-icon="inline-start" />
		{t.metadata.editChapters}
	</Button>
	<Dialog.Content class="max-h-[90vh] overflow-y-auto sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>{t.metadata.editChapters}</Dialog.Title>
		</Dialog.Header>

		{#if loading}
			<p class="text-sm text-muted-foreground">{t.common.loading}</p>
		{:else}
			<div class="flex flex-col gap-2">
				{#if chapters.length === 0}
					<p class="text-sm text-muted-foreground">{t.player.chaptersEmpty}</p>
				{/if}
				{#each chapters as chapter, index (index)}
					<div class="flex items-center gap-2">
						<Input
							type="number"
							min="0"
							step="0.1"
							class="w-28 font-mono tabular-nums"
							placeholder={t.metadata.startSeconds}
							bind:value={chapter.start_time}
						/>
						<Input class="flex-1" placeholder={t.metadata.chapterTitle} bind:value={chapter.title} />
						<Button
							size="icon-sm"
							variant="ghost"
							aria-label={t.common.delete}
							onclick={() => removeChapter(index)}
						>
							<XIcon />
						</Button>
					</div>
				{/each}
			</div>
			<Button size="sm" variant="outline" class="w-fit" onclick={addChapter}>
				<PlusIcon data-icon="inline-start" />
				{t.common.add}
			</Button>
		{/if}

		<Dialog.Footer>
			<Button type="button" variant="ghost" disabled={saving} onclick={() => void reset()}>
				<RotateCcwIcon data-icon="inline-start" />
				{t.metadata.resetToFeed}
			</Button>
			<Button type="button" variant="outline" onclick={() => (open = false)}>{t.common.cancel}</Button>
			<Button type="button" disabled={saving || loading} onclick={() => void save()}>
				{saving ? t.common.loading : t.common.save}
			</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
