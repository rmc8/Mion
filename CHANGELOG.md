# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.2] - 2026-12-27

### Added

- Home screen "Refresh" button next to Recent episodes that refreshes all subscribed podcast feeds and reloads the episode list
- Favorite/unfavorite endpoints for podcasts and episodes publish a `podcasts` sync event so connected clients refresh favorites
- Sync events carry the originating client's `X-Mion-Device-Id` as `origin` in SSE payloads, and a task-local `SYNC_ORIGIN` captures it from request middleware so clients can ignore their own echoes without changing individual `publish_sync` call sites

### Fixed

- Web logo no longer stays black and disappears in dark mode (dark-mode inversion is now a global rule in `app.css`)
- Podcast feeds larger than 10 MB (e.g. long-running Omny shows) can now be added: the feed size limit is raised to 64 MB with a 30 s timeout, and oversized responses report a fetch error instead of a parse error
- Stats hourly distribution converts timestamps to JST and excludes imported history without a clock time (naive or offset-midnight placeholders) from the 0:00 bucket, returning it separately as `hourly_unknown_seconds`

## [0.2.1] - 2026-12-26

### Added

- API key expiry: `POST /api/v1/api-keys` accepts `expires_in_days` (1–3650; `0` or omitted = unlimited), `ApiKeyInfo` exposes `expires_at`, expired keys are rejected across API/feed/gPodder auth, and rotation preserves the remaining expiry
- Web API keys list shows created / expiry / revoked dates and Active / Current / Expired / Revoked status badges, and offers Unlimited / 30d / 90d / 180d / 1y lifetimes
- Settings now have a sidebar entry and split into Basic / Playback / Notifications / Automation & integrations / Storage / System / Account / API & integrations / Users sections

### Changed

- Revoked API keys are hidden from `GET /api/v1/api-keys` and the web list 24 hours after revocation
- OIDC (e.g. Authelia) sign-in rotates the existing `SSO: <provider>` key in place instead of adding a new key on every login; duplicate legacy SSO keys are removed on next sign-in

### Fixed

- Restoring a Mion 0.2.0 SQLite backup now applies pending migrations after the swap, so older valid backups remain restorable
- `POST /api/v1/system/backup/restore` accepts backups up to the documented 512 MB limit instead of the default 2 MB request body cap
- Web UI aligns header/sidebar dividers, fixes sidebar toggle icon alignment, and migrates forms/cards/empty states to shadcn-svelte Field / Card / Alert / Empty / Spinner / Avatar
- TypeScript strictness: enabled `noUncheckedIndexedAccess`, `noUnusedLocals`, `noUnusedParameters`, `noFallthroughCasesInSwitch`, and `noImplicitOverride`; removed the `any` Chrome Cast boundary in favor of typed interfaces

## [0.2.0] - 2026-12-26

### Added

