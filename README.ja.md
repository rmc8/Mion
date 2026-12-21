<p align="center">
  <img src="./assets/mion.svg" alt="Mion logo" width="112" height="112" />
</p>

<h1 align="center">Mion</h1>

<p align="center">
  セルフホスト型Podcastサーバー。RustバックエンドとSvelteKit SPAを1つのポートで配信する。
</p>

<p align="center">
  <a href="https://github.com/rmc8/Mion/actions/workflows/ci.yml">
    <img src="https://github.com/rmc8/Mion/actions/workflows/ci.yml/badge.svg" alt="CI status" />
  </a>
</p>

<p align="center">
  <a href="./README.md">English</a>
</p>

Mionは、購読・再生・ダウンロード・同期をひとつにまとめた自前運用向けのPodcastサーバーです。バックエンドはLaravel for Rust（axum）、フロントエンドはSvelteKit SPAで構成し、Web UI・API・メディア配信を同一オリジンで提供します。データは既定でSQLiteに保存するため、単一バイナリとボリュームだけで運用できます。

## 機能

- マルチユーザーとロール管理、APIキー、OIDC (SSO)ログイン
- RSS購読と定期更新（ETag / Last-Modified、フィード移転の追従）、OPMLのインポート / エクスポート
- Apple Podcastsのディレクトリ検索とチャート取得
- HTTP Range / If-Range / HEADに対応したストリーミング再生とローカルダウンロード
- 再生位置の保存・復元、再生キュー、連続再生、プレイリスト、お気に入り、タグ
- 番組ごとの自動ダウンロード・自動クリーンアップ設定
- 聴取統計ダッシュボード（期間別集計、ヒートマップ、番組ランキング）
- gPodder API v2によるAntennaPod / Kastsとの購読・再生位置同期
- PWAとしてインストール可能。オフライン再生と多言語UI（日本語を含む）に対応
- OpenAPIスキーマ公開、MCP (HTTP JSON-RPC 2.0)による外部エージェント連携
- Webhook通知（汎用JSON、ntfy、Gotify、Telegram Bot）
- SQLiteバックアップAPIと管理画面

## クイックスタート（Docker）

```sh
cp .env.example .env

# APP_KEYを生成して.envのAPP_KEY=に設定
cd backend && cargo run -- key:generate --show && cd ..

docker compose up --build -d
```

`http://localhost:8000`を開き、最初の管理者アカウントを作成します。ホスト側の公開ポートは`.env`の`MION_PORT`で変更できます。

> [!NOTE]
> データは名前付きボリューム`mion-db`（SQLite）と`mion-media`（音声ファイル）に保存されます。コンテナを削除してもデータは残りますが、バックアップは別途取得してください。

サブパス（例: `https://example.com/podcast/`）へ配備する場合は、`.env`に`BASE_PATH=/podcast`を設定してビルドします。

## ローカル開発

必要な環境はRust（`backend/Cargo.toml`の`rust-version`準拠、edition 2024）、Node.js 22以上、pnpmです。

### バックエンド

```sh
cd backend
cp .env.example .env
cargo run
```

既定では`0.0.0.0:8000`で待ち受け、`backend/storage/app`にSQLiteとメディアを保存します。

### フロントエンド

```sh
cd web
pnpm install
pnpm dev
```

開発サーバーは`/api`と`/media`を`http://localhost:8000`へプロキシします。本番ビルドは`pnpm build`で、出力先は`web/build`です。バックエンドは`STATIC_DIR`からこのディレクトリを配信します。

## 設定

主な環境変数は次のとおりです。全項目と既定値は`.env.example`を参照してください。

| 変数 | 既定値 | 説明 |
| --- | --- | --- |
| `HOST` / `PORT` | `0.0.0.0` / `8000` | 待ち受けアドレスとポート |
| `MION_PORT` | `8000` | `docker compose`がホスト側に公開するポート |
| `APP_KEY` | なし | セッション暗号化用のキー。生成必須 |
| `APP_URL` | `http://localhost:8000` | 外部公開URL（OIDCのリダイレクト先などに使用） |
| `DATA_DIR` | `storage/app` | SQLiteとサーバー設定の保存先 |
| `MEDIA_DIR` | `storage/app/media` | ダウンロードした音声の保存先 |
| `STATIC_DIR` | `../web/build` | ビルド済みSPAの配信元 |
| `DB_CONNECTION` / `DATABASE_URL` | SQLite (WAL) | PostgreSQLを使う場合は`pgsql`と接続文字列を指定 |
| `POLL_INTERVAL_SECONDS` | `3600` | スケジューラ（フィード更新・自動DL・クリーンアップ）の実行間隔 |
| `MAX_PARALLEL_DOWNLOADS` | `2` | 同時ダウンロード数 |
| `COOKIE_SECURE` | `false` | HTTPS配備で`true`にしてCookieに`Secure`を付与 |
| `ALLOW_PRIVATE_URLS` | `false` | プライベート / ループバックURLの取得と購読を許可 |
| `OIDC_ENABLED`ほか`OIDC_*` | 無効 | 外部IdPによるSSO設定 |
| `BASE_PATH` | 空 | サブパス配備時のベースパス（フロントエンドのビルド時のみ） |

