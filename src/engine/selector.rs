use cozy_chess::Move;

use crate::board::position::Position;
use crate::search::limits::SearchLimits;

pub trait MoveSelector {
    fn select_move(&mut self, position: &Position, limits: &SearchLimits) -> Option<Move>;

    fn new_game(&mut self) {}

    fn set_option(&mut self, _name: &str, _value: Option<&str>) {}

    fn last_info(&self) -> Option<&str> { None }
}
