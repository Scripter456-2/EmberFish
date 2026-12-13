# Architecture

EmberFish keeps the separation used by the Rust UCI template:

- `uci`: parses protocol commands and handles the stdin/stdout loop.
- `engine::session`: owns the active position and delegates move selection.
- `engine::selector`: the trait boundary between UCI and a move-selection algorithm.
- `engine::search`: EmberFish's iterative-deepening alpha-beta implementation.
- `engine::eval`: the tapered hand-crafted evaluation (material, piece-square tables, mobility, pawn structure, king safety, mop-up). Fully bitboard based; a color-symmetry unit test guards against sign errors.
- `board::position`: a small adapter around `cozy-chess::Board` that also remembers the hashes of earlier reversible positions so the search can detect repetitions that began before the root.
- `search::limits`: the parsed limits from a UCI `go` command.
- `engine::selfplay`: game-ending rules (mate, stalemate, repetition, fifty-move, insufficient material), a small RNG for random openings, and a headless self-play loop. The GUI's EmberFish-vs-EmberFish mode is built on it.
- `engine::external`: a UCI client that launches an external engine (Stockfish), performs the handshake, and requests moves with timeouts. It powers the GUI's EmberFish-vs-Stockfish mode.
- `engine::freemove`: applies rule-breaking moves for the GUI's cheats mode by editing the FEN, and reports king captures and unrepresentable positions.

The searcher works on cloned board values. Move generation and legality are delegated
to `cozy-chess`; the engine's own code handles move ordering, searching, and scoring.

## Search iteration

1. Generate legal root moves and apply any `searchmoves` restriction.
2. Search depths 1 through the requested or calculated maximum.
3. Order moves using the previous best move / transposition entry, captures (bad captures
   last), promotions, killer moves, and history scores.
4. Search with negamax and alpha-beta pruning, principal-variation search, check extensions,
   null-move pruning, reverse futility and futility pruning, late-move pruning and reductions.
   Repeated positions (including ones from the game before the root) and the fifty-move rule
   score as draws.
5. Extend tactical resolution with quiescence search. If the side to move is in check,
   quiescence considers all legal evasions rather than standing pat.
6. Store search results with exact, lower-bound, or upper-bound flags in the transposition table.
7. Return the best move from the deepest fully completed iteration.

If a time or node limit interrupts an iteration, EmberFish keeps the best move that was
already verified inside the aspiration window during that iteration, otherwise the result
from the last completed depth. If no iteration completed, it returns the first legal root move.
