# Live Game Pack: developer reference

> The friendly overview is in [README](../README.md). This file is the map for anyone changing the code.

Live Game Pack is one Rust desktop app (eframe/egui + wgpu) that runs four chat-driven games in a
single 576 x 1024 (9:16) window and hands control between them with a chat vote:

| Slot | Game | Module |
| --- | --- | --- |
| A | Crossword | `src/cw.rs`, `src/cw_gen.rs` |
| B | Word Finder | `src/xs.rs`, `src/xs_gen.rs` |
| C | Territory Wars | `src/engine.rs`, `src/ui.rs`, `src/gpu.rs` |
| D | Ring Royale | `src/ring/` |

Viewers play by chatting. The bridges normalise TikTok/Twitch events to plain JSON and POST them to
the app's local HTTP API. Nothing in the game engines knows about sockets, windows or TikTok.

![Ring Royale](media/ringroyale.png)

## Layout

```
src/
  main.rs         CLI flags, window, API thread, demo feed wiring
  config.rs       embedded assets/config.json + external config.json + env overrides
  pack.rs         the pack: mode switching, vote box, round counting, leaders card, rendering glue
  api.rs          localhost JSON control API (std::net only, 127.0.0.1)
  audio.rs        procedural 48 kHz stereo SFX, master mixer, narrator hook
  narrator.rs     Territory Wars announcer (baked clips + KIE fallback)
  narrator_clips.rs  generated table of embedded narrator MP3s
  demo.rs         Territory Wars fake crowd (joins, likes, gifts, bot chatter)
  cw.rs           Crossword state: board, clues, guesses, scores, phase clock
  cw_gen.rs       criss-cross generator (11 x 11, up to 12 entries)
  xs.rs           Word Finder state: grid, hidden words, found words, scores
  xs_gen.rs       word search generator (11 x 11, 8 to 10 words)
  words.rs        word bank shared by both word games
  engine.rs       Territory Wars simulation (states, fronts, strikes, gifts, wins)
  ui.rs           Territory Wars HUD, map overlays, camera, toasts, podium, screenshot hook
  gpu.rs, map.rs  wgpu county-map compositor, map geometry, name parsing
  map_*.wgsl      fill and textured-quad shaders
  wins.rs         Territory Wars daily wins persistence (data/wins.json)
  ring/
    mod.rs        re-exports Show
    show.rs       running show: match flow, chat/events in, moves/sound/names out, save file, demo crowd
    rules.rs      match rules and league records, no drawing/sound/network
    chat.rs       comment -> side, move or vote (typos, styled letters, several languages)
    stage.rs      the 1080 x 1920 picture: versus screen, scoreboard, signs, names, winner
    arena.rs      ring, ropes, cage and the camera that follows both wrestlers
    body.rs, pose.rs  16 wrestlers as 3D meshes, every move as key poses
    canvas.rs, gpu.rs 2D canvas with distance-field lettering, one 4x MSAA pass
    flat.wgsl, body.wgsl
    sound.rs      synthesized music and effects, recorded announcer, live mix with ducking
    viewers.rs    display-safe names and background profile photos
  rng.rs, lib.rs
assets/
  config.json     embedded default config
  map.json, colors.json   US counties/states and palette
  fonts/          bundled fonts
  narrator/, narrator_voice.mp3  Territory Wars announcer clips
  ring/           portraits, icons, arena, announcer, fonts, wrestlers/
bridge/           TikTok and Twitch chat connectors (Node.js)
scripts/          Windows build helper and go-live launchers
docs/             this file and media/ (screenshots, demo.gif, demo.mp4)
```

## How the pack runs

- **Modes.** `LivePackApp.mode` is an index: 0 Crossword, 1 Word Finder, 2 Territory Wars, 3 Ring
  Royale (`RING` in `pack.rs`). Only one game is ticked and drawn at a time; the others keep their
  state in memory.
- **Starting game.** `startGame` in `config.json` picks the opening game: `crossword`, `word-finder`, `territory-wars` or `ring-royale` (default). `PACK_START_MODE=0..3` still overrides it.
- **Rounds and the vote.** Each finished round calls `count_round`. After `PACK_ROUNDS` (default 2)
  rounds the vote box opens with A/B/C/D. A round is: a new crossword board (0), a new word-finder
  board (1), a new Territory Wars round number (2), or a finished Ring Royale match (3).
