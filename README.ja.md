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

Webサイト: <https://mion.rmc-8.com/>

Mionは購読・再生・ダウンロード・同期をひとつにまとめた自前運用向けのPodcastサーバーです。バックエンドはLaravel for Rust（axum）、フロントエンドはSvelteKit SPAで構成し、Web UI・API・メディア配信を同一オリジンで提供します。データは既定でSQLiteに保存するため、単一バイナリとボリュームだけで運用できます。

## 機能

- マルチユーザーとロール管理（admin / manager / user / guest）、APIキー、OIDC (SSO)ログイン
- 共有ライブラリ（番組を共有指定すると全ユーザーが閲覧・再生・進捗保存可能）
- RSS購読と定期更新（ETag / Last-Modified、フィード移転の追従）、OPMLのインポート / エクスポート
- Apple Podcastsのディレクトリ検索とチャート取得
- 任意のPodcast Indexディレクトリ検索、Apple Podcastsの番組URL、YouTubeのチャンネル・プレイリスト・動画URL、さらに`YTDLP_ENABLED=true`時にTwitch・DailymotionのチャンネルURLからの購読
- HTTP Range / If-Range / HEADに対応したストリーミング再生とローカルダウンロード
- 動画ポッドキャストの再生（動画エピソードは小窓プレイヤーで再生、YouTubeエピソードは外部で開く）
- 再生位置の保存・復元、再生キュー、連続再生、プレイリスト、カテゴリ付きのお気に入り、タグ
- エピソードの一括操作（再生済み・未再生・キュー追加・ダウンロード削除）
- Chromium系ブラウザからのChromecastキャスト（短期署名付きメディアURL）
- 番組ごとの自動ダウンロード・新着エピソードの自動キュー投入・自動クリーンアップ設定と、ダウンロードファイル名テンプレート（`{podcast}`・`{episode}`・`{episode_id}`・`{date}`・`{year}`）
- SQLiteの日次自動バックアップ（`VACUUM INTO`による一貫スナップショット、7世代保存）
- 聴取統計ダッシュボード（期間別集計、ヒートマップ、番組ランキング）とページング可能な視聴履歴一覧
- Podcasting 2.0の`podcast:transcript`取り込みと文字起こしの全文検索
- 購読番組・エピソードのライブラリ横断検索と、Kodi向け`.nfo`出力
- 文字起こしの意味検索（任意）とハイブリッド検索（キーワード＋ベクトルをRRFで統合）、引用タイムスタンプ付きのライブラリ質問応答（RAG）
- ライト/ダーク/システムテーマと6色のアクセントカラー、カスタムアクセント、レイアウト密度、フォント、角丸、文字サイズ、テーマプリセットの保存
- 20言語のUI（英語、日本語、ドイツ語、スペイン語、フランス語、イタリア語、韓国語、ポルトガル語（ブラジル）、ロシア語、簡体字・繁体字中国語、オランダ語、ポーランド語、トルコ語、ベトナム語、インドネシア語、タイ語、ヒンディー語、ウクライナ語、アラビア語（RTLレイアウト））。初期表示言語はブラウザの言語設定に従い、未対応の場合は英語。
- ダウンロード済みエピソードの個人RSSフィード出力、エピソード公開共有リンク（既定は無期限、60秒〜30日の期限指定も可能）、チャプターおよびSponsorBlockによる広告スキップ
- 保存検索と条件ビルダー型スマートプレイリスト（検索語、再生状態、お気に入り、再生時間、配信日、番組・タグ、並び順）から結果をキューへ追加
- 番組のメタデータ・カバー画像とエピソードのメタデータ・チャプターの編集（管理権限のみ。フィード再取得後も上書きを保持し、フィードの値へ戻すことも可能）
- ローカル音声のアップロードとフォルダ取り込み（管理権限のみ）。ファイル名（`アーティスト - タイトル`）からのメタデータ抽出、認証付きストリーミング、欠損ファイルを除去する再スキャンに対応
- Podcasting 2.0拡張：出演者（person）、支援リンク（funding）、value/受取人、シーク可能なサウンドバイト、ライブアイテム、番組横断の出演者フォローと`/hosts`画面
- TOTP二段階認証（リカバリコード付き）とhttpOnlyセッションCookie認証
- 任意の文字起こし（OpenAI、Groq、Google AI、OpenRouter、Bifrost、OpenCodeGo、OpenAI互換API、Ollama、ローカルwhisper.cpp）
- gPodder API v2によるAntennaPod / Kastsとの購読・再生位置同期（設定・お気に入り・チャプター・リスト・結合アップデート、Nextcloud gPodder Syncエイリアスに対応）
- MionMobile向けモバイル同期API: 更新IDによる`/api/v1/progress`の冪等更新、`Last-Event-ID`で再開できる`/api/v1/sync/events` SSE、APIキーのローテーション、ダウンロード済みフィードの番組・タグ別フィルタ
- PWAとしてインストール可能。オフライン再生と多言語UI（日本語を含む）に対応
- OpenAPIスキーマ公開、MCP (HTTP JSON-RPC 2.0)による外部エージェント連携（`semantic_search`・`ask_library`ツールを含む）
- 外部プレイヤー・外部ツール連携: Mopidy / Kodi向けM3U出力、`/abs`配下の最小Audiobookshelf互換API（ブックマーク・コレクションを含む）
- Webhook通知（汎用JSON、ntfy、Gotify、Telegram Bot）
- SQLiteバックアップの取得・復元APIと管理画面

