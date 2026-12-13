use cozy_chess::{Color, Piece, Square};
use emberfish::board::position::Position;
use emberfish::engine::freemove::{apply_free_move, FreeMoveOutcome};
use emberfish::engine::search::SearchMoveSelector;
use emberfish::engine::selector::MoveSelector;
use emberfish::engine::selfplay::{game_result, SmallRng};
use emberfish::search::limits::SearchLimits;

fn all_squares() -> Vec<Square> {
    Square::ALL.to_vec()
}

#[test]
fn engine_answers_after_an_illegal_move() {
    let start = Position::startpos();
    let FreeMoveOutcome::Played { position, .. } =
        apply_free_move(&start, Square::D1, Square::E6, Color::White, false)
    else {
        panic!("cheat move should be playable");
    };
    let mut engine = SearchMoveSelector::new();
    let limits = SearchLimits { depth: Some(3), ..SearchLimits::default() };
    let reply = engine.select_move(&position, &limits).expect("engine should find a reply");
    let mut next = position.clone();
    assert!(next.apply_uci_move(&position.display_uci_move(reply)).is_ok());
}

#[test]
fn random_cheating_never_breaks_the_engine() {
    let mut rng = SmallRng::new(2024);
    let squares = all_squares();
    let mut engine = SearchMoveSelector::new();
    let limits = SearchLimits { depth: Some(2), ..SearchLimits::default() };
    let (mut played, mut king_games, mut rejected) = (0, 0, 0);

    for game in 0..60 {
        let human = if game % 2 == 0 { Color::White } else { Color::Black };
        let mut position = Position::startpos();
        let mut history = vec![position.clone()];
        'game: for _ply in 0..60 {
            if game_result(&position, &history).is_some() {
                break;
            }
            if position.board().side_to_move() == human {
                let mut done = false;
                for _ in 0..30 {
                    let from = squares[rng.below(64)];
                    let to = squares[rng.below(64)];
                    match apply_free_move(&position, from, to, human, true) {
                        FreeMoveOutcome::Played { position: next, .. } => {
                            position = next;
                            history.push(position.clone());
                            played += 1;
                            done = true;
                            break;
                        }
                        FreeMoveOutcome::GameOver { .. } => {
                            king_games += 1;
                            break 'game;
                        }
                        FreeMoveOutcome::Rejected(_) => rejected += 1,
                    }
                }
                if !done {
                    let legal = position.legal_moves();
                    let mv = legal[rng.below(legal.len())];
                    let uci = position.display_uci_move(mv);
                    position.apply_uci_move(&uci).unwrap();
                    history.push(position.clone());
                }
            } else {
                let mv = engine.select_move(&position, &limits).expect("engine must have a move");
                let uci = position.display_uci_move(mv);
                position.apply_uci_move(&uci).expect("engine move must be legal");
                history.push(position.clone());
            }
        }
    }
    eprintln!("cheat moves played: {played}, king-capture endings: {king_games}, rejected: {rejected}");
    assert!(played > 100);
    let _ = Piece::King;
}
