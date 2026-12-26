import type { Tag } from './user';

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
	refreshing?: boolean;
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
	processing_mode?: 'pass_through' | 'mark_as_ad_chapters' | 'cut';
	processed_feed_only?: boolean;
	skip_segments_enabled?: boolean;
	has_unplayed?: boolean;
	include_title_regex?: string | null;
	include_description_regex?: string | null;
	min_age_days?: number | null;
	max_age_days?: number | null;
	persons?: PodcastPerson[];
	funding?: PodcastFunding[];
	value?: PodcastValue | null;
	live_items?: PodcastLiveItem[];
	consecutive_failures: number;
	last_error: string | null;
	last_fetched_at: string | null;
	next_fetch_at?: string | null;
	fetch_interval_seconds?: number | null;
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
	https_url?: string | null;
	episode_count: number;
	episodes: {
		title: string;
		duration_seconds: number | null;
		published_at: string | null;
	}[];
}
