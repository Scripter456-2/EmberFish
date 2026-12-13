use crate::search::limits::SearchLimits;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PositionCommand {
    Startpos { moves: Vec<String> },
    Fen { fen: String, moves: Vec<String> },
}

impl PositionCommand {
    pub fn moves(&self) -> &[String] {
        match self {
            Self::Startpos { moves } | Self::Fen { moves, .. } => moves,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UciCommand {
    Uci,
    IsReady,
    UciNewGame,
    Position(PositionCommand),
    Go(SearchLimits),
    Stop,
    Debug(bool),
    SetOption { name: String, value: Option<String> },
    Quit,
    Unknown(String),
}
