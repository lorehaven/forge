---
title: Songbook
parent: Services
nav_order: 12
---

Songbook is the music library of the estate: a personal replacement for a streaming service. Its first module, **admin**, is the part that builds the library.

## Crates

| Crate | Path | Version | Role |
|---|---|---|---|
| `songbook-core` | `services/songbook/core` | 0.1.0 | Wire model, song identity (`key`), file names. No I/O. |
| `songbook-app` | `services/songbook/app` | 0.1.0 | Screens and the `Request`/`Msg` protocol (`quench-ui`). Translations are `service/i18n/*.ftl`. |
| `songbook-web` | `services/songbook/web` | 0.1.0 | `wasm32` module: `fetch` transport, `Request` to URL mapping, `Msg` from the answer. |
| `songbook` | `services/songbook/service` | 0.2.7 | The server: index, jobs, API, SSO and page routes. Binary `songbook-service`. |

## Facts

* Default port under foreman: HTTPS 16443, redirect 16080, `BASE_PATH=/songbook`.
* Dependencies: Gatehouse (JWKS, SSO, readiness); Redis for sessions (in-process store when `REDIS_URL` is unset); Postgres, schema `songbook`, installed by the Foundry module `songbook` (`DATABASE_URL`, `DB_SCHEMA`). Test with `SONGBOOK_TEST_DATABASE_URL`.
* Authentication: all of `/api/v1/admin` is behind `Auth` (bearer token or session cookie, audience `songbook`). The service checks no action of the catalog itself, so a grant of `songbook` is full admin and the service is in no permission template: give it to a user by hand.
* External tools: `yt-dlp` and `ffmpeg`/`ffprobe` on the `PATH`; the image carries them.

The library of every song. Songbook is meant to replace a streaming service for a personal collection; this is its first module, **admin**: the index of songs, artists, albums and tags, the Deezer sync that fills it, the YouTube
lookup, download and conversion that give every song a file, and the web interface that drives them. It is a Quench service like the others of Forge
(`core` / `app` / `web` / `service`), and runs in Docker.

## How the library is kept

