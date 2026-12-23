import { withBase } from './base';

const TOKEN_STORAGE_KEY = 'mion-api-key';
export const SESSION_TOKEN = 'session';

export function usesApiKeyHeader(token: string | null): token is string {
	return Boolean(token && token !== SESSION_TOKEN);
}

export interface User {
	id: number;
	name: string;
	email: string;
	role: string;
	avatar?: string | null;
}

export interface SemanticStatus {
	vector_backend: string;
	embedding_configured: boolean;
	embedding_provider: string | null;
	embedding_model: string | null;
	expected_model: string | null;
	rag_configured: boolean;
	rag_model: string | null;
	chunk_count: number;
	indexed_episodes: number;
	stale_chunks: number;
	needs_reindex: boolean;
}

export interface ApiKeyInfo {
	id: number;
	name: string;
	key_prefix: string;
	last_used_at: string | null;
	revoked_at: string | null;
	created_at: string;
}

export interface Tag {
	id: number;
	name: string;
}

export interface PodcastSetting {
	auto_download: boolean;
	auto_queue_mode: 'none' | 'play_next' | 'append';
	auto_cleanup_days: number | null;
	keep_latest: number | null;
	min_duration_seconds: number | null;
	max_duration_seconds: number | null;
	exclude_keywords: string | null;
	playback_speed: number;
	skip_intro_seconds: number;
	skip_outro_seconds: number;
	resume_rewind_seconds: number;
}

export interface PodcastDetailResponse {
	podcast: Podcast;
	settings: PodcastSetting;
	is_favorited?: boolean;
}

export interface PodcastPerson {
	name: string;
	role: string | null;
	group: string | null;
	img: string | null;
	href: string | null;
}

export interface PodcastFunding {
	url: string;
	message: string | null;
}

export interface PodcastValueRecipient {
	name: string | null;
	type: string | null;
	address: string | null;
	split: number | null;
	custom_key: string | null;
	custom_value: string | null;
}

export interface PodcastValue {
	type: string | null;
	method: string | null;
	suggested: string | null;
	recipients: PodcastValueRecipient[];
}

export interface PodcastLiveItem {
	guid: string;
	title: string | null;
	status: string | null;
	start: string | null;
	end: string | null;
	content_link: string | null;
	image: string | null;
	description: string | null;
}

export interface Podcast {
	id: number;
	rss_url: string;
	title: string;
	author: string | null;
	description_plain: string | null;
	categories: string[];
	tags: Tag[];
	is_favorited?: boolean;
	is_shared?: boolean;
	subscribed?: boolean;
	is_local?: boolean;
	image_url: string | null;
	persons?: PodcastPerson[];
	funding?: PodcastFunding[];
	value?: PodcastValue | null;
	live_items?: PodcastLiveItem[];
	consecutive_failures: number;
	last_error: string | null;
	last_fetched_at: string | null;
}

export interface EpisodeSoundbite {
	start_time: number;
	duration: number;
	title: string | null;
}

export interface EpisodeBookmark {
	id: number;
	episode_id: number;
	position_seconds: number;
	note: string | null;
	created_at: number;
	updated_at: number;
}

export interface BookmarkWithEpisode extends EpisodeBookmark {
	episode: Episode;
}

export interface PersonFollow {
	id: number;
	key: string;
	name: string;
	role: string | null;
	group: string | null;
	href: string | null;
	img: string | null;
}

export interface PersonSuggestion {
	key: string;
	name: string;
	role: string | null;
	group: string | null;
	href: string | null;
	img: string | null;
}

export interface PersonFollowDetailResponse {
	follow: PersonFollow;
	podcasts: { id: number; title: string; image_url: string | null }[];
	episodes: {
		id: number;
		title: string;
		podcast_id: number;
		podcast_title: string | null;
		image_url: string | null;
		duration_seconds: number | null;
		published_at: string | null;
	}[];
}

