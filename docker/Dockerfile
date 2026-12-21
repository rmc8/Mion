# Stage 1: Build SvelteKit SPA (static output)
FROM node:22-slim AS web-builder
ENV PNPM_HOME="/pnpm"
ENV PATH="$PNPM_HOME:$PATH"
RUN corepack enable

WORKDIR /web
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile

COPY web/ ./
RUN pnpm build

# Stage 2: Build Rust backend (Laravel for Rust)
FROM rust:slim AS rust-builder
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /backend
COPY backend/ ./
RUN cargo build --release

# Stage 3: Runtime image (amd64 / arm64)
FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libssl3 tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /app --uid 1000 mion

WORKDIR /app
RUN mkdir -p /app/data/db /app/data/media/.tmp /app/static \
    && chown -R mion:mion /app

COPY --from=rust-builder --chown=mion:mion /backend/target/release/backend /app/mion-server
COPY --from=web-builder --chown=mion:mion /web/build /app/static

USER mion
EXPOSE 8000

ENV HOST=0.0.0.0
ENV PORT=8000
ENV DB_CONNECTION=sqlite
ENV DATABASE_URL=sqlite:///app/data/db/mion.sqlite?mode=rwc&journal_mode=wal&synchronous=normal&busy_timeout=5000
ENV DATA_DIR=/app/data
ENV MEDIA_DIR=/app/data/media
ENV STATIC_DIR=/app/static

CMD ["/app/mion-server"]
