<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Spinner } from '$lib/components/ui/spinner';
	import * as Popover from '$lib/components/ui/popover';
	import { ApiClientError, apiRequest } from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { cn } from '$lib/utils';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';

	let {
		kind,
		value = $bindable(''),
		placeholder = ''
	}: {
		kind: 'rag' | 'embedding' | 'transcription';
		value: string;
		placeholder?: string;
	} = $props();

	const t = $derived(messages());
	let open = $state(false);
	let loading = $state(false);
	let filter = $state('');
	let models = $state.raw<string[]>([]);

	const filtered = $derived(
		filter.trim()
			? models.filter((m) => m.toLowerCase().includes(filter.trim().toLowerCase()))
			: models
	);

	async function fetchModels() {
		loading = true;
		try {
			const res = await apiRequest<{ models: string[] }>(`/api/v1/settings/models?kind=${kind}`);
			models = res.models ?? [];
			filter = '';
			open = true;
			if (models.length === 0) {
				toast(t.settings.noModelsReturned);
			}
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : t.settings.failedToFetchModels
			);
		} finally {
			loading = false;
		}
	}

	function selectModel(model: string) {
		value = model;
		open = false;
	}
</script>

<div class="flex w-full items-center gap-2 sm:w-80">
	<Input class="min-w-0 flex-1" bind:value {placeholder} />
	<Popover.Root bind:open>
		<Popover.Trigger>
			{#snippet child({ props })}
				<Button
					{...props}
					type="button"
					variant="outline"
					size="icon"
					disabled={loading}
					aria-label={t.settings.fetchModels}
					title={t.settings.fetchModels}
					onclick={() => void fetchModels()}
				>
					{#if loading}
						<Spinner />
					{:else}
						<RefreshCwIcon />
					{/if}
				</Button>
			{/snippet}
		</Popover.Trigger>
		<Popover.Content align="end" class="w-80 p-2">
			<div class="flex flex-col gap-2">
				<Input
					bind:value={filter}
					placeholder={t.settings.filterModels}
					class="h-8 text-xs"
				/>
				{#if filtered.length === 0}
					<p class="px-2 py-3 text-center text-xs text-muted-foreground">{t.settings.noMatchingModels}</p>
				{:else}
					<ul class="max-h-60 overflow-y-auto">
						{#each filtered as model (model)}
							<li>
								<button
									type="button"
									class={cn(
										'w-full truncate rounded-sm px-2 py-1.5 text-start font-mono text-xs transition-colors hover:bg-accent hover:text-accent-foreground',
										model === value && 'bg-accent font-medium'
									)}
									onclick={() => selectModel(model)}
								>
									{model}
								</button>
							</li>
						{/each}
					</ul>
				{/if}
			</div>
		</Popover.Content>
	</Popover.Root>
</div>
