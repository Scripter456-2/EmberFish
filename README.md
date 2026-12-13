# EmberFish Rust 0.5.3

EmberFish is a lightweight Rust chess engine with a Windows build menu. Run `build.bat` and choose one target:

1. **Legacy engine only** — command-line UCI engine using the classical evaluator; no GUI and no model file.
2. **Modern engine only** — command-line UCI engine using EmberFish's compact `model.bin` format.
3. **Desktop GUI** — interactive chessboard, engine opponent, Chess.com-style piece art (downloaded by the build script), and automatic move-quality review.
4. **PGN learning tool** — imports completed games from `pgns/` and prepares labelled positions for future model training.

## 0.5.3 strength upgrade

0.5.3 is a large step up in playing strength. In head-to-head play at 100 ms per move it beat the 0.5.2 engine 24-0 (12 openings, colors swapped), and it scored 20-0 against Stockfish limited to 1900 Elo, 16-1-3 against 2300 and 2-3-15 against 2700 (same conditions; Stockfish's Elo limit is not a CCRL rating, so treat these as rough relative numbers).

What changed:

- **Search:** null-move pruning, check extensions, reverse futility and futility pruning, late-move pruning, logarithmic late-move reductions, history gravity with penalties for quiet moves that failed to cut off, delta pruning and bad-capture skipping in quiescence, and a principal variation read back from the transposition table.
- **Draws:** the engine now knows the game history, so it avoids repeating positions when ahead and steers for repetition when behind. It also applies the fifty-move rule inside the search.
- **Time:** when time runs out mid-iteration, a move already verified inside the aspiration window is used instead of discarding the whole iteration, and no new iteration starts when it is unlikely to finish.
- **Transposition table:** a fixed-size two-way bucket table with age-aware replacement replaces the `HashMap`, which is much faster and respects the `Hash` option exactly.
- **Evaluation:** a new tapered middlegame/endgame evaluation (`src/engine/eval.rs`) built on bitboards with piece-square tables, piece mobility, passed/doubled/isolated/protected pawns, bishop pair, knight outposts, rook files and seventh rank, king pawn shield and king-zone pressure, and a mop-up term that drives a lone king to the edge so won endgames are actually converted. K v K and K+minor v K score as draws.

The 0.5.1 search upgrades add aspiration-window retries, principal-variation search (PVS), improved transposition-table replacement (shallow-entry eviction instead of clearing the whole table), and doubled/isolated/passed-pawn evaluation. The engine uses `cozy-chess` for legal move generation and includes iterative deepening, aspiration windows, principal-variation search, late-move reductions, quiescence search, killer/history move ordering, a transposition table, and positional evaluation with pawn-structure terms.

## Windows build menu

Requirements: Rust stable 1.95 or newer (including Cargo). The GUI target additionally uses Windows PowerShell and an internet connection if you want to download the optional Chess.com Neo PNGs.

1. Extract the project folder.
2. Make sure `rustc --version` reports 1.95 or newer. Run `rustup update stable` if necessary.
3. Double-click `build.bat`.
4. Select `1`, `2`, or `3`.

### Build targets

| Menu | Cargo target | Output |
|---|---|---|
| 1 — Legacy engine | `emberfish-uci` | `target\release\emberfish-uci.exe` |
| 2 — Modern engine | `emberfish-modern` + `modern` feature | `target\release\emberfish-modern.exe` and `model.bin` |
| 3 — Desktop GUI | `emberfish` + `gui` feature | `target\release\emberfish.exe` |
| 4 — PGN learning tool | `emberfish-learn` | `target\release\emberfish-learn.exe` |

Only the selected binary is built. The engine-only choices do not compile the GUI dependency stack. The modern build copies `model.bin` beside its executable automatically.

## Learning from PGN games (0.5.2)

Put standard `.pgn` files in the `pgns/` folder. Each file may contain multiple games. EmberFish reads SAN moves, game results, comments, NAG annotations, and ignores parenthesized side variations. It also supports custom starting positions using the PGN `SetUp` and `FEN` tags.

Build the importer with build-menu option **4**, then run it from the project directory:

```powershell
.\target\release\emberfish-learn.exe
```

Optional arguments:

```powershell
.\target\release\emberfish-learn.exe --dir pgns --out training\positions.tsv
```

The importer replays each completed game and writes one row per position to `training/positions.tsv`, with the FEN and game-result label from White's perspective (`1`, `0`, or `-1`). Games with unknown results or invalid move sequences are skipped. The importer never overwrites `model.bin`. **This release prepares supervised training data; it does not yet train or replace the NNUE model.** Keeping data ingestion separate from model promotion prevents an unvalidated PGN batch from silently making the engine weaker.

## Modern model format

`model.bin` uses EmberFish's own `EFNNUE01` format. It is **not** compatible with Stockfish `.nnue` files. The included starter model is a compact quantized material evaluator; it demonstrates loading and inference, but it is not a trained high-strength neural network. You can replace it only with another file using the documented `EFNNUE01` layout.

## GUI features

- Click-to-move board with legal-move indicators.
- Chess.com Neo PNG pieces when downloaded; Unicode fallback otherwise.
- Engine opponent, local two-player mode, **EmberFish vs EmberFish** self-play, or **EmberFish vs Stockfish**, or **You vs EmberFish (cheats)** where illegal moves are allowed (see below).
- Choose White or Black against the engine.
- Adjustable engine search depth.
- Undo, new game, board flip, move list, evaluation display, and FEN copy.
- Promotion choice (Queen, Rook, Bishop, or Knight).
- Automatic per-move search-based review labels: **Brilliant**, **Amazing**, **Good**, **Inaccuracy**, **Error**, and **Blunder**.
- Each rating compares the played move with EmberFish's best move at the selected review depth and shows estimated centipawn loss.

## EmberFish vs EmberFish mode

Pick **EmberFish vs EmberFish** in the *Opponent* menu and EmberFish plays both sides while you watch.

| Control | What it does |
|---|---|
| Pause / Resume | Stops or continues the game. |
| Step | While paused, plays exactly one move. |
| White depth / Black depth | Separate search depth for each side, so you can pit depth 3 against depth 8. |
| Delay between moves | Pause (0–3000 ms) after each move so the game is easy to follow. |
| Random opening plies | Number of opening plies (0–12) chosen at random so games differ. Set to 0 to replay the engine's own opening every time. |
| Start next game automatically | Starts a new game two seconds after one ends. |
| Scoreboard | Running White / Draws / Black tally; *Reset score* clears it. |

The GUI now ends games on checkmate, stalemate, threefold repetition, the fifty-move rule, and insufficient material in every mode. Self-play needs this because two engines will otherwise shuffle pieces forever. The rules live in `src/engine/selfplay.rs`, which also contains a headless `play_game` function used by `tests/selfplay.rs`.

Move ratings are still produced for self-play moves, including the random opening moves, which will often be rated poorly by design.

## EmberFish vs Stockfish mode

Pick **EmberFish vs Stockfish** in the *Opponent* menu to watch EmberFish play an external UCI engine. Stockfish is **not bundled** (it is GPLv3 and platform specific): download it from <https://stockfishchess.org/download/>, then either put the executable (e.g. `stockfish-windows-x86-64-avx2.exe`) next to `emberfish.exe` or in an `engines` folder beside it, or type its full path into the *UCI engine path* box. Any other UCI engine works the same way.

This mode shares the Pause / Step / delay / random-opening / auto-next-game / scoreboard controls of the self-play mode, plus:

| Control | What it does |
|---|---|
| EmberFish plays | Which color EmberFish takes. |
| EmberFish depth | EmberFish's search depth. |
| Stockfish time per move | 10–5000 ms per Stockfish move. |
| Skill level / Limit by Elo | Weakens Stockfish: Skill Level 0–20, or an Elo of 1320–3190. |
| Alternate colors each game | Swaps colors every game for a fair match. |
| Rate moves | Off by default here, because the move reviews would compete with Stockfish for CPU. |

Stockfish runs single-threaded with a 64 MB hash. If the engine cannot be started, the game pauses and the error is shown under the path box.

`tests/stockfish.rs` plays a real game against an engine when the `EMBERFISH_STOCKFISH` environment variable points at an executable; otherwise it is skipped.

## You vs EmberFish (cheats) mode

Pick **You vs EmberFish (cheats)** in the *Opponent* menu to play EmberFish while breaking the rules. Click one of your pieces, then click **any** square. Legal moves (castling, en passant, promotion choice) work as normal; anything else is played as a cheat move, shown in the move list with a trailing `!` and not rated.

| Option | What it does |
|---|---|
| Let me move EmberFish's pieces | You may pick up and move the engine's pieces too. |
| Let me capture my own pieces | Your pieces may land on your own pieces. |

Rules of the chaos:

- **Capturing a king wins the game.** The board shows the position from before the capture and the banner explains the result.
- **Leaving your own king attacked loses it.** EmberFish captures it and wins. This also applies if you ignore a check.
- **Pawns reaching a back rank** by a cheat move become queens.
- **Castling rights** are lost when a king or rook square is touched by a cheat move.
- Some cheat moves are refused because the board cannot represent them (for example a king checked three ways at once). Pick another move.
- Undo takes back both your move and EmberFish's reply.

The logic lives in `src/engine/freemove.rs`; `tests/freemove.rs` plays hundreds of random cheat moves against the engine to make sure it never breaks.

### Move-rating caveat

See [`docs/move-review.md`](docs/move-review.md) for the calculation and thresholds.


These are EmberFish's approximate labels, not Chess.com's proprietary classification. Results depend on EmberFish's playing strength, search depth, evaluator, and the sacrifice heuristic. A deeper search can change a rating. **Brilliant** is a heuristic label for a low-loss move that appears to offer an uncompensated piece; **Amazing** is used for a very low-loss forcing move.

## UCI usage

Load the executable matching the build target in Arena, Cute Chess, or another UCI-compatible GUI. Test a UCI engine from a terminal with:

```text
uci
isready
position startpos
go depth 5
```

## Piece-art notice

The optional Neo piece PNGs are downloaded from Chess.com's public asset CDN (`assets-themes.chess.com`). Chess.com owns or controls those assets. This project does not claim ownership; obtain permission before redistributing them or using them in a public/commercial release.

## Manual commands

```powershell
cargo build --release --no-default-features --bin emberfish-uci
cargo build --release --no-default-features --features modern --bin emberfish-modern
cargo build --release --no-default-features --features gui --bin emberfish
cargo test --release
```


## 0.5.1 performance targets and analysis cadence

- **1.56 million nodes/second (1.56 MN/s)** is a performance target, not a guaranteed speed. Actual NPS depends on CPU, build target, position, hash size, and whether the modern model evaluator is enabled. Measure it with the UCI `info ... nodes ... time ... nps ...` output.
- **1.56 analysis updates/second** corresponds to a refresh interval of about **641 ms**. The current synchronous UCI driver still emits the completed search information after `go` returns; it does not yet stream periodic analysis updates at this cadence. The search itself is not deliberately throttled to make a benchmark number look higher or lower.
- The two figures are deliberately separate: NPS measures search throughput; update cadence measures how often a GUI receives refreshed analysis.

## 0.5.1 search changes

1. Aspiration windows around the previous iteration's score, with widening retries on fail-low/fail-high.
2. Principal-variation search at the root and interior nodes to reduce unnecessary full-window searches.
3. Improved transposition-table eviction that removes a batch of shallow entries instead of clearing all useful cached positions.
4. Classical evaluation now accounts for doubled, isolated, and passed pawns.
5. Existing quiescence, killer moves, history heuristic, iterative deepening, and NNUE-style model loading remain intact.
