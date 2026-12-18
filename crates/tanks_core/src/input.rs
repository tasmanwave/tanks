//! Input intent helpers shared by the app and tests.

use crate::components::{Direction, TankInput};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputAction {
    Up,
    Down,
    Left,
    Right,
    Fire,
}

impl InputAction {
    pub const MOVEMENT: [InputAction; 4] = [
        InputAction::Up,
        InputAction::Down,
        InputAction::Left,
        InputAction::Right,
    ];
}

impl InputAction {
    pub fn direction(self) -> Option<Direction> {
        match self {
            InputAction::Up => Some(Direction::Up),
            InputAction::Down => Some(Direction::Down),
            InputAction::Left => Some(Direction::Left),
            InputAction::Right => Some(Direction::Right),
            InputAction::Fire => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            InputAction::Up => "Up",
            InputAction::Down => "Down",
            InputAction::Left => "Left",
            InputAction::Right => "Right",
            InputAction::Fire => "Fire",
        }
    }
}

/// A snapshot of held actions for one local player.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActionFrame {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub fire: bool,
}

impl ActionFrame {
    pub fn held(&self, action: InputAction) -> bool {
        match action {
            InputAction::Up => self.up,
            InputAction::Down => self.down,
            InputAction::Left => self.left,
            InputAction::Right => self.right,
            InputAction::Fire => self.fire,
        }
    }

    /// Resolves the latest direction, preferring the most recently pressed
    /// direction when multiple keys are held.
    pub fn resolve_direction(&self, last_pressed: Option<Direction>) -> Option<Direction> {
        let held: Vec<Direction> = [
            (self.up, Direction::Up),
            (self.down, Direction::Down),
            (self.left, Direction::Left),
            (self.right, Direction::Right),
        ]
        .into_iter()
        .filter_map(|(pressed, direction)| pressed.then_some(direction))
        .collect();
        if held.is_empty() {
            return None;
        }
        last_pressed
            .filter(|direction| held.contains(direction))
            .or_else(|| held.first().copied())
    }

    pub fn to_input(&self, last_pressed: Option<Direction>, shot_seq: u32) -> TankInput {
        TankInput {
            direction: self.resolve_direction(last_pressed),
            fire: self.fire,
            shot_seq,
        }
    }

    pub fn from_actions(mut pressed: impl FnMut(InputAction) -> bool) -> Self {
        Self {
            up: pressed(InputAction::Up),
            down: pressed(InputAction::Down),
            left: pressed(InputAction::Left),
            right: pressed(InputAction::Right),
            fire: pressed(InputAction::Fire),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_input_has_no_direction() {
        let frame = ActionFrame::default();
        assert_eq!(frame.resolve_direction(None), None);
    }

    #[test]
    fn last_pressed_direction_wins() {
        let frame = ActionFrame {
            up: true,
            left: true,
            ..Default::default()
        };
        assert_eq!(
            frame.resolve_direction(Some(Direction::Left)),
            Some(Direction::Left)
        );
        assert_eq!(frame.resolve_direction(None), Some(Direction::Up));
    }

    #[test]
    fn released_last_direction_falls_back() {
        let frame = ActionFrame {
            up: true,
            left: true,
            ..Default::default()
        };
        assert_eq!(
            frame.resolve_direction(Some(Direction::Down)),
            Some(Direction::Up)
        );
    }
}
