use std::time::{Duration, Instant};

use cozy_chess::util::display_uci_move as display_cozy_uci_move;
use cozy_chess::{get_pawn_attacks, Board, Color, Move, Piece, Square};
use crate::engine::model::NnueModel;

use crate::board::position::Position;
use crate::engine::eval::evaluate_classical;
use crate::engine::selector::MoveSelector;
use crate::search::limits::SearchLimits;

const INF: i32 = 32_000;
const MATE_SCORE: i32 = 30_000;
const MAX_PLY: usize = 64;
const PIECE_VALUES: [i32; 6] = [100, 320, 335, 500, 950, 20_000];
const TEMPO: i32 = 10;

#[derive(Clone, Copy)]
struct TableEntry {
    best_move: Option<Move>,
    score: i32,
    depth: i16,
    bound: Bound,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy)]
struct Slot {
    key: u64,
    age: u8,
    entry: TableEntry,
}

const EMPTY_SLOT: Slot = Slot {
    key: 0,
    age: 0,
    entry: TableEntry { best_move: None, score: 0, depth: -1, bound: Bound::Exact },
};

struct TransTable {
    slots: Vec<Slot>,
    mask: usize,
    megabytes: usize,
    age: u8,
}

impl TransTable {
    fn new(megabytes: usize) -> Self {
        Self { slots: Vec::new(), mask: 0, megabytes, age: 0 }
    }

    fn set_size(&mut self, megabytes: usize) {
        self.megabytes = megabytes;
        self.slots = Vec::new();
    }

    fn ensure_allocated(&mut self) {
        if self.slots.is_empty() {
            let wanted = (self.megabytes * 1024 * 1024 / std::mem::size_of::<Slot>()).max(2);
            let count = if wanted.is_power_of_two() { wanted } else { wanted.next_power_of_two() / 2 };
            self.slots = vec![EMPTY_SLOT; count];
            self.mask = count - 1;
        }
    }

    fn clear(&mut self) {
        for slot in self.slots.iter_mut() {
            *slot = EMPTY_SLOT;
        }
        self.age = 0;
    }

    fn next_search(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    fn get(&self, key: u64) -> Option<TableEntry> {
        let base = key as usize & self.mask;
        for index in [base, base ^ 1] {
            let slot = &self.slots[index];
            if slot.key == key {
                return Some(slot.entry);
            }
        }
        None
    }

    fn store(&mut self, key: u64, entry: TableEntry) {
        let base = key as usize & self.mask;
        let age = self.age;
        for index in [base, base ^ 1] {
            if self.slots[index].key == key {
                let old = self.slots[index].entry;
                if entry.depth >= old.depth || entry.bound == Bound::Exact || self.slots[index].age != age {
                    let best_move = entry.best_move.or(old.best_move);
                    self.slots[index] = Slot { key, age, entry: TableEntry { best_move, ..entry } };
                }
                return;
            }
        }
        let value = |slot: &Slot| -> i32 {
            if slot.key == 0 {
                return i32::MIN;
            }
            slot.entry.depth as i32 - 4 * age.wrapping_sub(slot.age) as i32
        };
        let victim = if value(&self.slots[base]) <= value(&self.slots[base ^ 1]) { base } else { base ^ 1 };
        self.slots[victim] = Slot { key, age, entry };
    }
}

pub struct SearchMoveSelector {
    table: TransTable,
    hash_mb: usize,
    move_overhead_ms: u64,
    last_info: Option<String>,
    model: Option<NnueModel>,
    model_error: Option<String>,
    last_score: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct MoveAnalysis {
    pub best_move: String,
    pub centipawn_loss: i32,
}

impl SearchMoveSelector {
    pub fn new() -> Self {
        let (model, model_error) = if cfg!(feature = "modern") {
            match NnueModel::load_default() {
                Ok(model) => (Some(model), None),
                Err(error) => (None, Some(error)),
            }
        } else {
            (None, None)
        };
        Self {
            table: TransTable::new(32),
            hash_mb: 32,
            move_overhead_ms: 20,
            last_info: None,
            model,
            model_error,
            last_score: None,
        }
    }

    pub fn model_loaded(&self) -> bool {
        self.model.is_some()
    }

