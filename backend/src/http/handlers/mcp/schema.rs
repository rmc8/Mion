use serde_json::{Value, json};

pub(super) fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_podcasts",
            "description": "List podcasts the authenticated user is subscribed to.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "q": { "type": "string", "description": "Optional title or author filter." }
                }
            }
        },
        {
            "name": "list_episodes",
            "description": "List and filter podcast episodes across subscribed shows.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "podcast_id": { "type": "integer", "description": "Filter by podcast ID." },
                    "q": { "type": "string", "description": "Keyword search on episode title or description." },
                    "status": { "type": "string", "enum": ["unplayed", "in_progress", "completed"] },
                    "favorite": { "type": "boolean", "description": "If true, return only favorited episodes." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }
        },
        {
            "name": "get_episode",
            "description": "Get full metadata and show notes for a specific episode.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "get_queue",
            "description": "Get the user's current playback queue and total remaining duration.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "add_to_queue",
            "description": "Add an episode to the playback queue.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["play_next", "append"], "default": "append" }
                }
            }
        },
        {
            "name": "toggle_favorite",
            "description": "Favorite or unfavorite a podcast or episode.",
            "inputSchema": {
                "type": "object",
                "required": ["target", "id", "favorite"],
                "properties": {
                    "target": { "type": "string", "enum": ["podcast", "episode"] },
                    "id": { "type": "integer" },
                    "favorite": { "type": "boolean" }
                }
            }
        },
        {
            "name": "get_listening_stats",
            "description": "Get listening statistics and year-in-review summary.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "year": { "type": "string", "description": "Four-digit year (e.g. '2026') or 'all'." }
                }
            }
        },
        {
            "name": "subscribe_podcast",
            "description": "Subscribe to a podcast by RSS feed URL.",
            "inputSchema": {
                "type": "object",
                "required": ["rss_url"],
                "properties": {
                    "rss_url": { "type": "string", "format": "uri" }
                }
            }
        },
        {
            "name": "unsubscribe_podcast",
            "description": "Unsubscribe from a podcast.",
            "inputSchema": {
                "type": "object",
                "required": ["podcast_id"],
                "properties": {
                    "podcast_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "refresh_podcast",
            "description": "Refresh a subscribed podcast feed to fetch new episodes.",
            "inputSchema": {
                "type": "object",
                "required": ["podcast_id"],
                "properties": {
                    "podcast_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "remove_from_queue",
            "description": "Remove an episode from the playback queue.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "clear_queue",
            "description": "Remove all episodes from the playback queue.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_playlists",
            "description": "List the user's playlists.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_playlist",
            "description": "Get a playlist and its ordered episodes.",
            "inputSchema": {
                "type": "object",
                "required": ["playlist_id"],
                "properties": {
                    "playlist_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "search_transcripts",
            "description": "Search episode transcript text across the user's subscribed podcasts.",
            "inputSchema": {
                "type": "object",
                "required": ["q"],
                "properties": {
                    "q": { "type": "string", "description": "Text to search for in transcripts." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }
        },
        {
            "name": "semantic_search",
            "description": "Semantic/hybrid transcript search across accessible podcasts using embeddings (falls back to keyword search).",
            "inputSchema": {
                "type": "object",
                "required": ["q"],
                "properties": {
                    "q": { "type": "string", "description": "Natural-language query." },
                    "mode": { "type": "string", "enum": ["hybrid", "semantic", "keyword"], "description": "Search mode (default hybrid)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                }
            }
        },
        {
            "name": "ask_library",
            "description": "Answer a question from the user's transcripts with timestamped citations (RAG).",
            "inputSchema": {
                "type": "object",
                "required": ["question"],
                "properties": {
                    "question": { "type": "string", "description": "Question to answer from the library." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 12 }
                }
            }
        },
        {
            "name": "get_episode_transcript",
            "description": "Get the stored transcript for an episode, fetching a Podcasting 2.0 transcript when available.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" }
                }
            }
        }
    ])
}