export interface LocalUploadResponse {
	podcast_id: number;
	podcast: { id: number; title: string; is_local: boolean; created: boolean };
	episodes: {
		id: number;
		title: string;
		filename: string;
		artist: string | null;
		size_bytes: number;
		mime_type: string;
	}[];
	skipped: string[];
}

export interface CastSessionResponse {
	episode_id: number;
	token: string;
	media_url: string;
	content_type: string;
	title: string;
	subtitle: string | null;
	artwork_url: string | null;
	duration_seconds: number | null;
	position_seconds: number;
}

export interface Episode {
	id: number;
	podcast_id: number;
	podcast_title?: string | null;
	podcast_speed?: number | null;
	guid: string;
	title: string;
	description?: string | null;
	description_plain: string | null;
	audio_url: string;
	media_type: string | null;
	file_size_bytes?: number | null;
	duration_seconds: number | null;
	episode_number?: number | null;
	season_number?: number | null;
	image_url: string | null;
	chapters_url?: string | null;
	chapters_type?: string | null;
	soundbites?: EpisodeSoundbite[];
	persons?: PodcastPerson[];
	source_filename?: string | null;
	transcript_url?: string | null;
	transcript_type?: string | null;
	transcript_language?: string | null;
	is_favorited?: boolean;
	position_seconds?: number;
	completed?: boolean;
	published_at: string | null;
}

export interface PodcastSearchResult {
	id: number | null;
	title: string;
	author: string | null;
	rss_url: string;
	image_url: string | null;
	genre: string | null;
	country: string | null;
	episode_count: number | null;
}

export interface PodcastSearchResponse {
	results: PodcastSearchResult[];
	page: number;
	page_size: number;
	has_more: boolean;
}

export interface PodcastChartItem {
	rank: number;
	id: string;
	title: string;
	author: string | null;
	rss_url: string | null;
	image_url: string | null;
	genre: string | null;
	episode_count: number | null;
	apple_url: string | null;
}

export interface PodcastChartsResponse {
	country: string;
	results: PodcastChartItem[];
}

export interface PodcastPreviewResponse {
	rss_url: string;
	title: string;
	author: string | null;
	description_plain: string | null;
	categories: string[];
	image_url: string | null;
	website_url: string | null;
	episode_count: number;
	episodes: {
		title: string;
		duration_seconds: number | null;
		published_at: string | null;
	}[];
}

export interface ChapterItem {
	start_time: number;
	title: string;
	img: string | null;
	url: string | null;
}

export interface ChaptersResponse {
	chapters: ChapterItem[];
	custom?: boolean;
}

export interface TranscriptSegment {
	start_time: number;
	end_time?: number | null;
	text: string;
}

export interface EpisodeTranscript {
	episode_id: number;
	source: string;
	provider: string | null;
	language: string | null;
	content: string;
	segments: TranscriptSegment[];
	updated_at?: string;
}

export interface TranscriptResponse {
	transcript: EpisodeTranscript | null;
}

export interface SkipSegment {
	start_time: number;
	end_time: number;
	category: string;
	title: string;
}

export interface SkipSegmentsResponse {
	segments: SkipSegment[];
}

export interface TranscriptSearchResult {
	episode_id: number;
	podcast_id: number;
	podcast_title: string | null;
	episode_title: string;
	image_url: string | null;
	published_at: string | null;
	snippet: string;
	start_time: number;
	end_time?: number | null;
	score?: number;
	source?: string;
}

export interface SemanticSearchResponse {
	results: TranscriptSearchResult[];
	total: number;
	total_is_exact?: boolean;
	mode_used: string;
	semantic_available: boolean;
	warning: string | null;
	vector_backend: string;
}

export interface SemanticCitation {
	index: number;
	episode_id: number;
	podcast_title: string;
	episode_title: string;
	image_url: string | null;
	published_at: string | null;
	start_time: number;
	snippet: string;
	source?: string;
}

export interface SemanticAskResponse {
	answer: string;
	citations: SemanticCitation[];
	model: string;
	notice?: string;
	semantic_available?: boolean;
	warning?: string | null;
}