- **Vote box.** `VOTE_MS` is 20 seconds (`PACK_VOTE_SECONDS` overrides, minimum 3). Votes are keyed
  by user id, so a new vote replaces the old one. A tie goes to the option furthest ahead of the
  game playing now. With no votes the current game stays. The winner starts fresh: new board, or the
  next Ring Royale match. In demo mode the fake crowd stops voting as soon as a real viewer votes.
  Ring Royale drops out of the vote (three rows) only when the graphics card refuses it; the reason
  is written to `data/ring-royale.error.txt`.
- **Skipping.** `POST /api/demo/skip` finishes an active vote, jumps Ring Royale to the bell / end of
  match / next match, or forwards the skip to Territory Wars.
- **Ring Royale warm-up.** While chat votes, Ring Royale prepares art and sound on background
  threads. If its graphics card refuses it, the vote continues with three games and the reason is
  written to `data/ring-royale.error.txt`.
- **Late votes.** For 12 seconds after a vote closes, a lone `A` to `D` or `1` to `4` is ignored,
  because `B` also means the blue corner.
- **Pausing.** While the vote box is up every game clock stands still. Crossword and Word Finder
  freeze their deadlines (`pause()`, resumed on the next `tick`), Territory Wars shifts its
  timestamps with `Game::shift_time`, and Ring Royale stops advancing.
- **Leaders card.** Crossword and Word Finder show the top 5 card on a solved or timed-out board.
  Ring Royale has its own winner screen; Territory Wars has the podium.

### Test and demo env switches

| Variable | Effect |
| --- | --- |
| `PACK_START_MODE` | 0 Crossword, 1 Word Finder, 2 Territory Wars, 3 Ring Royale (overrides `startGame`) |
| `PACK_ROUNDS` | Rounds before the vote (default 2) |
| `PACK_VOTE_SECONDS` | Vote box duration in seconds (default 20, minimum 3) |
| `PACK_ROUND_SECONDS` | Round length for Crossword, Word Finder and Ring Royale matches |
| `RING_SAVE_FILE` | Move the Ring Royale save file |
| `LIVE_PACK_WINDOW`, `TW_WINDOW_POS` | Initial window size (`576x1024`) and position (`x,y`) |

## Game 1: Crossword (`cw.rs`, `cw_gen.rs`)

- One board at a time on an 11 x 11 grid, up to 12 interlocking entries with clues
  (`cw_gen.rs`, word bank in `words.rs`).
- Round clock is 5 minutes (`ROUND_TIME`), then a 15 second countdown to the next board.
- Chat text is normalised (`normalize_word`) and matched against unsolved entries. A correct answer
  fills the cells, scores a point for the viewer and shows the solver on the board.
- `demo_step` lets `--demo` solve one entry at a time. One new board is one pack round.
- When the board is fully solved the phase is `solved` (leaders card straight away). When the clock
  runs out the phase is `reveal` for 7 seconds (`REVEAL_TIME`), which lights every answer while the
  clock under the board counts the pause down as `TIME'S UP`, and then `timeup` for the leaders card
  and the next-board countdown. A new board clears the player list, so
  each round has its own leaderboard.
- `snapshot()` returns `phase` (`play`/`solved`/`reveal`/`timeup`), `time_left`, `countdown`, `grid`
  (cells carry `s` for solved and `r` for time-up reveal), `entries`, `scores` and `recent` for the
  UI and the API.

## Game 2: Word Finder (`xs.rs`, `xs_gen.rs`)

- An 11 x 11 letter grid hides 8 to 10 words placed in 8 directions (`xs_gen.rs`).
- Same 5 minute clock and 15 second countdown as Crossword.
- Chat text is normalised and looked up in the hidden word list. A found word lights up its cells
  and scores a point; the count above the board ticks down.
- `demo_step` finds one hidden word at a time. A new board clears the player list.
- Same time-up flow as Crossword: `reveal` lights the hidden words for 7 seconds (`REVEAL_TIME`),
  then `timeup` shows the leaders card.
