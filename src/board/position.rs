use std::{error::Error, fmt};

use cozy_chess::util::{display_uci_move as display_cozy_uci_move, parse_uci_move};
use cozy_chess::{Board, Move};

#[derive(Clone, Debug)]
pub struct Position {
    board: Board,
    history: Vec<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PositionError {
    InvalidFen { text: String, message: String },
    InvalidMoveText { text: String, message: String },
    IllegalMove { text: String, message: String },
}

impl Position {
    pub fn startpos() -> Self {
        Self { board: Board::startpos(), history: Vec::new() }
    }

    pub fn from_fen(fen: &str) -> Result<Self, PositionError> {
        let board = fen.parse::<Board>().map_err(|error| PositionError::InvalidFen {
            text: fen.to_string(),
            message: error.to_string(),
        })?;
        Ok(Self { board, history: Vec::new() })
    }

    pub fn apply_uci_move(&mut self, text: &str) -> Result<(), PositionError> {
        let chess_move = parse_uci_move(&self.board, text).map_err(|error| {
            PositionError::InvalidMoveText {
                text: text.to_string(),
                message: error.to_string(),
            }
        })?;

        let previous_hash = self.board.hash();
        self.board.try_play(chess_move).map_err(|error| PositionError::IllegalMove {
            text: text.to_string(),
            message: error.to_string(),
        })?;
        if self.board.halfmove_clock() == 0 {
            self.history.clear();
        } else {
            self.history.push(previous_hash);
        }
        Ok(())
    }

    pub fn history_hashes(&self) -> &[u64] {
        &self.history
    }

    pub fn legal_moves(&self) -> Vec<Move> {
        let mut moves = Vec::with_capacity(64);
        self.board.generate_moves(|piece_moves| {
            moves.extend(piece_moves);
            false
        });
        moves
    }

    pub fn display_uci_move(&self, chess_move: Move) -> String {
        format!("{}", display_cozy_uci_move(&self.board, chess_move))
    }

    pub fn board(&self) -> &Board {
        &self.board
    }
}

impl Default for Position {
    fn default() -> Self {
        Self::startpos()
    }
}

impl fmt::Display for PositionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFen { text, message } => {
                write!(formatter, "invalid FEN '{text}': {message}")
            }
            Self::InvalidMoveText { text, message } => {
                write!(formatter, "invalid UCI move '{text}': {message}")
            }
            Self::IllegalMove { text, message } => {
                write!(formatter, "illegal UCI move '{text}': {message}")
            }
        }
    }
}

impl Error for PositionError {}

#[cfg(test)]
mod tests {
    use super::*;
    use cozy_chess::Color;

    #[test]
    fn start_position_has_twenty_moves() {
        assert_eq!(Position::startpos().legal_moves().len(), 20);
    }

    #[test]
    fn applying_uci_move_changes_side() {
        let mut position = Position::startpos();
        position.apply_uci_move("e2e4").unwrap();
        assert_eq!(position.board().side_to_move(), Color::Black);
    }

    #[test]
    fn history_tracks_reversible_moves_only() {
        let mut position = Position::startpos();
        for text in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            position.apply_uci_move(text).unwrap();
        }
        assert_eq!(position.history_hashes().len(), 4);
        position.apply_uci_move("e2e4").unwrap();
        assert!(position.history_hashes().is_empty());
    }

    #[test]
    fn illegal_move_is_rejected() {
        let mut position = Position::startpos();
        assert!(position.apply_uci_move("e1e8").is_err());
    }
}
