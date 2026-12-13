use std::env;
use std::fs;
use std::path::PathBuf;

use cozy_chess::{Board, Color, Piece};

const MAGIC: &[u8; 8] = b"EFNNUE01";
const INPUT_FEATURES: usize = 12 * 64;
const MAX_HIDDEN: usize = 256;

#[derive(Debug)]
pub struct NnueModel {
    hidden_size: usize,
    output_scale: i32,
    output_bias: i32,
    hidden_biases: Vec<i32>,
    weights: Vec<i8>,
    output_weights: Vec<i16>,
}

impl NnueModel {
    pub fn load_default() -> Result<Self, String> {
        let mut candidates = Vec::new();
        if let Ok(exe) = env::current_exe() {
            if let Some(parent) = exe.parent() {
                candidates.push(parent.join("model.bin"));
            }
        }
        if let Ok(current) = env::current_dir() {
            let cwd_model = current.join("model.bin");
            if !candidates.iter().any(|path| path == &cwd_model) {
                candidates.push(cwd_model);
            }
        }

        let mut errors = Vec::new();
        for path in candidates {
            if path.is_file() {
                return Self::load_file(&path).map_err(|error| {
                    format!("{}: {error}", path.display())
                });
            }
            errors.push(path.display().to_string());
        }
        Err(format!(
            "model.bin was not found. Checked: {}",
            errors.join("; ")
        ))
    }

    pub fn load_file(path: &std::path::Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|error| format!("could not read model: {error}"))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut cursor = 0usize;
        if take(bytes, &mut cursor, 8)? != MAGIC {
            return Err("invalid model magic; expected EFNNUE01".to_string());
        }
        let inputs = read_u16(bytes, &mut cursor)? as usize;
        let hidden_size = read_u16(bytes, &mut cursor)? as usize;
        let output_scale = read_i32(bytes, &mut cursor)?;
        let output_bias = read_i32(bytes, &mut cursor)?;

        if inputs != INPUT_FEATURES {
            return Err(format!(
                "unsupported input size {inputs}; expected {INPUT_FEATURES}"
            ));
        }
        if hidden_size == 0 || hidden_size > MAX_HIDDEN {
            return Err(format!("invalid hidden layer size: {hidden_size}"));
        }
        if output_scale <= 0 {
            return Err("model output scale must be positive".to_string());
        }

        let mut hidden_biases = Vec::with_capacity(hidden_size);
        for _ in 0..hidden_size {
            hidden_biases.push(read_i32(bytes, &mut cursor)?);
        }

        let weight_count = hidden_size
            .checked_mul(INPUT_FEATURES)
            .ok_or_else(|| "model weight dimensions overflow".to_string())?;
        let raw_weights = take(bytes, &mut cursor, weight_count)?;
        let weights = raw_weights.iter().map(|value| *value as i8).collect();

        let mut output_weights = Vec::with_capacity(hidden_size);
        for _ in 0..hidden_size {
            output_weights.push(read_i16(bytes, &mut cursor)?);
        }
        if cursor != bytes.len() {
            return Err(format!(
                "model has {} unexpected trailing bytes",
                bytes.len() - cursor
            ));
        }

        Ok(Self {
            hidden_size,
            output_scale,
            output_bias,
            hidden_biases,
            weights,
            output_weights,
        })
    }

    pub fn evaluate(&self, board: &Board) -> i32 {
        let mut hidden = self.hidden_biases.clone();

        for square in board.occupied().iter() {
            let Some(piece) = board.piece_on(square) else {
                continue;
            };
            let Some(color) = board.color_on(square) else {
                continue;
            };
            let color_index = if color == Color::White { 0 } else { 1 };
            let piece_index = piece_index(piece);
            let square_index = square.rank() as usize * 8 + square.file() as usize;
            let feature = (color_index * 6 + piece_index) * 64 + square_index;

            for (neuron, activation) in hidden.iter_mut().enumerate() {
                let weight = self.weights[neuron * INPUT_FEATURES + feature] as i32;
                *activation = activation.saturating_add(weight);
            }
        }

        let mut output = self.output_bias as i64;
        for (activation, weight) in hidden.iter().zip(self.output_weights.iter()) {
            let activated = (*activation).max(0) as i64;
            output = output.saturating_add(activated.saturating_mul(*weight as i64));
        }

        let white_score = (output / self.output_scale as i64)
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        if board.side_to_move() == Color::White {
            white_score
        } else {
            -white_score
        }
    }
}

fn piece_index(piece: Piece) -> usize {
    match piece {
        Piece::Pawn => 0,
        Piece::Knight => 1,
        Piece::Bishop => 2,
        Piece::Rook => 3,
        Piece::Queen => 4,
        Piece::King => 5,
    }
}

fn take<'a>(bytes: &'a [u8], cursor: &mut usize, count: usize) -> Result<&'a [u8], String> {
    let end = cursor
        .checked_add(count)
        .ok_or_else(|| "model file offset overflow".to_string())?;
    if end > bytes.len() {
        return Err("model file is truncated".to_string());
    }
    let result = &bytes[*cursor..end];
    *cursor = end;
    Ok(result)
}

fn read_u16(bytes: &[u8], cursor: &mut usize) -> Result<u16, String> {
    let raw = take(bytes, cursor, 2)?;
    Ok(u16::from_le_bytes([raw[0], raw[1]]))
}

fn read_i16(bytes: &[u8], cursor: &mut usize) -> Result<i16, String> {
    let raw = take(bytes, cursor, 2)?;
    Ok(i16::from_le_bytes([raw[0], raw[1]]))
}

fn read_i32(bytes: &[u8], cursor: &mut usize) -> Result<i32, String> {
    let raw = take(bytes, cursor, 4)?;
    Ok(i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_model_file_parses_and_scores_start_position_near_zero() {
        let model_bytes = include_bytes!("../../model.bin");
        let model = NnueModel::from_bytes(model_bytes).expect("starter model should parse");
        let board = Board::default();
        assert_eq!(model.evaluate(&board), 0);
    }
}