## クイックスタート（Docker）

ビルド済みイメージをそのまま起動できます（ソースビルド不要）:

```sh
docker run -d --name mion -p 8000:8000 \
  -v mion-db:/app/data/db -v mion-media:/app/data/media \
  ghcr.io/rmc8/mion:latest
```

`http://localhost:8000`を開き、最初の管理者アカウントを作成します。`APP_KEY`は初回起動時に自動生成され、データベースボリューム内の`/app/data/db/app_key`に保存されます。独自のキーを使う場合は`-e APP_KEY=base64:...`を追加してください。ホスト側の公開ポートは`-p <port>:8000`、または`.env`の`MION_PORT`で変更できます。

### ソースからビルド

```sh
cp .env.example .env
docker compose up --build -d
```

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

開発サーバーは`/api`と`/media`を`http://localhost:8000`へプロキシします。本番ビルドは`pnpm build`で、出力先は`web/build`です。バックエンドは`STATIC_DIR`からこのディレクトリを配信します。ビルド時は`.br`/`.gz`へ事前圧縮され、バックエンドは`Accept-Encoding`に応じて圧縮版を返します。

## 設定

主な環境変数は次のとおりです。全項目と既定値は`.env.example`を参照してください。

| 変数 | 既定値 | 説明 |
| --- | --- | --- |
| `HOST` / `PORT` | `0.0.0.0` / `8000` | 待ち受けアドレスとポート |
| `MION_PORT` | `8000` | `docker compose`がホスト側に公開するポート |
| `APP_KEY` | 自動生成 | セッション・秘密情報の暗号化キー。未設定時は初回起動時に生成し `<DATA_DIR>/db/app_key` に保存 |
| `APP_URL` | `http://localhost:8000` | 外部公開URL（OIDCのリダイレクト先などに使用） |
| `DATA_DIR` | `storage/app` | SQLiteとサーバー設定の保存先 |
| `MEDIA_DIR` | `storage/app/media` | ダウンロードした音声と作業用ファイルの保存先。カバーキャッシュにも使用 |
| `MEDIA_DISK` | `local` | メディア保存先。`local`または`s3` |
| `S3_ENDPOINT` / `S3_BUCKET` / `S3_REGION` | 空 / 空 / `us-east-1` | S3互換エンドポイント、バケット、リージョン |
| `S3_ACCESS_KEY_ID` / `S3_SECRET_ACCESS_KEY` | 空 | S3の認証情報。標準のAWS環境変数でも指定可能 |
| `S3_PREFIX` | 空 | バケット内のキー接頭辞 |
| `S3_ALLOW_HTTP` | `false` | ローカルMinIOなどのHTTPエンドポイントを許可 |
| `S3_VIRTUAL_HOSTED_STYLE` | `false` | パス形式ではなく仮想ホスト形式のS3リクエストを使用 |
| `STATIC_DIR` | `../web/build` | ビルド済みSPAの配信元 |
| `DB_CONNECTION` / `DATABASE_URL` | SQLite (WAL) | PostgreSQLを使う場合は`pgsql`と接続文字列を指定 |
| `POLL_INTERVAL_SECONDS` | `3600` | スケジューラ（フィード更新・自動DL・クリーンアップ）の実行間隔 |
| `MAX_PARALLEL_DOWNLOADS` | `2` | 同時ダウンロードの上限。超過分は待機し、空き容量不足時は`507 INSUFFICIENT_STORAGE`で拒否 |
| `COOKIE_SECURE` | `false` | HTTPS配備で`true`にしてCookieに`Secure`を付与 |
| `ALLOW_PRIVATE_URLS` | `false` | プライベート / ループバックURLの取得と購読を許可 |
| `MEDIA_PROXY_ENABLED` / `MEDIA_PROXY_REFERER` / `MEDIA_PROXY_TIMEOUT_SECONDS` | `true` / 空 / `30` | 未ダウンロード音声をMion経由でプロキシ配信（`Range` / `HEAD` / `If-Range`透過、SSRF検証）。`MEDIA_PROXY_REFERER`で上流へ送る`Referer`を任意指定 |
| `AUDIO_TRANSCODE_ENABLED` / `FFMPEG_BINARY` / `AUDIO_TRANSCODE_CACHE_ENABLED` | `false` / `ffmpeg` / `true` | 任意のオンデマンド音声トランスコード（`smooth` 32 kHz/48 kbps モノラル、`standard` 44.1 kHz/96 kbps、`high` 44.1 kHz/128 kbps）。`ffmpeg`は同梱しないため有効化時は別途導入が必要で、Raspberry PiなどではCPU負荷を事前に確認 |
| `AUDIO_CUT_ENABLED` | `false` | 任意の広告カット再配信ジョブ（`FFMPEG_BINARY`を使用）。`POST /api/v1/episodes/{id}/cut`でキャッシュを作成し、`processing_mode=cut`の番組で配信 |
| `YTDLP_ENABLED` / `YTDLP_BINARY` / `YTDLP_COOKIES_FILE` / `YTDLP_AUDIO_QUALITY` / `YTDLP_EXTRA_ARGS` | `false` / `yt-dlp` / 空 / `5` / 空 | 任意のYouTube／スタッシュ向けダウンロード（`yt-dlp`非同梱。無効時はYouTubeエピソードと直接音声URL以外のスタッシュを取得不可）。Cookieファイル、音声品質、追加引数を指定可能 |
| `YTDLP_REDOWNLOAD_DAYS` / `YTDLP_RETRY_MAX` | `0` / `2` | N日経過したYouTubeメディアを再取得して品質とSponsorBlock区間を更新（`0`で無効）。失敗したyt-dlpダウンロードを最大N回リトライし、保守サイクルごとに失敗を1通のダイジェストWebhookへ集約 |
| `OIDC_ENABLED`ほか`OIDC_*` | 無効 | 外部IdPによるSSO設定 |
| `BASE_PATH` | 空 | サブパス配備時のベースパス（フロントエンドのビルド時のみ） |
| `SPONSORBLOCK_ENABLED` / `SPONSORBLOCK_API_URL` / `SPONSORBLOCK_CATEGORIES` | `true` / `https://sponsor.ajay.app` / `sponsor,selfpromo` | SponsorBlockのスキップ区間取得（`skip`アクションのみ使用） |
| `PODCASTINDEX_KEY` / `PODCASTINDEX_SECRET` / `PODCASTINDEX_API_URL` | 空 / 空 / `https://api.podcastindex.org/api/1.0` | Podcast Indexディレクトリ検索（キーとシークレットの両方を設定した場合に有効） |
| `VECTOR_BACKEND` | `sqlite` | 意味検索のベクトルストア。`sqlite`（チャンクとJSON埋め込みをSQLiteに保存）または`qdrant` |
| `QDRANT_URL` / `QDRANT_API_KEY` / `QDRANT_COLLECTION` | 空 / 空 / `mion_transcripts` | `VECTOR_BACKEND=qdrant`のときに使う外部Qdrantベクトルストア |