- `snapshot()` returns `phase` (`play`/`solved`/`reveal`/`timeup`), `time_left`, `countdown`, `grid`
  (cells carry `s` for found and `r` for time-up reveal), `entries`, `scores`, `recent` and
  `remaining`.

## Game 3: Territory Wars (`engine.rs`, `ui.rs`, `gpu.rs`)

The original game in the pack, and the largest. A 51-state (50 + DC), 3,140-county US map where
viewers comment a state to join and armies grind county by county.

- **Phases:** mustering (`musteringSeconds`, default 8), battle (`roundSeconds`, default 300), ended /
  podium (`endCountdownSeconds`, default 20). `--fast` shortens all three for testing.
- **Joining:** a state name or uppercase two-letter abbreviation claims the state and its home
  counties, and adds `join.troopsPerJoin` troops per additional joiner up to `join.maxTroops`.
  `Map::parse_state` forgives typos: one edit (an adjacent swap counts as one) off any state name,
  two off names of 10+ letters, and one off a 3 to 4 letter abbreviation when exactly one code is
  that close; the longest name wins, so "Wes Virginia" is West Virginia. A message that still looks
  like a state attempt (`Map::near_state`) gets a `Type a state name or code` toast so the viewer
  knows to retry. Typing a different state after joining switches the viewer over (no extra join
  troops, so hopping does not farm troops); repeating the same state stays a like-rally comment.
- **Fronts:** each front is a queue of adjacent enemy or neutral counties. Capture chance per second
  scales with the squared attacker/defender troop ratio; both sides lose troops per step. Limits:
  `battle.maxFronts`, `maxFrontsPerAttacker`, `maxFrontsPerDefender`. Special `airRoutes` (Alaska to
  Washington, Hawaii to California) let those states fight across the map.
- **Likes:** `likes.troopsPerLike` troops per heart, plus `heartMilestones` (default: every 100
  hearts adds 100 troops, every 5,000 hearts launches a nuke). `likes.commentLikes` gives a repeat
  state comment from an existing joiner like-equivalent credit.
- **Gifts:** classified by name first, then coin value.
  - Small (Rose, TikTok; up to 19 coins): troops and revives an eliminated state.
  - Medium (Paper Crane, Donut; 20 to 99 coins): troops, a timed shield wall and a jet strike.
  - Large (Galaxy, Rocket; 100+ coins): troops and a nuke, or blocks one inbound to that state.
  - Gifts from viewers without a state, or sent between rounds, are banked and applied on join.
- **Strikes:** jets (`strikes.jet`) and nukes (`strikes.nuke`) capture counties for the launcher.
- **Winning:** most counties at the end of battle, ties broken on troops. The podium shows the top
  three contributors. Daily wins persist in `data/wins.json` (`TW_WINS_FILE` overrides).
- **Rendering:** one indexed triangle mesh for the counties, an owner-id lookup texture and a small
  colour uniform (`gpu.rs`, `map_*.wgsl`). HUD, units, FX and podium are painted with `egui::Painter`.
- **Narrator:** `narrator.rs` plays baked announcer clips (`narrator_clips.rs`), falls back to the
  local cache (`~/.cache/territory-wars/narrator`) and then live KIE Seed Audio generation using
  `assets/narrator_voice.mp3`. `KIE_API_KEY` is only needed for the live fallback.
- **Demo crowd:** `demo.rs` joins states, likes, sends gifts, banks a late gift and can chatter
  (`demo.chatEverySeconds`).

## Game 4: Ring Royale (`src/ring/`)

A wrestling tournament that chat fights by typing RED or BLUE. The pack only talks to `ring::Show`:
`enter`, `leave`, `action`, `advance`, `draw`, `skip`, `snapshot`, `prepare`, `reopen`, `refused`.

