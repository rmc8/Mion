import type { PodcastPerson } from './podcast';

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
	id?: number;
	start_time: number;
	end_time: number;
	category: string;
	title: string;
	source?: string;
	confidence?: number | null;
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
