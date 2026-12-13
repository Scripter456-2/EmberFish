use emberfish::engine::selfplay::{play_game, GameResult, SelfPlayConfig};

#[test]
fn engine_plays_a_full_game_against_itself() {
    let config = SelfPlayConfig {
        white_depth: 2,
        black_depth: 2,
        random_opening_plies: 4,
        seed: 12345,
        max_plies: 400,
    };
    let game = play_game(&config);
    assert!(game.moves.len() >= 4, "game ended implausibly early: {:?}", game.moves);
    assert!(game.result.is_some(), "game hit the ply cap without a result");
}

#[test]
fn same_seed_gives_same_game() {
    let config = SelfPlayConfig { white_depth: 1, black_depth: 1, seed: 99, max_plies: 300, ..SelfPlayConfig::default() };
    let first = play_game(&config);
    let second = play_game(&config);
    assert_eq!(first.moves, second.moves);
}

#[test]
fn different_seeds_vary_the_opening() {
    let base = SelfPlayConfig { white_depth: 1, black_depth: 1, random_opening_plies: 6, max_plies: 8, ..SelfPlayConfig::default() };
    let a = play_game(&SelfPlayConfig { seed: 1, ..base.clone() });
    let b = play_game(&SelfPlayConfig { seed: 2, ..base.clone() });
    assert_ne!(a.moves[..6], b.moves[..6]);
    let _ = GameResult::WhiteWins;
}
