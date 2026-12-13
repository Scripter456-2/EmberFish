use crate::{ENGINE_AUTHOR, ENGINE_NAME};

pub fn engine_name() -> String { format!("id name {ENGINE_NAME}") }
pub fn engine_author() -> String { format!("id author {ENGINE_AUTHOR}") }
pub fn uciok() -> &'static str { "uciok" }
pub fn readyok() -> &'static str { "readyok" }
pub fn bestmove(move_text: &str) -> String { format!("bestmove {move_text}") }
