use cozy_chess::Color;
use emberfish::board::position::Position;
use emberfish::engine::external::{GoLimit, UciEngineProcess};
use emberfish::engine::search::SearchMoveSelector;
use emberfish::engine::selector::MoveSelector;
use emberfish::engine::selfplay::game_result;
use emberfish::search::limits::SearchLimits;

#[test]
fn emberfish_plays_a_game_against_stockfish() {
    let Ok(path) = std::env::var("EMBERFISH_STOCKFISH") else {
        eprintln!("EMBERFISH_STOCKFISH not set; skipping");
        return;
    };
    let mut stockfish = UciEngineProcess::spawn(&path).expect("engine should start");
    assert!(stockfish.name().to_lowercase().contains("stockfish") || !stockfish.name().is_empty());
    stockfish.set_option("Skill Level", "0").unwrap();
    stockfish.new_game().unwrap();

    let ember_color = Color::White;
    let mut ember = SearchMoveSelector::new();
    let mut position = Position::startpos();
    let mut history = vec![position.clone()];
    let mut moves: Vec<String> = Vec::new();

    let result = loop {
        if let Some(result) = game_result(&position, &history) {
            break Some(result);
        }
        if moves.len() >= 300 {
            break None;
        }
        let uci = if position.board().side_to_move() == ember_color {
            let limits = SearchLimits { depth: Some(3), ..SearchLimits::default() };
            let mv = ember.select_move(&position, &limits).expect("ember move");
            position.display_uci_move(mv)
        } else {
            stockfish.best_move(&moves, GoLimit::MoveTimeMs(30)).expect("stockfish move").best_move
        };
        position.apply_uci_move(&uci).unwrap_or_else(|e| panic!("illegal move {uci}: {e}"));
        history.push(position.clone());
        moves.push(uci);
    };
    eprintln!("{} plies, result: {:?}", moves.len(), result.map(|r| r.score_text()));
    assert!(result.is_some(), "no result within 300 plies");
}
