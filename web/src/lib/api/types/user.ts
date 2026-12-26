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
	scope: 'full' | 'mobile';
	key_prefix: string;
	last_used_at: string | null;
	revoked_at: string | null;
	expires_at: string | null;
	created_at: string;
}

export interface Tag {
	id: number;
	name: string;
}