> [!WARNING]
> `ALLOW_PRIVATE_URLS=false`（既定）では、SSRF対策としてプライベートネットワークやループバック宛てのフィード取得・購読を拒否します。LAN内のフィードサーバーを購読する場合のみ`true`にしてください。

## 外部連携

| 連携 | エンドポイント / 設定 |
| --- | --- |
| gPodder | サーバーURL `https://<host>/api/2/`、ユーザー名はログインメール、パスワードはAPIキーまたはアカウントパスワード。Nextcloud gPodder Syncクライアントは`https://<host>/index.php/apps/gpoddersync/`を利用可能 |
| REST API | `/api/v1/*`。`Authorization: Bearer <API_KEY>`または`X-API-Key`で認証 |
| OpenAPI | `/api/v1/openapi.json` |
| MCP | `POST /api/v1/mcp`（JSON-RPC 2.0）。購読管理、検索、キュー操作、プレイリスト、出演者、ブックマーク、統計ツールを提供 |
| Webhook | 管理画面でURLと通知イベント（`new_episode` / `feed_error`）を設定 |
| Podcast Index | APIキー設定時に`GET /api/v1/podcasts/podcastindex/config`と`/search`を利用可能 |
| SponsorBlock | `GET /api/v1/episodes/{id}/skip-segments`がチャプター由来の広告区間とSponsorBlock区間を統合して返す |
| YouTube | RSS購読欄または`POST /api/v1/podcasts`にチャンネル・`@handle`・プレイリスト・動画URLを指定可能 |
| Chromecast | プレイヤーバーのキャストボタンが`POST /api/v1/cast/sessions?episode_id=...`で12時間有効な署名付きトークンを発行 |
| M3U (Mopidy / Kodi) | `GET /api/v1/library/m3u`、`/podcasts/{id}/m3u`、`/playlists/{id}/m3u`、`/queue/m3u`（専用プレイヤートークンをローテーション） |
| Mopidyプラグイン | `mopidy-mion/`の拡張をインストールすると、API経由で番組・キュー・プレイリストをブラウズし、再生時に`GET /api/v1/episodes/{id}/stream-url`でストリームURLを取得 |
| Audiobookshelf互換API | サーバーURLに`https://<host>/abs`を指定。ログイン、ライブラリ、アイテム、検索、カバー、ダウンロード・再生（Range対応）、進捗API、ブックマーク・コレクションAPIを提供 |
| 文字起こし | 設定画面の「Automation & notifications」でプロバイダー・APIキー・ベースURL・モデル・言語を設定。Podcasting 2.0の文字起こしは必要時に取得し、`/search`または`GET /api/v1/transcripts/search`で全文検索できます |
| 意味検索 / RAG | 設定画面の「Automation & notifications」で埋め込み・回答プロバイダー（`openai`、`openai_compatible`、`ollama`）を設定。`GET /api/v1/semantic/search?q=&mode=hybrid`、`POST /api/v1/semantic/ask`、`GET /api/v1/semantic/status`を提供します。再インデックスは管理画面または`POST /api/v1/semantic/reindex`から実行します。埋め込みが使えない場合はキーワード検索へフォールバックします |

