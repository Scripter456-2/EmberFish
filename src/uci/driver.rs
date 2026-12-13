use std::io::{self, BufRead, Write};

use crate::engine::selector::MoveSelector;
use crate::engine::session::EngineSession;
use crate::uci::command::UciCommand;
use crate::uci::parser::parse_uci_command;
use crate::uci::response;

pub fn run_uci_driver<R, W, S>(input: R, mut output: W, session: &mut EngineSession<S>) -> io::Result<()>
where
    R: BufRead,
    W: Write,
    S: MoveSelector,
{
    for line_result in input.lines() {
        let line = line_result?;
        let command = parse_uci_command(&line);
        if !dispatch_uci_command(command, &mut output, session)? {
            break;
        }
    }
    Ok(())
}

fn dispatch_uci_command<W, S>(command: UciCommand, output: &mut W, session: &mut EngineSession<S>) -> io::Result<bool>
where
    W: Write,
    S: MoveSelector,
{
    match command {
        UciCommand::Uci => {
            writeln!(output, "{}", response::engine_name())?;
            writeln!(output, "{}", response::engine_author())?;
            writeln!(output, "option name Hash type spin default 32 min 1 max 512")?;
            writeln!(output, "option name Move Overhead type spin default 20 min 0 max 5000")?;
            writeln!(output, "option name Clear Hash type button")?;
            writeln!(output, "option name Threads type spin default 1 min 1 max 1")?;
            writeln!(output, "{}", response::uciok())?;
            output.flush()?;
        }
        UciCommand::IsReady => {
            writeln!(output, "{}", response::readyok())?;
            output.flush()?;
        }
        UciCommand::UciNewGame => session.new_game(),
        UciCommand::Position(position) => {
            if let Err(error) = session.set_position(position) {
                eprintln!("position error: {error}");
            }
        }
        UciCommand::Go(limits) => {
            let move_text = session.best_move_text(&limits);
            if let Some(info) = session.last_info() {
                writeln!(output, "{info}")?;
            }
            writeln!(output, "{}", response::bestmove(&move_text))?;
            output.flush()?;
        }
        UciCommand::Stop => {}
        UciCommand::Debug(enabled) => session.set_debug_enabled(enabled),
        UciCommand::SetOption { name, value } => session.set_option(&name, value.as_deref()),
        UciCommand::Quit => return Ok(false),
        UciCommand::Unknown(text) => {
            if session.is_debug_enabled() {
                eprintln!("debug: ignored command '{text}'");
            }
        }
    }
    Ok(true)
}