    pub fn model_error(&self) -> Option<&str> {
        self.model_error.as_deref()
    }

    pub fn analyze_move_loss(
        &mut self,
        position: &Position,
        played_uci: &str,
        depth: u8,
    ) -> Option<MoveAnalysis> {
        let depth = u64::from(depth.clamp(1, 10));
        let normal_limits = SearchLimits {
            depth: Some(depth),
            ..SearchLimits::default()
        };
        let best = self.select_move(position, &normal_limits)?;
        let best_score = self.last_score?;
        let best_move = position.display_uci_move(best);

        let forced_limits = SearchLimits {
            search_moves: vec![played_uci.to_string()],
            depth: Some(depth),
            ..SearchLimits::default()
        };
        self.select_move(position, &forced_limits)?;
        let played_score = self.last_score?;

        Some(MoveAnalysis {
            best_move,
            centipawn_loss: best_score.saturating_sub(played_score).max(0),
        })
    }
}

impl Default for SearchMoveSelector {
    fn default() -> Self { Self::new() }
}

impl MoveSelector for SearchMoveSelector {
    fn select_move(&mut self, position: &Position, limits: &SearchLimits) -> Option<Move> {
        self.last_info = None;
        self.last_score = None;
        let board = position.board();
        let mut root_moves = position.legal_moves();

        if !limits.search_moves.is_empty() {
            root_moves.retain(|mv| {
                let text = position.display_uci_move(*mv);
                limits.search_moves.iter().any(|allowed| allowed == &text)
            });
        }
        if root_moves.is_empty() {
            return None;
        }

        let time_limit = if limits.infinite {
            None
        } else {
            calculate_time_limit(board, limits, self.move_overhead_ms)
        };
        let default_depth = if limits.infinite {
            8
        } else if time_limit.is_some() || limits.nodes.is_some() {
            (MAX_PLY - 1) as u64
        } else {
            8
        };
        let mut max_depth = limits.depth.unwrap_or(default_depth).clamp(1, (MAX_PLY - 1) as u64) as i32;
        if let Some(mate_moves) = limits.mate {
            max_depth = max_depth.min((mate_moves.saturating_mul(2)).clamp(1, (MAX_PLY - 1) as u64) as i32);
        }

        self.table.ensure_allocated();
        self.table.next_search();

        let game_history: Vec<u64> = position.history_hashes().to_vec();

        let mut best_move = root_moves[0];
        let mut best_score = 0;
        let info = {
            let mut searcher = Searcher::new(
                &mut self.table,
                time_limit,
                limits.nodes,
                self.model.as_ref(),
                game_history,
            );

            for depth in 1..=max_depth {
                let mut window = if depth >= 4 { 30 } else { INF };
                let mut alpha = if window == INF { -INF } else { best_score - window };
                let mut beta = if window == INF { INF } else { best_score + window };
                loop {
                    match searcher.search_root(board, &root_moves, depth, Some(best_move), alpha, beta) {
                        Some((move_found, score)) => {
                            if !searcher.stopped && score <= alpha && alpha > -INF {
                                window = (window * 3).min(INF);
                                alpha = (best_score - window).max(-INF);
                                beta = (best_score + window).min(INF);
                                if window >= 1_000 { alpha = -INF; beta = INF; }
                                continue;
                            }
                            if !searcher.stopped && score >= beta && beta < INF {
                                window = (window * 3).min(INF);
                                alpha = (best_score - window).max(-INF);
                                beta = (best_score + window).min(INF);
                                if window >= 1_000 { alpha = -INF; beta = INF; }
                                continue;
                            }
                            best_move = move_found;
                            best_score = score;
                            break;
                        }
                        None => break,
                    }
                }
                if searcher.stopped {
                    break;
                }
                if let Some(limit) = time_limit {
                    if depth >= 3 && searcher.start.elapsed() >= limit.mul_f64(0.65) {
                        break;
                    }
                }
                if best_score.abs() > MATE_SCORE - 100 && depth as i32 >= MATE_SCORE - best_score.abs() + 2 {
                    break;
                }
            }

            let elapsed_ms = searcher.start.elapsed().as_millis().max(1) as u64;
            let nps = searcher.nodes.saturating_mul(1000) / elapsed_ms;
            let score_text = uci_score(best_score);
            let pv = principal_variation(searcher.table, board, best_move, 12).join(" ");
            Some(format!(
                "info depth {} score {} nodes {} time {} nps {} pv {}",
                searcher.completed_depth.max(1),
                score_text,
                searcher.nodes,
                elapsed_ms,
                nps,
                pv
            ))
        };
        self.last_info = info;
        self.last_score = Some(best_score);
        Some(best_move)
    }

