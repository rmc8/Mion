<p align="center">
  <img src="./assets/mion.svg" alt="Mion logo" width="112" height="112" />
</p>

<h1 align="center">Mion</h1>

<p align="center">
  Self-hosted podcast server. A Rust backend and SvelteKit SPA served on one port.
</p>

<p align="center">
  <a href="https://github.com/rmc8/Mion/actions/workflows/ci.yml">
    <img src="https://github.com/rmc8/Mion/actions/workflows/ci.yml/badge.svg" alt="CI status" />
  </a>
</p>

<p align="center">
  <a href="./README.ja.md">日本語</a>
</p>

Website: <https://mion.rmc-8.com/>

Mion is a self-hosted podcast server for subscriptions, playback, downloads, and sync. The backend is Laravel for Rust (axum) and the frontend is a SvelteKit SPA, with the web UI, API, and media streaming on one origin. Data is stored in SQLite by default, so you can run it with one binary and its volumes.

## Features

- Multi-user accounts with roles (admin / manager / user / guest), API keys, and OIDC (SSO) login
- Shared library: mark podcasts as shared so every active user can browse, listen, and keep progress
- RSS subscriptions with scheduled refresh (ETag / Last-Modified, feed move tracking) and OPML import/export
- Apple Podcasts directory search and charts
- Optional Podcast Index directory search, subscriptions from Apple Podcasts show URLs, YouTube channel / playlist / video URLs, and (with `YTDLP_ENABLED=true`) Twitch and Dailymotion channel URLs
- Streaming playback with HTTP Range / If-Range / HEAD support, plus local downloads
- Video podcast episodes (video enclosure playback in a small overlay player; YouTube episodes open externally)
- Playback position save and restore, play queue, continuous playback, playlists, favorites with custom categories, tags
- Bulk episode actions (mark played/unplayed, queue, delete downloads) from show pages
- Chromecast casting from Chromium browsers with a short-lived signed media URL
- Per-show auto-download, auto-queue of new episodes, and auto-cleanup settings, plus a configurable download filename template (`{podcast}`, `{episode}`, `{episode_id}`, `{date}`, `{year}`)
- Automatic daily SQLite backups (consistent `VACUUM INTO` snapshots, 7-day retention)
- Listening stats dashboard (period totals, heatmap, show rankings) and a paged listening history page
- Podcasting 2.0 `podcast:transcript` import and full-text transcript search
- Library-wide search across subscribed shows and episodes, plus Kodi-compatible `.nfo` export
- Transcript search with optional semantic (embedding) search and hybrid keyword + vector ranking, plus RAG-style library Q&A with timestamped citations
- Light/dark/system themes with six accent colors, a custom accent, layout density, font family, corner radius, font size, and saved theme presets
- 20 UI languages (English, Japanese, German, Spanish, French, Italian, Korean, Portuguese (BR), Russian, Simplified/Traditional Chinese, Dutch, Polish, Turkish, Vietnamese, Indonesian, Thai, Hindi, Ukrainian, and Arabic with RTL layout). The initial language follows the browser language preferences and falls back to English
- External player and ecosystem exports: M3U playlists for Mopidy/Kodi and a minimal Audiobookshelf-compatible API under `/abs` (including bookmarks and collections)
- Personal RSS feed of downloaded episodes, public episode share links (no expiry by default, optional 60-second to 30-day expiry), and ad skipping from chapters and SponsorBlock
- Saved searches and condition-based smart playlists (query, status, favorite, duration, date, podcast/tag, sort) that can queue matching episodes
- Podcast metadata, cover image, and episode metadata/chapter editing with reset to feed values (admin/manager only; edits survive feed refreshes)
- Local audio upload and folder import (admin/manager) with filename metadata extraction (`Artist - Title`), authenticated streaming, and rescan that removes missing files
- Podcasting 2.0 extensions: persons (hosts/guests), funding links, value/recipients, seekable soundbites, and live items, plus host following across shows with a dedicated `/hosts` page
- TOTP two-factor authentication with recovery codes and httpOnly session cookie auth
- Optional transcription via OpenAI, Groq, Google AI, OpenRouter, Bifrost, OpenCodeGo, OpenAI-compatible endpoints, Ollama, or local whisper.cpp
- Subscription and playback-position sync with AntennaPod / Kasts via the gPodder API v2 (including settings, favorites, chapters, lists, combined updates, and a Nextcloud gPodder Sync alias)
- Mobile sync API for MionMobile: idempotent `/api/v1/progress` updates, resumable `/api/v1/sync/events` SSE (`Last-Event-ID`), API key rotation, and per-podcast/tag downloaded-feed filters
- Installable as a PWA with offline playback
- OpenAPI schema and MCP (HTTP JSON-RPC 2.0) for external agents (including `semantic_search` and `ask_library`)

