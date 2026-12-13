use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cozy_chess::util::display_san_move;
use cozy_chess::{Color, Piece, Square};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2};

use emberfish::board::position::Position;
use emberfish::engine::freemove::{apply_free_move, FreeMoveOutcome};
use emberfish::engine::external::{ExternalSearchResult, GoLimit, UciEngineProcess};
use emberfish::engine::search::SearchMoveSelector;
use emberfish::engine::review::{classify_move_quality, MoveQuality};
use emberfish::engine::selector::MoveSelector;
use emberfish::engine::selfplay::{game_result, random_legal_move, GameResult, SmallRng};
use emberfish::search::limits::SearchLimits;

const BOARD: [[Square; 8]; 8] = [
    [Square::A8, Square::B8, Square::C8, Square::D8, Square::E8, Square::F8, Square::G8, Square::H8],
    [Square::A7, Square::B7, Square::C7, Square::D7, Square::E7, Square::F7, Square::G7, Square::H7],
    [Square::A6, Square::B6, Square::C6, Square::D6, Square::E6, Square::F6, Square::G6, Square::H6],
    [Square::A5, Square::B5, Square::C5, Square::D5, Square::E5, Square::F5, Square::G5, Square::H5],
    [Square::A4, Square::B4, Square::C4, Square::D4, Square::E4, Square::F4, Square::G4, Square::H4],
    [Square::A3, Square::B3, Square::C3, Square::D3, Square::E3, Square::F3, Square::G3, Square::H3],
    [Square::A2, Square::B2, Square::C2, Square::D2, Square::E2, Square::F2, Square::G2, Square::H2],
    [Square::A1, Square::B1, Square::C1, Square::D1, Square::E1, Square::F1, Square::G1, Square::H1],
];

const BOARD_LIGHT: Color32 = Color32::from_rgb(238, 238, 210);
const BOARD_DARK: Color32 = Color32::from_rgb(118, 150, 86);
const PANEL: Color32 = Color32::from_rgb(37, 39, 42);
const PANEL_DARK: Color32 = Color32::from_rgb(29, 31, 33);
const ACCENT: Color32 = Color32::from_rgb(129, 182, 76);
const TEXT: Color32 = Color32::from_rgb(235, 237, 239);

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpponentMode {
    Engine,
    LocalTwoPlayer,
    SelfPlay,
    VsStockfish,
    Cheats,
}

struct SearchResult {
    best_move: Option<String>,
    info: String,
    failed: bool,
}

#[derive(Clone)]
struct StockfishConfig {
    path: String,
    skill: u8,
    elo: Option<u32>,
    movetime_ms: u32,
}

#[derive(Default)]
struct StockfishState {
    process: Option<UciEngineProcess>,
    key: Option<(String, u8, Option<u32>)>,
    last_serial: u64,
}

fn run_stockfish(
    shared: &Mutex<StockfishState>,
    serial: u64,
    config: &StockfishConfig,
    moves: &[String],
) -> Result<(String, ExternalSearchResult), String> {
    let mut state = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let key = (config.path.clone(), config.skill, config.elo);
    if state.process.is_none() || state.key.as_ref() != Some(&key) {
        state.process = None;
        let mut process = UciEngineProcess::spawn(&config.path)?;
        process.set_option("Threads", "1")?;
        process.set_option("Hash", "64")?;
        match config.elo {
            Some(elo) => {
                process.set_option("UCI_LimitStrength", "true")?;
                process.set_option("UCI_Elo", &elo.to_string())?;
            }
            None => {
                process.set_option("UCI_LimitStrength", "false")?;
                process.set_option("Skill Level", &config.skill.to_string())?;
            }
        }
        process.new_game()?;
        state.process = Some(process);
        state.key = Some(key);
        state.last_serial = serial;
    } else if state.last_serial != serial {
        if let Some(process) = state.process.as_mut() {
            process.new_game()?;
        }
        state.last_serial = serial;
    }
    let outcome = {
        let process = state.process.as_mut().ok_or("Engine process missing")?;
        let name = process.name().to_string();
        process
            .best_move(moves, GoLimit::MoveTimeMs(u64::from(config.movetime_ms)))
            .map(|found| (name, found))
    };
    if outcome.is_err() {
        state.process = None;
    }
    outcome
}

fn default_stockfish_path() -> String {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
            dirs.push(parent.join("engines"));
        }
    }
    dirs.push(PathBuf::from("."));
    dirs.push(PathBuf::from("engines"));
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let looks_like_binary = name.ends_with(".exe") || !name.contains('.');
            if name.starts_with("stockfish") && looks_like_binary && entry.path().is_file() {
                return entry.path().to_string_lossy().into_owned();
            }
        }
    }
    "stockfish".to_string()
}

#[derive(Clone)]
struct MoveReview {
    best_move: String,
    centipawn_loss: i32,
    quality: MoveQuality,
}

struct ReviewResult {
    id: u64,
    review: Option<MoveReview>,
}

pub struct EmberFishApp {
    egui_ctx: egui::Context,
    position: Position,
    history: Vec<Position>,
    move_log: Vec<String>,
    move_uci_log: Vec<String>,
    selected: Option<(usize, usize)>,
    pending_promotion: Vec<String>,
    flipped: bool,
    human_color: Color,
    opponent: OpponentMode,
    depth: u8,
    white_depth: u8,
    black_depth: u8,
    selfplay_paused: bool,
    step_requested: bool,
    move_delay_ms: u32,
    random_opening_plies: u8,
    auto_next_game: bool,
    next_move_at: Option<Instant>,
    restart_at: Option<Instant>,
    result_recorded: bool,
    white_wins: u32,
    black_wins: u32,
    draws: u32,
    rng: SmallRng,
    allow_move_opponent: bool,
    allow_own_capture: bool,
    forced_result: Option<(GameResult, String)>,
    ember_color: Color,
    sf_path: String,
    sf_skill: u8,
    sf_use_elo: bool,
    sf_elo: u32,
    sf_movetime_ms: u32,
    alternate_colors: bool,
    rate_moves: bool,
    ember_wins: u32,
    sf_wins: u32,
    sf_error: Option<String>,
    stockfish: Arc<Mutex<StockfishState>>,
    sf_game_serial: Arc<AtomicU64>,
    searching: bool,
    receiver: Option<Receiver<SearchResult>>,
    review_sender: Sender<ReviewResult>,
    review_receiver: Receiver<ReviewResult>,
    review_ids: Vec<u64>,
    move_reviews: Vec<Option<MoveReview>>,
    next_review_id: u64,
    status: String,
    last_move: Option<(String, String)>,
    evaluation_cp: Option<i32>,
    engine_info: String,
    piece_textures: HashMap<String, TextureHandle>,
    assets_loaded: usize,
}