- gPodder favorite removal: `DELETE /api/2/favorites/{username}` accepts `{podcast, episode}` and idempotently removes the user's episode favorite
- Web QR pairing now includes a one-time pairing code (alongside the direct key for older MionMobile builds) so the mobile app can exchange it for a mobile-scoped API key
- Media proxy for un-downloaded episodes: `/media/episodes/{id}` now relays upstream audio with `Range` / `HEAD` / `If-Range` passthrough, SSRF/DNS filtering, redirect validation, read/connect timeouts, and an optional `MEDIA_PROXY_REFERER`; `MEDIA_PROXY_ENABLED=false` restores the old 302 redirect
- Optional on-demand audio transcoding via ffmpeg (`AUDIO_TRANSCODE_ENABLED=true`): `?quality=smooth|standard|high` on `/media/episodes/{id}` serves 32 kHz/48 kbps mono, 44.1 kHz/96 kbps, or 44.1 kHz/128 kbps MP3, `?pos=` re-transcodes from a timestamp, full transcodes are cached (`transcode/<episode_id>/...`) for Range seeking, and `GET /api/v1/media/capabilities` reports availability
- Playback settings now offer a per-browser audio quality selector (Original / Smooth / Standard / High) wired to the stream endpoint; the web player routes all streamed episodes through the Mion media endpoint so proxy delivery and Voice Boost work without cross-origin restrictions
- Download history and analytics: `download_events` records completed/failed downloads with client and feed key, `GET /api/v1/stats/downloads` aggregates by day, podcast, client, and feed, and the Stats page shows a download history section
- Per-podcast feed processing settings (`PATCH /api/v1/podcasts/{id}/processing`): `processing_mode` (`pass_through` / `mark_as_ad_chapters` / `cut`), `processed_feed_only` to hide unprocessed episodes from the downloaded RSS feed, and `skip_segments_enabled`; podcast settings UI exposes these controls for managers/admins
- Learned skip segments: `episode_skip_segments` and `skip_segment_reports` tables, `POST /api/v1/episodes/{id}/skip-segments/detect` (ad chapters, transcript repetition/keyword heuristics, optional LLM detection with validation), per-podcast skip-segment settings, and `POST .../{segment_id}/report` where two distinct users or one admin disable a false positive
- `GET /api/v1/episodes/{id}/skip-segments` now merges learned segments with chapter and SponsorBlock results while hiding disabled segments
- Episode summaries: `episode_summaries` table, `GET`/`POST /api/v1/episodes/{id}/summary` generating an extractive summary (or an LLM summary when RAG is configured, with `auto` fallback), and an Episode summary section on the episode page
- Feed filters for ingestion: `include_title_regex`, `include_description_regex`, `min_age_days`, and `max_age_days` on `PATCH /api/v1/podcasts/{id}/processing`, applied when new feed episodes are upserted
- Optional yt-dlp YouTube audio downloads (`YTDLP_ENABLED=true`, `YTDLP_BINARY=yt-dlp`, plus optional `YTDLP_COOKIES_FILE` and `YTDLP_AUDIO_QUALITY`); disabled by default with a clear `YTDLP_DISABLED` response
- Stash ("listen later"): `stash_items` table, `/api/v1/stash` CRUD and retry endpoints, audio download for direct audio URLs or yt-dlp-supported pages, inclusion in the personal downloaded RSS feed, `/stash` UI with bookmarklet and retry/delete controls, and `GET /api/v1/feeds/downloaded/{token}/stash/{item_id}` streaming
- Ad cut redistribution (optional): `AUDIO_CUT_ENABLED=true` and `POST /api/v1/episodes/{id}/cut` generate a cached ad-free MP3 from active skip segments via ffmpeg; streams and the downloaded feed serve the cut automatically when a podcast's `processing_mode=cut` and a cut exists
- Download job controls: `POST /api/v1/jobs/{id}/cancel` (marks running jobs cancelled and discards late output), `DELETE /api/v1/jobs` (clear finished jobs), job cancel/clear buttons in Settings, and an episode-page download status panel with progress and failure retry
- Download job events are published over the existing SSE sync stream (`jobs` kind) so job lists and episode download status refresh immediately; polling remains as a fallback
- Episode page manager actions for "Detect ads" and "Generate cut" wired to the skip-segment detection and ad-cut APIs
- Single-video YouTube subscriptions (`youtube_single_video_id`): a watch/shorts URL without a playlist creates a one-episode YouTube podcast that is refreshed without network fetches
- YouTube history backfill via yt-dlp: `POST /api/v1/podcasts/{id}/youtube/backfill?limit=` lists older channel/playlist videos with `--flat-playlist --dump-single-json`, adds missing episodes, and skips duplicates
- Mobile UX: bottom navigation tabs (Home / Podcasts / Discover / Queue / Settings) with 44px tap targets, PWA install prompt capture/button, home priority cards (Continue listening / New episodes / Playback queue), and swipe-down to close the Now Playing sheet
- Podcast grid shows an unplayed indicator dot when a show has episodes not yet completed (`has_unplayed` in `GET /api/v1/podcasts`)
- LLM feature integration test: mock OpenAI-compatible chat provider verifies `method=llm` episode summaries and LLM-assisted skip-segment detection end to end
- yt-dlp scheduling: `YTDLP_REDOWNLOAD_DAYS` re-downloads stale YouTube media and refreshes SponsorBlock skip segments; `YTDLP_RETRY_MAX` retries failed yt-dlp downloads and sends one failure digest webhook per maintenance cycle; `YTDLP_EXTRA_ARGS` passes custom yt-dlp options
- Mobile/publication polish: YouTube history backfill button in podcast settings, cover-art accent tint on podcast hero and Now Playing sheet, collapsible desktop sidebar rail, sticky compact header on scroll, and phone landscape layout (two-column Now Playing, compact bottom nav)
- Skip-silence playback effect: Web Audio RMS analysis boosts playback rate up to 4x while sustained silence plays; toggle in Playback settings (per-browser preference)
- gPodder API completion for MionMobile / AntennaPod: JSON settings per account/device/podcast/episode scope (`/api/2/settings/{user}/{scope}.json`), favorites (`/api/2/favorites/{user}.json`), chapters (`/api/2/chapters/{user}.json`), podcast lists (`/api/2/lists/{user}/...`), combined device updates (`/api/2/updates/{user}/{device}.json`), `aggregated=true` episode actions, persisted `download`/`delete` actions, device `last_sync_at`, and Nextcloud gPodder Sync aliases under `/index.php/apps/gpoddersync/...`
- Apple Podcasts show URLs (`podcasts.apple.com/.../id...`) now resolve through the iTunes lookup to their RSS feed when subscribing or previewing; the lookup base URL is configurable with `ITUNES_API_URL`
- Downloaded RSS feed filters: `?podcast_id=` and `?tag_id=` on `/api/v1/feeds/downloaded/{token}.xml`
- Progress update idempotency: `/api/v1/progress` accepts `update_id` (aliases `id`, `client_event_id`) and returns the stored result with `duplicate: true` instead of counting `listened` twice on retries
- Sync SSE resume: `/api/v1/sync/events` assigns event ids and replays missed events from an in-memory buffer when the client reconnects with `Last-Event-ID` (or `?last_event_id=`)
- API key rotation for mobile token renewal: `POST /api/v1/api-keys/{id}/rotate` issues a replacement key and revokes the old one
- Mobile Web Push notification clicks now reuse a focused in-scope window and leave unrelated browser tabs untouched, opening a new app window when none matches
- Server-side backup restore: admin-only `POST /api/v1/system/backup/restore` accepts a raw SQLite backup body, validates the SQLite header, `PRAGMA integrity_check`, and required tables, snapshots the current database under `<db dir>/backups/pre-restore-*.sqlite`, then swaps the upload in and reopens connections
- Twitch and Dailymotion channel subscriptions via yt-dlp (`YTDLP_ENABLED=true`): channel URLs normalize to `/videos` yt-dlp playlist sources, episodes are stored as `video/ytdlp` (live broadcasts skipped), refresh re-lists through yt-dlp, and downloads reuse the yt-dlp pipeline; gPodder/OPML subscriptions resolve the same sources

