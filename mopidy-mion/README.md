# Mopidy-Mion

Mion サーバーの番組・エピソードを Mopidy からブラウズ、検索、再生するための Mopidy 拡張です。M3U をファイルに落とさず、Mion の REST API を直接利用します。

## できること

- `mion:` URI スキームで Mion のライブラリをブラウズする
  - `Podcasts` — 購読中と共有ライブラリの番組一覧（各番組の最新100エピソード）
  - `Queue` — Mion の再生キュー
  - `Playlists` — ユーザーのプレイリスト（読み取り専用）
- Mopidy の検索から Mion のライブラリ検索（`GET /api/v1/library/search`）を利用する
- 再生時は `GET /api/v1/episodes/{id}/stream-url` で都度有効なストリーム URL を取得する

## インストール

Mopidy 4 以降が必要です。

```sh
cd mopidy-mion
pip install .
```

## 設定

`mopidy.conf` に次のセクションを追加します。`api_key` は Mion の管理画面または `POST /api/v1/api-keys` で発行した API キーです。

```ini
[mion]
enabled = true
api_url = http://localhost:8000
api_key = mion_xxxxxxxxxxxxxxxx
```

## 制約

- 読み取り専用です。Mopidy 側でプレイリストを作成・編集しても Mion には反映されません。
- ストリーム URL は再生のたびに Mion のプレイヤートークンをローテーションします。Mopidy と Mion の Web UI で同時に M3U を書き出した場合、先に取得した URL は無効になります。
- YouTube エピソードなど Mion が音声ファイルとして配信しないエピソードは再生できません。

## テスト

```sh
cd mopidy-mion
python3 -m unittest discover -s tests
```