impl EmberFishApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = PANEL_DARK;
        visuals.window_fill = PANEL;
        visuals.widgets.noninteractive.bg_fill = PANEL;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(54, 57, 60);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(69, 76, 80);
        visuals.widgets.active.bg_fill = ACCENT;
        visuals.selection.bg_fill = Color32::from_rgb(78, 123, 59);
        cc.egui_ctx.set_visuals(visuals);

        let (piece_textures, assets_loaded) = load_piece_textures(&cc.egui_ctx);
        let (review_sender, review_receiver) = mpsc::channel();
        let mut app = Self {
            egui_ctx: cc.egui_ctx.clone(),
            position: Position::startpos(),
            history: vec![Position::startpos()],
            move_log: Vec::new(),
            move_uci_log: Vec::new(),
            selected: None,
            pending_promotion: Vec::new(),
            flipped: false,
            human_color: Color::White,
            opponent: OpponentMode::Engine,
            depth: 5,
            white_depth: 5,
            black_depth: 5,
            selfplay_paused: false,
            step_requested: false,
            move_delay_ms: 500,
            random_opening_plies: 4,
            auto_next_game: true,
            next_move_at: None,
            restart_at: None,
            result_recorded: false,
            white_wins: 0,
            black_wins: 0,
            draws: 0,
            rng: SmallRng::from_time(),
            allow_move_opponent: false,
            allow_own_capture: false,
            forced_result: None,
            ember_color: Color::White,
            sf_path: default_stockfish_path(),
            sf_skill: 20,
            sf_use_elo: false,
            sf_elo: 2000,
            sf_movetime_ms: 200,
            alternate_colors: true,
            rate_moves: true,
            ember_wins: 0,
            sf_wins: 0,
            sf_error: None,
            stockfish: Arc::new(Mutex::new(StockfishState::default())),
            sf_game_serial: Arc::new(AtomicU64::new(0)),
            searching: false,
            receiver: None,
            review_sender,
            review_receiver,
            review_ids: Vec::new(),
            move_reviews: Vec::new(),
            next_review_id: 1,
            status: "Your move — White".to_string(),
            last_move: None,
            evaluation_cp: None,
            engine_info: "Ready".to_string(),
            piece_textures,
            assets_loaded,
        };
        if app.assets_loaded != 12 {
            app.engine_info = format!("Chess.com PNGs: {}/12 loaded · fallback pieces enabled", app.assets_loaded);
        }
        app
    }

    fn reset_game(&mut self) {
        self.receiver = None;
        self.searching = false;
        self.position = Position::startpos();
        self.history.clear();
        self.history.push(self.position.clone());
        self.move_log.clear();
        self.move_uci_log.clear();
        self.review_ids.clear();
        self.move_reviews.clear();
        self.selected = None;
        self.pending_promotion.clear();
        self.last_move = None;
        self.evaluation_cp = None;
        self.next_move_at = None;
        self.restart_at = None;
        self.step_requested = false;
        self.result_recorded = false;
        self.forced_result = None;
        self.sf_game_serial.fetch_add(1, Ordering::SeqCst);
        self.engine_info = "Ready".to_string();
        self.status = if self.opponent == OpponentMode::VsStockfish {
            "EmberFish vs Stockfish".to_string()
        } else if self.opponent == OpponentMode::SelfPlay {
            "EmberFish vs EmberFish".to_string()
        } else if self.human_color == Color::White || self.opponent == OpponentMode::LocalTwoPlayer {
            "Your move — White".to_string()
        } else {
            "EmberFish is thinking…".to_string()
        };
    }

    fn is_human_turn(&self) -> bool {
        match self.opponent {
            OpponentMode::LocalTwoPlayer => true,
            OpponentMode::Engine | OpponentMode::Cheats => self.position.board().side_to_move() == self.human_color,
            OpponentMode::SelfPlay | OpponentMode::VsStockfish => false,
        }
    }

    fn is_engine_match(&self) -> bool {
        matches!(self.opponent, OpponentMode::SelfPlay | OpponentMode::VsStockfish)
    }

    fn engine_to_move(&self) -> bool {
        match self.opponent {
            OpponentMode::Engine | OpponentMode::Cheats => self.position.board().side_to_move() != self.human_color,
            OpponentMode::SelfPlay | OpponentMode::VsStockfish => true,
            OpponentMode::LocalTwoPlayer => false,
        }
    }

    fn side_name(&self) -> &'static str {
        if self.position.board().side_to_move() == Color::White { "White" } else { "Black" }
    }

    fn side_label(&self) -> String {
        let side = self.side_name();
        if self.opponent == OpponentMode::VsStockfish {
            let who = if self.position.board().side_to_move() == self.ember_color { "EmberFish" } else { "Stockfish" };
            format!("{side} ({who})")
        } else {
            side.to_string()
        }
    }

    fn review_pending(&self, index: usize) -> bool {
        self.review_ids.get(index).is_some_and(|id| *id != 0)
    }

    fn game_outcome(&self) -> Option<GameResult> {
        if let Some((result, _)) = &self.forced_result {
            return Some(*result);
        }
        game_result(&self.position, &self.history)
    }

    fn game_over_text(&self) -> Option<String> {
        if let Some((_, text)) = &self.forced_result {
            return Some(text.clone());
        }
        self.game_outcome().map(|result| result.description().to_string())
    }

    fn update_status(&mut self) {
        if let Some(result) = self.game_over_text() {
            self.status = result;
        } else if self.is_engine_match() {
            let side = self.side_label();
            self.status = if self.searching {
                format!("{side} is thinking…")
            } else if self.selfplay_paused {
                format!("Paused — {side} to move")
            } else {
                format!("{side} to move")
            };
        } else if self.searching {
            self.status = "EmberFish is thinking…".to_string();
        } else if self.position.board().side_to_move() != self.human_color && matches!(self.opponent, OpponentMode::Engine | OpponentMode::Cheats) {
            self.status = "EmberFish to move".to_string();
        } else {
            let who = if self.position.board().side_to_move() == Color::White { "White" } else { "Black" };
            self.status = format!("Your move — {who}");
        }
    }

    fn maybe_start_engine(&mut self, ctx: &egui::Context) {
        if self.searching || !self.engine_to_move() || self.game_outcome().is_some() {
            return;
        }

        if self.is_engine_match() {
            let stepping = self.step_requested;
            if self.selfplay_paused && !stepping {
                return;
            }
            if !stepping {
                if let Some(at) = self.next_move_at {
                    let now = Instant::now();
                    if now < at {
                        ctx.request_repaint_after(at - now);
                        return;
                    }
                }
            }
            self.step_requested = false;
            self.next_move_at = None;
            if self.move_log.len() < self.random_opening_plies as usize {
                if let Some(uci) = random_legal_move(&self.position, &mut self.rng) {
                    self.engine_info = "Random opening move".to_string();
                    self.apply_move(&uci);
                    ctx.request_repaint();
                    return;
                }
            }
        }

        let position = self.position.clone();
        let stockfish_turn = self.opponent == OpponentMode::VsStockfish
            && self.position.board().side_to_move() != self.ember_color;
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        self.searching = true;
        self.status = if self.is_engine_match() {
            format!("{} is thinking…", self.side_label())
        } else {
            "EmberFish is thinking…".to_string()
        };

        if stockfish_turn {
            self.engine_info = "Waiting for Stockfish…".to_string();
            let shared = Arc::clone(&self.stockfish);
            let serial = self.sf_game_serial.load(Ordering::SeqCst);
            let config = StockfishConfig {
                path: self.sf_path.clone(),
                skill: self.sf_skill,
                elo: if self.sf_use_elo { Some(self.sf_elo) } else { None },
                movetime_ms: self.sf_movetime_ms,
            };
            let moves = self.move_uci_log.clone();
            thread::spawn(move || {
                let result = match run_stockfish(&shared, serial, &config, &moves) {
                    Ok((name, found)) => {
                        let name = if name.is_empty() { "Stockfish".to_string() } else { name };
                        let info = match (found.depth, found.score_cp) {
                            (Some(depth), Some(cp)) => format!("{name} · depth {depth} score cp {cp}"),
                            _ => name,
                        };
                        SearchResult { best_move: Some(found.best_move), info, failed: false }
                    }
                    Err(error) => SearchResult { best_move: None, info: error, failed: true },
                };
                let _ = tx.send(result);
            });
            ctx.request_repaint_after(Duration::from_millis(30));
            return;
        }

        let depth = if self.opponent == OpponentMode::SelfPlay {
            if self.position.board().side_to_move() == Color::White { self.white_depth } else { self.black_depth }
        } else {
            self.depth
        };
        self.engine_info = format!("Searching to depth {depth}");

        thread::spawn(move || {
            let mut engine = SearchMoveSelector::new();
            engine.set_option("Hash", Some("16"));
            let limits = SearchLimits { depth: Some(depth as u64), ..SearchLimits::default() };
            let best_move = engine.select_move(&position, &limits)
                .map(|mv| position.display_uci_move(mv));
            let info = engine.last_info().unwrap_or("Search complete").to_string();
            let _ = tx.send(SearchResult { best_move, info, failed: false });
        });
        ctx.request_repaint_after(Duration::from_millis(30));
    }

    fn poll_engine(&mut self, ctx: &egui::Context) {
        let result = match self.receiver.as_ref() {
            Some(receiver) => match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(SearchResult {
                    best_move: None,
                    info: "Engine search stopped unexpectedly".to_string(),
                    failed: true,
                }),
            },
            None => None,
        };

        if let Some(result) = result {
            self.receiver = None;
            self.searching = false;
            self.engine_info = result.info.clone();
            if result.failed {
                if self.opponent == OpponentMode::VsStockfish {
                    self.sf_error = Some(result.info.clone());
                    self.selfplay_paused = true;
                }
                self.update_status();
                return;
            }
            if self.opponent == OpponentMode::VsStockfish {
                self.sf_error = None;
            }
            if let Some(score) = parse_cp_score(&result.info) {
                let ai_color = self.position.board().side_to_move();
                self.evaluation_cp = Some(if ai_color == Color::White { score } else { -score });
            }
            if let Some(uci) = result.best_move {
                self.apply_move(&uci);
            } else {
                self.update_status();
            }
        } else if self.searching {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    fn poll_move_reviews(&mut self) {
        loop {
            match self.review_receiver.try_recv() {
                Ok(result) => {
                    if let Some(index) = self.review_ids.iter().position(|id| *id == result.id) {
                        self.move_reviews[index] = result.review;
                    }
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
    }

    fn queue_move_review(&mut self, before: Position, uci: String) {
        if !self.rate_moves && self.is_engine_match() {
            self.review_ids.push(0);
            self.move_reviews.push(None);
            return;
        }
        let id = self.next_review_id;
        self.next_review_id = self.next_review_id.wrapping_add(1).max(1);
        self.review_ids.push(id);
        self.move_reviews.push(None);

        let sender = self.review_sender.clone();
        let repaint_ctx = self.egui_ctx.clone();
        let review_depth = self.depth.clamp(3, 7);
        thread::spawn(move || {
            let mut reviewer = SearchMoveSelector::new();
            reviewer.set_option("Hash", Some("8"));
            let review = reviewer.analyze_move_loss(&before, &uci, review_depth).map(|analysis| {
                let (is_sacrifice, is_forcing) = move_tactical_features(&before, &uci);
                let quality = classify_move_quality(
                    analysis.centipawn_loss,
                    is_sacrifice,
                    is_forcing,
                );
                MoveReview {
                    best_move: analysis.best_move,
                    centipawn_loss: analysis.centipawn_loss,
                    quality,
                }
            });
            let _ = sender.send(ReviewResult { id, review });
            repaint_ctx.request_repaint();
        });
    }

    fn apply_move(&mut self, uci: &str) {
        let legal = self.position.legal_moves();
        let Some(chess_move) = legal.into_iter().find(|mv| self.position.display_uci_move(*mv) == uci) else {
            self.status = format!("Engine returned an invalid move: {uci}");
            self.searching = false;
            return;
        };
        let san = display_san_move(self.position.board(), chess_move).to_string();
        let before = self.position.clone();
        if self.position.apply_uci_move(uci).is_ok() {
            self.history.push(self.position.clone());
            self.move_log.push(san);
            self.move_uci_log.push(uci.to_string());
            self.queue_move_review(before, uci.to_string());
            self.last_move = Some((uci[0..2].to_string(), uci[2..4].to_string()));
            self.selected = None;
            self.pending_promotion.clear();
            if self.is_engine_match() {
                self.next_move_at = Some(Instant::now() + Duration::from_millis(u64::from(self.move_delay_ms)));
            }
            self.update_status();
        } else {
            self.position = before;
            self.status = format!("Could not apply move: {uci}");
        }
    }

    fn on_square_click(&mut self, row: usize, col: usize) {
        if self.searching || !self.is_human_turn() || self.game_over_text().is_some() {
            return;
        }

        let square = BOARD[row][col];
        let current_color = self.position.board().color_on(square);
        if let Some((from_row, from_col)) = self.selected {
            if from_row == row && from_col == col {
                self.selected = None;
                return;
            }
            let from_square = BOARD[from_row][from_col];
            let candidates: Vec<String> = self.position.legal_moves().into_iter()
                .filter_map(|mv| {
                    let uci = self.position.display_uci_move(mv);
                    if uci.starts_with(square_name(from_square).as_str()) && uci[2..4].eq(square_name(square).as_str()) {
                        Some(uci)
                    } else {
                        None
                    }
                })
                .collect();
            if candidates.len() > 1 {
                self.pending_promotion = candidates;
                return;
            }
            if let Some(uci) = candidates.first() {
                let uci = uci.clone();
                self.apply_move(&uci);
                return;
            }
            if self.opponent == OpponentMode::Cheats {
                let moving_color = self.position.board().color_on(from_square);
                let blocked_by_own = current_color.is_some() && current_color == moving_color && !self.allow_own_capture;
                if !blocked_by_own {
                    self.play_cheat_move(from_square, square);
                    return;
                }
            }
            if self.can_select(current_color) {
                self.selected = Some((row, col));
            } else {
                self.selected = None;
            }
            return;
        }

        if self.can_select(current_color) {
            self.selected = Some((row, col));
        }
    }

    fn can_select(&self, color: Option<Color>) -> bool {
        match color {
            Some(color) => {
                color == self.position.board().side_to_move()
                    || (self.opponent == OpponentMode::Cheats && self.allow_move_opponent)
            }
            None => false,
        }
    }

    fn play_cheat_move(&mut self, from: Square, to: Square) {
        let outcome = apply_free_move(&self.position, from, to, self.human_color, self.allow_own_capture);
        let from_text = square_name(from);
        let to_text = square_name(to);
        match outcome {
            FreeMoveOutcome::Played { position, notation } => {
                self.position = position.clone();
                self.history.push(position);
                self.move_log.push(notation);
                self.move_uci_log.push(format!("{from_text}{to_text}"));
                self.review_ids.push(0);
                self.move_reviews.push(None);
                self.last_move = Some((from_text, to_text));
                self.selected = None;
                self.pending_promotion.clear();
                self.engine_info = "Cheat move played".to_string();
                self.update_status();
            }
            FreeMoveOutcome::GameOver { winner, notation, reason } => {
                self.history.push(self.position.clone());
                self.move_log.push(notation);
                self.move_uci_log.push(format!("{from_text}{to_text}"));
                self.review_ids.push(0);
                self.move_reviews.push(None);
                self.last_move = Some((from_text, to_text));
                self.selected = None;
                self.pending_promotion.clear();
                let result = if winner == Color::White { GameResult::WhiteWins } else { GameResult::BlackWins };
                self.forced_result = Some((result, reason.clone()));
                self.status = reason;
            }
            FreeMoveOutcome::Rejected(message) => {
                self.selected = None;
                self.engine_info = message;
            }
        }
    }

    fn tick_selfplay(&mut self, ctx: &egui::Context) {
        if !self.is_engine_match() {
            return;
        }
        let Some(result) = self.game_outcome() else { return };
        if !self.result_recorded {
            self.result_recorded = true;
            let ember_white = self.ember_color == Color::White;
            let versus_stockfish = self.opponent == OpponentMode::VsStockfish;
            match result {
                GameResult::WhiteWins => {
                    self.white_wins += 1;
                    if versus_stockfish {
                        if ember_white { self.ember_wins += 1 } else { self.sf_wins += 1 }
                    }
                }
                GameResult::BlackWins => {
                    self.black_wins += 1;
                    if versus_stockfish {
                        if ember_white { self.sf_wins += 1 } else { self.ember_wins += 1 }
                    }
                }
                GameResult::Draw(_) => self.draws += 1,
            }
        }
        if self.auto_next_game && !self.selfplay_paused {
            let now = Instant::now();
            let at = *self.restart_at.get_or_insert(now + Duration::from_millis(2000));
            if now >= at {
                if self.opponent == OpponentMode::VsStockfish && self.alternate_colors {
                    self.ember_color = if self.ember_color == Color::White { Color::Black } else { Color::White };
                }
                self.reset_game();
            } else {
                ctx.request_repaint_after(at - now);
            }
        } else {
            self.restart_at = None;
        }
    }

    fn undo(&mut self) {
        if self.searching || self.history.len() <= 1 {
            return;
        }
        if self.is_engine_match() {
            if self.result_recorded {
                return;
            }
            self.selfplay_paused = true;
            self.next_move_at = None;
        }
        let mut plies = if matches!(self.opponent, OpponentMode::Engine | OpponentMode::Cheats) {
            2.min(self.history.len() - 1)
        } else {
            1
        };
        if self.forced_result.take().is_some() {
            plies = 1;
        }
        for _ in 0..plies {
            self.history.pop();
            self.move_log.pop();
            self.move_uci_log.pop();
            self.review_ids.pop();
            self.move_reviews.pop();
        }
        self.position = self.history.last().cloned().unwrap_or_else(Position::startpos);
        self.last_move = self.move_uci_log.last().map(|uci| (uci[0..2].to_string(), uci[2..4].to_string()));
        self.selected = None;
        self.pending_promotion.clear();
        self.update_status();
    }

    fn board_ui(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let board_side = avail.x.min(avail.y).clamp(360.0, 720.0);
        let (board_rect, _) = ui.allocate_exact_size(Vec2::splat(board_side), Sense::hover());
        let painter = ui.painter_at(board_rect);
        let legal_destinations = self.selected.map(|(r, c)| {
            let from = BOARD[r][c];
            self.position.legal_moves().into_iter().filter_map(|mv| {
                let uci = self.position.display_uci_move(mv);
                if uci.starts_with(square_name(from).as_str()) {
                    parse_square(&uci[2..4])
                } else {
                    None
                }
            }).collect::<Vec<_>>()
        }).unwrap_or_default();

        for display_row in 0..8 {
            for display_col in 0..8 {
                let (row, col) = if self.flipped { (7 - display_row, 7 - display_col) } else { (display_row, display_col) };
                let square = BOARD[row][col];
                let cell = board_side / 8.0;
                let rect = Rect::from_min_size(
                    board_rect.min + Vec2::new(display_col as f32 * cell, display_row as f32 * cell),
                    Vec2::splat(cell),
                );
                let is_light = (row + col) % 2 == 0;
                painter.rect_filled(rect, 0.0, if is_light { BOARD_LIGHT } else { BOARD_DARK });

                if let Some((from, to)) = &self.last_move {
                    if square_name(square) == *from || square_name(square) == *to {
                        painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(246, 246, 105, 105));
                    }
                }
                if self.selected == Some((row, col)) {
                    painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(255, 220, 40, 100));
                }

                if legal_destinations.contains(&(row, col)) {
                    if self.position.board().piece_on(square).is_some() {
                        painter.circle_stroke(rect.center(), cell * 0.44, Stroke::new(5.0, Color32::from_rgba_unmultiplied(28, 36, 24, 125)));
                    } else {
                        painter.circle_filled(rect.center(), cell * 0.12, Color32::from_rgba_unmultiplied(28, 36, 24, 110));
                    }
                }

                if let (Some(piece), Some(color)) = (self.position.board().piece_on(square), self.position.board().color_on(square)) {
                    let asset = piece_asset(color, piece);
                    if let Some(texture) = self.piece_textures.get(&asset) {
                        let inset = cell * 0.055;
                        painter.image(texture.id(), rect.shrink(inset), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    } else {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            piece_glyph(color, piece),
                            FontId::proportional(cell * 0.77),
                            if color == Color::White { Color32::WHITE } else { Color32::from_rgb(25, 27, 29) },
                        );
                    }
                }

                if display_col == 0 {
                    painter.text(rect.left_top() + Vec2::new(4.0, 3.0), Align2::LEFT_TOP, (8 - row).to_string(), FontId::proportional(11.0), if is_light { BOARD_DARK } else { BOARD_LIGHT });
                }
                if display_row == 7 {
                    let file = (b'a' + col as u8) as char;
                    painter.text(rect.right_bottom() - Vec2::new(4.0, 3.0), Align2::RIGHT_BOTTOM, file.to_string(), FontId::proportional(11.0), if is_light { BOARD_DARK } else { BOARD_LIGHT });
                }

                let response = ui.interact(rect, ui.scope_id().with((row, col)), Sense::click());
                if response.clicked() {
                    self.on_square_click(row, col);
                }
            }
        }
    }

    fn draw_move_history(&self, ui: &mut egui::Ui, max_height: f32) {
        egui::ScrollArea::vertical().max_height(max_height).show(ui, |ui| {
            egui::Grid::new("move_history_grid").num_columns(2).spacing([12.0, 7.0]).show(ui, |ui| {
                for (move_number, start) in (0..self.move_log.len()).step_by(2).enumerate() {
                    ui.colored_label(Color32::from_gray(145), format!("{}.", move_number + 1));
                    ui.horizontal(|ui| {
                        draw_move_entry(ui, &self.move_log[start], self.move_reviews.get(start).and_then(Option::as_ref), self.review_pending(start));
                        ui.add_space(8.0);
                        if let Some(black_move) = self.move_log.get(start + 1) {
                            draw_move_entry(ui, black_move, self.move_reviews.get(start + 1).and_then(Option::as_ref), self.review_pending(start + 1));
                        }
                    });
                    ui.end_row();
                }
            });
        });
    }

    fn draw_last_move_review(&self, ui: &mut egui::Ui) {
        let Some(last_move) = self.move_log.last() else {
            ui.weak("Move ratings will appear after you play.");
            return;
        };
        match self.move_reviews.last().and_then(Option::as_ref) {
            Some(review) => {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(last_move).strong().color(TEXT));
                    ui.colored_label(quality_color(review.quality), review.quality.label());
                });
                ui.label(egui::RichText::new(format!(
                    "Estimated loss: {} cp · Engine preferred {}",
                    review.centipawn_loss, review.best_move
                )).size(10.0).color(Color32::from_gray(155)));
            }
            None => {
                if self.review_pending(self.move_log.len() - 1) {
                    ui.weak(format!("Analyzing {last_move}…"));
                } else {
                    ui.weak("Move ratings are turned off.");
                }
            }
        }
    }

    fn draw_eval_bar(&self, ui: &mut egui::Ui) {
        let score = self.evaluation_cp.unwrap_or(0).clamp(-800, 800);
        let white_share = (0.5 + score as f32 / 1600.0).clamp(0.03, 0.97);
        let desired = Vec2::new(24.0, 560.0);
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(38, 40, 42));
        let white_height = rect.height() * white_share;
        let white_rect = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - white_height),
            rect.right_bottom(),
        );
        painter.rect_filled(white_rect, 4.0, Color32::from_rgb(224, 224, 218));
        painter.rect_stroke(rect, 4.0, Stroke::new(1.0, Color32::from_gray(80)), egui::StrokeKind::Inside);
        ui.label(if self.evaluation_cp.is_some() { format_eval(self.evaluation_cp.unwrap()) } else { "—".to_string() });
    }
}