- Webhook notifications (generic JSON, ntfy, Gotify, Telegram Bot)
- SQLite backup download/restore API and admin screen

## Quick start (Docker)

Run the prebuilt image (no source build needed):

```sh
docker run -d --name mion -p 8000:8000 \
  -v mion-db:/app/data/db -v mion-media:/app/data/media \
  ghcr.io/rmc8/mion:latest
```

Open `http://localhost:8000` and create the first admin account. `APP_KEY` is generated automatically on first start and stored at `/app/data/db/app_key` inside the database volume. To supply your own key instead, add `-e APP_KEY=base64:...`.

To change the published host port, use `-p <port>:8000` or set `MION_PORT` in `.env` with Compose.

### Build from source

```sh
cp .env.example .env
docker compose up --build -d
```

> [!NOTE]
> Data is stored in the named volumes `mion-db` (SQLite) and `mion-media` (audio files). Removing the container leaves the data in place; back it up separately.

To deploy under a subpath (for example `https://example.com/podcast/`), set `BASE_PATH=/podcast` in `.env` before building.

## Local development

You need Rust (matching `rust-version` in `backend/Cargo.toml`, edition 2024), Node.js 22 or newer, and pnpm.

### Backend

```sh
cd backend
cp .env.example .env
cargo run
```

By default the server listens on `0.0.0.0:8000` and stores SQLite and media under `backend/storage/app`.

### Frontend

```sh
cd web
pnpm install
pnpm dev
```

The dev server proxies `/api` and `/media` to `http://localhost:8000`. The production build goes to `web/build` via `pnpm build`, which the backend serves from `STATIC_DIR`. The build precompresses assets to `.br`/`.gz`, and the backend serves the compressed variant when `Accept-Encoding` allows it.

## Configuration

The main environment variables are listed below. See `.env.example` for every variable and its default.