- Server capability discovery: `GET /api/v1/version` now returns `api_version` and a `capabilities` object (`sync_events`, `sync_event_replay`, `progress_update_id`, `backup_restore`, `api_key_rotation`, `api_key_scopes`, `pairing_codes`, `gpodder_nextcloud`, `downloaded_feed_filters`, `apple_podcasts_url`, `ytdlp_sources`, `media_proxy`, `transcode`) so mobile clients do not need to parse version strings
- One-time pairing codes: `POST /api/v1/pairing/codes` issues a 10-minute single-use code for MionMobile, and `POST /api/v1/pairing/exchange` (unauthenticated, rate-limited) exchanges it for an API key
- API key scopes: `full` (default) and `mobile`; mobile-scoped keys act as regular users even when their account is admin/manager and are blocked from managing API keys, while `POST /api/v1/api-keys` accepts an explicit `scope`
- Current-key rotation: `POST /api/v1/auth/api-key/rotate` rotates the key presented in `Authorization: Bearer` or `X-API-Key`, returns a replacement plaintext key, preserves the scope, and revokes the old key

### Fixed

- Playback progress timestamps sent in seconds by older mobile builds are normalized to milliseconds before `observed_at` is calculated, preventing progress updates from being stored 90 days in the past
- Sync event IDs now start from wall-clock microseconds so persisted `Last-Event-ID` cursors keep receiving events after a Mion restart
- Restored backups must include the current mobile sync migration; missing tables or outdated schemas are rejected before replacing the database
- Backup restore moves SQLite WAL/SHM sidecars with the old database so a failed swap can be rolled back without losing WAL data

## [0.1.14] - 2026-12-26

### Added

- Bookmark → playlist workflow: the playlist picker can create a new playlist and add the episode in one step, and `/bookmarks` rows now offer playlist and queue actions
- Followed-host episode feed: `GET /api/v1/person-follows/episodes` and a "New episodes from followed hosts" section on `/hosts`; inbox items (including the followed view) can be added to the queue directly
- Push notification preferences (`GET`/`PATCH /api/v1/push/preferences`) to choose subscribed-show and followed-host sources, per-user notification history (`GET /api/v1/push/history`), duplicate suppression for already-notified episodes, and continued auto-removal of expired subscriptions
- Notification clicks open `episodes/{id}?play=1` and load the episode directly into the player
- Onboarding checklist (`GET /api/v1/onboarding`) on the home page covering "add podcast → auto-download → notifications", plus empty-state calls to action for podcasts, bookmarks, search, inbox, and hosts
- Settings redesign: five grouped sections (Basic / Playback / Delivery & notifications / Storage & system / User management), collapsible advanced settings, settings search, save status indicator, and confirmation dialogs for sign-out, MFA disable, and passkey deletion
- Automatic `APP_KEY` generation and persistence at `<DATA_DIR>/db/app_key` when unset, plus a prebuilt Docker quick start (`ghcr.io/rmc8/mion`) in the READMEs
- Keyboard shortcut `H` for `/hosts` and updated shortcut hints in all 20 locales

### Changed

- Bookmark share buttons and the share dialog reuse an active share link instead of creating a new one on every click
- The mobile mini seek bar now shows chapter and bookmark markers
- `backend/openapi.json` and `web/src/lib/api/schema.d.ts` updated for `/onboarding`, `/person-follows/episodes`, `/push/preferences`, and `/push/history`

## [0.1.13] - 2026-12-25

### Added