export interface LibrarySearchPodcast {
	id: number;
	title: string;
	author: string | null;
	image_url: string | null;
	description_plain: string | null;
}

export interface LibrarySearchEpisode {
	id: number;
	podcast_id: number;
	podcast_title: string | null;
	title: string;
	image_url: string | null;
	published_at: string | null;
	duration_seconds: number | null;
	description_plain: string | null;
}

export interface SavedSearch {
	id: number;
	name: string;
	term: string;
}

export interface SmartPlaylistFilters {
	query?: string | null;
	query_is_regex?: boolean;
	podcast_ids?: number[];
	tag_ids?: number[];
	status?: 'unplayed' | 'in_progress' | 'completed' | null;
	favorite?: boolean;
	followed_hosts?: boolean;
	min_duration_seconds?: number | null;
	max_duration_seconds?: number | null;
	published_after?: string | null;
	published_before?: string | null;
	sort?: 'newest' | 'oldest' | 'longest' | 'shortest' | 'title' | null;
}

export interface SmartPlaylist {
	id: number;
	name: string;
	filters: SmartPlaylistFilters;
}

export interface SmartPlaylistEpisodesResponse {
	items: Episode[];
	total: number;
}

export interface LibrarySearchResponse {
	podcasts: LibrarySearchPodcast[];
	episodes: LibrarySearchEpisode[];
}

export interface QueueItemView {
	id: number;
	position: number;
	episode: Episode;
	playback_position_seconds: number;
	remaining_seconds: number;
}

export interface QueueResponse {
	items: QueueItemView[];
	total_remaining_seconds: number;
}

export interface Playlist {
	id: number;
	name: string;
	description: string | null;
}

export interface PlaylistDetailItem {
	id: number;
	playlist_id: number;
	episode_id: number;
	position: number;
	episode?: Episode;
}

export interface PlaylistDetailResponse {
	playlist: Playlist;
	items: PlaylistDetailItem[];
}

export interface DownloadJob {
	id: number;
	episode_id: number;
	title: string;
	status: 'running' | 'completed' | 'failed';
	received_bytes: number;
	total_bytes: number;
	error: string | null;
	created_at: number;
	updated_at: number;
}

export interface InboxResponse {
	items: (Episode & { completed?: boolean; position_seconds?: number; archived_at?: number | null })[];
	total: number;
}

export interface HistoryItem {
	id: number;
	episode_id: number;
	episode_title: string | null;
	podcast_id: number;
	podcast_title: string | null;
	image_url: string | null;
	media_kind: string;
	client: string;
	delta_seconds: number;
	duration_seconds: number | null;
	listened_at: number;
}

export interface HistoryResponse {
	items: HistoryItem[];
	total: number;
}

export interface FavoriteCategory {
	id: number;
	name: string;
	podcast_ids: number[];
	episode_ids: number[];
	item_count: number;
}

export interface EpisodeShare {
	id: number;
	episode_id: number;
	token: string;
	share_path: string;
	expires_at: number | null;
}

export interface SharedEpisode {
	episode_id: number;
	title: string;
	podcast_title: string | null;
	description_plain: string | null;
	image_url: string | null;
	duration_seconds: number | null;
	published_at: number | null;
	media_path: string;
	expires_at: number | null;
}