| Variable | Default | Description |
| --- | --- | --- |
| `HOST` / `PORT` | `0.0.0.0` / `8000` | Listen address and port |
| `MION_PORT` | `8000` | Host port published by `docker compose` |
| `APP_KEY` | auto-generated | Session and secret encryption key. Generated automatically on first start and persisted at `<DATA_DIR>/db/app_key` when unset |
| `APP_URL` | `http://localhost:8000` | Public URL (used for OIDC redirects and similar) |
| `DATA_DIR` | `storage/app` | Directory for SQLite and server settings |
| `MEDIA_DIR` | `storage/app/media` | Local directory for downloaded audio and scratch files; also the local cover cache |
| `MEDIA_DISK` | `local` | Media storage backend: `local` or `s3` |
| `S3_ENDPOINT` / `S3_BUCKET` / `S3_REGION` | empty / empty / `us-east-1` | S3-compatible endpoint, bucket, and region |
| `S3_ACCESS_KEY_ID` / `S3_SECRET_ACCESS_KEY` | empty | S3 credentials (can also come from the standard AWS environment variables) |
| `S3_PREFIX` | empty | Key prefix inside the bucket |
| `S3_ALLOW_HTTP` | `false` | Allow HTTP endpoints such as local MinIO |
| `S3_VIRTUAL_HOSTED_STYLE` | `false` | Use virtual-hosted-style S3 requests instead of path style |
| `STATIC_DIR` | `../web/build` | Directory served as the built SPA |
| `DB_CONNECTION` / `DATABASE_URL` | SQLite (WAL) | Set `pgsql` and a connection string to use PostgreSQL |
| `POLL_INTERVAL_SECONDS` | `3600` | Scheduler interval (feed refresh, auto-download, cleanup) |
| `MAX_PARALLEL_DOWNLOADS` | `2` | Maximum concurrent downloads. Extra downloads wait; rejected with `507 INSUFFICIENT_STORAGE` when free disk space is insufficient |
| `COOKIE_SECURE` | `false` | Set `true` on HTTPS to add `Secure` to cookies |
| `ALLOW_PRIVATE_URLS` | `false` | Allow fetching and subscribing to private and loopback URLs |
| `MEDIA_PROXY_ENABLED` / `MEDIA_PROXY_REFERER` / `MEDIA_PROXY_TIMEOUT_SECONDS` | `true` / empty / `30` | Proxy un-downloaded episode audio through Mion (`Range` / `HEAD` / `If-Range` passthrough, SSRF guard) with an optional upstream `Referer` |
| `AUDIO_TRANSCODE_ENABLED` / `FFMPEG_BINARY` / `AUDIO_TRANSCODE_CACHE_ENABLED` | `false` / `ffmpeg` / `true` | Optional on-demand audio transcoding (`smooth` 32 kHz/48 kbps mono, `standard` 44.1 kHz/96 kbps, `high` 44.1 kHz/128 kbps). `ffmpeg` is not bundled; enabling it requires ffmpeg on the host and adds CPU load (Raspberry Pi deployments should benchmark first) |
| `AUDIO_CUT_ENABLED` | `false` | Optional ad-cut redistribution job using `FFMPEG_BINARY`; `POST /api/v1/episodes/{id}/cut` creates a cached cut served for `processing_mode=cut` |
| `YTDLP_ENABLED` / `YTDLP_BINARY` / `YTDLP_COOKIES_FILE` / `YTDLP_AUDIO_QUALITY` / `YTDLP_EXTRA_ARGS` | `false` / `yt-dlp` / empty / `5` / empty | Optional YouTube/stash downloads through `yt-dlp` (not bundled; YouTube episodes and non-direct stash URLs stay non-downloadable when disabled), with optional cookies file, audio quality preset, and extra arguments |
| `YTDLP_REDOWNLOAD_DAYS` / `YTDLP_RETRY_MAX` | `0` / `2` | Re-download YouTube media older than N days to refresh quality and SponsorBlock segments (`0` disables); retry failed yt-dlp downloads up to N times and send a single failure digest webhook per maintenance cycle |
| `OIDC_ENABLED` and other `OIDC_*` | disabled | SSO through an external IdP |
| `BASE_PATH` | empty | Base path for a subpath deployment (frontend build only) |
| `SPONSORBLOCK_ENABLED` / `SPONSORBLOCK_API_URL` / `SPONSORBLOCK_CATEGORIES` | `true` / `https://sponsor.ajay.app` / `sponsor,selfpromo` | SponsorBlock skip-segment lookup (only `skip` action items are used) |
| `PODCASTINDEX_KEY` / `PODCASTINDEX_SECRET` / `PODCASTINDEX_API_URL` | empty / empty / `https://api.podcastindex.org/api/1.0` | Podcast Index directory search (enabled when both key and secret are set) |
| `VECTOR_BACKEND` | `sqlite` | Semantic search vector store: `sqlite` (chunks and JSON embeddings in SQLite) or `qdrant` |
| `QDRANT_URL` / `QDRANT_API_KEY` / `QDRANT_COLLECTION` | empty / empty / `mion_transcripts` | External Qdrant vector store when `VECTOR_BACKEND=qdrant` |

> [!WARNING]
> With `ALLOW_PRIVATE_URLS=false` (the default), Mion rejects feeds on private networks and loopback addresses to prevent SSRF. Set it to `true` only if you subscribe to feeds hosted on your LAN.

## Integrations