- Bidirectional sync APIs for MionMobile: `GET /api/v1/listening-events`, `POST /api/v1/listening-events` with `client_event_id` deduplication, and `GET /api/v1/progress` snapshot with `server_time_ms` for clock-skew compensation
- Passkeys (WebAuthn ES256): `passkey_credentials` table, `GET /api/v1/auth/passkeys`, `POST /api/v1/auth/passkeys/register/{start,finish}`, `DELETE /api/v1/auth/passkeys/{id}`, `POST /api/v1/auth/passkeys/login/{start,finish}` with `p256` signature verification, plus login and Settings security UI
- Server settings secret encryption at rest using `APP_KEY` (`enc:v1:` Encrypt-then-MAC) for API keys, VAPID private key, webhook secret, and SMTP password; legacy plaintext values remain readable and responses stay masked
- Webhook HMAC-SHA256 signing (`X-Mion-Timestamp` / `X-Mion-Signature`), custom `webhook_payload_template`, `download_failed` event notifications, and multi-target `apprise_urls` delivery with Settings UI
- SMTP email support (pure-Rust async client with `AUTH PLAIN`), `POST /api/v1/settings/smtp/test`, and password reset flow (`POST /api/v1/auth/password/forgot`, `POST /api/v1/auth/password/reset`, `password_reset_tokens` table)
- Prometheus metrics endpoint (`GET /metrics`) and admin feature/source status API (`GET /api/v1/system/features`) with a Feature Status card in Settings
- Remaining MCP playlist and smart playlist tools: `update_playlist`, `reorder_playlist`, `list_smart_playlists`, `update_smart_playlist`, and `delete_smart_playlist`

### Changed

- Updated `backend/openapi.json` and regenerated `web/src/lib/api/schema.d.ts` to cover all new v0.1.13 API routes

## [0.1.12] - 2026-12-25

### Added

- QR pairing for MionMobile: API key creation displays a `mion://pair` QR code and the server URL, and QR rendering supports deployments under a base path
- Cover image fallback discovery from the podcast website (`apple-touch-icon`, JSON-LD logo, `og:image`, largest icon, `/favicon.ico`), limited to same-host or public hosts and retried at most daily per podcast; existing covers are kept when nothing is found
- Podcast Index trending endpoint (`GET /api/v1/podcasts/podcastindex/trending`) with language/category filters and a Trending tab in Discover
- HTTP→HTTPS feed upgrade detection: `GET /api/v1/podcasts/https-upgrades`, `POST /api/v1/podcasts/{id}/upgrade-url`, preview `https_url` suggestions, and an HTTPS switch action in Discover previews and the Podcasts list
- External player handoff: `POST /api/v1/episodes/{id}/external-url` issues a short-lived signed media URL, `GET /api/v1/external/media/{episode_id}` streams it, and episode menus/pages offer "Open in external player"
- Keyboard shortcut help dialog (`?` or the header keyboard button) listing playback, skip, bookmark, search (`/`), and help shortcuts
- Settings diagnostics panel showing server version, client info, recent API/playback/window errors, and a copy-diagnostics action
- Playback failure dialog that classifies mixed-content, redirect/CORS/Referer rejection, network, and decode failures and offers retry, download-and-play, and external-player actions

### Changed

- Feed `website_url` is normalized to the origin when a feed echoes its own URL, avoiding tokenized feed URLs in OPML export and site lookups
- OPML import now accepts mixed text/fragments containing bare HTTP(S) feed URLs in addition to `xmlUrl` attributes
- Shortcut hint strings include bookmark (`B`) and help (`?`) in all 20 locales

## [0.1.11] - 2026-12-25

### Added

- MCP host tools: `list_hosts`, `list_host_suggestions`, `follow_host`, and `unfollow_host`; `list_podcasts` and `get_episode` now include Podcasting 2.0 `persons`
- `POST /api/v1/podcasts/{id}/refresh?force=true` and the MCP `refresh_podcast` tool accept `force` to ignore `ETag` / `Last-Modified` and backfill Podcasting 2.0 metadata such as persons
- In-player search tab: search transcripts/semantic results from the expanded player, jump to matching chapters or transcript timestamps, and add results to the queue
- Adaptive feed refresh: `podcasts.fetch_interval_seconds` and `next_fetch_at` derive a 1–24 hour schedule from recent publish cadence, skip feeds that are not due in the scheduler, and refresh feeds older than one hour when a podcast page is opened (`refreshing` in the response)
- OIDC hardening: verified ID token signatures via JWKS with `iss` / `aud` / `exp` / `nonce` checks, and accounts bound by `users.oidc_sub`; email-only matching to existing accounts is no longer allowed
- Queue and playlist drag reordering now shows an insertion line at the drop gap

### Fixed

- MCP `refresh_podcast` now propagates feed refresh failures and returns the handler's `status` / `added_episodes` instead of always reporting success
- CI release builds vendor OpenSSL for macOS so cross-compiled binaries link reliably

### Changed

- Existing OIDC accounts without an `oidc_sub` are not linked automatically by email; sign in with OIDC auto-registration to create a subject-bound account

## [0.1.10] - 2026-12-24

### Added

