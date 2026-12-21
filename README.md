<p align="center">
  <img src="./assets/mion.svg" alt="Mion logo" width="96" height="96" />
</p>

# Mion

Self-hosted podcast server built with **Laravel for Rust** (`backend/`), **SvelteKit SPA** (`web/`, managed with **pnpm**), and **Docker**.

## Structure

```text
Mion/
├── assets/               # Shared brand assets (mion.svg)
├── backend/              # Rust backend (Laravel for Rust)
├── web/                  # SvelteKit SPA frontend (pnpm, adapter-static)
├── mobile/               # (planned) Mobile app
├── docker/               # Multi-stage Dockerfile & .dockerignore
├── docker-compose.yml    # Self-hosting / local compose setup
└── .env.example
```

## Development

### Backend

```sh
cd backend
cargo run
```

### Frontend (Web)

```sh
cd web
pnpm install
pnpm dev
```

Dev server proxies `/api` and `/media` to `http://localhost:8000`.

### Docker

```sh
docker compose up --build
```