    fn new_game(&mut self) {
        self.table.clear();
        self.last_info = None;
        self.last_score = None;
    }

    fn set_option(&mut self, name: &str, value: Option<&str>) {
        match name.trim().to_ascii_lowercase().as_str() {
            "hash" => {
                if let Some(size) = value.and_then(|v| v.parse::<usize>().ok()) {
                    self.hash_mb = size.clamp(1, 512);
                    self.table.set_size(self.hash_mb);
                }
            }
            "move overhead" => {
                if let Some(ms) = value.and_then(|v| v.parse::<u64>().ok()) {
                    self.move_overhead_ms = ms.min(5_000);
                }
            }
            "clear hash" => self.table.clear(),
            _ => {}
        }
    }

    fn last_info(&self) -> Option<&str> {
        self.last_info.as_deref()
    }
}

fn principal_variation(table: &TransTable, root: &Board, first: Move, max_len: usize) -> Vec<String> {
    let mut board = root.clone();
    let mut seen = vec![board.hash()];
    let mut line = vec![display_cozy_uci_move(&board, first).to_string()];
    if board.try_play(first).is_err() {
        return line;
    }
    while line.len() < max_len {
        let key = board.hash();
        if seen.contains(&key) {
            break;
        }
        seen.push(key);
        let Some(next) = table.get(key).and_then(|entry| entry.best_move) else { break };
        let text = display_cozy_uci_move(&board, next).to_string();
        if board.try_play(next).is_err() {
            break;
        }
        line.push(text);
    }
    line
}

struct Searcher<'a> {
    table: &'a mut TransTable,
    model: Option<&'a NnueModel>,
    start: Instant,
    deadline: Option<Instant>,
    node_limit: Option<u64>,
    nodes: u64,
    stopped: bool,
    completed_depth: i32,
    killers: [[Option<Move>; 2]; MAX_PLY],
    history: [[i32; 64]; 64],
    path: Vec<u64>,
    game_history: Vec<u64>,
    reductions: [[i32; 64]; 64],
}

impl<'a> Searcher<'a> {
    fn new(
        table: &'a mut TransTable,
        time_limit: Option<Duration>,
        node_limit: Option<u64>,
        model: Option<&'a NnueModel>,
        game_history: Vec<u64>,
    ) -> Self {
        let start = Instant::now();
        let mut reductions = [[0i32; 64]; 64];
        for depth in 1..64usize {
            for moves in 1..64usize {
                reductions[depth][moves] = (0.5 + (depth as f64).ln() * (moves as f64).ln() / 2.0) as i32;
            }
        }
        Self {
            table,
            model,
            start,
            deadline: time_limit.map(|duration| start + duration),
            node_limit,
            nodes: 0,
            stopped: false,
            completed_depth: 0,
            killers: [[None; 2]; MAX_PLY],
            history: [[0; 64]; 64],
            path: Vec::with_capacity(MAX_PLY),
            game_history,
            reductions,
        }
    }

