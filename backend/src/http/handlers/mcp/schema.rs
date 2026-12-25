use serde_json::{Value, json};

pub(super) fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_podcasts",
            "description": "List podcasts the authenticated user is subscribed to, including Podcasting 2.0 persons from the feed metadata.",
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
            "description": "Refresh a subscribed podcast feed to fetch new episodes. Use force to ignore ETag/Last-Modified and backfill Podcasting 2.0 metadata such as persons.",
            "inputSchema": {
                "type": "object",
                "required": ["podcast_id"],
                "properties": {
                    "podcast_id": { "type": "integer" },
                    "force": { "type": "boolean", "default": false, "description": "Ignore ETag and Last-Modified and re-fetch the feed." }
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
        },
        {
            "name": "create_playlist",
            "description": "Create a playlist for the user.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "description": { "type": "string" }
                }
            }
        },
        {
            "name": "add_to_playlist",
            "description": "Add an episode to a playlist.",
            "inputSchema": {
                "type": "object",
                "required": ["playlist_id", "episode_id"],
                "properties": {
                    "playlist_id": { "type": "integer" },
                    "episode_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "remove_from_playlist",
            "description": "Remove an episode from a playlist.",
            "inputSchema": {
                "type": "object",
                "required": ["playlist_id", "episode_id"],
                "properties": {
                    "playlist_id": { "type": "integer" },
                    "episode_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "delete_playlist",
            "description": "Delete a playlist.",
            "inputSchema": {
                "type": "object",
                "required": ["playlist_id"],
                "properties": {
                    "playlist_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "update_playlist",
            "description": "Rename or update the description of a playlist.",
            "inputSchema": {
                "type": "object",
                "required": ["playlist_id", "name"],
                "properties": {
                    "playlist_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "description": { "type": "string" }
                }
            }
        },
        {
            "name": "reorder_playlist",
            "description": "Reorder episodes within a playlist.",
            "inputSchema": {
                "type": "object",
                "required": ["playlist_id", "episode_ids"],
                "properties": {
                    "playlist_id": { "type": "integer" },
                    "episode_ids": { "type": "array", "items": { "type": "integer" } }
                }
            }
        },
        {
            "name": "list_smart_playlists",
            "description": "List saved smart playlists.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "update_smart_playlist",
            "description": "Update a smart playlist name and/or filters.",
            "inputSchema": {
                "type": "object",
                "required": ["smart_playlist_id"],
                "properties": {
                    "smart_playlist_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "filters": { "type": "object" }
                }
            }
        },
        {
            "name": "delete_smart_playlist",
            "description": "Delete a smart playlist.",
            "inputSchema": {
                "type": "object",
                "required": ["smart_playlist_id"],
                "properties": {
                    "smart_playlist_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "archive_inbox",
            "description": "Archive or restore episodes in the user's inbox.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_ids"],
                "properties": {
                    "episode_ids": { "type": "array", "items": { "type": "integer" } },
                    "archived": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "mark_episode_played",
            "description": "Mark an episode as played or unplayed.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" },
                    "completed": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "create_smart_playlist",
            "description": "Create a smart playlist from filter rules.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "filters": { "type": "object", "description": "Smart playlist filters (query, favorite, followed_hosts, sort, ...)." }
                }
            }
        },
        {
            "name": "enqueue_smart_playlist",
            "description": "Enqueue all matching episodes of a smart playlist.",
            "inputSchema": {
                "type": "object",
                "required": ["smart_playlist_id"],
                "properties": {
                    "smart_playlist_id": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["play_next", "append"], "default": "append" }
                }
            }
        },
        {
            "name": "list_bookmarks",
            "description": "List the user's episode bookmarks, optionally filtered to one episode.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "episode_id": { "type": "integer", "description": "Optional episode ID filter." }
                }
            }
        },
        {
            "name": "add_bookmark",
            "description": "Save a bookmark at a playback position (updates the note when the position already exists).",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id", "position_seconds"],
                "properties": {
                    "episode_id": { "type": "integer" },
                    "position_seconds": { "type": "integer", "minimum": 0 },
                    "note": { "type": "string", "description": "Optional note." }
                }
            }
        },
        {
            "name": "delete_bookmark",
            "description": "Delete an episode bookmark.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id", "bookmark_id"],
                "properties": {
                    "episode_id": { "type": "integer" },
                    "bookmark_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "list_hosts",
            "description": "List Podcasting 2.0 persons (hosts, guests, producers) found in the feeds of accessible podcasts, aggregated across shows. Each entry returns the primary role plus all roles seen.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "podcast_id": { "type": "integer", "description": "Restrict to one accessible podcast." },
                    "role": { "type": "string", "description": "Case-insensitive role filter; matches any role the person has across shows." },
                    "q": { "type": "string", "description": "Case-insensitive name filter." },
                    "followed": { "type": "boolean", "description": "Filter by followed state." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 200 }
                }
            }
        },
        {
            "name": "list_host_suggestions",
            "description": "List persons found in accessible shows that the user does not follow yet.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "follow_host",
            "description": "Follow a Podcasting 2.0 person so their episodes are matched by the followed_hosts smart playlist filter.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "role": { "type": "string" },
                    "group": { "type": "string" },
                    "href": { "type": "string", "format": "uri" },
                    "img": { "type": "string", "format": "uri" }
                }
            }
        },
        {
            "name": "unfollow_host",
            "description": "Unfollow a previously followed person, identified by id, key, or name.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "description": "Follow id from list_hosts or follow_host." },
                    "key": { "type": "string", "description": "Person key, e.g. href:https://example.com/alice." },
                    "name": { "type": "string", "description": "Person name (must match exactly one follow)." }
                }
            }
        }
    ])
}
