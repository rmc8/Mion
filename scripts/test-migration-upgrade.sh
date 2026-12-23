#!/usr/bin/env bash
# Verifies that a database created by an older schema migrates forward cleanly.
# Usage: scripts/test-migration-upgrade.sh [path-to-backend-binary]
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=${1:-"$ROOT/backend/target/debug/backend"}
if [[ ! -x "$BIN" ]]; then
  echo "backend binary not found: $BIN" >&2
  exit 1
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

export APP_KEY
APP_KEY="base64:$(head -c 32 /dev/urandom | base64)"
export DATA_DIR="$TMP/data"
export MEDIA_DIR="$TMP/media"
export STATIC_DIR="$TMP/static"
mkdir -p "$DATA_DIR/db" "$MEDIA_DIR/.tmp" "$STATIC_DIR"
export DB_CONNECTION=sqlite
export DATABASE_URL="sqlite://$DATA_DIR/db/mion.sqlite?mode=rwc&journal_mode=wal&synchronous=normal&busy_timeout=5000"

"$BIN" migrate --force >/dev/null

DB="$DATA_DIR/db/mion.sqlite"
# Reconstruct an older v0.1.7-era schema: remove the tables and column added by recent migrations.
sqlite3 "$DB" <<'SQL'
DELETE FROM migrations WHERE migration IN (
  '0001_01_01_000023_create_episode_shares_table',
  '0001_01_01_000024_create_favorite_categories_tables',
  '0001_01_01_000025_create_smart_playlists_table',
  '0001_01_01_000029_create_person_follows_table',
  '0001_01_01_000031_make_episode_share_expiry_nullable'
);
DROP TABLE favorite_category_items;
DROP TABLE favorite_categories;
DROP TABLE smart_playlists;
DROP TABLE person_follows;
DROP TABLE episode_shares;
SQL

"$BIN" migrate --force >/dev/null

tables=$(sqlite3 "$DB" "SELECT name FROM sqlite_master WHERE type='table' AND name IN ('episode_shares','favorite_categories','favorite_category_items','smart_playlists','person_follows') ORDER BY name;")
[[ "$tables" == $'episode_shares\nfavorite_categories\nfavorite_category_items\nperson_follows\nsmart_playlists' ]]
nullable=$(sqlite3 "$DB" "SELECT \"notnull\" FROM pragma_table_info('episode_shares') WHERE name='expires_at';")
[[ "$nullable" == "0" ]]

echo "migration upgrade test passed"