* **One index, one writer.** The tables of the `songbook` schema in Postgres (`DATABASE_URL`, `DB_SCHEMA`; the tables are
  Foundry's, module `songbook`) are the single source of truth; this service is the only thing that writes them. Followed
  artists, categories, the album blacklist and the last suggestions live in them too (no text files). Up to 0.1 the index was a
  SQLite file; [moving a 0.1 library over](#moving-a-01-library-over-from-sqlite) is one command.
* **One row per song.** A song is identified by its artists (compared without case and punctuation) and its title with
  `(feat. X)` and remaster tags removed (`songbook_core::naming::song_key`). The same track on an album, a deluxe edition, a
  compilation or a collaborator's discography is one row. `Song (Sped Up)`, `(Live)` and `(Remix)` stay separate songs.
* **One file per song**, in one flat folder: `<Artist A, Artist B> - <Title>.<ext>`, artists in alphabetical order, never
  starting with a dot, at most 200 bytes. If two songs would get the same name the second gets ` [xxxxxx]`. The name is stored
  in `songs.filename`; the file is looked up by that stem in any extension.
* **Artists** come from Deezer's per-track contributor list, so features are real artists. Compilation "artists" such as
  `Nate Dogg featuring Snoop Dogg` are split when every part is an artist known from the fetched data.
* **Tags** are derived and rebuilt on every sync: a `category` tag for each category of the followed artists on a song (and of
  the owners of its albums), a `genre` tag for each Deezer genre of its albums. Tags of kind `custom` are never touched.

### Tables

```
songs        id, key, title, filename, duration, yt_url, yt_channel, yt_title, yt_official, yt_score, yt_manual, yt_status, yt_candidate
artists      id, deezer_id, name, listed_as            (listed_as = the followed name; NULL for artists not followed)
albums       id, deezer_id, title, year, type, genre, owner_id
tags         id, kind ('category' | 'genre' | 'custom'), name
song_artist  song_id, artist_id, position              (position 0 = Deezer's main artist)
song_album   song_id, album_id, track_no
song_tag     song_id, tag_id
song_track   deezer_id, song_id                        (every Deezer track id folded into the song)
follows      name, pin, category, position, deezer_name, deezer_id, fans, note   (note NULL = not synced yet)
categories   name, position
blacklist    artist, album_key, title
suggestions  artist, deezer_id, fans, related_to_count, related_to, scope, position
meta         key, value                                (schema, key_scheme)
```

The tables are made by Foundry (`services/foundry/service/migrations/songbook`, `0001-library` and `0002-listeners`); the service
creates nothing and only needs the schema to exist. No foreign keys are declared, as before: the service removes dependants
itself. Ids are identity columns, `BIGINT` throughout (Deezer's ids do not fit 32 bits). `yt_status` is `NULL` (not searched),
`ok` or `miss`. The listeners' tables are `playlists`, `playlist_songs`, `plays`, `contexts` and `resume`, kept apart from the
library so that writing one never drops the cached copy of the library. Text is sorted bytewise (`COLLATE "C"`) wherever the
page shows an order, so the order does not depend on the locale of the database.

## The admin API

All under `/api/v1/admin`, JSON, behind Gatehouse sign-in (`Auth`: bearer token or the session cookie). The shapes are in
`core/src/api.rs` in the Songbook source.

| Method and path | Body / query | Answer |
|---|---|---|
| `GET /state` | | artists (with counts), categories, genres, suggestions |
| `GET /browse` | `artist`, `category`, `genre`, `q`, `links` (`has` / `missing` / `unofficial`) | albums with tracklists; `total`, `linked`, `shown` (at most 300) |
| `GET /stats` | | the numbers on the main page: artists (followed, and all credited), albums, songs, downloaded and missing (and how many of the missing have a link); the audio folder is looked at on every call |
| `POST /link` | `{track_id, url}` (empty url clears) | `{updated}` |
| `POST /albums/blacklist` | `{artist, album_id}` | `{removed}` |
| `POST /artists/add` | `{items: [{name, id, category}]}` | `{added: [names]}` |
| `POST /artists/remove` | `{name}` | `{}` |
| `POST /artists/category` | `{name, category}` | `{retagged}` |
| `POST /categories/add` | `{name}` | `{added: [name]}` (empty when it exists) |
| `POST /jobs` | `{name: sync / tags / similar / youtube / download / convert / fix-links, singles, artist, limit, top, per_artist, category, retry_missing, dry_run}` | `{started}` (`false`: a job is running) |
| `GET /job?from=N` | | `{name, running, error, log, offset}`: the log from byte `N`; poll with the last `offset` |

`link`, `albums/blacklist` and `artists/category` answer `409` while a job runs. Errors are `{"error": "..."}`.

### Jobs

One job at a time, in the background, with its log kept in memory (the last 4 MB).

* **sync** reads each followed artist's albums and tracks from Deezer (`api.deezer.com`, no key; about 7 requests a second, 4
  track lookups at once), writes songs, artists, albums and links, drops what left Deezer or was blacklisted, rebuilds the tags.
  Albums and tracks are cached as JSON in `$MUSIC_HOME/.deezer_cache`, so a repeat run is fast (the cache of the Python helper
  is reused as is). `singles` also fetches singles.
* **tags** rebuilds category and genre tags without fetching.
* **similar** asks Deezer for the related artists of the followed ones and ranks them by how many of yours point at them.
* **youtube** searches YouTube (`yt-dlp --flat-playlist ytsearch20:...`, metadata only) for each song without a link or file. A
  video is accepted only when its title holds the song's title **and** its title or channel names one of the song's artists, and its
  score is 4 or more: the artist's "Topic" channel, VEVO or an artist-named channel, a matching title and a duration within a few
  seconds win; live, cover, remix, karaoke and similar lose. Titles are compared as whole words without case, accents or
  punctuation; brackets, `feat. X` and remaster tags are left out, but a `Live`, `Remix`, `Instrumental`, `Acoustic`, `Demo`, ... in
  them has to be in the video's title too. When nothing is accepted, YouTube Music's song search is asked and up to 3 of its
  results with a fitting title are looked at (one more request for the search and one for each). A song with no good match is
  marked `miss` (`retry_missing` looks again). Also writes `meta/youtube_misses.csv`.
* **download** fetches each linked song that has no file into the audio folder (audio only, `-f bestaudio/best`).
* **convert** turns every media file in the audio folder into mp3 (VBR quality 0) in place and removes the source; a leftover
  source whose mp3 exists is removed too when both last the same within 2 s. A download with no audio stream is reported and left.
* **fix-links** (`POST /jobs {name: "fix-links", dry_run, artist, limit}`) repairs links that do not match their song. It is not a step of
  the pipeline or the nightly run; the Pipeline page has its own card with a *Preview* and a *Fix links* button. A song whose automatic
  link (not one set by hand) points at a video whose title does not hold the song's title (the rule of **youtube** above) is a
  suspect. The preview lists them. Fixing moves each suspect's audio file to `<audio>/.mismatch-old/`
  (nothing is deleted), clears its link, then runs find links, download and convert. Find links looks at every song without a link,
  not only the cleared ones. A suspect for which no new match is found keeps no file; its old one is in `.mismatch-old/`.

## Configuration

| Variable | Default | Meaning |
|---|---|---|
| `DATABASE_URL` (or `POSTGRES_URL`) | none, **required** | the Postgres holding the `songbook` schema; the service refuses to start without it |
| `DB_SCHEMA` | `songbook` | the schema Foundry installed the module in (the connections are opened with it on the `search_path`) |
| `MUSIC_HOME` | working directory | holds `meta/` (`cookies.txt`, `images/`, `youtube_misses.csv`) and `.deezer_cache/` |
| `MUSIC_DATA` | `$MUSIC_HOME/data` | the audio folder |
| `COOKIES_FILE` | `$MUSIC_HOME/meta/cookies.txt` | YouTube cookies (Netscape format) for yt-dlp; checked once per job against a public video and dropped, with a warning in the log, when YouTube rejects them |
| `COOKIES_BROWSER` | empty | a browser whose cookies yt-dlp reads when there is no cookies file |
| `WEB_DIR` | `web` | directory holding `app.wasm`, the browser client |
| `BASE_PATH` | `/` | mount prefix |
| `SERVER_ADDR` | `0.0.0.0:443` (image: `0.0.0.0:8080`) | listen address; plain HTTP when no `SERVER_CERT_PATH` / `SERVER_KEY_PATH` can be loaded |
| `GATEHOUSE_URL` | none, **required** | Gatehouse origin including its base path: JWKS, and `/health/ready` of this service turns ready once Gatehouse answers |
| `GATEHOUSE_CLIENT_ID`, `GATEHOUSE_CLIENT_SECRET` | empty | the OAuth client of this service in Gatehouse (`songbook`) |
| `SERVICE_AUTH_ENABLED` | `false` | `true` turns the token check on; the page routes always require a session |
| `SERVICE_NAME` | `service` | the audience the token must carry (set `songbook`) |
| `REDIS_URL` | none | shared session store; sessions are held in the process when unset |
| `YTDLP_ARGS` | empty | extra options for every yt-dlp run, e.g. `--js-runtimes node` |
| `YTDLP_UPDATE` | `true` | keep a current yt-dlp of the service's own in `$MUSIC_HOME/bin/yt-dlp` (see below); `false` uses the one on the `PATH` |
| `RUST_LOG`, `LOG_*` | | logging, as for every quench service |

Every other platform variable (`GATEHOUSE_TLS_VERIFY`, `AUTH_COOKIE_*`, ...) is the quench-starter / quench-auth one, listed in
the [common service runtime](../common-runtime.md). **`SERVICE_AUTH_ENABLED` defaults to `false`: set
it to `true` in any deployment**, or `/api/v1` answers anyone.

**yt-dlp is kept current by the service.** YouTube changes often enough that a yt-dlp a few months old is refused (`HTTP Error 403: Forbidden`
on every download), and the copy a distribution puts in an image only ages: the one in the image got 403 on 12 of 12 sample links where a current
one got all 12. So before Find links and Download (and so before the pipeline) the service downloads the official standalone build to
`$MUSIC_HOME/bin/yt-dlp` (checked against the release's `SHA2-256SUMS`), and runs `yt-dlp -U` on it at most every 12 hours; the first lines of the log say
what happened. The pod needs to reach `github.com`. If that fails the job goes on with the copy it has, or the `yt-dlp` on the `PATH`. A download
stops after 5 refusals in a row (403) with a message, instead of working through the whole list: then it is the cookies (push fresh ones) or YouTube.

The service needs `yt-dlp` (with a JavaScript runtime such as node, for YouTube's challenges), `ffmpeg` and `ffprobe` on the
`PATH`; the image has them.

## Running

```sh
foreman start songbook     # builds, then serves https://localhost:16443/songbook/ behind the local Gatehouse
cargo test -p songbook     # unit tests; the ones that need the database skip themselves without SONGBOOK_TEST_DATABASE_URL (see below)
```

For a quick look without Gatehouse, run the binary from this directory with `GATEHOUSE_URL=http://127.0.0.1:9`,
`SERVER_ADDR=127.0.0.1:8080` and `MUSIC_HOME=<dir>`: sign-in is off unless `SERVICE_AUTH_ENABLED=true`, and the page is served to
anyone (`/health/ready` stays 503 because Gatehouse is not there). The browser client is the `songbook-web` crate:
`scripts/web.sh` at the root of the workspace builds it to `service/web/app.wasm`.

## Moving a 0.1 library over from SQLite

Songbook 0.2 keeps the library in Postgres. A 0.1 library (`meta/library.db` and `meta/user.db` under `MUSIC_HOME`) moves with
one command that is part of the service binary, and one wrapper script around it:

1. Stop the 0.1 service (it holds the SQLite files).
2. Install the tables: `foundry apply --catalog services/foundry/service/migrations --database-url "$DATABASE_URL" --install songbook`
   (the Foundry Job of a deployment does it when `songbook` is in its install list).
3. Run `services/songbook/scripts/migrate-to-postgres.sh` with `MUSIC_HOME`, `DATABASE_URL` and `SONGBOOK_BIN` (the 0.2
   `songbook-service`) or `SONGBOOK_IMAGE` (a 0.2 image, run with `docker run --network host`) set. It copies the two files to
   `meta/sqlite-backup-<time>/`, does a dry run (every table copied and checked, then rolled back), asks, and copies for real.
   `--yes` skips the question, `--dry-run` stops after the dry run, `--replace` empties the songbook tables first (without it a
   target that already holds rows is refused).
4. Start the 0.2 service with `DATABASE_URL`. Keep the SQLite files until you have looked at the library.

The command itself is `songbook-service migrate-sqlite [--home DIR] [--library FILE] [--user FILE] [--database-url URL] [--schema NAME]
[--replace] [--dry-run]` (`--help` lists them). Every row keeps its id, so playlists, plays and the apps' links keep working, and
the identity counters are moved past the largest id. It is one transaction: either every table is copied and its row count equals
the file's, or nothing changes. A file from the first release, without the later columns, moves too (the defaults fill them). The
audio folder is not touched.

The import of the Python helper's text files (`artists.txt`, ...) that 0.1 did on a first start is gone: a library that still comes
from the Python helper goes through Songbook 0.1 first.

## Docker

Built like every service: `anvil docker` with the `songbook` module of `.anvil/docker.toml`, on `images/Dockerfile.alpine`
(musl binary, the wasm client in `web/`; `RUNTIME_PACKAGES = "ffmpeg yt-dlp nodejs"`). yt-dlp needs a JavaScript runtime for YouTube's
challenges, so the deployment sets `YTDLP_ARGS=--js-runtimes node`. Volumes: `/data` (`MUSIC_HOME`) and `/music` (`MUSIC_DATA`); it runs as
root, as the hostPath volumes it is deployed with are created root-owned.
