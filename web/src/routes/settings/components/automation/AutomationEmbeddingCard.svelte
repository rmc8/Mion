<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { Input } from '$lib/components/ui/input';
	import * as Select from '$lib/components/ui/select';
	import { Separator } from '$lib/components/ui/separator';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';
	import { embeddingProviders } from '../../settings-types';

	const t = $derived(messages());
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="px-4 py-4">
		<Card.Title>{t.settings.embeddingTitle}</Card.Title>
	</Card.Header>
	<Separator />
	<Card.Content class="divide-y divide-border py-0">
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.embeddingProvider}</span>
			<Select.Root
				type="single"
				value={serverSettings.settings.embedding_provider || 'none'}
				onValueChange={(value) => {
					const next = String(value ?? 'none');
					serverSettings.settings.embedding_provider = next === 'none' ? '' : next;
				}}
			>
				<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.embeddingProvider}>
					{serverSettings.settings.embedding_provider || t.settings.embeddingDisabled}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						<Select.Item value="none" label={t.settings.embeddingDisabled} />
						{#each embeddingProviders as provider (provider)}
							<Select.Item value={provider} label={provider} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.embeddingApiKey}</span>
			<div class="flex w-full items-center gap-2 sm:w-80">
				<Input
					type="password"
					autocomplete="off"
					bind:value={serverSettings.settings.embedding_api_key}
					placeholder={serverSettings.settings.embedding_api_key_set
						? t.settings.embeddingApiKeySet
						: t.settings.embeddingApiKeyPlaceholder}
				/>
				{#if serverSettings.settings.embedding_api_key_set}
					<Button
						type="button"
						size="sm"
						variant={serverSettings.embeddingClearKey ? 'destructive' : 'outline'}
						class="shrink-0"
						onclick={() => (serverSettings.embeddingClearKey = !serverSettings.embeddingClearKey)}
					>
						{t.settings.embeddingClearKey}
					</Button>
				{/if}
			</div>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.embeddingBaseUrl}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.embedding_base_url}
				placeholder="https://api.openai.com/v1"
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.embeddingModel}</span>
			<Input
				class="w-full sm:w-64"
				bind:value={serverSettings.settings.embedding_model}
				placeholder="text-embedding-3-small"
			/>
		</div>
	</Card.Content>
	<Card.Footer class="flex-col items-stretch gap-3 sm:flex-row sm:items-center sm:justify-between">
		{#if serverSettings.semanticStatus}
			<div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
				<span>{t.settings.semanticIndex}</span>
				<span class="font-mono tabular-nums">{serverSettings.semanticStatus.vector_backend}</span>
				<span class="font-mono tabular-nums">
					{t.settings.semanticChunks}: {serverSettings.semanticStatus.chunk_count}
				</span>
				<span class="font-mono tabular-nums">
					{t.settings.semanticEpisodes}: {serverSettings.semanticStatus.indexed_episodes}
				</span>
				{#if serverSettings.semanticStatus.needs_reindex}
					<span class="text-destructive">
						{t.settings.semanticNeedsReindex} ({serverSettings.semanticStatus.stale_chunks})
					</span>
				{:else}
					<span>{t.settings.semanticUpToDate}</span>
				{/if}
			</div>
		{/if}
		<div class="flex flex-wrap items-center justify-end gap-2 sm:ms-auto">
			<Button
				type="button"
				size="sm"
				variant="outline"
				disabled={serverSettings.testingEmbedding}
				onclick={() => void serverSettings.testEmbedding()}
			>
				{t.settings.testEmbedding}
			</Button>
			<Button
				type="button"
				size="sm"
				variant="outline"
				disabled={serverSettings.semanticBusy}
				onclick={() => void serverSettings.reindexSemantic()}
			>
				{t.settings.semanticReindex}
			</Button>
		</div>
	</Card.Footer>
</Card.Root>