    fn search_root(
        &mut self,
        board: &Board,
        root_moves: &[Move],
        depth: i32,
        previous_best: Option<Move>,
        mut alpha: i32,
        beta: i32,
    ) -> Option<(Move, i32)> {
        if self.should_stop() {
            return None;
        }
        let key = board.hash();
        self.path.clear();
        self.path.push(key);

        let table_move = self.table.get(key).and_then(|entry| entry.best_move);
        let preferred = previous_best.or(table_move);
        let mut moves = root_moves.to_vec();
        self.order_moves(board, &mut moves, preferred, 0);

        let alpha_original = alpha;
        let mut best_score = -INF;
        let mut best_move = moves[0];

        for (index, mv) in moves.into_iter().enumerate() {
            if self.should_stop() {
                break;
            }
            let mut child = board.clone();
            child.play_unchecked(mv);
            let mut score = if index == 0 {
                -self.negamax(&mut child, depth - 1, -beta, -alpha, 1, true)
            } else {
                -self.negamax(&mut child, depth - 1, -alpha - 1, -alpha, 1, true)
            };
            if index > 0 && score > alpha && score < beta {
                score = -self.negamax(&mut child, depth - 1, -beta, -alpha, 1, true);
            }
            if self.stopped {
                break;
            }
            if score > best_score {
                best_score = score;
                best_move = mv;
            }
            alpha = alpha.max(score);
            if alpha >= beta {
                break;
            }
        }

        self.path.clear();
        if self.stopped {
            if best_score > alpha_original && best_score < beta {
                return Some((best_move, best_score));
            }
            return None;
        }
        self.completed_depth = depth;
        let bound = if best_score <= alpha_original {
            Bound::Upper
        } else if best_score >= beta {
            Bound::Lower
        } else {
            Bound::Exact
        };
        self.store_table(key, depth, score_to_table(best_score, 0), bound, Some(best_move));
        Some((best_move, best_score))
    }

    fn negamax(&mut self, board: &mut Board, depth: i32, alpha: i32, beta: i32, ply: usize, allow_null: bool) -> i32 {
        if depth <= 0 {
            return self.quiescence(board, alpha, beta, ply);
        }
        if self.should_stop() || ply >= MAX_PLY - 1 {
            return self.evaluate(board);
        }

        let key = board.hash();
        if self.path.contains(&key) || self.game_history.contains(&key) {
            return 0;
        }
        self.path.push(key);
        let score = self.negamax_inner(board, key, depth, alpha, beta, ply, allow_null);
        self.path.pop();
        score
    }

