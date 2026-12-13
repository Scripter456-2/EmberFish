use std::time::{SystemTime, UNIX_EPOCH};

use cozy_chess::{Color, Piece};

use crate::board::position::Position;
use crate::engine::search::SearchMoveSelector;
use crate::engine::selector::MoveSelector;
use crate::search::limits::SearchLimits;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DrawReason {
    Stalemate,
    ThreefoldRepetition,
    FiftyMoveRule,
    InsufficientMaterial,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GameResult {
    WhiteWins,
    BlackWins,
    Draw(DrawReason),
}

impl GameResult {
    pub fn description(&self) -> &'static str {
        match self {
            Self::WhiteWins => "Checkmate — White wins",
            Self::BlackWins => "Checkmate — Black wins",
            Self::Draw(DrawReason::Stalemate) => "Draw by stalemate",
            Self::Draw(DrawReason::ThreefoldRepetition) => "Draw by threefold repetition",
            Self::Draw(DrawReason::FiftyMoveRule) => "Draw by the fifty-move rule",
            Self::Draw(DrawReason::InsufficientMaterial) => "Draw by insufficient material",
        }
    }

    pub fn score_text(&self) -> &'static str {
        match self {
            Self::WhiteWins => "1-0",
            Self::BlackWins => "0-1",
            Self::Draw(_) => "1/2-1/2",
        }
    }
}

pub fn game_result(position: &Position, history: &[Position]) -> Option<GameResult> {
    let board = position.board();

    if position.legal_moves().is_empty() {
        return Some(if board.checkers().is_empty() {
            GameResult::Draw(DrawReason::Stalemate)
        } else if board.side_to_move() == Color::White {
            GameResult::BlackWins
        } else {
            GameResult::WhiteWins
        });
    }
    if insufficient_material(position) {
        return Some(GameResult::Draw(DrawReason::InsufficientMaterial));
    }
    if board.halfmove_clock() >= 100 {
        return Some(GameResult::Draw(DrawReason::FiftyMoveRule));
    }
    let hash = board.hash();
    let repetitions = history.iter().filter(|earlier| earlier.board().hash() == hash).count();
    if repetitions >= 3 {
        return Some(GameResult::Draw(DrawReason::ThreefoldRepetition));
    }
    None
}

pub fn insufficient_material(position: &Position) -> bool {
    let board = position.board();
    if !(board.pieces(Piece::Pawn) | board.pieces(Piece::Rook) | board.pieces(Piece::Queen))
        .is_empty()
    {
        return false;
    }
    let knights = board.pieces(Piece::Knight);
    let bishops = board.pieces(Piece::Bishop);
    let minors = knights.len() + bishops.len();
    if minors <= 1 {
        return true;
    }
    if !knights.is_empty() {
        return false;
    }
    let mut light = false;
    let mut dark = false;
    for square in bishops {
        if (square.file() as usize + square.rank() as usize) % 2 == 0 {
            dark = true;
        } else {
            light = true;
        }
    }
    !(light && dark)
}

#[derive(Clone, Debug)]
pub struct SmallRng(u64);

impl SmallRng {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    pub fn from_time() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos() as u64)
            .unwrap_or(0x1234_5678);
        Self::new(nanos)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() % bound as u64) as usize
    }
}

pub fn random_legal_move(position: &Position, rng: &mut SmallRng) -> Option<String> {
    let moves = position.legal_moves();
    if moves.is_empty() {
        return None;
    }
    let chosen = moves[rng.below(moves.len())];
    Some(position.display_uci_move(chosen))
}

#[derive(Clone, Debug)]
pub struct SelfPlayConfig {
    pub white_depth: u8,
    pub black_depth: u8,
    pub random_opening_plies: usize,
    pub seed: u64,
    pub max_plies: usize,
}

impl Default for SelfPlayConfig {
    fn default() -> Self {
        Self { white_depth: 4, black_depth: 4, random_opening_plies: 4, seed: 1, max_plies: 600 }
    }
}

#[derive(Clone, Debug)]
pub struct SelfPlayGame {
    pub moves: Vec<String>,
    pub result: Option<GameResult>,
}

