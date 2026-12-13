use cozy_chess::{Color, Square};

use crate::board::position::Position;

type Grid = [[Option<char>; 8]; 8];

#[derive(Clone, Debug)]
pub enum FreeMoveOutcome {
    Played { position: Position, notation: String },
    GameOver { winner: Color, notation: String, reason: String },
    Rejected(String),
}

pub fn apply_free_move(
    position: &Position,
    from: Square,
    to: Square,
    human: Color,
    allow_own_capture: bool,
) -> FreeMoveOutcome {
    if from == to {
        return FreeMoveOutcome::Rejected("Pick a different square".to_string());
    }
    let fen = position.board().to_string();
    let fields: Vec<&str> = fen.split_whitespace().collect();
    if fields.len() < 6 {
        return FreeMoveOutcome::Rejected("Unexpected board description".to_string());
    }
    let Some(mut grid) = parse_placement(fields[0]) else {
        return FreeMoveOutcome::Rejected("Unexpected board description".to_string());
    };

    let (from_row, from_col) = cell(from);
    let (to_row, to_col) = cell(to);
    let Some(piece) = grid[from_row][from_col] else {
        return FreeMoveOutcome::Rejected("There is no piece on that square".to_string());
    };
    let target = grid[to_row][to_col];
    if let Some(captured) = target {
        if captured.is_ascii_uppercase() == piece.is_ascii_uppercase() && !allow_own_capture {
            return FreeMoveOutcome::Rejected("You can't capture your own piece".to_string());
        }
    }

    let capture = target.is_some();
    let letter = match piece.to_ascii_uppercase() {
        'P' => String::new(),
        other => other.to_string(),
    };
    let notation = format!(
        "{}{}{}{}!",
        letter,
        square_text(from),
        if capture { "x" } else { "→" },
        square_text(to)
    );

    if let Some(captured) = target {
        if captured.to_ascii_lowercase() == 'k' {
            let winner = if captured.is_ascii_uppercase() { Color::Black } else { Color::White };
            return FreeMoveOutcome::GameOver {
                winner,
                notation,
                reason: if winner == human {
                    "You captured the king — you win!".to_string()
                } else {
                    "King captured — EmberFish wins".to_string()
                },
            };
        }
    }

    let mut placed = piece;
    if piece.to_ascii_lowercase() == 'p' && (to_row == 0 || to_row == 7) {
        placed = if piece.is_ascii_uppercase() { 'Q' } else { 'q' };
    }
    grid[to_row][to_col] = Some(placed);
    grid[from_row][from_col] = None;

    let human_white = human == Color::White;
    let human_king = if human_white { 'K' } else { 'k' };
    match find_piece(&grid, human_king) {
        Some((row, col)) => {
            if is_attacked(&grid, row, col, !human_white) {
                return FreeMoveOutcome::GameOver {
                    winner: !human,
                    notation,
                    reason: "Your king was left attacked — EmberFish captures it".to_string(),
                };
            }
        }
        None => return FreeMoveOutcome::Rejected("Your king is missing".to_string()),
    }
    if find_piece(&grid, if human_white { 'k' } else { 'K' }).is_none() {
        return FreeMoveOutcome::Rejected("The opposing king is missing".to_string());
    }

    let mut castling = fields[2].to_string();
    for square in [from, to] {
        let removed: &[char] = match square_text(square).as_str() {
            "e1" => &['K', 'Q'],
            "h1" => &['K'],
            "a1" => &['Q'],
            "e8" => &['k', 'q'],
            "h8" => &['k'],
            "a8" => &['q'],
            _ => &[],
        };
        castling.retain(|c| !removed.contains(&c));
    }
    let present = |row: usize, col: usize, wanted: char| grid[row][col] == Some(wanted);
    castling.retain(|c| match c {
        'K' => present(7, 4, 'K') && present(7, 7, 'R'),
        'Q' => present(7, 4, 'K') && present(7, 0, 'R'),
        'k' => present(0, 4, 'k') && present(0, 7, 'r'),
        'q' => present(0, 4, 'k') && present(0, 0, 'r'),
        _ => false,
    });
    if castling.is_empty() {
        castling.push('-');
    }

    let old_halfmove: u32 = fields[4].parse().unwrap_or(0);
    let halfmove = if capture || piece.to_ascii_lowercase() == 'p' { 0 } else { old_halfmove + 1 };
    let old_fullmove: u32 = fields[5].parse().unwrap_or(1);
    let fullmove = if human_white { old_fullmove } else { old_fullmove + 1 };

    let new_fen = format!(
        "{} {} {} - {} {}",
        placement_string(&grid),
        if human_white { "b" } else { "w" },
        castling,
        halfmove,
        fullmove
    );
    match Position::from_fen(&new_fen) {
        Ok(position) => FreeMoveOutcome::Played { position, notation },
        Err(_) => FreeMoveOutcome::Rejected(
            "That would create an impossible position (such as a king checked three ways at once). Try another move.".to_string(),
        ),
    }
}

