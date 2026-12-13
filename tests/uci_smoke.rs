use std::io::Cursor;

use emberfish::engine::search::SearchMoveSelector;
use emberfish::engine::session::EngineSession;
use emberfish::uci::driver::run_uci_driver;

#[test]
fn uci_handshake_and_search_return_bestmove() {
    let input = Cursor::new("uci\nisready\nposition startpos\ngo depth 2\nquit\n");
    let mut output = Vec::new();
    let mut session = EngineSession::new(SearchMoveSelector::new());

    run_uci_driver(input, &mut output, &mut session).unwrap();
    let output = String::from_utf8(output).unwrap();

    assert!(output.contains("uciok"));
    assert!(output.contains("readyok"));
    assert!(output.contains("info depth 2"));
    assert!(output.lines().any(|line| line.starts_with("bestmove ")));
}