pub fn play_game(config: &SelfPlayConfig) -> SelfPlayGame {
    let mut rng = SmallRng::new(config.seed);
    let mut white = SearchMoveSelector::new();
    let mut black = SearchMoveSelector::new();
    let mut position = Position::startpos();
    let mut history = vec![position.clone()];
    let mut moves = Vec::new();

    while moves.len() < config.max_plies {
        if let Some(result) = game_result(&position, &history) {
            return SelfPlayGame { moves, result: Some(result) };
        }
        let uci = if moves.len() < config.random_opening_plies {
            random_legal_move(&position, &mut rng)
        } else {
            let (engine, depth) = if position.board().side_to_move() == Color::White {
                (&mut white, config.white_depth)
            } else {
                (&mut black, config.black_depth)
            };
            let limits = SearchLimits { depth: Some(u64::from(depth)), ..SearchLimits::default() };
            engine.select_move(&position, &limits).map(|mv| position.display_uci_move(mv))
        };
        let Some(uci) = uci else { break };
        if position.apply_uci_move(&uci).is_err() {
            break;
        }
        history.push(position.clone());
        moves.push(uci);
    }
    let result = game_result(&position, &history);
    SelfPlayGame { moves, result }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(fen: &str) -> Position {
        Position::from_fen(fen).unwrap()
    }

    #[test]
    fn detects_checkmate_and_stalemate() {
        let mated = pos("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3");
        assert_eq!(game_result(&mated, &[mated.clone()]), Some(GameResult::BlackWins));
        let stalemate = pos("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1");
        assert_eq!(
            game_result(&stalemate, &[stalemate.clone()]),
            Some(GameResult::Draw(DrawReason::Stalemate))
        );
    }

    #[test]
    fn detects_insufficient_material() {
        assert!(insufficient_material(&pos("8/8/4k3/8/8/3K4/8/8 w - - 0 1")));
        assert!(insufficient_material(&pos("8/8/4k3/8/8/3K1N2/8/8 w - - 0 1")));
        assert!(insufficient_material(&pos("8/8/4k3/8/5b2/3K4/8/2B5 w - - 0 1")));
        assert!(!insufficient_material(&pos("8/8/4k3/8/4b3/3K4/8/2B5 w - - 0 1")));
        assert!(!insufficient_material(&pos("8/8/4k3/8/8/3K4/4P3/8 w - - 0 1")));
        assert!(!insufficient_material(&Position::startpos()));
    }

    #[test]
    fn detects_fifty_move_rule() {
        let p = pos("k7/8/8/8/8/8/4R3/4K3 w - - 100 80");
        assert_eq!(game_result(&p, &[p.clone()]), Some(GameResult::Draw(DrawReason::FiftyMoveRule)));
        let fresh = pos("k7/8/8/8/8/8/4R3/4K3 w - - 99 80");
        assert_eq!(game_result(&fresh, &[fresh.clone()]), None);
    }

    #[test]
    fn detects_threefold_repetition() {
        let mut position = Position::startpos();
        let mut history = vec![position.clone()];
        for uci in ["g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8"] {
            assert!(game_result(&position, &history).is_none());
            position.apply_uci_move(uci).unwrap();
            history.push(position.clone());
        }
        assert_eq!(
            game_result(&position, &history),
            Some(GameResult::Draw(DrawReason::ThreefoldRepetition))
        );
    }

    #[test]
    fn rng_is_deterministic_and_bounded() {
        let mut a = SmallRng::new(42);
        let mut b = SmallRng::new(42);
        for _ in 0..100 {
            let value = a.below(20);
            assert_eq!(value, b.below(20));
            assert!(value < 20);
        }
        assert_ne!(SmallRng::new(0).next_u64(), 0);
    }

    #[test]
    fn random_move_is_legal() {
        let position = Position::startpos();
        let mut rng = SmallRng::new(7);
        for _ in 0..50 {
            let uci = random_legal_move(&position, &mut rng).unwrap();
            let mut copy = position.clone();
            assert!(copy.apply_uci_move(&uci).is_ok());
        }
    }
}