WebhookはURLから送信先を判定します。ntfyはプレーンテキスト、Gotifyは`title` / `message` / `priority`、Telegramは`chat_id`クエリ付きのBot API URLに`chat_id`と`text`を送り、それ以外は汎用JSONを送信します。

ロールごとの権限は次のとおりです。`admin`はユーザー・サーバー設定・共有ライブラリを管理し、`manager`は共有ライブラリ設定と共有番組の更新を担当し、`user`は自分の購読・進捗・キュー・ダウンロード・文字起こしを操作し、`guest`は共有ライブラリの閲覧・再生（進捗とキューを含む）のみ可能で購読・ダウンロード・文字起こしはできません。一括操作は`POST /api/v1/library/bulk`です。外部連携の詳細とAudiobookshelf互換の範囲は`mion-docs/guide/integrations.md`を参照してください。

動画エピソードはカバー画像をポスターにした小窓の`<video>`プレイヤーで再生し、YouTubeエピソード（`video/youtube`）はYouTubeのAtomフィードから取り込み、再生時は新しいタブで開きます。YouTubeエピソードのダウンロードと動画エピソードの文字起こしは拒否し、分かりやすいエラーを返します。

## 運用

### S3互換ストレージ

`MEDIA_DISK=s3`を設定すると、エピソード音声とカバーキャッシュをAWS S3、MinIO、Cloudflare R2、Backblaze B2などのS3互換オブジェクトストレージへ保存できます。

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

オブジェクトキーは`episode_files.local_path`に保存されます（例: `podcasts/3/ep-42.mp3`）。既定はローカル保存のままで、アップグレード後も既存のローカルファイルを読み取れます。既存環境をS3へ切り替えても、以前にローカルへダウンロードしたファイルは移行されません。ローカル文字起こしは引き続き`MEDIA_DIR`配下の一時ファイルを使用します。`S3_ENDPOINT`は信頼できるサーバー環境変数として扱い、SSRF検証は行いません。

