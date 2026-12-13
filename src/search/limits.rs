#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SearchLimits {
    pub search_moves: Vec<String>,
    pub white_time: Option<u64>,
    pub black_time: Option<u64>,
    pub white_increment: Option<u64>,
    pub black_increment: Option<u64>,
    pub moves_to_go: Option<u64>,
    pub depth: Option<u64>,
    pub nodes: Option<u64>,
    pub mate: Option<u64>,
    pub move_time: Option<u64>,
    pub infinite: bool,
}

impl SearchLimits {
    pub fn parse_from_tokens(tokens: &[&str]) -> Self {
        let mut limits = Self::default();
        let mut index = 0;
        while index < tokens.len() {
            match tokens[index] {
                "searchmoves" => {
                    index += 1;
                    while index < tokens.len() && !is_limit_keyword(tokens[index]) {
                        limits.search_moves.push(tokens[index].to_string());
                        index += 1;
                    }
                }
                "wtime" => { limits.white_time = number_after(tokens, index); index += 2; }
                "btime" => { limits.black_time = number_after(tokens, index); index += 2; }
                "winc" => { limits.white_increment = number_after(tokens, index); index += 2; }
                "binc" => { limits.black_increment = number_after(tokens, index); index += 2; }
                "movestogo" => { limits.moves_to_go = number_after(tokens, index); index += 2; }
                "depth" => { limits.depth = number_after(tokens, index); index += 2; }
                "nodes" => { limits.nodes = number_after(tokens, index); index += 2; }
                "mate" => { limits.mate = number_after(tokens, index); index += 2; }
                "movetime" => { limits.move_time = number_after(tokens, index); index += 2; }
                "infinite" => { limits.infinite = true; index += 1; }
                "ponder" => { index += 1; }
                _ => { index += 1; }
            }
        }
        limits
    }
}

fn number_after(tokens: &[&str], index: usize) -> Option<u64> {
    tokens.get(index + 1).and_then(|token| token.parse::<u64>().ok())
}

fn is_limit_keyword(token: &str) -> bool {
    matches!(token,
        "searchmoves" | "wtime" | "btime" | "winc" | "binc" | "movestogo" |
        "depth" | "nodes" | "mate" | "movetime" | "infinite" | "ponder")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_depth_and_time() {
        let limits = SearchLimits::parse_from_tokens(&["depth", "6", "wtime", "30000", "winc", "200"]);
        assert_eq!(limits.depth, Some(6));
        assert_eq!(limits.white_time, Some(30_000));
        assert_eq!(limits.white_increment, Some(200));
    }

    #[test]
    fn parses_searchmoves_until_next_limit() {
        let limits = SearchLimits::parse_from_tokens(&["searchmoves", "e2e4", "d2d4", "depth", "3"]);
        assert_eq!(limits.search_moves, vec!["e2e4", "d2d4"]);
        assert_eq!(limits.depth, Some(3));
    }
}