impl eframe::App for EmberFishApp {
    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx().clone();
        self.poll_engine(&ctx);
        self.poll_move_reviews();
        self.tick_selfplay(&ctx);
        if self.review_ids.iter().zip(self.move_reviews.iter()).any(|(id, review)| *id != 0 && review.is_none()) {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        self.maybe_start_engine(&ctx);

        egui::Panel::top("top_bar").frame(egui::Frame::default().fill(PANEL_DARK).inner_margin(egui::Margin::symmetric(18, 12))).show(root_ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("♟ EMBERFISH").size(23.0).strong().color(TEXT));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("RUST CHESS ENGINE").size(10.0).strong().color(ACCENT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("UCI ENGINE  ·  v0.5").small().color(Color32::from_gray(145)));
                });
            });
        });

        egui::Panel::right("game_panel").resizable(false).exact_size(300.0).frame(egui::Frame::default().fill(PANEL).inner_margin(egui::Margin::same(16))).show(root_ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label(egui::RichText::new("GAME SETTINGS").size(11.0).strong().color(Color32::from_gray(150)));
            ui.add_space(7.0);
            ui.label(egui::RichText::new(&self.status).size(17.0).strong().color(TEXT));
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                if ui.add_sized([128.0, 34.0], egui::Button::new("↻  New game").fill(ACCENT).stroke(Stroke::NONE)).clicked() {
                    self.reset_game();
                }
                if ui.add_sized([120.0, 34.0], egui::Button::new("↶  Undo")).clicked() {
                    self.undo();
                }
            });
            ui.add_space(12.0);

            ui.label(egui::RichText::new("OPPONENT").size(10.0).strong().color(Color32::from_gray(145)));
            let mut mode = self.opponent;
            egui::ComboBox::from_id_salt("opponent_mode").selected_text(match mode { OpponentMode::Engine => "EmberFish engine", OpponentMode::LocalTwoPlayer => "Local 2-player", OpponentMode::SelfPlay => "EmberFish vs EmberFish", OpponentMode::VsStockfish => "EmberFish vs Stockfish", OpponentMode::Cheats => "You vs EmberFish (cheats)" }).width(250.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut mode, OpponentMode::Engine, "EmberFish engine");
                ui.selectable_value(&mut mode, OpponentMode::LocalTwoPlayer, "Local 2-player");
                ui.selectable_value(&mut mode, OpponentMode::SelfPlay, "EmberFish vs EmberFish");
                ui.selectable_value(&mut mode, OpponentMode::VsStockfish, "EmberFish vs Stockfish");
                ui.selectable_value(&mut mode, OpponentMode::Cheats, "You vs EmberFish (cheats)");
            });
            if mode != self.opponent {
                self.opponent = mode;
                self.rate_moves = mode != OpponentMode::VsStockfish;
                self.sf_error = None;
                self.reset_game();
            }

            if matches!(self.opponent, OpponentMode::Engine | OpponentMode::Cheats) {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("YOU PLAY AS").size(10.0).strong().color(Color32::from_gray(145)));
                let mut color = self.human_color;
                egui::ComboBox::from_id_salt("human_color").selected_text(if color == Color::White { "White" } else { "Black" }).width(250.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut color, Color::White, "White");
                    ui.selectable_value(&mut color, Color::Black, "Black");
                });
                if color != self.human_color {
                    self.human_color = color;
                    self.reset_game();
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("ENGINE DEPTH").size(10.0).strong().color(Color32::from_gray(145)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} ply", self.depth)); });
                });
                ui.add(egui::Slider::new(&mut self.depth, 1..=12).show_value(false));
                ui.label(egui::RichText::new("Higher depth uses more thinking time.").size(10.0).color(Color32::from_gray(135)));
            }

            if self.opponent == OpponentMode::Cheats {
                ui.add_space(10.0);
                ui.label(egui::RichText::new("CHEATS").size(10.0).strong().color(Color32::from_rgb(235, 139, 62)));
                ui.label(egui::RichText::new("Select a piece, then click any square. Legal moves are played normally; anything else is a cheat move.").size(10.0).color(Color32::from_gray(150)));
                ui.checkbox(&mut self.allow_move_opponent, "Let me move EmberFish's pieces");
                ui.checkbox(&mut self.allow_own_capture, "Let me capture my own pieces");
                ui.label(egui::RichText::new("Capturing a king wins. Leaving your own king attacked lets EmberFish capture it. Pawns reaching a back rank become queens. Cheat moves are not rated.").size(10.0).color(Color32::from_gray(135)));
            }

            if self.opponent == OpponentMode::VsStockfish {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("UCI ENGINE (STOCKFISH) PATH").size(10.0).strong().color(Color32::from_gray(145)));
                ui.add(egui::TextEdit::singleline(&mut self.sf_path).desired_width(250.0).hint_text("e.g. C:\\engines\\stockfish.exe"));
                if let Some(error) = &self.sf_error {
                    ui.colored_label(Color32::from_rgb(235, 83, 83), error);
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new("EMBERFISH PLAYS").size(10.0).strong().color(Color32::from_gray(145)));
                let mut ember_color = self.ember_color;
                egui::ComboBox::from_id_salt("ember_color").selected_text(if ember_color == Color::White { "White" } else { "Black" }).width(250.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut ember_color, Color::White, "White");
                    ui.selectable_value(&mut ember_color, Color::Black, "Black");
                });
                if ember_color != self.ember_color {
                    self.ember_color = ember_color;
                    self.reset_game();
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("EMBERFISH DEPTH").size(10.0).strong().color(Color32::from_gray(145)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} ply", self.depth)); });
                });
                ui.add(egui::Slider::new(&mut self.depth, 1..=12).show_value(false));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("STOCKFISH TIME PER MOVE").size(10.0).strong().color(Color32::from_gray(145)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} ms", self.sf_movetime_ms)); });
                });
                ui.add(egui::Slider::new(&mut self.sf_movetime_ms, 10..=5000).show_value(false));
                ui.checkbox(&mut self.sf_use_elo, "Limit Stockfish by Elo");
                if self.sf_use_elo {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("STOCKFISH ELO").size(10.0).strong().color(Color32::from_gray(145)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{}", self.sf_elo)); });
                    });
                    ui.add(egui::Slider::new(&mut self.sf_elo, 1320..=3190).show_value(false));
                } else {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("STOCKFISH SKILL LEVEL").size(10.0).strong().color(Color32::from_gray(145)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} / 20", self.sf_skill)); });
                    });
                    ui.add(egui::Slider::new(&mut self.sf_skill, 0..=20).show_value(false));
                }
                ui.label(egui::RichText::new("Stockfish runs single-threaded with 64 MB hash. Strength changes restart it.").size(10.0).color(Color32::from_gray(135)));
            }

            if self.is_engine_match() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = if self.selfplay_paused { "▶  Resume" } else { "⏸  Pause" };
                    if ui.add_sized([128.0, 30.0], egui::Button::new(label)).clicked() {
                        self.selfplay_paused = !self.selfplay_paused;
                        self.update_status();
                    }
                    let can_step = self.selfplay_paused && !self.searching && self.game_outcome().is_none();
                    if ui.add_enabled(can_step, egui::Button::new("⏭  Step").min_size(Vec2::new(120.0, 30.0))).clicked() {
                        self.step_requested = true;
                    }
                });
                ui.add_space(8.0);
                if self.opponent == OpponentMode::SelfPlay {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("WHITE DEPTH").size(10.0).strong().color(Color32::from_gray(145)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} ply", self.white_depth)); });
                });
                ui.add(egui::Slider::new(&mut self.white_depth, 1..=12).show_value(false));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("BLACK DEPTH").size(10.0).strong().color(Color32::from_gray(145)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} ply", self.black_depth)); });
                });
                ui.add(egui::Slider::new(&mut self.black_depth, 1..=12).show_value(false));
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("DELAY BETWEEN MOVES").size(10.0).strong().color(Color32::from_gray(145)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} ms", self.move_delay_ms)); });
                });
                ui.add(egui::Slider::new(&mut self.move_delay_ms, 0..=3000).show_value(false));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("RANDOM OPENING PLIES").size(10.0).strong().color(Color32::from_gray(145)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{}", self.random_opening_plies)); });
                });
                ui.add(egui::Slider::new(&mut self.random_opening_plies, 0..=12).show_value(false));
                ui.label(egui::RichText::new("Applies to the next new game. 0 replays the engine's own opening.").size(10.0).color(Color32::from_gray(135)));
                ui.checkbox(&mut self.auto_next_game, "Start the next game automatically");
                if self.opponent == OpponentMode::VsStockfish {
                    ui.checkbox(&mut self.alternate_colors, "Alternate colors each game");
                }
                ui.checkbox(&mut self.rate_moves, "Rate moves (uses extra CPU)");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let score_text = if self.opponent == OpponentMode::VsStockfish {
                        format!("EmberFish {}  ·  Draws {}  ·  Stockfish {}", self.ember_wins, self.draws, self.sf_wins)
                    } else {
                        format!("White {}  ·  Draws {}  ·  Black {}", self.white_wins, self.draws, self.black_wins)
                    };
                    ui.label(egui::RichText::new(score_text).strong().color(TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Reset score").clicked() {
                            self.white_wins = 0;
                            self.black_wins = 0;
                            self.draws = 0;
                            self.ember_wins = 0;
                            self.sf_wins = 0;
                        }
                    });
                });
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("MOVE HISTORY").size(10.0).strong().color(Color32::from_gray(145)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{} moves", self.move_log.len())); });
            });
            ui.add_space(6.0);
            egui::Frame::default().fill(PANEL_DARK).corner_radius(6.0).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                let history_height = if self.is_engine_match() { 130.0 } else { 280.0 };
                self.draw_move_history(ui, history_height);
            });

            ui.add_space(10.0);
            ui.label(egui::RichText::new("LAST MOVE REVIEW").size(10.0).strong().color(Color32::from_gray(145)));
            ui.label(egui::RichText::new("Approximate search-based ratings").size(9.0).color(Color32::from_gray(120)));
            egui::Frame::default().fill(PANEL_DARK).corner_radius(6.0).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                self.draw_last_move_review(ui);
            });

            ui.add_space(14.0);
            ui.label(egui::RichText::new("ENGINE ANALYSIS").size(10.0).strong().color(Color32::from_gray(145)));
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Evaluation").color(Color32::from_gray(175)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(self.evaluation_cp.map(format_eval).unwrap_or_else(|| "—".to_string())).strong().color(TEXT));
                });
            });
            ui.label(egui::RichText::new(&self.engine_info).size(10.0).color(Color32::from_gray(125)));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(if self.flipped { "View White" } else { "View Black" }).clicked() { self.flipped = !self.flipped; }
                if ui.button("Copy FEN").clicked() { ctx.copy_text(self.position.board().to_string()); }
            });
            if !self.pending_promotion.is_empty() {
                ui.add_space(10.0);
                ui.label(egui::RichText::new("PROMOTE PAWN TO").size(10.0).strong().color(Color32::from_gray(145)));
                ui.horizontal(|ui| {
                    let choices = self.pending_promotion.clone();
                    for uci in choices {
                        let name = match uci.chars().last().unwrap_or('q') { 'q' => "Queen", 'r' => "Rook", 'b' => "Bishop", 'n' => "Knight", _ => "Queen" };
                        if ui.button(name).clicked() { self.apply_move(&uci); }
                    }
                });
            }
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::default().fill(PANEL_DARK).inner_margin(egui::Margin::same(18))).show(root_ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(if self.flipped { "BLACK" } else { "WHITE" }).size(10.0).strong().color(Color32::from_gray(140)));
                ui.label(egui::RichText::new("  vs  ").size(10.0).color(Color32::from_gray(100)));
                ui.label(egui::RichText::new(if self.flipped { "WHITE" } else { "BLACK" }).size(10.0).strong().color(Color32::from_gray(140)));
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                self.draw_eval_bar(ui);
                ui.add_space(14.0);
                self.board_ui(ui);
            });
            if self.assets_loaded < 12 {
                ui.add_space(5.0);
                ui.colored_label(Color32::from_rgb(215, 180, 90), "Chess.com PNGs were not found. Run build.bat while online to download them; fallback pieces are active.");
            }
        });
    }
}

