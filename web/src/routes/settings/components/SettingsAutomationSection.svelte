<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Select from '$lib/components/ui/select';
	import { Switch } from '$lib/components/ui/switch';
	import ModelPicker from './ModelPicker.svelte';
	import SettingsFeatureStatusCard from './SettingsFeatureStatusCard.svelte';
	import { messages } from '$lib/i18n/index.svelte';

	export interface ServerSettingsForm {
		refresh_interval_minutes: number;
		auto_cleanup_days: number;
		keep_latest_per_podcast: number;
		delete_after_played: boolean;
		exclude_keywords: string;
		download_filename_template: string;
		webhook_enabled: boolean;
		webhook_url: string;
		webhook_secret: string;
		webhook_secret_set: boolean;
		webhook_payload_template: string;
		webhook_events: string[];
		apprise_urls: string[];
		smtp_enabled: boolean;
		smtp_host: string;
		smtp_port: number;
		smtp_username: string;
		smtp_password: string;
		smtp_password_set: boolean;
		smtp_from: string;
		app_public_url: string;
		transcription_provider: string;
		transcription_api_key: string;
		transcription_api_key_set: boolean;
		transcription_base_url: string;
		transcription_model: string;
		transcription_language: string;
		transcription_local_binary: string;
		transcription_local_model: string;
		embedding_provider: string;
		embedding_api_key: string;
		embedding_api_key_set: boolean;
		embedding_base_url: string;
		embedding_model: string;
		rag_provider: string;
		rag_api_key: string;
		rag_api_key_set: boolean;
		rag_base_url: string;
		rag_model: string;
	}

	export interface SemanticStatusSummary {
		vector_backend: string;
		chunk_count: number;
		indexed_episodes: number;
		needs_reindex: boolean;
		stale_chunks: number;
	}

	let {
		serverSettings = $bindable(),
		webhookClearSecret = $bindable(),
		smtpClearPassword = $bindable(),
		appriseUrlsText = $bindable(),
		transcriptionClearKey = $bindable(),
		embeddingClearKey = $bindable(),
		ragClearKey = $bindable(),
		transcriptionProviders,
		embeddingProviders,
		semanticStatus,
		testingWebhook,
		testingSmtp,
		testingTranscription,
		testingEmbedding,
		semanticBusy,
		savingServer,
		onSave,
		onTestWebhook,
		onTestSmtp,
		onTestTranscription,
		onTestEmbedding,
		onReindexSemantic
	}: {
		serverSettings: ServerSettingsForm;
		webhookClearSecret: boolean;
		smtpClearPassword: boolean;
		appriseUrlsText: string;
		transcriptionClearKey: boolean;
		embeddingClearKey: boolean;
		ragClearKey: boolean;
		transcriptionProviders: readonly string[];
		embeddingProviders: readonly string[];
		semanticStatus: SemanticStatusSummary | null;
		testingWebhook: boolean;
		testingSmtp: boolean;
		testingTranscription: boolean;
		testingEmbedding: boolean;
		semanticBusy: boolean;
		savingServer: boolean;
		onSave: (event: SubmitEvent) => void | Promise<void>;
		onTestWebhook: () => void | Promise<void>;
		onTestSmtp: () => void | Promise<void>;
		onTestTranscription: () => void | Promise<void>;
		onTestEmbedding: () => void | Promise<void>;
		onReindexSemantic: () => void | Promise<void>;
	} = $props();

	const t = $derived(messages());

	const allWebhookEvents = ['new_episode', 'feed_error', 'download_failed'] as const;

	function toggleWebhookEvent(eventName: string) {
		if (serverSettings.webhook_events.includes(eventName)) {
			serverSettings.webhook_events = serverSettings.webhook_events.filter((e) => e !== eventName);
		} else {
			serverSettings.webhook_events = [...serverSettings.webhook_events, eventName];
		}
	}
</script>

