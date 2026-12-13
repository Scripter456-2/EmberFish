use std::io::{self, BufWriter};
use std::process::ExitCode;

use emberfish::engine::search::SearchMoveSelector;
use emberfish::engine::session::EngineSession;
use emberfish::uci::driver::run_uci_driver;

fn main() -> ExitCode {
    let selector = SearchMoveSelector::new();
    if !selector.model_loaded() {
        eprintln!(
            "EmberFish Modern could not load model.bin: {}",
            selector.model_error().unwrap_or("unknown model loading error")
        );
        return ExitCode::FAILURE;
    }
    eprintln!("EmberFish Modern: loaded model.bin");

    let stdin = io::stdin();
    let stdout = io::stdout();
    let input = stdin.lock();
    let output = BufWriter::new(stdout.lock());
    let mut session = EngineSession::new(selector);

    match run_uci_driver(input, output, &mut session) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("UCI driver error: {error}");
            ExitCode::FAILURE
        }
    }
}