    #[allow(clippy::too_many_arguments)]
    fn negamax_inner(
        &mut self,
        board: &mut Board,
        key: u64,
        mut depth: i32,
        mut alpha: i32,
        beta: i32,
        ply: usize,
        allow_null: bool,
    ) -> i32 {
        let alpha_original = alpha;
        let is_pv = beta - alpha > 1;
        let in_check = !board.checkers().is_empty();
        if in_check && ply < MAX_PLY - 8 {
            depth += 1;
        }

        let mut table_move = None;
        if let Some(entry) = self.table.get(key) {
            table_move = entry.best_move;
            if !is_pv && entry.depth as i32 >= depth {
                let score = score_from_table(entry.score, ply);
                match entry.bound {
                    Bound::Exact => return score,
                    Bound::Lower if score >= beta => return score,
                    Bound::Upper if score <= alpha => return score,
                    _ => {}
                }
            }
        }

        let mut moves = legal_moves(board);
        if moves.is_empty() {
            return if in_check { -MATE_SCORE + ply as i32 } else { 0 };
        }
        if board.halfmove_clock() >= 100 {
            return 0;
        }

        let static_eval = if !is_pv && !in_check { self.evaluate(board) } else { 0 };

        if !is_pv && !in_check && beta.abs() < MATE_SCORE - 100 {
            if depth <= 6 && static_eval - 85 * depth >= beta {
                return static_eval - 85 * depth;
            }
            if allow_null && depth >= 3 && static_eval >= beta && has_non_pawn_material(board) {
                if let Some(mut null_board) = board.null_move() {
                    let reduction = 2 + depth / 4 + ((static_eval - beta) / 250).clamp(0, 2);
                    let score = -self.negamax(&mut null_board, depth - 1 - reduction, -beta, -beta + 1, ply + 1, false);
                    if self.stopped {
                        return 0;
                    }
                    if score >= beta {
                        return if score >= MATE_SCORE - 100 { beta } else { score };
                    }
                }
            }
        }

        self.order_moves(board, &mut moves, table_move, ply);

        let mut best_score = -INF;
        let mut best_move = None;
        let mut move_number = 0usize;
        let mut quiets_tried: Vec<Move> = Vec::with_capacity(16);

        for mv in moves {
            if self.stopped {
                break;
            }
            let capture = is_capture(board, mv);
            let promotion = mv.promotion.is_some();
            let quiet = !capture && !promotion;
            let mut child = board.clone();
            child.play_unchecked(mv);
            let gives_check = !child.checkers().is_empty();

            if quiet && move_number > 0 && !is_pv && !in_check && !gives_check && best_score > -MATE_SCORE + 100 {
                let futile = depth <= 3 && static_eval + 100 + 100 * depth <= alpha;
                let too_late = depth <= 3 && move_number >= (3 + depth * depth) as usize;
                if futile || too_late {
                    move_number += 1;
                    continue;
                }
            }

            let new_depth = depth - 1;
            let score = if move_number == 0 {
                -self.negamax(&mut child, new_depth, -beta, -alpha, ply + 1, true)
            } else {
                let mut reduction = 0;
                if depth >= 3 && quiet && !in_check && !gives_check && move_number >= 3 {
                    reduction = self.reductions[depth.min(63) as usize][move_number.min(63)];
                    if is_pv {
                        reduction -= 1;
                    }
                    if self.killers[ply.min(MAX_PLY - 1)].contains(&Some(mv)) {
                        reduction -= 1;
                    }
                    if self.history[square_index(mv.from)][square_index(mv.to)] > 4_000 {
                        reduction -= 1;
                    }
                    reduction = reduction.clamp(0, depth - 2);
                }
                let mut score = -self.negamax(&mut child, new_depth - reduction, -alpha - 1, -alpha, ply + 1, true);
                if score > alpha && reduction > 0 {
                    score = -self.negamax(&mut child, new_depth, -alpha - 1, -alpha, ply + 1, true);
                }
                if score > alpha && score < beta {
                    score = -self.negamax(&mut child, new_depth, -beta, -alpha, ply + 1, true);
                }
                score
            };

            if self.stopped {
                break;
            }
            move_number += 1;
            if score > best_score {
                best_score = score;
                best_move = Some(mv);
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                if quiet {
                    self.record_killer(ply, mv);
                    let bonus = (depth * depth).min(1_600);
                    self.update_history(mv, bonus);
                    for earlier in &quiets_tried {
                        self.update_history(*earlier, -bonus);
                    }
                }
                break;
            }
            if quiet {
                quiets_tried.push(mv);
            }
        }

        if self.stopped {
            return 0;
        }
        if best_move.is_none() {
            return alpha_original.max(static_eval);
        }

        let bound = if best_score <= alpha_original {
            Bound::Upper
        } else if best_score >= beta {
            Bound::Lower
        } else {
            Bound::Exact
        };
        self.store_table(key, depth, score_to_table(best_score, ply), bound, best_move);
        best_score
    }

    fn quiescence(&mut self, board: &mut Board, alpha: i32, beta: i32, ply: usize) -> i32 {
        if self.should_stop() || ply >= MAX_PLY - 1 {
            return self.evaluate(board);
        }
        self.quiescence_inner(board, alpha, beta, ply)
    }

    fn quiescence_inner(&mut self, board: &mut Board, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        let in_check = !board.checkers().is_empty();
        let stand_pat = self.evaluate(board);
        if !in_check {
            if stand_pat >= beta {
                return stand_pat;
            }
            alpha = alpha.max(stand_pat);
        }

        let mut moves = legal_moves(board);
        if moves.is_empty() {
            return if in_check { -MATE_SCORE + ply as i32 } else { 0 };
        }
        if !in_check {
            moves.retain(|mv| is_capture(board, *mv) || mv.promotion.is_some());
            if moves.is_empty() {
                return stand_pat;
            }
        }
        self.order_moves(board, &mut moves, None, ply);

        let mut best = if in_check { -INF } else { stand_pat };
        for mv in moves {
            if self.stopped {
                break;
            }
            if !in_check && mv.promotion.is_none() {
                let victim = board.piece_on(mv.to).map(piece_value).unwrap_or(PIECE_VALUES[0]);
                if stand_pat + victim + 200 < alpha {
                    continue;
                }
                let attacker = board.piece_on(mv.from).map(piece_value).unwrap_or(PIECE_VALUES[0]);
                if attacker > victim + 100 && pawn_defended(board, mv.to) {
                    continue;
                }
            }
            let mut child = board.clone();
            child.play_unchecked(mv);
            let score = -self.quiescence(&mut child, -beta, -alpha, ply + 1);
            if self.stopped {
                break;
            }
            best = best.max(score);
            alpha = alpha.max(score);
            if alpha >= beta {
                break;
            }
        }
        if self.stopped { 0 } else { best }
    }

