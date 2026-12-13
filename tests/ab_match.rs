use cozy_chess::Color;
use emberfish::board::position::Position;
use emberfish::engine::external::{GoLimit, UciEngineProcess};
use emberfish::engine::selfplay::{game_result, random_legal_move, GameResult, SmallRng};

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

#[test]
fn ab_match() {
    let (Ok(path_a), Ok(path_b)) = (std::env::var("EF_A"), std::env::var("EF_B")) else { return };
    let pairs: u64 = env("EF_PAIRS", "10").parse().unwrap();
    let ms: u64 = env("EF_MS", "100").parse().unwrap();
    let seed: u64 = env("EF_SEED", "1").parse().unwrap();
    let mut a = UciEngineProcess::spawn(&path_a).expect("engine A");
    let mut b = UciEngineProcess::spawn(&path_b).expect("engine B");
    for (engine, variable) in [(&mut a, "EF_A_OPT"), (&mut b, "EF_B_OPT")] {
        for pair in env(variable, "").split(';').filter(|pair| !pair.is_empty()) {
            if let Some((name, value)) = pair.split_once('=') {
                engine.set_option(name, value).unwrap();
            }
        }
    }
    let mut rng = SmallRng::new(seed);
    let (mut w, mut d, mut l) = (0u32, 0u32, 0u32);

    for _pair in 0..pairs {
        let mut opening = Position::startpos();
        let mut opening_moves: Vec<String> = Vec::new();
        for _ in 0..4 {
            let uci = random_legal_move(&opening, &mut rng).unwrap();
            opening.apply_uci_move(&uci).unwrap();
            opening_moves.push(uci);
        }
        for a_color in [Color::White, Color::Black] {
            a.new_game().unwrap();
            b.new_game().unwrap();
            let mut pos = Position::startpos();
            let mut moves: Vec<String> = Vec::new();
            for uci in &opening_moves {
                pos.apply_uci_move(uci).unwrap();
                moves.push(uci.clone());
            }
            let mut hist = vec![Position::startpos()];
            {
                let mut p = Position::startpos();
                for uci in &moves {
                    p.apply_uci_move(uci).unwrap();
                    hist.push(p.clone());
                }
            }
            let result = loop {
                if let Some(r) = game_result(&pos, &hist) {
                    break Some(r);
                }
                if moves.len() > 300 {
                    break None;
                }
                let engine = if pos.board().side_to_move() == a_color { &mut a } else { &mut b };
                let uci = match engine.best_move(&moves, GoLimit::MoveTimeMs(ms)) {
                    Ok(found) => found.best_move,
                    Err(error) => panic!("engine failed: {error}"),
                };
                pos.apply_uci_move(&uci).unwrap_or_else(|e| panic!("illegal move {uci}: {e}"));
                hist.push(pos.clone());
                moves.push(uci);
            };
            match result {
                Some(GameResult::WhiteWins) if a_color == Color::White => w += 1,
                Some(GameResult::BlackWins) if a_color == Color::Black => w += 1,
                Some(GameResult::WhiteWins) | Some(GameResult::BlackWins) => l += 1,
                _ => d += 1,
            }
        }
    }
    let games = (w + d + l) as f64;
    let score = (w as f64 + d as f64 / 2.0) / games;
    let elo = if score <= 0.0 || score >= 1.0 { f64::NAN } else { -400.0 * (1.0 / score - 1.0).log10() };
    println!("RESULT A={} B={} ms={ms} W{w} D{d} L{l} score={score:.3} elo_diff={elo:+.0}", path_a, path_b);
}
