<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Textarea } from '$lib/components/ui/textarea';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, type LocalUploadResponse, type Podcast } from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';

	let {
		localPodcasts,
		onUploaded
	}: {
		localPodcasts: Podcast[];
		onUploaded: () => Promise<void> | void;
	} = $props();

	const t = $derived(messages());
	let localTarget = $state('new');
	let localTitle = $state('');
	let localAuthor = $state('');
	let localDescription = $state('');
	let localFiles = $state.raw<File[]>([]);
	let localUploading = $state(false);
	let localError = $state<string | null>(null);
	let localUploadedId = $state<number | null>(null);
	let localFileInput = $state<HTMLInputElement | null>(null);
	let localFolderInput = $state<HTMLInputElement | null>(null);

	const selectedLocalTargetLabel = $derived(
		localTarget === 'new'
			? t.local.newPodcast
			: (localPodcasts.find((podcast) => String(podcast.id) === localTarget)?.title ??
				t.local.newPodcast)
	);

	function addLocalFiles(files: FileList | null) {
		if (!files || files.length === 0) return;
		localFiles = [...localFiles, ...Array.from(files)];
		localError = null;
	}

	async function uploadLocal() {
		if (localFiles.length === 0 || localUploading) return;
		localUploading = true;
		localError = null;
		try {
			const form = new FormData();
			if (localTarget === 'new') {
				if (localTitle.trim()) form.append('title', localTitle.trim());
				if (localAuthor.trim()) form.append('author', localAuthor.trim());
				if (localDescription.trim()) form.append('description', localDescription.trim());
			} else {
				form.append('podcast_id', localTarget);
			}
			for (const file of localFiles) form.append('files[]', file, file.name);
			const res = await apiRequest<LocalUploadResponse>('/api/v1/local/episodes', {
				method: 'POST',
				body: form
			});
			localUploadedId = res.podcast_id;
			localTarget = String(res.podcast_id);
			localTitle = '';
			localAuthor = '';
			localDescription = '';
			localFiles = [];
			if (localFileInput) localFileInput.value = '';
			if (localFolderInput) localFolderInput.value = '';
			toast(t.local.uploaded);
			await onUploaded();
		} catch (err) {
			localError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			toast.error(localError);
		} finally {
			localUploading = false;
		}
	}
</script>

<div class="flex flex-col gap-4">
	<p class="max-w-xl text-xs text-muted-foreground">{t.local.hint}</p>
	<form
		class="flex max-w-xl flex-col gap-3"
		onsubmit={(event) => {
			event.preventDefault();
			void uploadLocal();
		}}
	>
		<div class="flex flex-col gap-1 text-xs text-muted-foreground">
			<span>{t.local.addTo}</span>
			<Select.Root type="single" bind:value={localTarget}>
				<Select.Trigger class="w-full sm:w-64" aria-label={t.local.addTo}>
					{selectedLocalTargetLabel}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						<Select.Item value="new" label={t.local.newPodcast} />
						{#each localPodcasts as podcast (podcast.id)}
							<Select.Item value={String(podcast.id)} label={podcast.title} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		</div>
		{#if localTarget === 'new'}
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.local.title}
				<Input bind:value={localTitle} />
			</label>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.local.author}
				<Input bind:value={localAuthor} />
			</label>
			<label class="flex flex-col gap-1 text-xs text-muted-foreground">
				{t.local.description}
				<Textarea rows={3} bind:value={localDescription} />
			</label>
		{/if}
		<div class="flex flex-wrap items-center gap-2">
			<input
				bind:this={localFileInput}
				type="file"
				multiple
				accept="audio/*,video/mp4,video/webm,video/quicktime"
				class="hidden"
				onchange={(event) => addLocalFiles(event.currentTarget.files)}
			/>
			<Button type="button" size="sm" variant="outline" onclick={() => localFileInput?.click()}>
				{t.local.chooseFiles}
			</Button>
			<input
				bind:this={localFolderInput}
				type="file"
				multiple
				webkitdirectory={true}
				class="hidden"
				onchange={(event) => addLocalFiles(event.currentTarget.files)}
			/>
			<Button type="button" size="sm" variant="outline" onclick={() => localFolderInput?.click()}>
				{t.local.chooseFolder}
			</Button>
			{#if localFiles.length > 0}
				<span class="font-mono text-xs text-muted-foreground tabular-nums">
					{localFiles.length}
				</span>
			{/if}
		</div>
		{#if localFiles.length > 0}
			<ul class="max-h-40 overflow-y-auto rounded-md border border-border text-xs text-muted-foreground">
				{#each localFiles as file (file.name + file.size + file.lastModified)}
					<li class="truncate border-b border-border px-2 py-1 last:border-b-0">{file.name}</li>
				{/each}
			</ul>
		{:else}
			<p class="text-xs text-muted-foreground">{t.local.empty}</p>
		{/if}
		<div class="flex flex-wrap items-center gap-2">
			<Button type="submit" disabled={localFiles.length === 0 || localUploading}>
				{localUploading ? t.local.uploading : t.local.upload}
			</Button>
			{#if localUploadedId !== null}
				<Button
					size="sm"
					variant="secondary"
					href={withBase(`/podcasts/${localUploadedId}`)}
				>
					{t.podcasts.openShowPage}
				</Button>
			{/if}
		</div>
		{#if localError}
			<p class="text-sm text-destructive">{localError}</p>
		{/if}
	</form>
</div>