```
src/ring/
  show.rs            running show, match flow, chat and events in, moves, sound and names out, save file, demo crowd
  rules.rs           match rules and league records, no drawing, sound or networking
  chat.rs            turns a comment into a side, a move or a vote (typos, styled letters, a few languages)
  stage.rs           the 1080 x 1920 picture: versus screen, scoreboard, signs, names, winner
  arena.rs           ring, ropes, cage and the camera that follows both wrestlers
  body.rs, pose.rs   the 16 wrestlers as 3D meshes, and every move as key poses
  canvas.rs, gpu.rs  small 2D canvas with distance-field lettering, drawn with the wrestlers in one 4x MSAA pass
  sound.rs           synthesized music and effects, the recorded announcer, and a live mix with ducking
  viewers.rs         names fit for a public screen, and profile photos loaded in the background
assets/ring/         portraits, icons, arena, two fonts, the announcer recording, wrestlers/
```

- **Bell:** every match opens with a 30 second pick screen (`Show::pick_time`). Chat picks a corner
  or a wrestler. The bell rings when the countdown ends and at least 3 fans have picked a corner
  (`FANS_TO_START` in `show.rs`); below that the screen waits and reads
  `WAITING FOR 3 FANS · n IN`. `skip` forces the bell. Picks stop counting while chat votes.
- **Corner signs:** during the pick screen the two signs read `TYPE RED` and `TYPE BLUE`. During the
  fight and the result screen they read `RED` and `BLUE`, so chat is not told to pick again.
- **Cheering:** after picking a corner, every comment is a cheer (throttled to one per 0.35 seconds
  per viewer). Cheers fill the corner's finisher bar; a full bar fires the wrestler's finisher.
- **Moves only happen when chat calls them.** The wrestlers do not attack on their own; a move is
  played when a viewer calls it (`SLAP`, `DROPKICK`, `SLAM`, ...) or when cheering charges a
  finisher. A match where nobody calls a move is a draw: `League::draw` ends it with no winner, no
  bracket result, and the same pair runs again; the card reads `DRAW`, `TIME RAN OUT`,
  `NO MOVE WAS CALLED`, `TYPE A MOVE TO FIGHT`. A match where moves were called but health is level
  goes to 5 seconds of overtime (`NEXT LEAD WINS`), then the corner with more momentum (coin flip on
  a tie) takes the win.
- **Banner ticker:** `TICKER` in `show.rs` scrolls one line at a time, including
  `TYPE AN ACTION BELOW TO FIGHT`.
- **Moves are free.** No currency: a viewer calls a move and it plays. Limits are per match (one
  FINISHER per corner, two HEALs, three defenses, one SAVE), a three-deep queue per corner, one call
  per viewer in the queue and the global 1.35 second cooldown between hits.
- **Hype:** likes/taps feed a shared hype meter (`tap`); a full meter starts a 15 second surge where
  every cheer counts double. Taps from viewers without a corner do not score.
- **Pins:** at zero HP a pin starts and the pinned corner must cheer the count out; `KICK OUT` /
  `GET UP` are free cheers, `SAVE`/`HEAL` are paid options.
- **Chat commands:** `RED`/`BLUE` or a wrestler name, move names and synonyms, `KICK OUT`,
  `VOTE 1..3`, `CLUB 1..16`, `ALT n`/`HOME n` (gear votes). Matching folds styled and accented
  letters and accepts a few languages (`chat.rs`).
- **Tournaments:** `classic`, `cage`, `tag` and `royale`, rotating after each final when
  `ring.rotateTournaments` is on. 16 wrestlers, a bracket, a champion and a title history.
- **Gifts are cosmetic here:** `show.rs` handles `chat`, `like`, `follow`, `subscribe` and `share`
  events; `gift` events fall through and change nothing.
- **Save file:** `data/ring-royale.json` beside the executable (`RING_SAVE_FILE` overrides). Holds
  the bracket, records and fans, capped at 4000 fans. A demo never reads or writes it.
  A damaged file is kept as `ring-royale.damaged.json`. Saves are atomic (temp + rename) and happen
  at match end, on leave, every 20 seconds while dirty, and on drop.
- **Host:** the bridges mark the streamer's own events with `"host": true`; Ring Royale skips those.

`cargo test ring::` covers comment reading, match rules, names and photos. `cargo test pack::` covers
the vote helpers.

## Shared systems

### Config