fn draw_move_entry(ui: &mut egui::Ui, notation: &str, review: Option<&MoveReview>, pending: bool) {
    ui.horizontal(|ui| {
        ui.label(notation);
        if let Some(review) = review {
            ui.colored_label(quality_color(review.quality), review.quality.label());
        } else if pending {
            ui.label(egui::RichText::new("…").size(10.0).color(Color32::from_gray(115)));
        }
    });
}

fn quality_color(quality: MoveQuality) -> Color32 {
    match quality {
        MoveQuality::Brilliant => Color32::from_rgb(39, 190, 177),
        MoveQuality::Amazing => Color32::from_rgb(153, 125, 255),
        MoveQuality::Good => Color32::from_rgb(132, 190, 82),
        MoveQuality::Inaccuracy => Color32::from_rgb(222, 184, 75),
        MoveQuality::Error => Color32::from_rgb(235, 139, 62),
        MoveQuality::Blunder => Color32::from_rgb(235, 83, 83),
    }
}

fn piece_review_value(piece: Piece) -> i32 {
    match piece {
        Piece::Pawn => 100,
        Piece::Knight => 320,
        Piece::Bishop => 335,
        Piece::Rook => 500,
        Piece::Queen => 950,
        Piece::King => 20_000,
    }
}

fn move_tactical_features(before: &Position, uci: &str) -> (bool, bool) {
    let Some(mv) = before.legal_moves().into_iter()
        .find(|candidate| before.display_uci_move(*candidate) == uci) else {
        return (false, false);
    };

    let mover = before.board().side_to_move();
    let moving_piece = before.board().piece_on(mv.from);
    let is_capture = before.board().piece_on(mv.to).is_some()
        || (moving_piece == Some(Piece::Pawn) && mv.from.file() != mv.to.file());
    let is_promotion = mv.promotion.is_some();

    let mut after = before.clone();
    if after.apply_uci_move(uci).is_err() {
        return (false, false);
    }
    let gives_check = !after.board().checkers().is_empty();
    let forcing = is_capture || is_promotion || gives_check;

    let mut sacrifice = false;
    if moving_piece.is_some_and(|piece| piece_review_value(piece) >= 320)
        && after.board().piece_on(mv.to).is_some()
    {
        for reply in after.legal_moves() {
            if reply.to != mv.to || after.board().color_on(reply.to) != Some(mover) {
                continue;
            }
            let capture_uci = after.display_uci_move(reply);
            let mut after_capture = after.clone();
            if after_capture.apply_uci_move(&capture_uci).is_err() {
                continue;
            }
            let can_recapture = after_capture.legal_moves().into_iter().any(|recapture| recapture.to == mv.to);
            if !can_recapture {
                sacrifice = true;
                break;
            }
        }
    }

    (sacrifice, forcing)
}