<section class="flex flex-col gap-4">
	<h2 class="text-base font-medium">{t.settings.sectionAutomation}</h2>
	<SettingsFeatureStatusCard />
	<form class="flex flex-col gap-4" onsubmit={onSave}>
		<div class="rounded-xl border border-border bg-card">
			<div class="border-b border-border px-4 py-3">
				<h3 class="text-sm font-medium">{t.settings.maintenance}</h3>
			</div>
			<div class="divide-y divide-border">
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.refreshInterval}</span>
					<Input
						type="number"
						min="15"
						max="1440"
						class="w-full font-mono tabular-nums sm:w-32"
						bind:value={serverSettings.refresh_interval_minutes}
					/>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.autoCleanupDays}</span>
					<Input
						type="number"
						min="0"
						max="3650"
						class="w-full font-mono tabular-nums sm:w-32"
						bind:value={serverSettings.auto_cleanup_days}
					/>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.keepLatest}</span>
					<Input
						type="number"
						min="0"
						max="500"
						class="w-full font-mono tabular-nums sm:w-32"
						bind:value={serverSettings.keep_latest_per_podcast}
					/>
				</div>
				<div class="flex items-center justify-between gap-4 px-4 py-3">
					<span class="text-sm font-medium">{t.settings.deleteAfterPlayed}</span>
					<Switch bind:checked={serverSettings.delete_after_played} />
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.excludeKeywords}</span>
					<Input
						class="w-full sm:w-80"
						bind:value={serverSettings.exclude_keywords}
						placeholder="trailer, 予告, 広告"
					/>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<div class="flex flex-col gap-0.5">
						<span class="text-sm font-medium">{t.settings.downloadFilenameTemplate}</span>
						<span class="font-mono text-xs text-muted-foreground">{'{podcast} {episode} {episode_id} {date} {year}'}</span>
					</div>
					<Input
						class="w-full font-mono sm:w-80"
						bind:value={serverSettings.download_filename_template}
						placeholder={'ep-{episode_id}'}
					/>
				</div>
			</div>
		</div>

		<div class="divide-y divide-border rounded-xl border border-border bg-card">
			<div class="flex items-center justify-between gap-4 px-4 py-3">
				<span class="text-sm font-medium">{t.settings.webhookEnabled}</span>
				<Switch bind:checked={serverSettings.webhook_enabled} />
			</div>
			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
				<span class="text-sm font-medium">{t.settings.webhookUrl}</span>
				<div class="flex w-full items-center gap-2 sm:w-96">
					<Input
						class="flex-1"
						bind:value={serverSettings.webhook_url}
						placeholder="https://ntfy.sh/your-topic"
					/>
					<Button
						type="button"
						variant="outline"
						class="shrink-0"
						disabled={testingWebhook}
						onclick={() => void onTestWebhook()}
					>
						{t.settings.testWebhook}
					</Button>
				</div>
			</div>
			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
				<span class="text-sm font-medium">Webhook Secret (HMAC-SHA256)</span>
				<div class="flex w-full items-center gap-2 sm:w-96">
					<Input
						type="password"
						autocomplete="off"
						bind:value={serverSettings.webhook_secret}
						placeholder={serverSettings.webhook_secret_set ? '•••••••• (set)' : 'Optional signing secret'}
					/>
					{#if serverSettings.webhook_secret_set}
						<Button
							type="button"
							variant={webhookClearSecret ? 'destructive' : 'outline'}
							class="shrink-0"
							onclick={() => (webhookClearSecret = !webhookClearSecret)}
						>
							Clear
						</Button>
					{/if}
				</div>
			</div>
			<div class="flex flex-col gap-2 px-4 py-3">
				<span class="text-sm font-medium">Webhook Events</span>
				<div class="flex flex-wrap gap-3 text-xs">
					{#each allWebhookEvents as ev (ev)}
						<label class="flex items-center gap-1.5">
							<input
								type="checkbox"
								checked={serverSettings.webhook_events.includes(ev)}
								onchange={() => toggleWebhookEvent(ev)}
							/>
							<span class="font-mono">{ev}</span>
						</label>
					{/each}
				</div>
			</div>
			<div class="flex flex-col gap-1.5 px-4 py-3">
				<span class="text-sm font-medium">Webhook Payload Template</span>
				<span class="font-mono text-[11px] text-muted-foreground">
					{'Optional JSON/text template using {{event}}, {{message}}, {{timestamp}}, {{source}}'}
				</span>
				<textarea
					rows="2"
					class="w-full rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
					bind:value={serverSettings.webhook_payload_template}
					placeholder={'{"event":"{{event}}","text":"{{message}}"}'}
				></textarea>
			</div>
			<div class="flex flex-col gap-1.5 px-4 py-3">
				<span class="text-sm font-medium">Apprise / Additional Webhook URLs</span>
				<span class="text-[11px] text-muted-foreground">One URL per line (Discord, Slack, ntfy, Gotify, Telegram).</span>
				<textarea
					rows="2"
					class="w-full rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
					bind:value={appriseUrlsText}
					placeholder="https://ntfy.sh/mion-alerts"
				></textarea>
			</div>
		</div>

		<div class="rounded-xl border border-border bg-card">
			<div class="flex items-center justify-between border-b border-border px-4 py-3">
				<h3 class="text-sm font-medium">SMTP Email (Password Reset &amp; Alerts)</h3>
				<Switch bind:checked={serverSettings.smtp_enabled} />
			</div>
			<div class="divide-y divide-border">
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">SMTP Host / Port</span>
					<div class="flex w-full items-center gap-2 sm:w-80">
						<Input class="flex-1" bind:value={serverSettings.smtp_host} placeholder="smtp.example.com" />
						<Input type="number" min="1" max="65535" class="w-24 font-mono" bind:value={serverSettings.smtp_port} />
					</div>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">SMTP Username</span>
					<Input class="w-full sm:w-80" bind:value={serverSettings.smtp_username} />
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">SMTP Password</span>
					<div class="flex w-full items-center gap-2 sm:w-80">
						<Input
							type="password"
							autocomplete="off"
							bind:value={serverSettings.smtp_password}
							placeholder={serverSettings.smtp_password_set ? '•••••••• (set)' : 'Optional SMTP password'}
						/>
						{#if serverSettings.smtp_password_set}
							<Button
								type="button"
								variant={smtpClearPassword ? 'destructive' : 'outline'}
								class="shrink-0"
								onclick={() => (smtpClearPassword = !smtpClearPassword)}
							>
								Clear
							</Button>
						{/if}
					</div>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">From Address</span>
					<Input class="w-full sm:w-80" bind:value={serverSettings.smtp_from} placeholder="mion@example.com" />
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">Public App URL</span>
					<Input class="w-full sm:w-80" bind:value={serverSettings.app_public_url} placeholder="https://mion.example.com" />
				</div>
			</div>
			<div class="flex justify-end border-t border-border px-4 py-3">
				<Button
					type="button"
					variant="outline"
					disabled={testingSmtp}
					onclick={() => void onTestSmtp()}
				>
					Test SMTP
				</Button>
			</div>
		</div>

		<div class="rounded-xl border border-border bg-card">
			<div class="border-b border-border px-4 py-3">
				<h3 class="text-sm font-medium">{t.settings.transcription}</h3>
			</div>
			<div class="divide-y divide-border">
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.transcriptionProvider}</span>
					<Select.Root
						type="single"
						value={serverSettings.transcription_provider || 'none'}
						onValueChange={(value) => {
							const next = String(value ?? 'none');
							serverSettings.transcription_provider = next === 'none' ? '' : next;
						}}
					>
						<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.transcriptionProvider}>
							{serverSettings.transcription_provider || t.settings.transcriptionDisabled}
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
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.transcriptionApiKey}</span>
					<div class="flex w-full items-center gap-2 sm:w-80">
						<Input
							type="password"
							autocomplete="off"
							bind:value={serverSettings.transcription_api_key}
							placeholder={serverSettings.transcription_api_key_set
								? t.settings.transcriptionApiKeySet
								: t.settings.transcriptionApiKeyPlaceholder}
						/>
						{#if serverSettings.transcription_api_key_set}
							<Button
								type="button"
								variant={transcriptionClearKey ? 'destructive' : 'outline'}
								class="shrink-0"
								onclick={() => (transcriptionClearKey = !transcriptionClearKey)}
							>
								{t.settings.transcriptionClearKey}
							</Button>
						{/if}
					</div>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.transcriptionBaseUrl}</span>
					<Input
						class="w-full sm:w-80"
						bind:value={serverSettings.transcription_base_url}
						placeholder="https://api.openai.com/v1"
					/>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.transcriptionModel}</span>
					<Input class="w-full sm:w-64" bind:value={serverSettings.transcription_model} />
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.transcriptionLanguage}</span>
					<Input class="w-full sm:w-32" bind:value={serverSettings.transcription_language} placeholder="ja" />
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.transcriptionLocalBinary}</span>
					<Input class="w-full sm:w-64" bind:value={serverSettings.transcription_local_binary} placeholder="whisper-cli" />
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.transcriptionLocalModel}</span>
					<Input
						class="w-full sm:w-80"
						bind:value={serverSettings.transcription_local_model}
						placeholder="/models/ggml-large-v3-turbo.bin"
					/>
				</div>
			</div>
			<div class="flex justify-end border-t border-border px-4 py-3">
				<Button
					type="button"
					variant="outline"
					disabled={testingTranscription}
					onclick={() => void onTestTranscription()}
				>
					{t.settings.testTranscription}
				</Button>
			</div>
		</div>

		<div class="rounded-xl border border-border bg-card">
			<div class="border-b border-border px-4 py-3">
				<h3 class="text-sm font-medium">{t.settings.embeddingTitle}</h3>
			</div>
			<div class="divide-y divide-border">
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.embeddingProvider}</span>
					<Select.Root
						type="single"
						value={serverSettings.embedding_provider || 'none'}
						onValueChange={(value) => {
							const next = String(value ?? 'none');
							serverSettings.embedding_provider = next === 'none' ? '' : next;
						}}
					>
						<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.embeddingProvider}>
							{serverSettings.embedding_provider || t.settings.embeddingDisabled}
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
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.embeddingApiKey}</span>
					<div class="flex w-full items-center gap-2 sm:w-80">
						<Input
							type="password"
							autocomplete="off"
							bind:value={serverSettings.embedding_api_key}
							placeholder={serverSettings.embedding_api_key_set
								? t.settings.embeddingApiKeySet
								: t.settings.embeddingApiKeyPlaceholder}
						/>
						{#if serverSettings.embedding_api_key_set}
							<Button
								type="button"
								variant={embeddingClearKey ? 'destructive' : 'outline'}
								class="shrink-0"
								onclick={() => (embeddingClearKey = !embeddingClearKey)}
							>
								{t.settings.embeddingClearKey}
							</Button>
						{/if}
					</div>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.embeddingBaseUrl}</span>
					<Input
						class="w-full sm:w-80"
						bind:value={serverSettings.embedding_base_url}
						placeholder="https://api.openai.com/v1"
					/>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.embeddingModel}</span>
					<Input
						class="w-full sm:w-64"
						bind:value={serverSettings.embedding_model}
						placeholder="text-embedding-3-small"
					/>
				</div>
			</div>
			<div class="flex flex-col gap-3 border-t border-border px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
				{#if semanticStatus}
					<div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
						<span>{t.settings.semanticIndex}</span>
						<span class="font-mono tabular-nums">{semanticStatus.vector_backend}</span>
						<span class="font-mono tabular-nums">
							{t.settings.semanticChunks}: {semanticStatus.chunk_count}
						</span>
						<span class="font-mono tabular-nums">
							{t.settings.semanticEpisodes}: {semanticStatus.indexed_episodes}
						</span>
						{#if semanticStatus.needs_reindex}
							<span class="text-destructive">
								{t.settings.semanticNeedsReindex} ({semanticStatus.stale_chunks})
							</span>
						{:else}
							<span>{t.settings.semanticUpToDate}</span>
						{/if}
					</div>
				{/if}
				<div class="flex flex-wrap items-center justify-end gap-2">
					<Button
						type="button"
						variant="outline"
						disabled={testingEmbedding}
						onclick={() => void onTestEmbedding()}
					>
						{t.settings.testEmbedding}
					</Button>
					<Button
						type="button"
						variant="outline"
						disabled={semanticBusy}
						onclick={() => void onReindexSemantic()}
					>
						{t.settings.semanticReindex}
					</Button>
				</div>
			</div>
		</div>

		<div class="rounded-xl border border-border bg-card">
			<div class="border-b border-border px-4 py-3">
				<h3 class="text-sm font-medium">{t.settings.ragTitle}</h3>
			</div>
			<div class="divide-y divide-border">
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.ragProvider}</span>
					<Select.Root
						type="single"
						value={serverSettings.rag_provider || 'none'}
						onValueChange={(value) => {
							const next = String(value ?? 'none');
							serverSettings.rag_provider = next === 'none' ? '' : next;
						}}
					>
						<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.ragProvider}>
							{serverSettings.rag_provider || t.settings.embeddingDisabled}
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
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.ragApiKey}</span>
					<div class="flex w-full items-center gap-2 sm:w-80">
						<Input
							type="password"
							autocomplete="off"
							bind:value={serverSettings.rag_api_key}
							placeholder={serverSettings.rag_api_key_set
								? t.settings.ragApiKeySet
								: t.settings.ragApiKeyPlaceholder}
						/>
						{#if serverSettings.rag_api_key_set}
							<Button
								type="button"
								variant={ragClearKey ? 'destructive' : 'outline'}
								class="shrink-0"
								onclick={() => (ragClearKey = !ragClearKey)}
							>
								{t.settings.ragClearKey}
							</Button>
						{/if}
					</div>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.ragBaseUrl}</span>
					<Input
						class="w-full sm:w-80"
						bind:value={serverSettings.rag_base_url}
						placeholder="https://api.openai.com/v1"
					/>
				</div>
				<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
					<span class="text-sm font-medium">{t.settings.ragModel}</span>
					<ModelPicker
						kind="rag"
						bind:value={serverSettings.rag_model}
						placeholder="gpt-4o-mini"
					/>
				</div>
			</div>
		</div>

		<div class="flex justify-end">
			<Button type="submit" disabled={savingServer}>{t.common.save}</Button>
		</div>
	</form>
</section>