Defaults live in `assets/config.json` and are embedded in the binary. The app deep-merges the first
external `config.json` it finds: `$TW_CONFIG`, then `./config.json`, then beside the executable, then
two levels above it. Environment overrides apply last.

| Key | Default | Meaning |
| --- | --- | --- |
| `roundSeconds` | 300 | Territory Wars battle length |
| `musteringSeconds` | 8 | Territory Wars lobby before battle |
| `endCountdownSeconds` | 20 | Territory Wars podium / reset |
| `join.baseTroops`, `join.troopsPerJoin`, `join.maxTroops` | 1200, 220, 500000 | Troops on claim, per extra joiner, cap |
| `join.minHomeCells` | 2 | Foothold cells when joining a partly eaten state |
| `battle.maxFronts`, `maxFrontsPerAttacker`, `maxFrontsPerDefender` | 9, 3, 3 | Front limits |
| `battle.spawnIntervalMs`, `frontMaxSeconds`, `captureSpeed`, `lossFactor` | 700, 14, 0.42, 0.05 | Front pacing and attrition |
| `battle.attackerWeightPower`, `enemyTargetWeight`, `neutralTargetWeight` | 1.35, 1.35, 0.9 | Attacker and target weights |
| `battle.jetFrontChance`, `jetFrontSpeedMultiplier`, `jetFrontCells` | 0.06, 1.9, 3 | Jet-front behaviour |
| `battle.cameraHoldSeconds`, `battle.airRoutes` | 7, AK-WA and HI-CA | Camera hold and special routes |
| `likes.troopsPerLike`, `likes.commentLikes`, `likes.heartMilestones` | 1, 50, 100 hearts and 5000 hearts | Like rules |
| `gifts.small`, `gifts.medium`, `gifts.large` | see file | Gift names, coin bands, troops and effects |
| `strikes.jet`, `strikes.nuke` | see file | Flight time, damage, captures, radius |
| `demo.*` | see file | Demo crowd pacing, including `demo.chatEverySeconds` |
| `tiktok.username` | empty | Default channel name for the bridge |
| `audio.enabled`, `audio.volume` | true, 0.85 | Master sound switch and volume |
| `ring.matchSeconds` | 90 | Ring Royale match clock |
| `ring.streamDelaySeconds` | 5 | How far viewers are behind; pins stay open longer on a slow stream |
| `ring.tournament` | classic | `classic`, `cage`, `tag` or `royale` for a new league |
| `ring.rotateTournaments` | true | Move to the next tournament type after every final |
| `ring.musicVolume`, `ring.announcerVolume` | 0.5, 0.65 | Ring Royale mix, on top of `audio.volume` |
| `ring.nextShow` | empty | Shown on the ring, for example `Friday 8 PM ET` |

Environment: `ROUND_SECONDS`, `MUSTER_SECONDS`, `END_COUNTDOWN_SECONDS`, `TIKTOK_USERNAME`,
`TW_CONFIG`, `TW_WINS_FILE`, `TW_WINDOW`, `TW_WINDOW_POS`, `TW_MUTE`, `TW_VOLUME`, plus the pack and
ring variables above.

### Audio

`audio.rs` synthesises every shared effect at startup as 48 kHz stereo buffers (capture blips, round
fanfare, countdown ticks, join and state sounds, gifts, notice, narrator ducking). `rodio`/`cpal`
mixes them through an in-memory `SamplesBuffer` cache. A missing sound card simply disables audio.
Ring Royale has its own synthesized soundtrack and ring effects in `src/ring/sound.rs`, including the
recorded announcer in `assets/ring/announcer.mp3`.

Territory Wars narrator: baked clips are generated with KIE Seed Audio 1.5 using
`assets/narrator_voice.mp3` and embedded in `narrator_clips.rs`. Live generation runs in its own
thread, `KIE_API_KEY` is read from the environment, `./.env` or `~/.hermes/.env`.
`TW_NARRATOR=0`, `TW_NARRATOR_VOLUME`, `TW_NARRATOR_MIN_GAP_MS`, `TW_NARRATOR_CACHE` and
`TW_NARRATOR_DEBUG=1` tune or silence it.

### Local control API

