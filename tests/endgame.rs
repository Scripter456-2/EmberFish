use emberfish::board::position::Position;
use emberfish::engine::search::SearchMoveSelector;
use emberfish::engine::selector::MoveSelector;
use emberfish::engine::selfplay::{game_result, GameResult};
use emberfish::search::limits::SearchLimits;

fn play_out(fen: &str, depth: u64, max_plies: usize) -> (usize, Option<GameResult>) {
    let mut position = Position::from_fen(fen).unwrap();
    let mut history = vec![position.clone()];
    let mut engine = SearchMoveSelector::new();
    let limits = SearchLimits { depth: Some(depth), ..SearchLimits::default() };
    for ply in 0..max_plies {
        if let Some(result) = game_result(&position, &history) {
            return (ply, Some(result));
        }
        let mv = engine.select_move(&position, &limits).expect("a move");
        let uci = position.display_uci_move(mv);
        position.apply_uci_move(&uci).unwrap();
        history.push(position.clone());
    }
    (max_plies, game_result(&position, &history))
}

fn expect_win(fen: &str, white_wins: bool, depth: u64, max_plies: usize) {
    let (plies, result) = play_out(fen, depth, max_plies);
    let wanted = if white_wins { GameResult::WhiteWins } else { GameResult::BlackWins };
    assert_eq!(result, Some(wanted), "{fen}: no win after {plies} plies");
    eprintln!("{fen}: mate after {plies} plies");
}

#[test]
fn converts_queen_versus_king() {
    expect_win("8/8/8/4k3/8/8/Q7/4K3 w - - 0 1", true, 4, 60);
    expect_win("4k3/8/8/8/8/8/8/3QK3 b - - 0 1", true, 4, 80);
}

#[test]
fn converts_rook_versus_king() {
    expect_win("8/8/8/3k4/8/8/8/R3K3 w - - 0 1", true, 5, 100);
    expect_win("8/8/8/8/3k4/8/8/4K2R w - - 0 1", true, 5, 100);
}

#[test]
fn converts_two_rooks_versus_king() {
    expect_win("8/8/8/4k3/8/8/8/R3K2R w - - 0 1", true, 4, 40);
}

#[test]
fn does_not_blunder_into_a_draw_when_up_a_queen() {
    let (plies, result) = play_out("6k1/5ppp/8/8/8/8/5PPP/3QK3 w - - 0 1", 5, 150);
    assert_eq!(result, Some(GameResult::WhiteWins), "no win after {plies} plies");
}