> [!WARNING]
> `ALLOW_PRIVATE_URLS=false`（既定）では、SSRF対策としてプライベートネットワークやループバック宛てのフィード取得・購読を拒否します。LAN内のフィードサーバーを購読する場合のみ`true`にしてください。

## 外部連携

| 連携 | エンドポイント / 設定 |
| --- | --- |
| gPodder | サーバーURL `https://<host>/api/2/`、ユーザー名はログインメール、パスワードはAPIキーまたはアカウントパスワード |
| REST API | `/api/v1/*`。`Authorization: Bearer <API_KEY>`または`X-API-Key`で認証 |
| OpenAPI | `/api/v1/openapi.json` |
| MCP | `POST /api/v1/mcp`（JSON-RPC 2.0）。購読管理、検索、キュー操作、プレイリスト、統計ツールを提供 |
| Webhook | 管理画面でURLと通知イベント（`new_episode` / `feed_error`）を設定 |

WebhookはURLから送信先を判定します。ntfyはプレーンテキスト、Gotifyは`title` / `message` / `priority`、Telegramは`chat_id`クエリ付きのBot API URLに`chat_id`と`text`を送り、それ以外は汎用JSONを送信します。

## 運用

### 逆プロキシとサブパス

リバースプロキシからバックエンド（既定`127.0.0.1:8000`）へ転送し、HTTPSで公開する場合は`COOKIE_SECURE=true`と`APP_URL=https://<host>`を設定します。SPAの履歴ルーティングはバックエンド側でフォールバックするため、プロキシでrewriteは不要です。

サブパス配備ではフロントエンドを`BASE_PATH=/podcast pnpm build`（Dockerでは`--build-arg BASE_PATH=/podcast`）でビルドし、プロキシ側でプレフィックスを剥がしてバックエンドへ転送します。`proxy_pass http://127.0.0.1:8000/;`のように末尾の`/`を付けると`/podcast/`が取り除かれます。

### バックアップと復元

```sh
# 管理APIから取得（WALの未反映分は含まれない）
curl -H "Authorization: Bearer <API_KEY>" \
  -o mion-backup.sqlite \
  https://podcast.example.com/api/v1/system/backup

# 一貫性が必要なら、サービス停止中にボリュームからコピー
docker compose stop mion
docker run --rm -v mion-db:/data -v "$PWD":/backup alpine \
  sh -c 'cp /data/mion.sqlite /backup/mion.sqlite'
docker compose start mion
```

WALを考慮したオンラインバックアップが必要な場合は、`sqlite3` CLIの`.backup`を`mion-db`ボリュームへマウントしたホストや別コンテナから実行してください。メディアディレクトリは`tar`やボリュームスナップショットで別途保存します。

復元時はサービスを停止し、`mion.sqlite`（と`-wal` / `-shm`）を退避してからバックアップを配置します。DBスキーマは起動時にマイグレーションされるため、より新しいバージョンのDBを古いバイナリへ戻さないでください。

## データベース

既定のSQLite（`journal_mode=wal`、`synchronous=normal`、`busy_timeout=5000`）は、個人から小規模チームの運用（数百番組・数万エピソード・数ユーザー）を想定しています。

PostgreSQLは任意の選択肢として`postgres` Cargo featureで維持しています。同時書き込みが多い、複数インスタンスで水平スケールする、DB側でバックアップや監視を行いたいといった場合に選択してください。

```sh
cd backend
cargo build --release --features postgres
```

```env
DB_CONNECTION=pgsql
DATABASE_URL=postgres://mion:password@postgres:5432/mion
```

## テストとCI

```sh
# backend
cd backend
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo check --features postgres

# web
cd web
pnpm check
pnpm test
pnpm build
BASE_PATH=/podcast pnpm build
```

`.github/workflows/ci.yml`が同じ検証とDockerイメージのビルドを実行します。

## リポジトリ構成

```text
Mion/
├── assets/               # ロゴなどブランドアセット
├── backend/              # Rustバックエンド（Laravel for Rust / axum）
│   ├── src/              # ハンドラ、モデル、サービス、サポート
│   ├── database/         # マイグレーション
│   └── tests/            # API統合テスト
├── web/                  # SvelteKit SPA（pnpm、adapter-static）
├── docker/               # マルチステージDockerfile
├── docker-compose.yml    # セルフホスト用compose設定
└── .env.example          # 環境変数の既定値
```