### リリース

`v0.2.0`のようなタグをpushすると、テストを実行したうえで以下を公開します。

- マルチアーキテクチャDockerイメージ（`linux/amd64`、`linux/arm64`）を`ghcr.io/<owner>/<repo>`へ公開
- Linux/macOS向けバイナリとSHA-256チェックサムを添えたGitHub Releaseを作成
- 静的Webバンドル（`web/build`）のアーカイブを添付

### 逆プロキシとサブパス

リバースプロキシからバックエンド（既定`127.0.0.1:8000`）へ転送し、HTTPSで公開する場合は`COOKIE_SECURE=true`と`APP_URL=https://<host>`を設定します。SPAの履歴ルーティングはバックエンド側でフォールバックするため、プロキシでrewriteは不要です。

サブパス配備ではフロントエンドを`BASE_PATH=/podcast pnpm build`（Dockerでは`--build-arg BASE_PATH=/podcast`）でビルドし、プロキシ側でプレフィックスを剥がしてバックエンドへ転送します。`proxy_pass http://127.0.0.1:8000/;`のように末尾の`/`を付けると`/podcast/`が取り除かれます。

### バックアップと復元

メンテナンススケジューラが1日1回、`VACUUM INTO`で一貫したSQLiteスナップショットを作成し、最新7世代を`<DBディレクトリ>/backups/mion-YYYYMMDD.sqlite`へ保存します（Dockerでは`mion-db`ボリューム内）。

```sh
# 管理APIから一貫したスナップショットを取得
curl -H "Authorization: Bearer <API_KEY>" \
  -o mion-backup.sqlite \
  https://podcast.example.com/api/v1/system/backup
```

サービス停止中のボリュームコピーも引き続き利用できます。メディアディレクトリは`tar`やボリュームスナップショットで別途保存します。

管理APIからも復元できます。アップロードされたSQLiteファイルを検証し、現在のDBを`<DBディレクトリ>/backups/pre-restore-*.sqlite`へスナップショットしてから差し替えます。

```sh
curl -X POST -H "Authorization: Bearer <API_KEY>" \
  -H "Content-Type: application/octet-stream" \
  --data-binary @mion-backup.sqlite \
  https://podcast.example.com/api/v1/system/backup/restore
```

オフライン復元も可能です。サービスを停止し、`mion.sqlite`（と`-wal` / `-shm`）を退避してからバックアップを配置します。DBスキーマは起動時にマイグレーションされるため、より新しいバージョンのDBを古いバイナリへ戻さないでください。

## データベース

既定のSQLite（`journal_mode=wal`、`synchronous=normal`、`busy_timeout=5000`）は、個人から小規模チームの運用（数百番組・数万エピソード・数ユーザー）を想定しています。

PostgreSQLは任意の選択肢として`postgres` Cargo featureで維持しています。同時書き込みが多い、複数インスタンスで水平スケールする、DB側でバックアップや監視を行いたいといった場合に選択してください。PostgreSQLの文字起こし全文検索は日本語のような分かち書きしない言語の部分一致に対応するため、`pg_trgm`拡張のGINインデックスと`ILIKE`部分一致を使用します。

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
cargo test --features postgres --all-targets   # PostgreSQL 16に対して実行
cargo check --features postgres
cargo bench --bench core

# 起動中のインスタンスへの負荷試験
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

`.github/workflows/ci.yml`は同じ検証とPostgreSQLジョブを実行し、`scripts/test-migration-upgrade.sh`でマイグレーションのアップグレード経路を確認したうえでDockerイメージをビルドします。`backend/tests/fuzz.rs`は決定論的に生成した入力をRSS・Range・TOTP・文字起こし・OPML・ファイル名・YouTube URLの各パーサへ投入します。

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
├── mopidy-mion/          # 外部プレイヤー連携用のMopidy拡張
├── docker-compose.yml    # セルフホスト用compose設定
└── .env.example          # 環境変数の既定値
```

## ライセンス

Copyright (C) 2026 k.rmc-8.com

Mionは、フリーソフトウェア財団が公表するGNU General Public License（バージョン3、またはそれ以降）の下で自由に再配布・改変できます。

全文は[LICENSE](./LICENSE)を参照してください。
