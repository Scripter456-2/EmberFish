use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const READY_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GoLimit {
    MoveTimeMs(u64),
    Depth(u32),
}

#[derive(Clone, Debug)]
pub struct ExternalSearchResult {
    pub best_move: String,
    pub score_cp: Option<i32>,
    pub depth: Option<u32>,
}

pub struct UciEngineProcess {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    name: String,
}

impl UciEngineProcess {
    pub fn spawn(path: &str) -> Result<Self, String> {
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            return Err("No engine path set".to_string());
        }
        let mut command = Command::new(path);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if let Some(parent) = Path::new(path).parent() {
            if parent.is_dir() && !parent.as_os_str().is_empty() {
                command.current_dir(parent);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("Could not start '{path}': {error}"))?;
        let stdin = child.stdin.take().ok_or("Engine stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("Engine stdout unavailable")?;

        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) => {
                        if sender.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let mut engine = Self { child, stdin, lines, name: String::new() };
        engine.send("uci")?;
        let handshake = engine
            .read_until(HANDSHAKE_TIMEOUT, |line| line.trim() == "uciok")
            .map_err(|error| format!("'{path}' did not answer the UCI handshake ({error})"))?;
        for line in handshake {
            if let Some(name) = line.strip_prefix("id name ") {
                engine.name = name.trim().to_string();
            }
        }
        engine.wait_ready()?;
        Ok(engine)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_option(&mut self, name: &str, value: &str) -> Result<(), String> {
        self.send(&format!("setoption name {name} value {value}"))
    }

    pub fn new_game(&mut self) -> Result<(), String> {
        self.send("ucinewgame")?;
        self.wait_ready()
    }

    pub fn best_move(&mut self, moves: &[String], limit: GoLimit) -> Result<ExternalSearchResult, String> {
        if moves.is_empty() {
            self.send("position startpos")?;
        } else {
            self.send(&format!("position startpos moves {}", moves.join(" ")))?;
        }
        let (go, timeout) = match limit {
            GoLimit::MoveTimeMs(ms) => (format!("go movetime {ms}"), Duration::from_millis(ms) + Duration::from_secs(15)),
            GoLimit::Depth(depth) => (format!("go depth {depth}"), Duration::from_secs(300)),
        };
        self.send(&go)?;
        let lines = self.read_until(timeout, |line| line.starts_with("bestmove"))?;

        let mut score_cp = None;
        let mut depth = None;
        for line in &lines {
            if line.starts_with("info ") && line.contains(" score ") && !line.contains("lowerbound") && !line.contains("upperbound") {
                let (d, s) = parse_info(line);
                if s.is_some() {
                    score_cp = s;
                    depth = d;
                }
            }
        }
        let best_line = lines.last().map(String::as_str).unwrap_or("");
        let best_move = best_line.split_whitespace().nth(1).unwrap_or("");
        if best_move.is_empty() || best_move == "(none)" || best_move == "0000" {
            return Err("Engine has no legal move".to_string());
        }
        Ok(ExternalSearchResult { best_move: best_move.to_string(), score_cp, depth })
    }

    fn wait_ready(&mut self) -> Result<(), String> {
        self.send("isready")?;
        self.read_until(READY_TIMEOUT, |line| line.trim() == "readyok")
            .map(|_| ())
            .map_err(|error| format!("Engine did not become ready ({error})"))
    }

    fn send(&mut self, line: &str) -> Result<(), String> {
        writeln!(self.stdin, "{line}")
            .and_then(|_| self.stdin.flush())
            .map_err(|error| format!("Could not talk to the engine ({error}); it may have exited"))
    }

    fn read_until(&mut self, timeout: Duration, done: impl Fn(&str) -> bool) -> Result<Vec<String>, String> {
        let deadline = Instant::now() + timeout;
        let mut collected = Vec::new();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(remaining) {
                Ok(line) => {
                    let finished = done(&line);
                    collected.push(line);
                    if finished {
                        return Ok(collected);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err("timed out".to_string()),
                Err(RecvTimeoutError::Disconnected) => return Err("engine closed its output".to_string()),
            }
        }
    }
}

impl Drop for UciEngineProcess {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "quit");
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse_info(line: &str) -> (Option<u32>, Option<i32>) {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut depth = None;
    let mut score = None;
    for (index, token) in tokens.iter().enumerate() {
        match *token {
            "depth" => depth = tokens.get(index + 1).and_then(|t| t.parse().ok()),
            "score" => match (tokens.get(index + 1), tokens.get(index + 2)) {
                (Some(&"cp"), Some(value)) => score = value.parse().ok(),
                (Some(&"mate"), Some(value)) => {
                    score = value.parse::<i32>().ok().map(|moves| if moves > 0 { 29_000 } else { -29_000 });
                }
                _ => {}
            },
            _ => {}
        }
    }
    (depth, score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_centipawn_and_mate_scores() {
        let (depth, score) = parse_info("info depth 17 seldepth 20 multipv 1 score cp -37 nodes 87142 pv e2e4");
        assert_eq!((depth, score), (Some(17), Some(-37)));
        let (_, mate) = parse_info("info depth 9 score mate 3 nodes 100 pv a1a8");
        assert_eq!(mate, Some(29_000));
        let (_, mated) = parse_info("info depth 9 score mate -2 nodes 100 pv a1a8");
        assert_eq!(mated, Some(-29_000));
    }

    #[test]
    fn missing_engine_reports_an_error() {
        assert!(UciEngineProcess::spawn("definitely-not-a-real-engine-xyz").is_err());
        assert!(UciEngineProcess::spawn("   ").is_err());
    }
}
