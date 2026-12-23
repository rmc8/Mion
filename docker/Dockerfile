# syntax=docker/dockerfile:1.7

# Stage 1: Build SvelteKit SPA (static output)
FROM node:22-slim AS web-builder
ENV PNPM_HOME="/pnpm"
ENV PATH="$PNPM_HOME:$PATH"
RUN corepack enable

WORKDIR /web
# Optional sub-path deployment, e.g. --build-arg BASE_PATH=/podcast
ARG BASE_PATH=
ENV BASE_PATH=${BASE_PATH}
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN --mount=type=cache,id=mion-pnpm,target=/pnpm/store \
    pnpm install --frozen-lockfile

COPY web/ ./
RUN pnpm build

# Stage 2: Build Rust backend (Laravel for Rust)
FROM rust:slim-bookworm AS rust-builder
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked \
    --mount=type=cache,target=/var/lib/apt,sharing=locked \
    apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev ca-certificates

WORKDIR /backend
COPY backend/ ./
RUN --mount=type=cache,id=mion-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=mion-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=mion-cargo-target,target=/backend/target \
    cargo build --release --locked \
    && cp /backend/target/release/backend /usr/local/bin/mion-server

# Stage 3: Runtime image (amd64 / arm64)
FROM debian:bookworm-slim AS runtime
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked \
    --mount=type=cache,target=/var/lib/apt,sharing=locked \
    apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl libssl3 tzdata \
    && useradd --system --create-home --home-dir /app --uid 1000 mion

WORKDIR /app
RUN mkdir -p /app/data/db /app/data/media/.tmp /app/static \
    && chown -R mion:mion /app

COPY --from=rust-builder --chown=mion:mion /usr/local/bin/mion-server /app/mion-server
COPY --from=web-builder --chown=mion:mion /web/build /app/static

USER mion
EXPOSE 8000
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT:-8000}/up" >/dev/null || exit 1

ENV HOST=0.0.0.0
ENV PORT=8000
ENV SERVER_HOST=0.0.0.0
ENV SERVER_PORT=8000
ENV DB_CONNECTION=sqlite
ENV DATABASE_URL=sqlite:///app/data/db/mion.sqlite?mode=rwc&journal_mode=wal&synchronous=normal&busy_timeout=5000
ENV DATA_DIR=/app/data
ENV MEDIA_DIR=/app/data/media
ENV STATIC_DIR=/app/static

CMD ["sh", "-c", "/app/mion-server migrate --force && exec /app/mion-server"]
