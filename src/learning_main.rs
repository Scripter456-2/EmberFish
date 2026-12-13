use std::path::PathBuf;
use std::process::ExitCode;

use emberfish::learning::prepare_dataset;

fn main() -> ExitCode {
    let mut pgn_dir = PathBuf::from("pgns");
    let mut output = PathBuf::from("training/positions.tsv");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dir" => match args.next() { Some(value) => pgn_dir = value.into(), None => return usage() },
            "--out" => match args.next() { Some(value) => output = value.into(), None => return usage() },
            "--help" | "-h" => return usage(),
            other => { eprintln!("Unknown argument: {other}"); return usage(); }
        }
    }

    match prepare_dataset(&pgn_dir, &output) {
        Ok(report) => {
            println!("EmberFish PGN import complete");
            println!("PGN files:       {}", report.files);
            println!("Games processed: {}", report.games - report.skipped_games);
            println!("Games skipped:   {}", report.skipped_games);
            println!("Positions:       {}", report.positions);
            println!("Dataset:         {}", output.display());
            if report.positions == 0 {
                eprintln!("No training positions were produced. Add completed PGN games to pgns/.");
                ExitCode::FAILURE
            } else {
                println!("Note: this prepares labelled training data; it does not yet update model.bin.");
                ExitCode::SUCCESS
            }
        }
        Err(error) => { eprintln!("Learning data preparation failed: {error}"); ExitCode::FAILURE }
    }
}

fn usage() -> ExitCode {
    println!("EmberFish PGN learning-data importer\n\nUsage: emberfish-learn [--dir pgns] [--out training/positions.tsv]");
    ExitCode::SUCCESS
}
