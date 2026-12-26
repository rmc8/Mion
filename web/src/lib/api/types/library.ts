import type { Episode } from './episode';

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
	status: 'running' | 'completed' | 'failed' | 'cancelled';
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

export interface PushPreferences {
	subscribed_shows: boolean;
	followed_hosts: boolean;
}

export interface PushHistoryItem {
	id: number;
	episode_id: number | null;
	podcast_id: number | null;
	kind: string;
	title: string;
	body: string;
	url: string;
	delivered: number;
	failed: number;
	created_at: number;
}

export interface PushHistoryResponse {
	items: PushHistoryItem[];
}

export interface HostFeedResponse {
	items: Episode[];
}

export interface OnboardingStatus {
	steps: {
		add_podcast: boolean;
		auto_download: boolean;
		notifications: boolean;
	};
	completed: boolean;
}
