<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { Input } from '$lib/components/ui/input';
	import * as Select from '$lib/components/ui/select';
	import { Separator } from '$lib/components/ui/separator';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';
	import { transcriptionProviders } from '../../settings-types';

	const t = $derived(messages());
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="px-4 py-4">
		<Card.Title>{t.settings.transcription}</Card.Title>
	</Card.Header>
	<Separator />
	<Card.Content class="divide-y divide-border py-0">
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.transcriptionProvider}</span>
			<Select.Root
				type="single"
				value={serverSettings.settings.transcription_provider || 'none'}
				onValueChange={(value) => {
					const next = String(value ?? 'none');
					serverSettings.settings.transcription_provider = next === 'none' ? '' : next;
				}}
			>
				<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.transcriptionProvider}>
					{serverSettings.settings.transcription_provider || t.settings.transcriptionDisabled}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						<Select.Item value="none" label={t.settings.transcriptionDisabled} />
						{#each transcriptionProviders as provider (provider)}
							<Select.Item value={provider} label={provider} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.transcriptionApiKey}</span>
			<div class="flex w-full items-center gap-2 sm:w-80">
				<Input
					type="password"
					autocomplete="off"
					bind:value={serverSettings.settings.transcription_api_key}
					placeholder={serverSettings.settings.transcription_api_key_set
						? t.settings.transcriptionApiKeySet
						: t.settings.transcriptionApiKeyPlaceholder}
				/>
				{#if serverSettings.settings.transcription_api_key_set}
					<Button
						type="button"
						size="sm"
						variant={serverSettings.transcriptionClearKey ? 'destructive' : 'outline'}
						class="shrink-0"
						onclick={() =>
							(serverSettings.transcriptionClearKey = !serverSettings.transcriptionClearKey)}
					>
						{t.settings.transcriptionClearKey}
					</Button>
				{/if}
			</div>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.transcriptionBaseUrl}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.transcription_base_url}
				placeholder="https://api.openai.com/v1"
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.transcriptionModel}</span>
			<Input class="w-full sm:w-64" bind:value={serverSettings.settings.transcription_model} />
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.transcriptionLanguage}</span>
			<Input
				class="w-full sm:w-32"
				bind:value={serverSettings.settings.transcription_language}
				placeholder="ja"
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.transcriptionLocalBinary}</span>
			<Input
				class="w-full sm:w-64"
				bind:value={serverSettings.settings.transcription_local_binary}
				placeholder="whisper-cli"
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.transcriptionLocalModel}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.transcription_local_model}
				placeholder="/models/ggml-large-v3-turbo.bin"
			/>
		</div>
	</Card.Content>
	<Card.Footer class="justify-end">
		<Button
			type="button"
			size="sm"
			variant="outline"
			disabled={serverSettings.testingTranscription}
			onclick={() => void serverSettings.testTranscription()}
		>
			{t.settings.testTranscription}
		</Button>
	</Card.Footer>
</Card.Root>