- Episode bookmarks: save the current playback position with an optional note from the player, manage notes on the episode page, and jump to a bookmark to play from that time (`episode_bookmarks`, `/api/v1/episodes/{id}/bookmarks`)
- `/hosts` now lists unfollowed persons from the accessible library (`GET /api/v1/person-follows/suggestions`) below followed hosts with follow buttons
- Followed-host filters: smart playlists accept `followed_hosts`, and the inbox adds a followed-hosts view (`view=followed`)
- `/bookmarks` page lists every bookmark across episodes (`GET /api/v1/bookmarks`) with playback from the saved position and note editing; bookmark share buttons copy links that start at the bookmarked time
- Audiobookshelf-compatible bookmark endpoints now share `episode_bookmarks` with the native bookmark feature; legacy `abs_bookmarks` rows are migrated and the table is dropped
- MCP tools `list_bookmarks`, `add_bookmark`, `delete_bookmark`, `create_playlist`, `add_to_playlist`, `remove_from_playlist`, `delete_playlist`, `archive_inbox`, `mark_episode_played`, `create_smart_playlist`, and `enqueue_smart_playlist`
- Browser push notifications: per-user `push_subscriptions`, auto-generated VAPID keys, `/api/v1/push/*` endpoints, service-worker `push`/`notificationclick` handling, and a Notifications section in Settings for subscribed shows and followed hosts
- Bookmark export/import (JSON download and `POST /api/v1/bookmarks/import`) plus per-bookmark and "add all" queue actions on `/bookmarks`

### Changed

- Single-episode queue button now appends to the end (`append`, labeled "Add to queue" / キュー追加); `play_next` moved to the episode menu and a separate "Play next" / 次に再生 button on episode detail
- Player queue tab now lists the full queue with move up/down and remove controls; bookmarks appear as seek-bar markers, reuse the `B` shortcut to add one, and sync across clients in real time
- Unsubscribing on a podcast page now requires confirmation and no longer navigates away; a Subscribe button stays on the page so an accidental unsubscribe can be reversed immediately
- Downgrade note: migration `0001_01_01_000033` merges `abs_bookmarks` into `episode_bookmarks` and drops the legacy table; downgrading below v0.1.10 after upgrading breaks Audiobookshelf bookmark endpoints

## [0.1.9] - 2026-12-23

### Added

- Episode share links now default to no expiry (`expires_in_seconds` omitted or `0`), with optional `expires_in_seconds` between 60 seconds and 30 days (`0001_01_01_000031_make_episode_share_expiry_nullable`)
- "No expiry" label for share links in all 20 locales; public share metadata and lists return `expires_at: null` for links without expiry
- Automatic queueing of newly detected episodes according to `podcast_settings.auto_queue_mode`, on both scheduled and manual feed refreshes
- Enforced `MAX_PARALLEL_DOWNLOADS` concurrency with a semaphore and free-space checks before downloads (`507 INSUFFICIENT_STORAGE` when space is insufficient)
- `openapi-fetch` typed API client and `pnpm openapi:check` route coverage check; added missing OpenAPI paths for shares, history, person follows, smart playlists, favorite categories, and more
- Podcast links from listening history and performer follow/unfollow buttons on episode detail
- Regenerated `web/src/lib/api/schema.d.ts` from `backend/openapi.json`
- `scripts/test-migration-upgrade.sh` and a CI step that migrates a simulated older SQLite schema forward
- Docker `HEALTHCHECK` for both runtime images
- Roadmap status and release documentation updates

### Changed

- Queue modes restored to `play_next` (insert at the front) and `append` (add to the end, FIFO); batch enqueue preserves playlist/search/smart-playlist order and "Play today" enqueues in order
- Split large Rust modules without behavior changes: `smart_playlists`, `transcripts`, `media`, `media_storage`, and transcript remote providers
- UI cleanup: removed artwork tint radial gradients and backdrop blur from the player/header, narrowed hover transitions, made skeletons static, removed unused artwork color code, and aligned CJK small-label spacing

### Fixed

- Share dialog long URLs wrapping inside the dialog instead of overflowing horizontally
- Scheduler startup now uses `laravel::task::spawn`, fixing a runtime panic when the background maintenance task accessed `laravel::config()`
- Transcript and media handler splits keep route and test behavior intact

## [0.1.8] - 2026-12-23

### Added

- Audiobookshelf-compatible `GET /abs/api/series/{id}`, `GET /abs/api/libraries/{id}/personalized`, and `/abs/api/playlists` CRUD aliases reusing the collection handlers
- Mopidy plugin (`mopidy-mion`): wired `report_progress` into `MionPlaybackProvider` so playback progress is reported back to Mion on track change, pause, and stop
- Unit test for `maintenance_interval_secs` clamping and fallback behavior

### Changed