fn load_piece_textures(ctx: &egui::Context) -> (HashMap<String, TextureHandle>, usize) {
    let mut textures = HashMap::new();
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() { candidates.push(parent.join("assets").join("pieces")); }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join("pieces"));
    candidates.push(PathBuf::from("assets").join("pieces"));

    let names = ["wk", "wq", "wr", "wb", "wn", "wp", "bk", "bq", "br", "bb", "bn", "bp"];
    for name in names {
        let mut loaded = None;
        for dir in &candidates {
            let path = dir.join(format!("{name}.png"));
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(image) = image::load_from_memory(&bytes) {
                    let rgba = image.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    loaded = Some(ctx.load_texture(format!("chesscom_{name}"), color_image, egui::TextureOptions::LINEAR));
                    break;
                }
            }
        }
        if let Some(texture) = loaded { textures.insert(name.to_string(), texture); }
    }
    let count = textures.len();
    (textures, count)
}

fn piece_asset(color: Color, piece: Piece) -> String {
    let c = if color == Color::White { 'w' } else { 'b' };
    let p = match piece { Piece::King => 'k', Piece::Queen => 'q', Piece::Rook => 'r', Piece::Bishop => 'b', Piece::Knight => 'n', Piece::Pawn => 'p' };
    format!("{c}{p}")
}

