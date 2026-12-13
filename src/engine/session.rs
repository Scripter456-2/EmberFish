use std::{error::Error, fmt};
use cozy_chess::Move;

use crate::board::position::{Position, PositionError};
use crate::engine::selector::MoveSelector;
use crate::search::limits::SearchLimits;
use crate::uci::command::PositionCommand;

pub struct EngineSession<S: MoveSelector> {
    position: Position,
    selector: S,
    debug_enabled: bool,
}

#[derive(Debug)]
pub enum EngineError {
    Position(PositionError),
}

impl<S: MoveSelector> EngineSession<S> {
    pub fn new(selector: S) -> Self {
        Self { position: Position::startpos(), selector, debug_enabled: false }
    }

    pub fn new_game(&mut self) {
        self.position = Position::startpos();
        self.selector.new_game();
    }

    pub fn set_debug_enabled(&mut self, enabled: bool) {
        self.debug_enabled = enabled;
    }

    pub fn is_debug_enabled(&self) -> bool {
        self.debug_enabled
    }

    pub fn set_position(&mut self, command: PositionCommand) -> Result<(), EngineError> {
        let mut next = match command {
            PositionCommand::Startpos { .. } => Position::startpos(),
            PositionCommand::Fen { ref fen, .. } => Position::from_fen(fen)?,
        };
        for move_text in command.moves() {
            next.apply_uci_move(move_text)?;
        }
        self.position = next;
        Ok(())
    }

    pub fn best_move(&mut self, limits: &SearchLimits) -> Option<Move> {
        self.selector.select_move(&self.position, limits)
    }

    pub fn best_move_text(&mut self, limits: &SearchLimits) -> String {
        match self.best_move(limits) {
            Some(chess_move) => self.position.display_uci_move(chess_move),
            None => "0000".to_string(),
        }
    }

    pub fn last_info(&self) -> Option<&str> {
        self.selector.last_info()
    }

    pub fn set_option(&mut self, name: &str, value: Option<&str>) {
        self.selector.set_option(name, value);
    }
}

impl From<PositionError> for EngineError {
    fn from(error: PositionError) -> Self { Self::Position(error) }
}

impl fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self { Self::Position(error) => write!(formatter, "{error}") }
    }
}

impl Error for EngineError {}
