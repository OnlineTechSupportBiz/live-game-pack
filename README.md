# 🎮 Live Game Pack

[![windows](https://github.com/OnlineTechSupportBiz/live-game-pack/actions/workflows/windows.yml/badge.svg)](https://github.com/OnlineTechSupportBiz/live-game-pack/actions/workflows/windows.yml)

**Four hit TikTok LIVE games. One app. Your chat picks what plays next.**

Live Game Pack puts **Crossword**, **Word Finder**, **Territory Wars** and **Ring Royale** in a single
window that is built for the vertical 9:16 TikTok frame. Your viewers don't just watch, they play: they
type answers, claim states, back a wrestler, and every few rounds they **vote on what game comes next**. No website, no subscriptions, no
setup maze. Start the app, start your live, let chat take over.

![Demo of Live Game Pack: Ring Royale, crossword, Word Finder, Territory Wars and the vote box](docs/media/demo.gif)

**Prefer full quality?** 👉 [Watch the demo video (MP4)](docs/media/demo.mp4)

---

## Four games, one window

### 🔤 Crossword
Clues sit above the board. Chat types the answer, it fills in gold, and the fastest viewers climb the
scoreboard. When the clock runs out the rest of the answers light up in blue for a few seconds before
the leaders card.

![Crossword](docs/media/crossword.png)

### 🔍 Word Finder
A big letter grid with hidden words. Chat calls out a word they spot, it lights up, and the count above
the board ticks down to zero. When time runs out the words still hidden light up in blue for a few
seconds before the leaders card.

![Word Finder](docs/media/wordfinder.png)

### 🗺️ Territory Wars
Comment a US state to join the map. Typos are forgiven, and typing another state moves you over. Armies
push county by county, nukes fly, and the state holding the most land when the clock hits zero wins the
round.

![Territory Wars](docs/media/territory.png)

### 🤼 Ring Royale
Two wrestlers, two corners. Chat types **RED** or **BLUE** once to pick a side, and after that every
comment is a cheer. The pick screen waits until at least 3 fans have picked, and the wrestlers only
move when chat calls an action. Cheers fill the gold bar for a finisher, screen taps fill the hype meter, and the
whole corner has to save her when the count starts. 16 wrestlers, a full tournament bracket, an
announcer, and a crown for the top fan in each corner.

![Ring Royale](docs/media/ringroyale.png)

---

## The part everyone loves: chat votes for the next game

After every 2 rounds a voting box pops up right over the game:

- **A** Crossword
- **B** Word Finder
- **C** Territory Wars
- **D** Ring Royale

Viewers type **A**, **B**, **C** or **D** in chat. One vote per person, a new vote just replaces the old one,
and live totals update in front of everyone. The game clock and the board pause while the vote box is
open, and when the countdown ends the winning game starts fresh.
The crowd is in charge.

![Voting box](docs/media/vote.png)

## And the leaderboard moment

When a puzzle is solved (or time runs out), the leaders card takes a bow with the top 5 players and a
countdown to the next board, with confetti when the board was cleared.

![Leaders card](docs/media/leaders.png)

---

## Why streamers love it

- 🎯 **Made for TikTok LIVE** - one tall 9:16 window that drops straight into OBS or TikTok Studio.
- 🗳️ **Interactive** - chat is the controller. No bots, no fuss, real viewers decide the game.
- ⚡ **Fast and flashy** - smooth graphics, gold highlights, sound effects on every solve.
- 🔊 **Sound built in** - capture blips, round fanfare, tick on the final seconds.
- 🧠 **Zero config** - runs locally, no accounts, no internet needed for the games themselves.
- 🪟 **Windows ready** - a simple double-click launcher (and a Linux build for the techy crowd).

---

## Install

**Prebuilt downloads are in [`dist/`](dist/)** - pick `live-game-pack-windows-x64.zip` or
`live-game-pack-linux-x64.tar.gz`, unzip, and double-click the launcher. Nothing to install.

### Windows (easiest)

1. Grab the `live-game-pack-windows-x64` folder (or build it with the one-line command below).
2. Double-click **`demo.bat`** to see it in action, or **`live-game-pack.bat`** to open an empty lobby.
3. To go live with real TikTok chat, install [Node.js](https://nodejs.org) and double-click
   **`go-live.bat`**. Enter your TikTok username when asked (without the @) and you are on.

**Downloaded the source code instead of the release folder?** Install [Rust](https://rustup.rs) and
[Node.js](https://nodejs.org), then run `scripts\go-live.bat` from the project folder. It builds the game
the first time, starts it, and connects your TikTok chat.

### Build it yourself (Windows or Linux)

You need [Rust](https://rustup.rs).

```bash
cd live-game-pack
cargo build --release
```

On Linux you also need the usual desktop dev packages (`libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libxcursor-dev`, `libxi-dev`, `libxrandr-dev`, `libasound2-dev`). On Windows, a packaging script builds the portable folder for you:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1 -Package
```

Look in `dist\live-game-pack-windows-x64`. For architecture, config, the API and how each game works, see [docs/DEVELOPER.md](docs/DEVELOPER.md).

---

## Usage

### 1. Start the game

```
live-game-pack --demo     # fake crowd - great for testing and filming your intro
live-game-pack            # empty lobby for real chat
```

### 2. Start the TikTok bridge

```
cd bridge
npm install
node tiktok-bridge.mjs --user YOUR_TIKTOK_NAME
```

On Windows, `go-live.bat` does both steps for you.

### 3. Point your stream software at the window

In OBS, add a **Window Capture** picking *Live Game Pack*. The stage is always 9:16 so there are never
ugly side bars. Keep the window at its default size (576x1024) and you are done.

### Playing on Twitch

Twitch chat works the same way as TikTok chat. Two ways to connect:

- **No setup:** Twitch allows reading public chat over IRC without any login.
- **Official (EventSub + Helix API):** create a free app at dev.twitch.tv/console (Client Type
  **Public**, scope `user:read:chat`), paste its Client ID into `bridge/host.env` as
  `TWITCH_CLIENT_ID=...`, and the first run prints a short code to approve at twitch.tv/activate.
  The token is saved locally in `bridge/twitch-token.json` and refreshed automatically.

```
cd bridge
node twitch-bridge.mjs --channel YOUR_TWITCH_CHANNEL
```

With a Client ID set the bridge uses EventSub; without one it uses IRC. Add `--irc` to force IRC.

On Windows use **`go-live-twitch.bat`**, on Linux **`./go-live-twitch.sh`** - both start the game and
connect Twitch chat. Viewers type answers in Twitch chat exactly like TikTok, and the vote box works
the same (A, B, C or D).

### 4. Tell chat what to do

- **Crossword:** type the answer to a clue.
- **Word Finder:** type a word you spot in the grid.
- **Territory Wars:** comment a US state to join the battle.
- **Ring Royale:** type **RED** or **BLUE** to pick a corner, then keep commenting to cheer.
- **Vote box:** type **A**, **B**, **C** or **D**.

#### Ring Royale: what viewers can type

| Type | What happens |
| --- | --- |
| `RED` or `BLUE` | Pick a corner. After that every comment is a cheer |
| `DROPKICK`, `SLAP`, `SLAM`, `FINISHER` | Call a move for your corner |
| `HEAL`, `BLOCK`, `REVERSE`, `SAVE` | Protect your wrestler |
| `TAG` | Bring in the partner in a tag match |
| `KICK OUT`, `GET UP` | Cheer a pinned wrestler back into the match |
| `VOTE 1` to `VOTE 3` | Vote on the look of a future recruit |
| `CLUB 1` to `CLUB 16` | Join a wrestler's fan club |
| `ALT 1` to `ALT 16`, `HOME 1` to `HOME 16` | Vote on a wrestler's gear |

Every move is free: chat types an action and it plays. One FINISHER per match for each corner, two HEALs,
three defenses and one SAVE, with a short cooldown between hits. If the clock runs out and nobody called
a move, the match is a draw and the same pair runs again. Follows and shares get a shout-out on stage.
Gifts do not change the match. Your own comments never count, so you can post the instructions in chat
yourself.

Works with TikTok LIVE and Twitch chat. Pick either bridge (or one at a time) - both send chat to the
same local game API.

### Handy extras

- `--port 4135` - change the local API port (default 4135).
- `--size 576x1024` - change the window size (default).
- `--demo` - fake crowd that plays and votes, perfect for practice streams.
- `demo-ring-royale.bat` (Windows) or `demo-ring-royale.sh` (Linux) - the demo, starting on Ring Royale.
- `--fast` - shorter rounds for quick testing.

Everything is included and local: no accounts, no keys, no cloud.

---

## What's in the box

```
live-game-pack        the app (Crossword + Word Finder + Territory Wars + Ring Royale + voting)
bridge/               TikTok chat connector (Node.js)
scripts/              Windows build + go-live launchers
docs/media/           the screenshots, GIF and MP4 used in this README
```

Licensed under MIT. Built for streamers. Go get some viewers. 🚀

---

<!-- Copyright 2026 Online Tech Support LLC -->
