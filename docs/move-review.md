# Move review

The GUI reviews every move asynchronously so the board stays responsive.

For each move, EmberFish searches the pre-move position twice at the configured review depth:

1. Search all legal moves to find EmberFish's preferred move and score.
2. Restrict the root to the move that was actually played and score that line.
3. Calculate estimated centipawn loss as `max(0, best_score - played_score)` from the mover's perspective.
4. Apply the review thresholds in `src/engine/review.rs`.

Current heuristic labels:

- **Brilliant** — low centipawn loss and a candidate piece sacrifice that cannot be immediately recaptured.
- **Amazing** — very low loss on a forcing move (check, capture, or promotion).
- **Good** — sound move with modest loss.
- **Inaccuracy** — 80–149 cp loss.
- **Error** — 150–299 cp loss.
- **Blunder** — 300 cp loss or more.

These are EmberFish's own search-based estimates, not Chess.com's private classification algorithm. The sacrifice heuristic is deliberately conservative but cannot recognize every positional or long-term sacrifice. The rating can change with search depth and engine version.