| Integration | Endpoint / setting |
| --- | --- |
| gPodder | Server URL `https://<host>/api/2/`, username is the login email, password is an API key or the account password; Nextcloud gPodder Sync clients can use `https://<host>/index.php/apps/gpoddersync/` |
| REST API | `/api/v1/*`, authenticated with `Authorization: Bearer <API_KEY>` or `X-API-Key` |
| OpenAPI | `/api/v1/openapi.json` |
| MCP | `POST /api/v1/mcp` (JSON-RPC 2.0). Tools for subscriptions, search, queue, playlists, hosts, bookmarks, and stats |
| Webhook | Set the URL and events (`new_episode` / `feed_error`) in the admin screen |
| Podcast Index | `GET /api/v1/podcasts/podcastindex/config` and `/search` when API keys are configured |
| SponsorBlock | `GET /api/v1/episodes/{id}/skip-segments` merges chapter ads with SponsorBlock segments |
| YouTube | Paste a channel, `@handle`, playlist, or video URL into the RSS subscription field or `POST /api/v1/podcasts` |
| Apple Podcasts / Twitch / Dailymotion | Paste an Apple Podcasts show URL to resolve its RSS feed; Twitch and Dailymotion channel URLs subscribe when `YTDLP_ENABLED=true` |
| Chromecast | The cast button in the player bar creates a 12-hour signed token via `POST /api/v1/cast/sessions?episode_id=...` |
| M3U (Mopidy / Kodi) | `GET /api/v1/library/m3u`, `/podcasts/{id}/m3u`, `/playlists/{id}/m3u`, and `/queue/m3u` (rotates a dedicated player token) |
| Mopidy plugin | `mopidy-mion/` installs a Mopidy extension that browses podcasts, queue, and playlists over the API and resolves streams via `GET /api/v1/episodes/{id}/stream-url` |
| Audiobookshelf-compatible API | Set the server URL to `https://<host>/abs`; login, libraries, items, search, cover, download/play (Range), and progress endpoints are available |
| Transcription | Configure the provider, API key, base URL, model, and language under Settings → Automation. Podcasting 2.0 transcripts are fetched on demand; search transcripts at `/search` or `GET /api/v1/transcripts/search` |
| Semantic search / RAG | Configure embedding and answer providers (`openai`, `openai_compatible`, `ollama`) under Settings → Automation. `GET /api/v1/semantic/search?q=&mode=hybrid`, `POST /api/v1/semantic/ask`, `GET /api/v1/semantic/status`, and `POST /api/v1/semantic/reindex` (admin). Falls back to keyword search when embeddings are unavailable |

Webhooks pick the sender from the URL. ntfy receives plain text, Gotify receives `title` / `message` / `priority`, and Telegram receives `chat_id` and `text` at a Bot API URL with a `chat_id` query parameter. Any other URL receives a generic JSON payload.

Roles control what each account can do: `admin` manages users, server settings, and library sharing; `manager` manages shared library flags and can refresh shared shows; `user` manages their own subscriptions, progress, queues, downloads, and transcription; `guest` can browse and listen to the shared library (including progress and queue) but cannot subscribe, download, or transcribe. Bulk actions live at `POST /api/v1/library/bulk`. See `mion-docs/guide/integrations.md` for the external integration details and Audiobookshelf compatibility scope.

Video episodes play in a small overlay `<video>` player using the episode artwork as poster. YouTube episodes (`video/youtube`) resolve through the YouTube Atom feed and open in a new tab when played. Mion rejects download requests for YouTube episodes and transcription of video episodes.

## Operations

### S3-compatible media storage

Set `MEDIA_DISK=s3` to store episode audio and cached podcast covers in S3-compatible object storage such as AWS S3, MinIO, Cloudflare R2, or Backblaze B2.

```env
MEDIA_DISK=s3
S3_ENDPOINT=http://minio:9000
S3_BUCKET=mion-media
S3_REGION=us-east-1
S3_ACCESS_KEY_ID=minioadmin
S3_SECRET_ACCESS_KEY=minioadmin
S3_PREFIX=mion
S3_ALLOW_HTTP=true
```

Object keys are stored in `episode_files.local_path` (for example `podcasts/3/ep-42.mp3`). Local storage remains the default, and existing local files are still readable after an upgrade. Switching an existing deployment to S3 does not migrate previously downloaded local files. Local transcription may still use temporary files under `MEDIA_DIR`, and `S3_ENDPOINT` is not SSRF-filtered because it comes from the trusted server environment.

### Releases

Pushing a tag such as `v0.2.1` runs the test suite and publishes:

