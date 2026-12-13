use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use cozy_chess::util::parse_san_move;
use cozy_chess::Board;

#[derive(Debug, Clone, Default)]
pub struct LearnReport {
    pub files: usize,
    pub games: usize,
    pub positions: usize,
    pub skipped_games: usize,
}

#[derive(Debug)]
struct ParsedGame {
    headers: Vec<(String, String)>,
    movetext: String,
}

pub fn prepare_dataset(pgn_dir: &Path, output: &Path) -> Result<LearnReport, String> {
    if !pgn_dir.exists() {
        fs::create_dir_all(pgn_dir)
            .map_err(|e| format!("could not create {}: {e}", pgn_dir.display()))?;
    }
    if !pgn_dir.is_dir() {
        return Err(format!("{} is not a directory", pgn_dir.display()));
    }

    let mut files: Vec<PathBuf> = fs::read_dir(pgn_dir)
        .map_err(|e| format!("could not read {}: {e}", pgn_dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("pgn")))
        .collect();
    files.sort();

    let mut report = LearnReport { files: files.len(), ..LearnReport::default() };
    let mut rows = Vec::new();
    for path in files {
        let source = fs::read_to_string(&path)
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        for game in split_games(&source) {
            report.games += 1;
            match game_positions(&game) {
                Ok(mut positions) if !positions.is_empty() => rows.append(&mut positions),
                _ => report.skipped_games += 1,
            }
        }
    }

    report.positions = rows.len();
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("could not create {}: {e}", parent.display()))?;
        }
    }
    let mut file = fs::File::create(output)
        .map_err(|e| format!("could not create {}: {e}", output.display()))?;
    writeln!(file, "fen\twhite_result")
        .map_err(|e| format!("could not write dataset: {e}"))?;
    for (fen, result) in rows {
        writeln!(file, "{}\t{}", fen, result)
            .map_err(|e| format!("could not write dataset: {e}"))?;
    }
    file.flush().map_err(|e| format!("could not flush dataset: {e}"))?;
    Ok(report)
}

fn split_games(source: &str) -> Vec<ParsedGame> {
    let mut games = Vec::new();
    let mut headers = Vec::new();
    let mut movetext = String::new();
    let mut saw_movetext = false;

    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if saw_movetext && has_result(&movetext) {
                games.push(ParsedGame { headers, movetext: std::mem::take(&mut movetext) });
                headers = Vec::new();
                saw_movetext = false;
            }
            if let Some((key, value)) = parse_header(trimmed) {
                headers.push((key, value));
            }
        } else if !trimmed.is_empty() {
            movetext.push_str(line);
            movetext.push('\n');
            saw_movetext = true;
            if has_result(&movetext) {
                games.push(ParsedGame { headers: std::mem::take(&mut headers), movetext: std::mem::take(&mut movetext) });
                saw_movetext = false;
            }
        }
    }
    if saw_movetext || !headers.is_empty() {
        games.push(ParsedGame { headers, movetext });
    }
    games.into_iter().filter(|g| !g.movetext.trim().is_empty()).collect()
}

fn parse_header(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?.trim();
    let split = inner.find(char::is_whitespace)?;
    let key = inner[..split].to_string();
    let raw = inner[split..].trim();
    let value = raw.strip_prefix('"')?.strip_suffix('"')?.to_string();
    Some((key, value))
}

fn header<'a>(game: &'a ParsedGame, name: &str) -> Option<&'a str> {
    game.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

fn has_result(text: &str) -> bool {
    movetext_tokens(text).iter().any(|token| matches!(token.as_str(), "1-0" | "0-1" | "1/2-1/2" | "*"))
}

fn game_positions(game: &ParsedGame) -> Result<Vec<(String, i8)>, String> {
    let result = header(game, "Result").unwrap_or_else(|| {
        game.movetext.split_whitespace().find(|token| matches!(*token, "1-0" | "0-1" | "1/2-1/2" | "*")).unwrap_or("*")
    });
    let label = match result {
        "1-0" => 1,
        "0-1" => -1,
        "1/2-1/2" => 0,
        _ => return Err("game has no decisive/draw result".to_string()),
    };

    let mut board = if header(game, "SetUp") == Some("1") {
        header(game, "FEN").ok_or_else(|| "SetUp=1 game is missing FEN".to_string())?.parse::<Board>().map_err(|e| format!("invalid FEN: {e}"))?
    } else {
        Board::startpos()
    };

    let mut positions = Vec::new();
    for token in movetext_tokens(&game.movetext) {
        if matches!(token.as_str(), "1-0" | "0-1" | "1/2-1/2" | "*") { break; }
        let san = normalize_san(&token);
        if san.is_empty() || san == "e.p." || san == "ep" { continue; }
        let mv = parse_san_move(&board, &san).map_err(|e| format!("invalid SAN '{san}': {e}"))?;
        positions.push((board.to_string(), label));
        board.play(mv);
    }
    if positions.is_empty() {
        return Err("game contains no replayable moves".to_string());
    }
    positions.push((board.to_string(), label));
    Ok(positions)
}

fn movetext_tokens(text: &str) -> Vec<String> {
    let mut cleaned = String::with_capacity(text.len());
    let mut brace_depth = 0usize;
    let mut variation_depth = 0usize;
    let mut semicolon_comment = false;
    for ch in text.chars() {
        match ch {
            '\n' | '\r' if semicolon_comment => { semicolon_comment = false; cleaned.push(' '); }
            _ if semicolon_comment => {}
            ';' if brace_depth == 0 => semicolon_comment = true,
            '{' if variation_depth == 0 => brace_depth += 1,
            '}' if variation_depth == 0 && brace_depth > 0 => brace_depth -= 1,
            '(' if brace_depth == 0 => variation_depth += 1,
            ')' if brace_depth == 0 && variation_depth > 0 => variation_depth -= 1,
            _ if brace_depth == 0 && variation_depth == 0 => cleaned.push(ch),
            _ => {}
        }
    }
    cleaned.split_whitespace().map(str::to_string).collect()
}

fn normalize_san(token: &str) -> String {
    if token.starts_with('$') { return String::new(); }
    let mut value = token.to_string();
    if let Some(index) = value.rfind('.') {
        if value[..=index].chars().all(|c| c.is_ascii_digit() || c == '.') {
            value = value[index + 1..].to_string();
        }
    }
    while value.ends_with('!') || value.ends_with('?') { value.pop(); }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_multiple_games_and_skips_comments_and_variations() {
        let pgn = "[Event \"One\"]\n[Result \"1-0\"]\n\n1. e4 {comment} e5 (1... c5) 2. Nf3 Nc6 1-0\n\n[Event \"Two\"]\n[Result \"0-1\"]\n\n1. d4 d5 0-1\n";
        let games = split_games(pgn);
        assert_eq!(games.len(), 2);
        assert_eq!(game_positions(&games[0]).unwrap().len(), 5);
        assert_eq!(game_positions(&games[1]).unwrap().len(), 3);
    }

    #[test]
    fn handles_fen_starting_positions() {
        let game = ParsedGame {
            headers: vec![("SetUp".into(), "1".into()), ("FEN".into(), "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1".into()), ("Result".into(), "1/2-1/2".into())],
            movetext: "1. e4 1/2-1/2".into(),
        };
        assert_eq!(game_positions(&game).unwrap().len(), 2);
    }
}
