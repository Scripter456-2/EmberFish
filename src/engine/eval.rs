use cozy_chess::{
    get_bishop_moves, get_king_moves, get_knight_moves, get_pawn_attacks, get_rook_moves, BitBoard, Board, Color,
    Piece, Square,
};

const MG_VALUE: [i32; 5] = [100, 320, 335, 500, 950];
const EG_VALUE: [i32; 5] = [120, 300, 325, 520, 950];

#[rustfmt::skip]
const PAWN_PST: [i32; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
    50, 50, 50, 50, 50, 50, 50, 50,
    10, 10, 20, 30, 30, 20, 10, 10,
     5,  5, 10, 25, 25, 10,  5,  5,
     0,  0,  0, 20, 20,  0,  0,  0,
     5, -5,-10,  0,  0,-10, -5,  5,
     5, 10, 10,-20,-20, 10, 10,  5,
     0,  0,  0,  0,  0,  0,  0,  0,
];
#[rustfmt::skip]
const KNIGHT_PST: [i32; 64] = [
    -50,-40,-30,-30,-30,-30,-40,-50,
    -40,-20,  0,  0,  0,  0,-20,-40,
    -30,  0, 10, 15, 15, 10,  0,-30,
    -30,  5, 15, 20, 20, 15,  5,-30,
    -30,  0, 15, 20, 20, 15,  0,-30,
    -30,  5, 10, 15, 15, 10,  5,-30,
    -40,-20,  0,  5,  5,  0,-20,-40,
    -50,-40,-30,-30,-30,-30,-40,-50,
];
#[rustfmt::skip]
const BISHOP_PST: [i32; 64] = [
    -20,-10,-10,-10,-10,-10,-10,-20,
    -10,  0,  0,  0,  0,  0,  0,-10,
    -10,  0,  5, 10, 10,  5,  0,-10,
    -10,  5,  5, 10, 10,  5,  5,-10,
    -10,  0, 10, 10, 10, 10,  0,-10,
    -10, 10, 10, 10, 10, 10, 10,-10,
    -10,  5,  0,  0,  0,  0,  5,-10,
    -20,-10,-10,-10,-10,-10,-10,-20,
];
#[rustfmt::skip]
const ROOK_PST: [i32; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
     5, 10, 10, 10, 10, 10, 10,  5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
     0,  0,  0,  5,  5,  0,  0,  0,
];
#[rustfmt::skip]
const QUEEN_PST: [i32; 64] = [
    -20,-10,-10, -5, -5,-10,-10,-20,
    -10,  0,  0,  0,  0,  0,  0,-10,
    -10,  0,  5,  5,  5,  5,  0,-10,
     -5,  0,  5,  5,  5,  5,  0, -5,
      0,  0,  5,  5,  5,  5,  0, -5,
    -10,  5,  5,  5,  5,  5,  0,-10,
    -10,  0,  5,  0,  0,  0,  0,-10,
    -20,-10,-10, -5, -5,-10,-10,-20,
];
#[rustfmt::skip]
const KING_MG_PST: [i32; 64] = [
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -20,-30,-30,-40,-40,-30,-30,-20,
    -10,-20,-20,-20,-20,-20,-20,-10,
     20, 20,  0,  0,  0,  0, 20, 20,
     20, 30, 10,  0,  0, 10, 30, 20,
];
#[rustfmt::skip]
const KING_EG_PST: [i32; 64] = [
    -50,-40,-30,-20,-20,-30,-40,-50,
    -30,-20,-10,  0,  0,-10,-20,-30,
    -30,-10, 20, 30, 30, 20,-10,-30,
    -30,-10, 30, 40, 40, 30,-10,-30,
    -30,-10, 30, 40, 40, 30,-10,-30,
    -30,-10, 20, 30, 30, 20,-10,-30,
    -30,-30,  0,  0,  0,  0,-30,-30,
    -50,-30,-30,-30,-30,-30,-30,-50,
];

const PASSED_MG: [i32; 8] = [0, 5, 10, 20, 35, 60, 100, 0];
const PASSED_EG: [i32; 8] = [0, 10, 20, 40, 70, 120, 180, 0];