- Extracted `SettingsAutomationSection.svelte` from `settings/+page.svelte`, `PodcastSettingsTab.svelte` from `podcasts/[id]/+page.svelte`, and `DiscoverPreviewDialog.svelte` from `discover/+page.svelte`
- Extracted `maintenance_interval_secs` helper in `backend/src/app.rs` and added scheduler interval update logs

### Fixed

- Kept the player seek bar in the fullscreen sheet and the bottom bar updating during playback by starting scrubbing only on pointer interaction, since bits-ui snaps fractional positions and fires `onValueChange`
- Loaded the Cast Web Sender SDK with `?loadCastFramework=1` so `cast.framework` is available and Cast sessions can start
- Read `server_settings.refresh_interval_minutes` dynamically in the background maintenance scheduler (falling back to `POLL_INTERVAL_SECONDS` when `0`) and run an initial refresh shortly after startup
- Used the `window.chrome.cast` namespace for Cast Web Sender SDK media constants and requests, and logged errors when starting a Cast session fails

## [0.1.7] - 2026-12-22

### Added

- Regular-expression matching (`query_is_regex`) for smart playlist queries and podcast search in the smart playlist dialog
- Queue shuffle button that randomizes the current queue and persists the new order
- Per-podcast playback speed (`playback_speed` in podcast settings, exposed as `podcast_speed` on episode APIs); the player applies it instead of the app default unless it is `1.0`

### Changed

- Expanded the smart playlist dialog layout and added podcast filtering controls; dialog labels are translated in all 20 locales
- Made `/history` load more automatically when the bottom sentinel approaches the viewport, while keeping the manual load-more button as an accessible fallback
- Grouped `/history` entries by local date with today/yesterday and date headings
- Showed listening durations shorter than 60 seconds in seconds (for example `15s`) instead of `0m`, and stopped filtering short sessions from history

### Fixed

- Merged contiguous progress updates into one listening session (30-minute gap) so played episodes appear in `/history` and stats with accurate durations; existing split events are merged by migration
- Ignored stale progress retries when recording listening events

## [0.1.6] - 2026-12-22

### Added

- Optional reverse-proxy header authentication (`PROXY_AUTH_ENABLED`, `PROXY_AUTH_HEADER`) behind trusted reverse proxies
- TOTP MFA support (with `totp_last_used_step` replay protection) on `POST /abs/api/login`
- Audiobookshelf-compatible series listing (`GET /abs/api/libraries/{id}/series`) and `POST /abs/api/upload` (reusing the local episode upload handler)
- Mopidy plugin (`mopidy-mion`): playlist create/update/delete/reorder write-back and `report_progress` client method
- `[lints]` table in `backend/Cargo.toml` forbidding `unsafe_code` and enabling key Clippy lints (`manual_clamp`, `uninlined_format_args`, `needless_collect`, `large_enum_variant`)

### Changed

- Split large Rust modules into focused submodules (`services/semantic/`, `services/rss/`, `services/transcript/`, `http/handlers/audiobookshelf/`, `http/handlers/mcp/`, `http/handlers/podcasts/`, `http/handlers/server_settings/`, `http/handlers/gpodder/`, `http/handlers/episodes/`)
- Extracted 5 components from `web/src/routes/settings/+page.svelte` (`About`, `JobsCard`, `Playback`, `General`, `Storage`)
- Scaled semantic search candidate pool dynamically with `offset + limit` up to `1000` for accurate paging
- Batched episode counts in ABS `library_series` to avoid N+1 queries
- Trimmed top header navigation from 11 to 7 core items (keeping all routes accessible)
- Formatted `/stats` KPI numbers with locale commas and showed `last7Days` when `timeSaved` is zero
- Softened marquee edge fade (`12px` → `24px`), slowed marquee scroll speed, added bottom padding on `/discover`, and boosted text contrast in the expanded player

### Fixed

- Filtered out listening history entries shorter than 60 seconds (`0m`) in both `GET /api/v1/history` and `/history`
- Fixed `[ / ]` shortcut key badge parsing in `PlayerBar.svelte` so both `[` and `]` render as `<kbd>` elements
- Removed duplicate `"metadata"` key in Audiobookshelf item serializer
- Fixed `needless_collect` in local whisper stderr excerpt handling

## [0.1.5] - 2026-12-22

### Added

