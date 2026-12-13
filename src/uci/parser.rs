use crate::search::limits::SearchLimits;
use crate::uci::command::{PositionCommand, UciCommand};

pub fn parse_uci_command(line: &str) -> UciCommand {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let Some(command) = tokens.first().copied() else {
        return UciCommand::Unknown(String::new());
    };

    match command {
        "uci" => UciCommand::Uci,
        "isready" => UciCommand::IsReady,
        "ucinewgame" => UciCommand::UciNewGame,
        "stop" => UciCommand::Stop,
        "quit" => UciCommand::Quit,
        "debug" if tokens.get(1) == Some(&"on") => UciCommand::Debug(true),
        "debug" if tokens.get(1) == Some(&"off") => UciCommand::Debug(false),
        "go" => UciCommand::Go(SearchLimits::parse_from_tokens(&tokens[1..])),
        "position" => parse_position(&tokens).unwrap_or_else(|| UciCommand::Unknown(line.to_string())),
        "setoption" => parse_setoption(&tokens).unwrap_or_else(|| UciCommand::Unknown(line.to_string())),
        _ => UciCommand::Unknown(line.to_string()),
    }
}

fn parse_position(tokens: &[&str]) -> Option<UciCommand> {
    match *tokens.get(1)? {
        "startpos" => {
            let moves = tokens.iter().position(|token| *token == "moves")
                .map(|index| tokens[index + 1..].iter().map(|s| (*s).to_string()).collect())
                .unwrap_or_default();
            Some(UciCommand::Position(PositionCommand::Startpos { moves }))
        }
        "fen" => {
            let moves_index = tokens.iter().position(|token| *token == "moves").unwrap_or(tokens.len());
            if moves_index <= 2 { return None; }
            let fen = tokens[2..moves_index].join(" ");
            let moves = if moves_index < tokens.len() {
                tokens[moves_index + 1..].iter().map(|s| (*s).to_string()).collect()
            } else {
                Vec::new()
            };
            Some(UciCommand::Position(PositionCommand::Fen { fen, moves }))
        }
        _ => None,
    }
}

fn parse_setoption(tokens: &[&str]) -> Option<UciCommand> {
    if tokens.get(1) != Some(&"name") {
        return None;
    }
    let value_index = tokens.iter().position(|token| *token == "value");
    let name_end = value_index.unwrap_or(tokens.len());
    let name = tokens.get(2..name_end)?.join(" ");
    if name.is_empty() {
        return None;
    }
    let value = value_index.map(|index| tokens[index + 1..].join(" "));
    Some(UciCommand::SetOption { name, value })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_startpos_moves() {
        let command = parse_uci_command("position startpos moves e2e4 e7e5");
        assert_eq!(command, UciCommand::Position(PositionCommand::Startpos {
            moves: vec!["e2e4".to_string(), "e7e5".to_string()]
        }));
    }

    #[test]
    fn parses_fen_and_moves() {
        let command = parse_uci_command("position fen 4k3/8/8/8/8/8/8/4K3 w - - 0 1 moves e1e2");
        assert_eq!(command, UciCommand::Position(PositionCommand::Fen {
            fen: "4k3/8/8/8/8/8/8/4K3 w - - 0 1".to_string(),
            moves: vec!["e1e2".to_string()]
        }));
    }

    #[test]
    fn parses_setoption() {
        assert_eq!(parse_uci_command("setoption name Hash value 64"), UciCommand::SetOption {
            name: "Hash".to_string(), value: Some("64".to_string())
        });
    }
}
