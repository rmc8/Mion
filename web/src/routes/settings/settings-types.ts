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

export const embeddingProviders = [
	'openai',
	'openrouter',
	'mistral',
	'together',
	'fireworks',
	'voyage',
	'jina',
	'openai_compatible',
	'opencodego',
	'bifrost',
	'ollama'
] as const;

export const transcriptionProviders = [
	'openai',
	'groq',
	'google',
	'openrouter',
	'bifrost',
	'opencodego',
	'openai_compatible',
	'ollama',
	'deepgram',
	'assemblyai',
	'elevenlabs',
	'mistral',
	'together',
	'fireworks',
	'azure_openai',
	'local'
] as const;

export function defaultServerSettings(): ServerSettingsForm {
	return {
		refresh_interval_minutes: 60,
		auto_cleanup_days: 0,
		keep_latest_per_podcast: 0,
		delete_after_played: false,
		exclude_keywords: '',
		download_filename_template: 'ep-{episode_id}',
		webhook_enabled: false,
		webhook_url: '',
		webhook_secret: '',
		webhook_secret_set: false,
		webhook_payload_template: '',
		webhook_events: ['new_episode', 'feed_error', 'download_failed'],
		apprise_urls: [],
		smtp_enabled: false,
		smtp_host: '',
		smtp_port: 587,
		smtp_username: '',
		smtp_password: '',
		smtp_password_set: false,
		smtp_from: '',
		app_public_url: '',
		transcription_provider: '',
		transcription_api_key: '',
		transcription_api_key_set: false,
		transcription_base_url: '',
		transcription_model: '',
		transcription_language: '',
		transcription_local_binary: '',
		transcription_local_model: '',
		embedding_provider: '',
		embedding_api_key: '',
		embedding_api_key_set: false,
		embedding_base_url: '',
		embedding_model: '',
		rag_provider: '',
		rag_api_key: '',
		rag_api_key_set: false,
		rag_base_url: '',
		rag_model: ''
	};
}