    fn order_moves(&self, board: &Board, moves: &mut [Move], tt_move: Option<Move>, ply: usize) {
        moves.sort_by_cached_key(|mv| -self.move_order_score(board, *mv, tt_move, ply));
    }

    fn move_order_score(&self, board: &Board, mv: Move, tt_move: Option<Move>, ply: usize) -> i32 {
        if Some(mv) == tt_move {
            return 2_000_000;
        }
        if is_capture(board, mv) {
            let attacker = board.piece_on(mv.from).map(piece_value).unwrap_or(100);
            let victim = board.piece_on(mv.to).map(piece_value).unwrap_or(100);
            let base = victim * 10 - attacker;
            if attacker > victim + 100 && pawn_defended(board, mv.to) {
                return 600_000 + base;
            }
            return 1_000_000 + base;
        }
        if let Some(piece) = mv.promotion {
            return 900_000 + piece_value(piece);
        }
        if ply < MAX_PLY {
            if self.killers[ply][0] == Some(mv) { return 800_000; }
            if self.killers[ply][1] == Some(mv) { return 700_000; }
        }
        self.history[square_index(mv.from)][square_index(mv.to)]
    }

    fn record_killer(&mut self, ply: usize, mv: Move) {
        if ply >= MAX_PLY || self.killers[ply][0] == Some(mv) {
            return;
        }
        self.killers[ply][1] = self.killers[ply][0];
        self.killers[ply][0] = Some(mv);
    }

    fn update_history(&mut self, mv: Move, bonus: i32) {
        let entry = &mut self.history[square_index(mv.from)][square_index(mv.to)];
        *entry += bonus - *entry * bonus.abs() / 16_384;
    }

    fn store_table(&mut self, key: u64, depth: i32, score: i32, bound: Bound, best_move: Option<Move>) {
        self.table.store(key, TableEntry {
            best_move,
            score,
            depth: depth.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            bound,
        });
    }

    fn evaluate(&self, board: &Board) -> i32 {
        let classical = evaluate_classical(board);
        let score = match self.model {
            Some(model) => {
                let neural = model.evaluate(board) as i64;
                ((neural * 2 + classical as i64 * 3) / 5)
                    .clamp(i32::MIN as i64, i32::MAX as i64) as i32
            }
            None => classical,
        };
        score + TEMPO
    }

    fn should_stop(&mut self) -> bool {
        self.nodes = self.nodes.saturating_add(1);
        if self.node_limit.is_some_and(|limit| self.nodes >= limit) {
            self.stopped = true;
        }
        if self.nodes & 31 == 0 {
            if self.deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                self.stopped = true;
            }
        }
        self.stopped
    }
}

fn legal_moves(board: &Board) -> Vec<Move> {
    let mut moves = Vec::with_capacity(64);
    board.generate_moves(|piece_moves| {
        moves.extend(piece_moves);
        false
    });
    moves
}

fn is_capture(board: &Board, mv: Move) -> bool {
    if let Some(target_color) = board.color_on(mv.to) {
        return target_color != board.side_to_move();
    }
    board.piece_on(mv.from) == Some(Piece::Pawn) && mv.from.file() != mv.to.file()
}

fn pawn_defended(board: &Board, square: Square) -> bool {
    let us = board.side_to_move();
    !(get_pawn_attacks(square, us) & board.colored_pieces(!us, Piece::Pawn)).is_empty()
}

fn has_non_pawn_material(board: &Board) -> bool {
    let us = board.side_to_move();
    let heavy = board.pieces(Piece::Knight) | board.pieces(Piece::Bishop) | board.pieces(Piece::Rook) | board.pieces(Piece::Queen);
    !(board.colors(us) & heavy).is_empty()
}