export interface StatsOverview {
	scope?: 'all' | 'year';
	total_seconds: number;
	session_count: number;
	avg_session_seconds: number;
	speed_saved_seconds: number;
	skip_saved_seconds: number;
	current_week_seconds: number;
	current_week_sessions: number;
	current_week_days: { date: string; seconds: number; sessions: number; is_today: boolean }[];
	year_review: {
		year: number;
		available_years: number[];
		seconds: number;
		sessions?: number;
		active_days: number;
		longest_streak: number;
		best_month: number | null;
		best_weekday?: number | null;
		peak_hour?: number | null;
		unique_podcasts?: number;
		speed_saved_seconds?: number;
		skip_saved_seconds?: number;
		top_podcast: string | null;
		top_podcast_id?: number | null;
		top_podcast_image_url?: string | null;
		top_podcast_seconds?: number;
		completed_episodes: number;
		longest_completed_episode: { episode_id: number; title: string; duration_seconds: number } | null;
	};
	daily_activity: { date: string; seconds: number; sessions: number }[];
	monthly_seconds?: number[];
	hourly_seconds?: number[];
	top_podcasts: {
		podcast_id: number;
		title: string;
		image_url: string | null;
		seconds: number;
		sessions: number;
		share_pct: number;
	}[];
	weekday_seconds: number[];
	clients: Record<string, number>;
	recent_sessions: {
		id: number;
		episode_id: number;
		episode_title: string;
		podcast_id: number;
		podcast_title: string;
		media_kind: string;
		client: string;
		delta_seconds: number;
		listened_at: number;
	}[];
}

export interface StorageUsage {
	total_bytes: number;
	podcasts: { podcast_id: number; title: string; bytes: number; episode_count: number }[];
}

export class ApiClientError extends Error {
	constructor(
		public readonly status: number,
		public readonly code: string,
		message: string
	) {
		super(message);
	}
}

export const authStore = $state<{ token: string | null; user: User | null }>({
	token: typeof window !== 'undefined' ? localStorage.getItem(TOKEN_STORAGE_KEY) : null,
	user: null
});

export function setAuthToken(token: string | null, user: User | null = null) {
	authStore.token = token;
	authStore.user = user;
	if (typeof window === 'undefined') return;
	try {
		if (token) localStorage.setItem(TOKEN_STORAGE_KEY, token);
		else localStorage.removeItem(TOKEN_STORAGE_KEY);
	} catch {
		// ignore storage errors
	}
}

export async function apiRequest<T>(path: string, init: RequestInit = {}): Promise<T> {
	const headers = new Headers(init.headers);
	if (init.body && !(init.body instanceof FormData) && !headers.has('Content-Type')) {
		headers.set('Content-Type', 'application/json');
	}
	if (usesApiKeyHeader(authStore.token)) {
		headers.set('X-API-Key', authStore.token);
	}

	const res = await fetch(withBase(path), { ...init, headers });
	if (!res.ok) {
		let code = res.status === 401 ? 'UNAUTHORIZED' : 'NETWORK_ERROR';
		let message = `HTTP ${res.status}`;
		try {
			const body = await res.json();
			if (typeof body.error_code === 'string') code = body.error_code;
			if (typeof body.message === 'string') message = body.message;
		} catch {
			// ignore non-json errors
		}
		throw new ApiClientError(res.status, code, message);
	}

	if (res.status === 204) {
		return undefined as T;
	}
	return (await res.json()) as T;
}

export async function apiRequestWithTotal<T>(
	path: string,
	init: RequestInit = {}
): Promise<{ data: T; total: number }> {
	const headers = new Headers(init.headers);
	if (init.body && !headers.has('Content-Type')) {
		headers.set('Content-Type', 'application/json');
	}
	if (usesApiKeyHeader(authStore.token)) {
		headers.set('X-API-Key', authStore.token);
	}

	const res = await fetch(withBase(path), { ...init, headers });
	if (!res.ok) {
		let code = res.status === 401 ? 'UNAUTHORIZED' : 'NETWORK_ERROR';
		let message = `HTTP ${res.status}`;
		try {
			const body = await res.json();
			if (typeof body.error_code === 'string') code = body.error_code;
			if (typeof body.message === 'string') message = body.message;
		} catch {
			// ignore non-json errors
		}
		throw new ApiClientError(res.status, code, message);
	}

	const data = (await res.json()) as T;
	const rawTotal = res.headers.get('X-Total-Count');
	const parsed = rawTotal !== null ? Number(rawTotal) : NaN;
	const total = Number.isFinite(parsed) && parsed >= 0 ? parsed : Array.isArray(data) ? data.length : 0;
	return { data, total };
}