fn square_text(square: Square) -> String {
    square.to_string().to_ascii_lowercase()
}

fn cell(square: Square) -> (usize, usize) {
    (7 - square.rank() as usize, square.file() as usize)
}

fn parse_placement(text: &str) -> Option<Grid> {
    let mut grid: Grid = [[None; 8]; 8];
    let rows: Vec<&str> = text.split('/').collect();
    if rows.len() != 8 {
        return None;
    }
    for (row, line) in rows.iter().enumerate() {
        let mut col = 0usize;
        for ch in line.chars() {
            if let Some(skip) = ch.to_digit(10) {
                col += skip as usize;
            } else {
                if col >= 8 {
                    return None;
                }
                grid[row][col] = Some(ch);
                col += 1;
            }
        }
        if col != 8 {
            return None;
        }
    }
    Some(grid)
}

fn placement_string(grid: &Grid) -> String {
    let mut text = String::new();
    for (row, line) in grid.iter().enumerate() {
        let mut empty = 0;
        for square in line {
            match square {
                Some(ch) => {
                    if empty > 0 {
                        text.push_str(&empty.to_string());
                        empty = 0;
                    }
                    text.push(*ch);
                }
                None => empty += 1,
            }
        }
        if empty > 0 {
            text.push_str(&empty.to_string());
        }
        if row < 7 {
            text.push('/');
        }
    }
    text
}

fn find_piece(grid: &Grid, wanted: char) -> Option<(usize, usize)> {
    for (row, line) in grid.iter().enumerate() {
        for (col, square) in line.iter().enumerate() {
            if *square == Some(wanted) {
                return Some((row, col));
            }
        }
    }
    None
}