fn piece_glyph(color: Color, piece: Piece) -> &'static str {
    match (color, piece) {
        (Color::White, Piece::King) => "♔", (Color::White, Piece::Queen) => "♕",
        (Color::White, Piece::Rook) => "♖", (Color::White, Piece::Bishop) => "♗",
        (Color::White, Piece::Knight) => "♘", (Color::White, Piece::Pawn) => "♙",
        (Color::Black, Piece::King) => "♚", (Color::Black, Piece::Queen) => "♛",
        (Color::Black, Piece::Rook) => "♜", (Color::Black, Piece::Bishop) => "♝",
        (Color::Black, Piece::Knight) => "♞", (Color::Black, Piece::Pawn) => "♟",
    }
}

fn square_name(square: Square) -> String { square.to_string().to_ascii_lowercase() }

fn parse_square(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if bytes.len() < 2 { return None; }
    let file = bytes[0].to_ascii_lowercase().checked_sub(b'a')? as usize;
    let rank = bytes[1].checked_sub(b'1')? as usize;
    if file > 7 || rank > 7 { return None; }
    Some((7 - rank, file))
}

fn parse_cp_score(info: &str) -> Option<i32> {
    let tokens: Vec<&str> = info.split_whitespace().collect();
    tokens.windows(2).find_map(|pair| if pair[0] == "cp" { pair[1].parse().ok() } else { None })
}

fn format_eval(cp: i32) -> String {
    if cp >= 0 { format!("+{:.2}", cp as f32 / 100.0) } else { format!("{:.2}", cp as f32 / 100.0) }
}