- a multi-architecture Docker image (`linux/amd64`, `linux/arm64`) to `ghcr.io/<owner>/<repo>`
- a GitHub Release with Linux and macOS binary archives plus SHA-256 checksums
- a static web bundle archive (`web/build`)

### Reverse proxy and subpaths

Forward traffic from a reverse proxy to the backend (default `127.0.0.1:8000`). When serving over HTTPS, set `COOKIE_SECURE=true` and `APP_URL=https://<host>`. The backend handles history-routing fallback for the SPA, so the proxy needs no rewrite rules.

Subpath deployments build the frontend with `BASE_PATH=/podcast pnpm build` (Docker: `--build-arg BASE_PATH=/podcast`), and the proxy strips the prefix before forwarding. A trailing slash as in `proxy_pass http://127.0.0.1:8000/;` removes `/podcast/`.

### Backup and restore

The maintenance scheduler creates one consistent SQLite snapshot per day with `VACUUM INTO` and keeps the newest 7 files in `<database directory>/backups/mion-YYYYMMDD.sqlite` (inside `mion-db` for Docker deployments).

```sh
# Download a consistent snapshot via the admin API
curl -H "Authorization: Bearer <API_KEY>" \
  -o mion-backup.sqlite \
  https://podcast.example.com/api/v1/system/backup
```

Offline copies from the volume are still supported. Save the media directory separately with `tar` or a volume snapshot.

Restore through the admin API with the downloaded snapshot; Mion validates the SQLite file, snapshots the current database to `<database directory>/backups/pre-restore-*.sqlite`, and swaps the restored database in:

```sh
curl -X POST -H "Authorization: Bearer <API_KEY>" \
  -H "Content-Type: application/octet-stream" \
  --data-binary @mion-backup.sqlite \
  https://podcast.example.com/api/v1/system/backup/restore
```

You can also restore offline: stop the service, move `mion.sqlite` (plus `-wal` / `-shm`) aside, and place the backup in its spot. The schema is migrated on startup, so do not move a database from a newer version back to an older binary.

## Database

The default SQLite setup (`journal_mode=wal`, `synchronous=normal`, `busy_timeout=5000`) targets personal and small-team use: hundreds of shows, tens of thousands of episodes, and a few users.

PostgreSQL is available as an option behind the `postgres` Cargo feature. Choose it when you have heavy concurrent writes, run multiple instances behind a load balancer, or want to handle backups and monitoring at the database level. Transcript full-text search uses the `pg_trgm` extension with a GIN trigram index and `ILIKE` substring matching on PostgreSQL so non-space-delimited languages like Japanese work.

```sh
cd backend
cargo build --release --features postgres
```

```env
DB_CONNECTION=pgsql
DATABASE_URL=postgres://mion:password@postgres:5432/mion
```

## Tests and CI

```sh
# backend
cd backend
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo test --features postgres --all-targets   # against a PostgreSQL 16 instance
cargo check --features postgres
cargo bench --bench core

# load test against a running instance
node scripts/load-test.mjs --url http://127.0.0.1:8000 --path /up --requests 200 --concurrency 10

# web
cd web
pnpm check
pnpm test
pnpm build
pnpm openapi:check
pnpm perf:budget
BASE_PATH=/podcast pnpm build
pnpm test:e2e
```

`.github/workflows/ci.yml` runs the same checks and a PostgreSQL job, checks the migration upgrade path with `scripts/test-migration-upgrade.sh`, and builds the Docker image. `backend/tests/fuzz.rs` feeds deterministically generated inputs to the RSS, range, TOTP, transcript, OPML, filename, and YouTube URL parsers.

## Repository layout

```text
Mion/
├── assets/               # Logo and brand assets
├── backend/              # Rust backend (Laravel for Rust / axum)
│   ├── src/              # Handlers, models, services, support
│   ├── database/         # Migrations
│   └── tests/            # API integration tests
├── web/                  # SvelteKit SPA (pnpm, adapter-static)
├── docker/               # Multi-stage Dockerfile
├── mopidy-mion/          # Mopidy extension for external player integration
├── docker-compose.yml    # Self-hosting compose config
└── .env.example          # Environment variable defaults
```

## License

Copyright (C) 2026 k.rmc-8.com

Mion is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

See [LICENSE](./LICENSE) for the full text.