fn piece_value(piece: Piece) -> i32 {
    match piece {
        Piece::Pawn => PIECE_VALUES[0],
        Piece::Knight => PIECE_VALUES[1],
        Piece::Bishop => PIECE_VALUES[2],
        Piece::Rook => PIECE_VALUES[3],
        Piece::Queen => PIECE_VALUES[4],
        Piece::King => PIECE_VALUES[5],
    }
}

fn square_index(square: Square) -> usize {
    square.rank() as usize * 8 + square.file() as usize
}

fn calculate_time_limit(board: &Board, limits: &SearchLimits, overhead_ms: u64) -> Option<Duration> {
    if let Some(move_time) = limits.move_time {
        return Some(Duration::from_millis(move_time.saturating_sub(overhead_ms).max(1)));
    }
    let (remaining, increment) = match board.side_to_move() {
        Color::White => (limits.white_time, limits.white_increment),
        Color::Black => (limits.black_time, limits.black_increment),
    };
    remaining.map(|remaining| {
        let usable = remaining.saturating_sub(overhead_ms).max(1);
        let moves = limits.moves_to_go.unwrap_or(30).clamp(1, 60);
        let bonus = increment.unwrap_or(0).saturating_mul(3) / 4;
        let budget = (usable / moves).saturating_add(bonus).clamp(1, usable.max(1));
        Duration::from_millis(budget)
    })
}

fn score_to_table(score: i32, ply: usize) -> i32 {
    if score > MATE_SCORE - 100 { score + ply as i32 }
    else if score < -MATE_SCORE + 100 { score - ply as i32 }
    else { score }
}

fn score_from_table(score: i32, ply: usize) -> i32 {
    if score > MATE_SCORE - 100 { score - ply as i32 }
    else if score < -MATE_SCORE + 100 { score + ply as i32 }
    else { score }
}

fn uci_score(score: i32) -> String {
    if score > MATE_SCORE - 100 {
        format!("mate {}", (MATE_SCORE - score + 1) / 2)
    } else if score < -MATE_SCORE + 100 {
        format!("mate -{}", (MATE_SCORE + score + 1) / 2)
    } else {
        format!("cp {score}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_returns_a_legal_move() {
        let position = Position::startpos();
        let legal = position.legal_moves();
        let mut selector = SearchMoveSelector::new();
        let selected = selector.select_move(&position, &SearchLimits { depth: Some(2), ..SearchLimits::default() });
        assert!(selected.is_some());
        assert!(legal.contains(&selected.unwrap()));
    }

    #[test]
    fn selector_respects_searchmoves() {
        let position = Position::startpos();
        let mut selector = SearchMoveSelector::new();
        let selected = selector.select_move(&position, &SearchLimits {
            search_moves: vec!["e2e4".to_string()],
            depth: Some(1),
            ..SearchLimits::default()
        });
        assert_eq!(position.display_uci_move(selected.unwrap()), "e2e4");
    }

    #[test]
    fn no_legal_move_returns_none() {
        let position = Position::from_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        let mut selector = SearchMoveSelector::new();
        assert!(selector.select_move(&position, &SearchLimits::default()).is_none());
    }
}

#[cfg(test)]
mod analysis_tests {
    use super::*;

    #[test]
    fn move_analysis_returns_an_alternative_and_nonnegative_loss() {
        let position = Position::startpos();
        let mut engine = SearchMoveSelector::new();
        let analysis = engine.analyze_move_loss(&position, "e2e4", 1)
            .expect("a legal opening move should be analyzable");
        assert!(!analysis.best_move.is_empty());
        assert!(analysis.centipawn_loss >= 0);
    }
}

#[cfg(test)]
mod evaluation_051_tests {
    use super::*;

    #[test]
    fn classical_evaluation_is_symmetric_in_start_position() {
        let board = Board::default();
        assert_eq!(evaluate_classical(&board), 0);
    }

    #[test]
    fn pawn_structure_evaluation_handles_passed_pawns() {
        let board: Board = "7k/8/8/4P3/8/8/8/K7 w - - 0 1".parse().unwrap();
        let score = evaluate_classical(&board);
        assert!(score > 0);
    }
}