fn is_attacked(grid: &Grid, row: usize, col: usize, by_white: bool) -> bool {
    let piece = |ch: char| if by_white { ch.to_ascii_uppercase() } else { ch.to_ascii_lowercase() };
    let at = |r: i32, c: i32| -> Option<char> {
        if (0..8).contains(&r) && (0..8).contains(&c) { grid[r as usize][c as usize] } else { None }
    };
    let (row, col) = (row as i32, col as i32);

    let pawn_row = if by_white { row + 1 } else { row - 1 };
    for dc in [-1, 1] {
        if at(pawn_row, col + dc) == Some(piece('p')) {
            return true;
        }
    }
    for (dr, dc) in [(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)] {
        if at(row + dr, col + dc) == Some(piece('n')) {
            return true;
        }
    }
    for dr in -1..=1 {
        for dc in -1..=1 {
            if (dr != 0 || dc != 0) && at(row + dr, col + dc) == Some(piece('k')) {
                return true;
            }
        }
    }
    let rays: [(i32, i32, [char; 2]); 8] = [
        (1, 0, ['r', 'q']), (-1, 0, ['r', 'q']), (0, 1, ['r', 'q']), (0, -1, ['r', 'q']),
        (1, 1, ['b', 'q']), (1, -1, ['b', 'q']), (-1, 1, ['b', 'q']), (-1, -1, ['b', 'q']),
    ];
    for (dr, dc, sliders) in rays {
        let (mut r, mut c) = (row + dr, col + dc);
        while (0..8).contains(&r) && (0..8).contains(&c) {
            if let Some(found) = grid[r as usize][c as usize] {
                if sliders.iter().any(|s| piece(*s) == found) {
                    return true;
                }
                break;
            }
            r += dr;
            c += dc;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use cozy_chess::Piece;

    fn pos(fen: &str) -> Position {
        Position::from_fen(fen).unwrap()
    }

    #[test]
    fn illegal_teleport_is_played_and_passes_the_turn() {
        let start = Position::startpos();
        match apply_free_move(&start, Square::B1, Square::E5, Color::White, false) {
            FreeMoveOutcome::Played { position, notation } => {
                assert_eq!(position.board().side_to_move(), Color::Black);
                assert_eq!(position.board().piece_on(Square::E5), Some(Piece::Knight));
                assert_eq!(position.board().piece_on(Square::B1), None);
                assert_eq!(notation, "Nb1→e5!");
            }
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn capturing_a_king_ends_the_game() {
        let p = pos("4k3/8/8/8/8/8/8/R3K3 w - - 0 1");
        match apply_free_move(&p, Square::A1, Square::E8, Color::White, false) {
            FreeMoveOutcome::GameOver { winner, .. } => assert_eq!(winner, Color::White),
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn leaving_your_king_attacked_loses_the_king() {
        let p = pos("k7/8/8/8/8/8/P3r3/4K3 w - - 0 1");
        match apply_free_move(&p, Square::A2, Square::A4, Color::White, false) {
            FreeMoveOutcome::GameOver { winner, .. } => assert_eq!(winner, Color::Black),
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn giving_check_is_fine() {
        let p = pos("4k3/8/8/8/8/8/8/R3K3 w - - 0 1");
        match apply_free_move(&p, Square::A1, Square::H8, Color::White, false) {
            FreeMoveOutcome::Played { position, .. } => assert!(!position.board().checkers().is_empty()),
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn pawns_on_a_back_rank_become_queens() {
        let p = pos("4k3/8/8/8/8/8/P7/4K3 w - - 0 1");
        match apply_free_move(&p, Square::A2, Square::A8, Color::White, false) {
            FreeMoveOutcome::Played { position, .. } => {
                assert_eq!(position.board().piece_on(Square::A8), Some(Piece::Queen));
            }
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn own_capture_needs_permission() {
        let start = Position::startpos();
        assert!(matches!(
            apply_free_move(&start, Square::D1, Square::D2, Color::White, false),
            FreeMoveOutcome::Rejected(_)
        ));
        assert!(matches!(
            apply_free_move(&start, Square::D1, Square::D2, Color::White, true),
            FreeMoveOutcome::Played { .. }
        ));
    }

    #[test]
    fn moving_a_rook_drops_that_castling_right() {
        let p = pos("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
        match apply_free_move(&p, Square::A1, Square::A4, Color::White, false) {
            FreeMoveOutcome::Played { position, .. } => {
                let fen = position.board().to_string();
                let castling = fen.split_whitespace().nth(2).unwrap();
                assert_eq!(castling, "Kkq");
            }
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn black_human_gets_correct_side_and_move_number() {
        let mut p = Position::startpos();
        p.apply_uci_move("e2e4").unwrap();
        match apply_free_move(&p, Square::D8, Square::H4, Color::Black, false) {
            FreeMoveOutcome::Played { position, .. } => {
                assert_eq!(position.board().side_to_move(), Color::White);
                assert!(position.board().to_string().ends_with(" 2"));
            }
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn impossible_triple_check_is_rejected_with_a_message() {
        let p = pos("4k3/8/8/8/8/8/1P1P4/1N2K3 w - - 0 1");
        match apply_free_move(&p, Square::E8, Square::C3, Color::White, false) {
            FreeMoveOutcome::Rejected(message) => assert!(message.contains("impossible")),
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn attack_detection_matches_chess_rules() {
        let grid = parse_placement("4k3/8/8/8/8/8/8/4K2R").unwrap();
        assert!(is_attacked(&grid, 7, 6, true));
        assert!(is_attacked(&grid, 0, 7, true));
        assert!(!is_attacked(&grid, 0, 0, true));
    }
}