#[derive(Default)]
struct SideScore {
    mg: i32,
    eg: i32,
    phase: i32,
    material: i32,
    pawns: i32,
    king_attack_units: i32,
    king_attackers: i32,
}

fn ahead_mask(color: Color, rank: usize) -> u64 {
    match color {
        Color::White => {
            if rank >= 7 { 0 } else { !0u64 << (8 * (rank + 1)) }
        }
        Color::Black => (1u64 << (8 * rank)) - 1,
    }
}

fn pst_index(color: Color, square: Square) -> usize {
    let relative_rank = square.rank().relative_to(color) as usize;
    (7 - relative_rank) * 8 + square.file() as usize
}

fn pawn_attack_map(board: &Board, color: Color) -> BitBoard {
    let mut attacks = BitBoard::EMPTY;
    for square in board.colored_pieces(color, Piece::Pawn) {
        attacks |= get_pawn_attacks(square, color);
    }
    attacks
}

fn king_zone(board: &Board, color: Color) -> BitBoard {
    let king = board.king(color);
    get_king_moves(king) | king.bitboard()
}

fn side_terms(board: &Board, color: Color, pawn_attacks: [BitBoard; 2], zones: [BitBoard; 2]) -> SideScore {
    let c = color as usize;
    let enemy = !color;
    let e = enemy as usize;
    let own = board.colors(color);
    let occupied = board.occupied();
    let own_pawns = board.colored_pieces(color, Piece::Pawn);
    let their_pawns = board.colored_pieces(enemy, Piece::Pawn);
    let safe = !(own | pawn_attacks[e]);
    let enemy_zone = zones[e];
    let mut s = SideScore::default();

    for square in own_pawns {
        let index = pst_index(color, square);
        let relative_rank = square.rank().relative_to(color) as usize;
        s.mg += MG_VALUE[0] + PAWN_PST[index];
        s.eg += EG_VALUE[0] + PAWN_PST[index] / 2;
        s.material += MG_VALUE[0];
        s.pawns += 1;

        let file_bb = square.file().bitboard();
        let adjacent = square.file().adjacent();
        if (own_pawns & file_bb).len() > 1 {
            s.mg -= 8;
            s.eg -= 14;
        }
        if (own_pawns & adjacent).is_empty() {
            s.mg -= 10;
            s.eg -= 14;
        }
        let ahead = BitBoard(ahead_mask(color, square.rank() as usize));
        if (their_pawns & ((file_bb | adjacent) & ahead)).is_empty() && (own_pawns & file_bb & ahead).is_empty() {
            s.mg += PASSED_MG[relative_rank];
            s.eg += PASSED_EG[relative_rank];
        }
        if pawn_attacks[c].has(square) {
            s.mg += 6;
            s.eg += 6;
        }
    }

    for square in board.colored_pieces(color, Piece::Knight) {
        let index = pst_index(color, square);
        s.mg += MG_VALUE[1] + KNIGHT_PST[index];
        s.eg += EG_VALUE[1] + KNIGHT_PST[index];
        s.material += MG_VALUE[1];
        s.phase += 1;
        let attacks = get_knight_moves(square);
        let mobility = (attacks & safe).len() as i32;
        s.mg += (mobility - 4) * 4;
        s.eg += (mobility - 4) * 4;
        let relative_rank = square.rank().relative_to(color) as usize;
        if (3..=5).contains(&relative_rank) && pawn_attacks[c].has(square) && !pawn_attacks[e].has(square) {
            s.mg += 15;
            s.eg += 10;
        }
        let hits = (attacks & enemy_zone).len() as i32;
        if hits > 0 {
            s.king_attack_units += 2 * hits;
            s.king_attackers += 1;
        }
    }

    let mut bishops = 0;
    for square in board.colored_pieces(color, Piece::Bishop) {
        bishops += 1;
        let index = pst_index(color, square);
        s.mg += MG_VALUE[2] + BISHOP_PST[index];
        s.eg += EG_VALUE[2] + BISHOP_PST[index];
        s.material += MG_VALUE[2];
        s.phase += 1;
        let attacks = get_bishop_moves(square, occupied);
        let mobility = (attacks & safe).len() as i32;
        s.mg += (mobility - 6) * 5;
        s.eg += (mobility - 6) * 5;
        let hits = (attacks & enemy_zone).len() as i32;
        if hits > 0 {
            s.king_attack_units += 2 * hits;
            s.king_attackers += 1;
        }
    }
    if bishops >= 2 {
        s.mg += 30;
        s.eg += 45;
    }

    for square in board.colored_pieces(color, Piece::Rook) {
        let index = pst_index(color, square);
        s.mg += MG_VALUE[3] + ROOK_PST[index];
        s.eg += EG_VALUE[3] + ROOK_PST[index];
        s.material += MG_VALUE[3];
        s.phase += 2;
        let attacks = get_rook_moves(square, occupied);
        let mobility = (attacks & safe).len() as i32;
        s.mg += (mobility - 7) * 2;
        s.eg += (mobility - 7) * 4;
        let file_bb = square.file().bitboard();
        if (own_pawns & file_bb).is_empty() {
            if (their_pawns & file_bb).is_empty() {
                s.mg += 20;
                s.eg += 12;
            } else {
                s.mg += 10;
                s.eg += 6;
            }
        }
        if square.rank().relative_to(color) as usize == 6 {
            s.mg += 15;
            s.eg += 25;
        }
        let hits = (attacks & enemy_zone).len() as i32;
        if hits > 0 {
            s.king_attack_units += 3 * hits;
            s.king_attackers += 1;
        }
    }

    for square in board.colored_pieces(color, Piece::Queen) {
        let index = pst_index(color, square);
        s.mg += MG_VALUE[4] + QUEEN_PST[index];
        s.eg += EG_VALUE[4] + QUEEN_PST[index];
        s.material += MG_VALUE[4];
        s.phase += 4;
        let attacks = get_rook_moves(square, occupied) | get_bishop_moves(square, occupied);
        let mobility = (attacks & safe).len() as i32;
        s.mg += mobility - 14;
        s.eg += (mobility - 14) * 2;
        let hits = (attacks & enemy_zone).len() as i32;
        if hits > 0 {
            s.king_attack_units += 5 * hits;
            s.king_attackers += 1;
        }
    }

    let king = board.king(color);
    let king_index = pst_index(color, king);
    s.mg += KING_MG_PST[king_index];
    s.eg += KING_EG_PST[king_index];
    let king_file = king.file() as i32;
    let king_rank = king.rank().relative_to(color) as i32;
    let mut shield = 0;
    for step in 1..=2 {
        let rank = king_rank + step;
        if rank > 7 {
            continue;
        }
        for file in (king_file - 1).max(0)..=(king_file + 1).min(7) {
            let actual_rank = if color == Color::White { rank } else { 7 - rank };
            let square = Square::index((actual_rank * 8 + file) as usize);
            if own_pawns.has(square) {
                shield += if step == 1 { 10 } else { 5 };
            }
        }
    }
    s.mg += shield - 45;
    let king_file_bb = king.file().bitboard();
    if (own_pawns & king_file_bb).is_empty() {
        s.mg -= 12;
        if (their_pawns & king_file_bb).is_empty() {
            s.mg -= 8;
        }
    }
    s
}

