<script lang="ts">
	import * as Card from '$lib/components/ui/card';
	import { Input } from '$lib/components/ui/input';
	import { Button } from '$lib/components/ui/button';
	import * as Select from '$lib/components/ui/select';
	import { Separator } from '$lib/components/ui/separator';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';
	import { embeddingProviders } from '../../settings-types';
	import ModelPicker from '../ModelPicker.svelte';

	const t = $derived(messages());
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="px-4 py-4">
		<Card.Title>{t.settings.ragTitle}</Card.Title>
	</Card.Header>
	<Separator />
	<Card.Content class="divide-y divide-border py-0">
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.ragProvider}</span>
			<Select.Root
				type="single"
				value={serverSettings.settings.rag_provider || 'none'}
				onValueChange={(value) => {
					const next = String(value ?? 'none');
					serverSettings.settings.rag_provider = next === 'none' ? '' : next;
				}}
			>
				<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.ragProvider}>
					{serverSettings.settings.rag_provider || t.settings.embeddingDisabled}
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
			<span class="text-sm font-medium">{t.settings.ragApiKey}</span>
			<div class="flex w-full items-center gap-2 sm:w-80">
				<Input
					type="password"
					autocomplete="off"
					bind:value={serverSettings.settings.rag_api_key}
					placeholder={serverSettings.settings.rag_api_key_set
						? t.settings.ragApiKeySet
						: t.settings.ragApiKeyPlaceholder}
				/>
				{#if serverSettings.settings.rag_api_key_set}
					<Button
						type="button"
						size="sm"
						variant={serverSettings.ragClearKey ? 'destructive' : 'outline'}
						class="shrink-0"
						onclick={() => (serverSettings.ragClearKey = !serverSettings.ragClearKey)}
					>
						{t.settings.ragClearKey}
					</Button>
				{/if}
			</div>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.ragBaseUrl}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.rag_base_url}
				placeholder="https://api.openai.com/v1"
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.ragModel}</span>
			<ModelPicker
				kind="rag"
				bind:value={serverSettings.settings.rag_model}
				placeholder="gpt-4o-mini"
			/>
		</div>
	</Card.Content>
</Card.Root>