- Queue and playlist drag-and-drop reordering using a shared `DragReorder` component, saved through the existing reorder endpoints
- Daily SQLite backups using `VACUUM INTO` with 7-day retention under `<DB directory>/backups/mion-YYYYMMDD.sqlite`
- Configurable download filename template (`{podcast}`, `{podcast_id}`, `{episode}`, `{episode_id}`, `{date}`, `{year}`)
- Paged listening history (`GET /api/v1/history`, `/history`)
- Time-limited public episode share links (`/api/v1/episodes/{id}/shares`, `/api/v1/shares/{token}`, `/share/[token]`, and a share dialog on episode pages)
- Favorite categories (`/api/v1/favorite-categories`, `/favorites`), including category assignment for podcasts and episodes
- Condition-based smart playlists with CRUD, evaluation, and queueing APIs, a `/smart-playlists/{id}` page, and create/edit dialogs
- Podcast metadata and cover image overrides, episode metadata editing, and custom chapter editing with reset-to-feed actions (admin/manager only); overrides survive feed refreshes
- Local audio upload and folder import (admin/manager only) with filename metadata extraction (`Artist - Title`), authenticated streaming, and a local rescan that removes episodes whose stored files are gone
- Podcasting 2.0 extensions: `podcast:person`, `podcast:funding`, `podcast:value` / `valueRecipient`, `podcast:soundbite`, and `podcast:liveItem` parsing, storage, API output, and UI display
- Host following across podcasts (`person_follows`, `/api/v1/person-follows`, and `/hosts`) with episode aggregation across shows
- Translations for the new features in all 20 locales

### Changed

- Local audio, Podcasting 2.0, and host follow UI: consolidated funding/value display, quiet live indicator, aligned person rows and follow controls, selectable local podcast target, avatar fallback, and soundbite chips matching the existing control radius
- README updated for the new features, with tightened English and Japanese copy

## [0.1.4] - 2026-12-22

### Added

- Inbox triage: `GET /api/v1/inbox`, `POST /api/v1/inbox/archive`, `POST /api/v1/inbox/unarchive`, and a new Inbox screen with Inbox/Archived views, mark-played, archive, and restore actions
- Playlist management UI: playlist detail page with name/description editing, episode list, playback, reordering, removal, and queue-all
- Playlist picker on episode detail and search results for adding episodes to existing playlists
- `PUT /api/v1/playlists/{id}/reorder` and episode data (with artwork fallback) in playlist detail responses
- Download jobs API (`GET /api/v1/jobs`) with progress updates, plus a download job list with progress bars in Settings
- Realtime sync between browser tabs via `BroadcastChannel` and cross-device invalidation via SSE (`GET /api/v1/sync/events`)
- Remote playback coordination that stops playback in other tabs/players when a new episode starts
- Show notes search (`GET /api/v1/notes/search`) and a Show notes tab in the search screen
- Semantic search result metadata (`total_is_exact`) with an approximate-total indicator in the UI
- Profile avatars stored in local/S3 media storage and served through `GET /api/v1/users/{id}/avatar`, with legacy data URL fallback
- RTL layout support using logical Tailwind properties, plus right-side sheet placement for Arabic
- Translations for the new inbox, playlist, jobs, notes search, and search UI strings in all supported languages
- Queue screen artwork thumbnails

### Changed

- Unified artwork fallback (episode image, then podcast image) across queue, library, transcripts, semantic results, playlists, inbox, and show notes search
- Semantic search candidate pool is capped at 200 and reports whether totals are exact
- Media downloads emit progress callbacks for job tracking

## [0.1.3] - 2026-12-22

### Added

- Stats: month labels above the activity heatmap
- Stats: CSV (daily activity) and JSON (full overview) export buttons
- Stats: instant hover/focus readout for heatmap cells and month-over-month (`MoM`) badge on the monthly chart

### Fixed

- Stats: scale heatmap gradient using the 90th percentile of active days so outliers stay at maximum without flattening normal days
- Stats: soften peak heatmap cell opacity (`bg-primary/80`)
- Stats: align hourly chart bar bottoms with a fixed label height
- Stats: scale top podcast bars relative to the #1 show (100% width) while keeping total share percentages
- Navigation: remove duplicate Settings link from top nav (kept in account menu)

## [0.1.2] - 2026-12-22

### Added

- Built-in periodic maintenance scheduler inside `mion-server` (`POLL_INTERVAL_SECONDS`, minimum 60s), so RSS refreshes, auto-downloads, and cleanup run automatically without an external cron job
- Startup warning when `APP_KEY` is missing, so misconfiguration is visible in the logs immediately

### Changed

- Release CI: split `binaries-linux` and `binaries-macos` so multi-arch Docker images never wait on macOS runner queues

## [0.1.1] - 2026-12-22

### Added

- Mopidy plugin (`mopidy-mion/`): browses Mion podcasts, queue, playlists and library search over the REST API and resolves streams per playback
- `GET /api/v1/episodes/{id}/stream-url` returns a fresh player stream URL for one accessible episode
- Web: semantic search mode switch (Hybrid / Semantic / Keyword) and embedding index status with a rebuild button in settings
- Web: collapse header navigation into a menu sheet on small screens, label the settings player sample as a preview, localize the download label, and toggle the shared-library button between share and unshare
- API: `GET /api/v1/version` includes the Mion version and the home header shows `Mion 0.1.1`
- CI: Docker image smoke test that boots a fresh container and checks `/api/v1/setup/status`
- Full-screen player: `MarqueeText` component that scrolls overflowing episode titles and podcast names (with edge fade and `prefers-reduced-motion` support)
- Full-screen player: `<kbd>` keycap styling for keyboard shortcut hints