pub fn evaluate_classical(board: &Board) -> i32 {
    let pawns = board.pieces(Piece::Pawn);
    if (pawns | board.pieces(Piece::Rook) | board.pieces(Piece::Queen)).is_empty()
        && board.pieces(Piece::Knight).len() + board.pieces(Piece::Bishop).len() <= 1
    {
        return 0;
    }

    let pawn_attacks = [pawn_attack_map(board, Color::White), pawn_attack_map(board, Color::Black)];
    let zones = [king_zone(board, Color::White), king_zone(board, Color::Black)];
    let white = side_terms(board, Color::White, pawn_attacks, zones);
    let black = side_terms(board, Color::Black, pawn_attacks, zones);

    let danger = |units: i32, attackers: i32| -> i32 {
        if attackers < 2 { 0 } else { (units * attackers.min(4) * 3 / 2).min(150) }
    };
    let mg = white.mg - black.mg - danger(black.king_attack_units, black.king_attackers)
        + danger(white.king_attack_units, white.king_attackers);
    let eg = white.eg - black.eg;
    let phase = (white.phase + black.phase).min(24);
    let mut score = (mg * phase + eg * (24 - phase)) / 24;

    let diff = white.material - black.material;
    if diff.abs() >= 300 {
        let (winner, loser_pawns) = if diff > 0 { (Color::White, black.pawns) } else { (Color::Black, white.pawns) };
        if loser_pawns == 0 {
            let loser_king = board.king(!winner);
            let winner_king = board.king(winner);
            let file = loser_king.file() as i32;
            let rank = loser_king.rank() as i32;
            let edge_distance = ((file * 2 - 7).abs() + (rank * 2 - 7).abs()) - 2;
            let king_distance = (winner_king.file() as i32 - loser_king.file() as i32).abs()
                + (winner_king.rank() as i32 - loser_king.rank() as i32).abs();
            let bonus = edge_distance * 8 + (14 - king_distance) * 4;
            score += if winner == Color::White { bonus } else { -bonus };
        }
    }

    if board.side_to_move() == Color::White { score } else { -score }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mirror_fen(fen: &str) -> String {
        let parts: Vec<&str> = fen.split_whitespace().collect();
        let ranks: Vec<String> = parts[0]
            .split('/')
            .rev()
            .map(|rank| {
                rank.chars()
                    .map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() })
                    .collect()
            })
            .collect();
        let side = if parts[1] == "w" { "b" } else { "w" };
        let castling: String = if parts[2] == "-" {
            "-".to_string()
        } else {
            let mut chars: Vec<char> = parts[2]
                .chars()
                .map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() })
                .collect();
            chars.sort_by_key(|c| "KQkq".find(*c).unwrap());
            chars.into_iter().collect()
        };
        let en_passant = if parts[3] == "-" {
            "-".to_string()
        } else {
            let file = &parts[3][..1];
            let rank = if &parts[3][1..] == "3" { "6" } else { "3" };
            format!("{file}{rank}")
        };
        format!("{} {} {} {} {} {}", ranks.join("/"), side, castling, en_passant, parts[4], parts[5])
    }

    const FENS: [&str; 8] = [
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
        "r2q1rk1/pp2bppp/2n1pn2/3p4/3P4/2NBPN2/PP3PPP/R2Q1RK1 b - - 3 10",
        "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1",
        "2kr3r/ppp2ppp/2n5/3q4/3P4/2N2N2/PPP2PPP/R2QR1K1 b - - 0 12",
    ];

    #[test]
    fn evaluation_is_color_symmetric() {
        for fen in FENS {
            let board: Board = fen.parse().unwrap();
            let mirrored: Board = mirror_fen(fen).parse().unwrap();
            assert_eq!(evaluate_classical(&board), evaluate_classical(&mirrored), "asymmetric for {fen}");
        }
    }

    #[test]
    fn start_position_is_balanced() {
        assert_eq!(evaluate_classical(&Board::default()), 0);
    }

    #[test]
    fn extra_material_is_worth_having() {
        let up_a_queen: Board = "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".parse().unwrap();
        let even: Board = Board::default();
        assert!(evaluate_classical(&up_a_queen) > evaluate_classical(&even) + 800);
    }

    #[test]
    fn dead_drawn_endings_score_zero() {
        for fen in ["8/8/4k3/8/8/3K4/8/8 w - - 0 1", "8/8/4k3/8/8/3K1N2/8/8 w - - 0 1", "8/8/4k3/8/8/3KB3/8/8 b - - 0 1"] {
            let board: Board = fen.parse().unwrap();
            assert_eq!(evaluate_classical(&board), 0, "{fen}");
        }
    }

    #[test]
    fn passed_pawns_and_structure_matter() {
        let passed: Board = "7k/8/8/4P3/8/8/8/K7 w - - 0 1".parse().unwrap();
        let blocked: Board = "7k/4p3/8/4P3/8/8/8/K7 w - - 0 1".parse().unwrap();
        assert!(evaluate_classical(&passed) > evaluate_classical(&blocked));
    }

    #[test]
    fn mop_up_prefers_the_cornered_king() {
        let corner: Board = "7k/8/8/8/8/8/8/R3K3 w - - 0 1".parse().unwrap();
        let centre: Board = "8/8/8/3k4/8/8/8/R3K3 w - - 0 1".parse().unwrap();
        assert!(evaluate_classical(&corner) > evaluate_classical(&centre));
    }
}