Bound to `127.0.0.1`, JSON in and out, `Cache-Control: no-store`. Default port 4135 (`--port N`).

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/health` | `{"ok":true}` |
| GET | `/api/state` | Latest pack snapshot: `mode`, `mode_index`, `rounds_in_mode`, `rounds_per_game`, `vote`, `game` |
| GET | `/api/config` | Effective config as camelCase JSON |
| POST | `/api/action` | Normalised viewer action (chat, like, gift, follow, share, subscribe) |
| POST | `/api/demo/join` | `{ "name": "Maya R.", "state": "Texas" }` sends a chat join |
| POST | `/api/demo/like` | `{ "name": "Maya R.", "count": 10 }` |
| POST | `/api/demo/gift` | `{ "name": "Maya R.", "coins": 50, "giftName": "Donut" }` |
| POST | `/api/demo/skip` | Finish the vote or jump the active game ahead |

Action shape:

```json
{"type":"chat","user":{"id":"u-1","name":"Maya R.","avatar":"https://example.com/a.jpg"},"text":"RED"}
{"type":"like","user":{"id":"u-1","name":"Maya R."},"count":12}
{"type":"follow","user":{"id":"u-1","name":"Maya R."}}
```

`follow`, `share` and `subscribe` are shout-outs only. `user.handle` is optional and is used when a
nickname has no characters the fonts can draw. The `game` object is the active game's snapshot:
Territory Wars, Crossword/Word Finder or Ring Royale fields depending on `mode`.

### Bridges

- `bridge/tiktok-bridge.mjs --user YOUR_HANDLE [--api URL]` uses `tiktok-live-connector`, normalises
  events to the action JSON above and POSTs them to the app. `--self-test` checks normalisation
  without a connection. Host chat activity: `--host-state Texas` (or `TW_HOST_STATE` in
  `bridge/host.env`), routed through Meuler Stream Server when `MEULER_URL` is set, otherwise through
  `tiktok-live-connector` `sendMessage` with `TIKTOK_SESSION_ID` and `TIKTOK_TARGET_IDC`.
- `bridge/twitch-bridge.mjs --channel YOUR_CHANNEL` reads chat over anonymous IRC, or over EventSub +
  Helix when `TWITCH_CLIENT_ID` is set in `bridge/host.env` (first run does the device-code flow and
  stores `bridge/twitch-token.json`). `--irc` forces IRC, `--dry` prints without posting,
  `--self-test` checks normalisation.

#### Meuler Stream Server

[Meuler Stream Server](https://github.com/OnlineTechSupportBiz/meuler-stream-server) is the standalone
browser-based host activity server. It runs Scrapling's stealth Chromium with a persistent profile,
opens TikTok login for one manual sign-in, saves `data/session.json` (and the profile), and exposes
`GET /status`, `POST /login`, `POST /activity`, `POST /chat`, `POST /like` on `127.0.0.1:4195`.
`POST /activity` accepts `{text, likes}`, enforces a minimum gap with jitter and performs mouse-moved
like clicks plus chunked human-speed chat typing. Set `MEULER_URL=http://127.0.0.1:4195` in
`bridge/host.env` to route host activity through it.

#### Host activity in the bridge

`bridge/tiktok-bridge.mjs --host-state Texas [--host-every 45]` (or `TW_HOST_STATE` in
`bridge/host.env`) posts that state name to the LIVE chat on a timer after connecting. Without
Meuler it uses `tiktok-live-connector` `sendMessage`, which needs a `session` cookie bundle and an
Euler Stream key with send-chat access (`EULER_SIGN_API_KEY`). `bridge/host.env` is loaded
automatically if present and is gitignored. The connector exposes sending chat only; likes are
receive-only. Each post echoes back through the chat listener and reaches the app as a normal
comment.

## Build

### Linux

Requirements: Rust 1.81+ plus the desktop dev packages for `winit`/`wgpu` and audio:
`libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libxcursor-dev`, `libxi-dev`,
`libxrandr-dev`, `libasound2-dev`, and Vulkan/Mesa.

```bash
cargo build --release
cargo test
./target/release/live-game-pack --demo
```

### Windows