### Fixed

- Security: route outbound HTTP clients through a DNS resolver that filters blocked addresses, disable automatic redirects on validated clients, and stream response bodies with a byte limit before buffering
- Security: expand blocked SSRF ranges (0.0.0.0/8, 198.18.0.0/15, 192.0.0.0/24, 240.0.0.0/4, IPv6 site-local and IPv4-compatible) and reject traversal or absolute keys in local media paths
- Security: rate-limit gPodder Basic authentication, add timing equalization for unknown accounts, reject reused TOTP steps, consume recovery codes atomically with constant-time comparison, and use the `hmac` crate for signed tokens
- Backend: log and preserve corrupt `server_settings.json` instead of silently replacing it with defaults, and store settings with 0600 permissions on Unix
- Backend: serialize playlist item insertion in a transaction, sanitize forwarded origin headers, and avoid a panic in semantic snippet extraction with expanding Unicode lowercase characters
- Docker: run database migrations before starting the server so a fresh volume initializes on first boot
- Semantic search: restrict Qdrant searches to accessible podcasts, deduplicate hybrid results per episode, and clean up orphaned points on reindex instead of deleting the collection
- Web: hide the player bar footer when nothing is playing, await logout before navigating, and tidy the settings preview
- Web: detect the initial language from the browser's ordered language preferences and fall back to English, defaulting the HTML lang attribute to `en`
- Full-screen player: height-responsive artwork (`dvh`) and `lg:overflow-hidden` to eliminate unwanted outer vertical scrolling
- Full-screen player: remove duplicate top borders in empty Queue, Show Notes, and Chapters tab states
- Docker: use `ubuntu:24.04` base image in `docker/Dockerfile.prebuilt` to match glibc 2.39 of GitHub Actions prebuilt binaries
- Docker: set `SERVER_HOST=0.0.0.0` and `SERVER_PORT=8000` in `Dockerfile` and `Dockerfile.prebuilt` for reverse-proxy deployments
- Backend: log underlying errors in OIDC discovery and gPodder JSON parsing instead of discarding them, and drop an unfulfilled clippy expectation in `nfo.rs`

### Changed

- Release CI: build `linux/amd64` and `linux/arm64` Docker images natively using prebuilt binary/web artifacts, reducing release time from ~60 min (QEMU) to ~10 min
- Release CI: download only `binary-*` and `web-bundle` artifacts when creating the GitHub Release
- Semantic search docs: note that loopback Qdrant/Ollama endpoints require `ALLOW_PRIVATE_URLS=true` and describe the new orphan cleanup behavior

## [0.1.0] - 2026-12-21

Initial release of Mion, a self-hosted podcast server and web player built with Rust (`laravel-rust`) and SvelteKit.

### Added

- **Backend & Storage**
  - SQLite backend (with optional `postgres` feature flag) and SPA static serving
  - Authentication, API keys (with self-revoke guard), user management, and OIDC (Authorization Code + PKCE S256) SSO
  - Podcast catalog, RSS sync (`feed-rs 2.3.1`) with SSRF guard, and OPML import/export
  - Streaming media downloads, HTTP `Range`/`If-Range` serving, storage usage API, and auto-cleanup policies
  - S3-compatible media storage via `object_store`
  - Transcription and full-text search
  - Scheduled `mion:maintenance` command (RSS refresh, auto-download, cleanup)
  - Batch progress sync, gPodder API v2 sync & device endpoints
  - Webhook notifications (with test endpoint) and system info/backup
  - User tags, favorites, playlists, stacked queue, and episode resume / played status tracking
  - Built-in MCP server endpoint and OpenAPI specification
- **Web UI (SvelteKit SPA)**
  - Library (`/podcasts`, list/grid views, filters, tags), discovery (`/discover`), search, charts (country/genre), and episode detail pages
  - Full-screen podcast player with tabs, chapters, voice boost, ambient tint, play-today batch, and last-played restoration
  - Playback statistics with calendar heatmap, monthly/hourly/client charts, and yearly review dialog
  - Categorized settings (playback UX preferences, server settings, webhooks, backups, user management)
  - PWA offline support (Service Worker, Cache API, IndexedDB queue)
  - Theme toggle (light/dark) and bundled Fontsource variable fonts
  - Multi-language i18n (including `ja`, `en`, `pt-BR`, `zh-Hant`, `it`, `ru`, and more)
- **Docker & CI/CD**
  - Multi-stage `docker/Dockerfile` with BuildKit cache mounts and `BASE_PATH` sub-path support
  - GitHub Actions CI (`ci.yml`) for backend checks, web checks, and Docker build verification
  - Tag-driven release workflow (`release.yml`) publishing multi-arch (`linux/amd64`, `linux/arm64`) Docker images to GHCR and Linux binaries (`x86_64`, `aarch64`)

### Documentation

- README (`README.md`, `README.ja.md`) covering transcription, S3 storage, and releases
