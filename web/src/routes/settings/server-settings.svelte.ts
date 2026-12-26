import { toast } from 'svelte-sonner';
import { ApiClientError, apiRequest, type SemanticStatus } from '$lib/api/client.svelte';
import { messages, translateError } from '$lib/i18n/index.svelte';
import { defaultServerSettings, type ServerSettingsForm } from './settings-types';

class ServerSettingsState {
	settings = $state<ServerSettingsForm>(defaultServerSettings());
	saving = $state(false);
	testingWebhook = $state(false);
	testingSmtp = $state(false);
	testingTranscription = $state(false);
	testingEmbedding = $state(false);
	webhookClearSecret = $state(false);
	smtpClearPassword = $state(false);
	appriseUrlsText = $state('');
	transcriptionClearKey = $state(false);
	embeddingClearKey = $state(false);
	ragClearKey = $state(false);
	semanticStatus = $state<SemanticStatus | null>(null);
	semanticBusy = $state(false);
	lastSavedAt = $state<number | null>(null);

	async loadAccountData() {
		try {
			this.settings = await apiRequest<ServerSettingsForm>('/api/v1/settings/server');
			this.appriseUrlsText = (this.settings.apprise_urls ?? []).join('\n');
			await this.loadSemanticStatus();
		} catch {
			// ignore when not authorized or offline
		}
	}

	async loadSemanticStatus() {
		try {
			this.semanticStatus = await apiRequest<SemanticStatus>('/api/v1/semantic/status');
		} catch {
			// keep the last known status
		}
	}

	async save(event: SubmitEvent) {
		event.preventDefault();
		this.saving = true;
		try {
			const payload: Record<string, unknown> = {
				...this.settings,
				apprise_urls: this.appriseUrlsText
					.split('\n')
					.map((line) => line.trim())
					.filter((line) => line.length > 0)
			};
			this.applySecretFields(payload);
			this.settings = await apiRequest<ServerSettingsForm>('/api/v1/settings/server', {
				method: 'PATCH',
				body: JSON.stringify(payload)
			});
			this.appriseUrlsText = (this.settings.apprise_urls ?? []).join('\n');
			this.webhookClearSecret = false;
			this.smtpClearPassword = false;
			this.transcriptionClearKey = false;
			this.embeddingClearKey = false;
			this.ragClearKey = false;
			this.lastSavedAt = Date.now();
			toast(messages().podcasts.saved);
			await this.loadSemanticStatus();
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : messages().errors.NETWORK_ERROR
			);
		} finally {
			this.saving = false;
		}
	}

	private applySecretFields(payload: Record<string, unknown>) {
		delete payload.webhook_secret_set;
		if (this.webhookClearSecret) payload.webhook_secret = '';
		else if (!this.settings.webhook_secret) delete payload.webhook_secret;

		delete payload.smtp_password_set;
		if (this.smtpClearPassword) payload.smtp_password = '';
		else if (!this.settings.smtp_password) delete payload.smtp_password;

		delete payload.transcription_api_key_set;
		if (this.transcriptionClearKey) payload.transcription_api_key = '';
		else if (!this.settings.transcription_api_key) delete payload.transcription_api_key;

		delete payload.embedding_api_key_set;
		if (this.embeddingClearKey) payload.embedding_api_key = '';
		else if (!this.settings.embedding_api_key) delete payload.embedding_api_key;

		delete payload.rag_api_key_set;
		if (this.ragClearKey) payload.rag_api_key = '';
		else if (!this.settings.rag_api_key) delete payload.rag_api_key;
	}

	async testWebhook() {
		this.testingWebhook = true;
		try {
			await apiRequest('/api/v1/settings/webhook/test', {
				method: 'POST',
				body: JSON.stringify({ url: this.settings.webhook_url })
			});
			toast(messages().settings.webhookTestSucceeded);
		} catch (err) {
			this.showError(err);
		} finally {
			this.testingWebhook = false;
		}
	}

	async testSmtp() {
		this.testingSmtp = true;
		try {
			await apiRequest('/api/v1/settings/smtp/test', { method: 'POST', body: JSON.stringify({}) });
			toast(messages().settings.smtpTestSucceeded);
		} catch (err) {
			this.showError(err);
		} finally {
			this.testingSmtp = false;
		}
	}

	async testTranscription() {
		this.testingTranscription = true;
		try {
			await apiRequest('/api/v1/settings/transcription/test', { method: 'POST' });
			toast(messages().settings.transcriptionTestSucceeded);
		} catch (err) {
			this.showError(err);
		} finally {
			this.testingTranscription = false;
		}
	}

	async testEmbedding() {
		this.testingEmbedding = true;
		try {
			await apiRequest('/api/v1/settings/embedding/test', { method: 'POST' });
			toast(messages().settings.embeddingTestSucceeded);
			await this.loadSemanticStatus();
		} catch (err) {
			this.showError(err);
		} finally {
			this.testingEmbedding = false;
		}
	}

	async reindexSemantic() {
		this.semanticBusy = true;
		try {
			await apiRequest('/api/v1/semantic/reindex', { method: 'POST' });
			toast(messages().settings.semanticReindexDone);
			await this.loadSemanticStatus();
		} catch (err) {
			this.showError(err);
		} finally {
			this.semanticBusy = false;
		}
	}

	private showError(err: unknown) {
		toast.error(
			err instanceof ApiClientError ? translateError(err.code) : messages().errors.NETWORK_ERROR
		);
	}
}

export const serverSettings = new ServerSettingsState();
