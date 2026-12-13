use std::io::{self, BufWriter};
use std::process::ExitCode;

use emberfish::engine::search::SearchMoveSelector;
use emberfish::engine::session::EngineSession;
use emberfish::uci::driver::run_uci_driver;

fn main() -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let input = stdin.lock();
    let output = BufWriter::new(stdout.lock());

    let selector = SearchMoveSelector::new();
    let mut session = EngineSession::new(selector);

    match run_uci_driver(input, output, &mut session) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("UCI driver error: {error}");
            ExitCode::FAILURE
        }
    }
}
