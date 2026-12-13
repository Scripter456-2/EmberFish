#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveQuality {
    Brilliant,
    Amazing,
    Good,
    Inaccuracy,
    Error,
    Blunder,
}

impl MoveQuality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Brilliant => "Brilliant",
            Self::Amazing => "Amazing",
            Self::Good => "Good",
            Self::Inaccuracy => "Inaccuracy",
            Self::Error => "Error",
            Self::Blunder => "Blunder",
        }
    }
}

pub fn classify_move_quality(
    centipawn_loss: i32,
    is_sound_sacrifice: bool,
    is_forcing_move: bool,
) -> MoveQuality {
    let loss = centipawn_loss.max(0);

    if loss >= 300 {
        MoveQuality::Blunder
    } else if loss >= 150 {
        MoveQuality::Error
    } else if loss >= 80 {
        MoveQuality::Inaccuracy
    } else if is_sound_sacrifice && loss <= 25 {
        MoveQuality::Brilliant
    } else if is_forcing_move && loss <= 15 {
        MoveQuality::Amazing
    } else {
        MoveQuality::Good
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_large_search_losses() {
        assert_eq!(classify_move_quality(350, false, false), MoveQuality::Blunder);
        assert_eq!(classify_move_quality(180, false, false), MoveQuality::Error);
        assert_eq!(classify_move_quality(95, false, false), MoveQuality::Inaccuracy);
        assert_eq!(classify_move_quality(40, false, false), MoveQuality::Good);
    }

    #[test]
    fn tactical_labels_need_low_loss() {
        assert_eq!(classify_move_quality(10, false, true), MoveQuality::Amazing);
        assert_eq!(classify_move_quality(20, true, false), MoveQuality::Brilliant);
        assert_eq!(classify_move_quality(40, true, false), MoveQuality::Good);
    }
}