On Windows 11 with the default MSVC toolchain:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1 -Test -Package
```

The script builds `target\release\live-game-pack.exe`, copies the portable folder to
`dist\live-game-pack-windows-x64\` (exe, `config.json`, `README-WINDOWS.txt`, `LICENSE`, launchers,
`bridge\`) and zips it to `dist\live-game-pack-windows-x64.zip` with `-Package`.

Cross-compiling from Linux (how the released zip is produced):

```bash
rustup target add x86_64-pc-windows-gnu
cargo install cargo-zigbuild
cargo zigbuild --target x86_64-pc-windows-gnu --release
```

`zig` 0.13 or newer must be on PATH. Output:
`target/x86_64-pc-windows-gnu/release/live-game-pack.exe`. The GitHub workflow
`.github/workflows/windows.yml` runs tests, builds and packages on `windows-latest` with the MSVC
toolchain.

### Dist folders

`dist/` holds the two portable releases:

- `dist/live-game-pack-linux-x64/` + `dist/live-game-pack-linux-x64.tar.gz`
- `dist/live-game-pack-windows-x64/` + `dist/live-game-pack-windows-x64.zip`

Linux folder: `live-game-pack`, `config.json`, `README-LINUX.txt`, `LICENSE`, `bridge/`, and the
shell launchers (`demo.sh`, `demo-ring-royale.sh`, `live-game-pack.sh`, `go-live.sh`,
`go-live-twitch.sh`, `live-bots.sh`). Windows folder mirrors it with `.bat` launchers and `.exe`.

## CLI

```
live-game-pack [--demo] [--fast] [--port N] [--size WxH] [--no-api]
```

- `--demo` fake crowd for every game.
- `--fast` shorter rounds (Territory Wars 75 s battle / 2 s muster / 8 s podium, faster demo crowd).
- `--port N` local API port (default 4135); `--no-api` disables it.
- `--size 576x1024` window size.
- `--bots`, `--headless` and `--seconds N` are accepted and currently do nothing; `--demo` drives
  the fake crowd.

Territory Wars screenshot/bench helpers still read `TW_SCREENSHOT`, `TW_SCREENSHOT_DELAY`,
`TW_EXIT_AFTER_SHOT`, `TW_SCREENSHOT_MODE`, `TW_BENCH`, `TW_AUDIO_DEBUG`.

## Media

`docs/media/` is referenced by the README: `crossword.png`, `wordfinder.png`, `territory.png`,
`ringroyale.png`, `vote.png`, `leaders.png`, `demo.mp4` and `demo.gif`. They are 576 x 1024 captures
of the real build taken under Xvfb, not mockups:

```bash
Xvfb :99 -screen 0 1200x2000x24 &
DISPLAY=:99 TW_MUTE=1 PACK_START_MODE=3 ./dist/live-game-pack-linux-x64/live-game-pack --demo --port 4211 &
# still:  ffmpeg -f x11grab -video_size 576x1024 -i :99+0,0 -frames:v 1 out.png
# video:  ffmpeg -f x11grab -framerate 30 -video_size 576x1024 -i :99+0,0 -t 20 -c:v libx264 -crf 18 out.mp4
```

Useful switches for timing: `PACK_START_MODE`, `PACK_ROUNDS`, `PACK_VOTE_SECONDS`,
`PACK_ROUND_SECONDS`, `ROUND_SECONDS`, `MUSTER_SECONDS`. `POST /api/demo/skip` jumps phases.

## Notes and limitations

- Ring Royale needs a graphics card that accepts its 4x MSAA pipeline; otherwise it drops out of the
  vote and writes `data/ring-royale.error.txt`.
- Remote avatars are best-effort; the initials disc stays when an image cannot be fetched.
- The window is 9:16 at any size; on shorter displays pass `--size 432x768`.
- Territory Wars fonts: Barlow Condensed, Oswald, Space Mono, Teko (SIL Open Font License 1.1).
  Ring Royale fonts and art ship in `assets/ring/`.
- `cargo test` runs the inline unit tests for the ring rules, comment reader, name handling and pack
  vote parsing.

---

Copyright 2026 Online Tech Support LLC.
