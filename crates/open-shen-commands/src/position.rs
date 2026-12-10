//! Positions: a player to go to, or three axes, each absolute or relative to the caller.

use open_shen_types::Uid;
use serde::{Deserialize, Serialize};

/// The axis names, in the order a position types them.
pub(crate) const AXES: [&str; 3] = ["x", "y", "z"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Absolute(f32),
    /// Added to the caller's own coordinate on this axis.
    Relative(f32),
}

impl Axis {
    /// `~`, `~<float>` such as `~-5`, or a finite float.
    pub fn parse(text: &str) -> Option<Self> {
        let (offset, wrap): (&str, fn(f32) -> Self) = match text.strip_prefix('~') {
            Some("") => return Some(Self::Relative(0.0)),
            Some(offset) => (offset, Self::Relative),
            None => (text, Self::Absolute),
        };

        let value = offset
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())?;

        Some(wrap(value))
    }

    /// The word that parses back to this axis: `~`, `~-5` or `1.5`.
    fn canonical(self) -> String {
        match self {
            Self::Absolute(value) => value.to_string(),
            Self::Relative(0.0) => "~".to_owned(),
            Self::Relative(offset) => format!("~{offset}"),
        }
    }

    /// Absolute on its own, relative added to `origin`; `None` past the float range.
    fn resolve(self, origin: f32) -> Option<f32> {
        match self {
            Self::Absolute(value) => Some(value),
            Self::Relative(offset) => Some(origin + offset).filter(|value| value.is_finite()),
        }
    }

    fn is_relative(self) -> bool {
        matches!(self, Self::Relative(_))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    /// Where this player stands; `@s` is already the caller's uid.
    Player(Uid),
    /// `scene` only ever follows three axes, and only in a location.
    Axes { axes: [Axis; 3], scene: Option<u32> },
}

impl Position {
    pub fn is_relative(&self) -> bool {
        match self {
            Self::Player(_) => false,
            Self::Axes { axes, .. } => axes.iter().any(|axis| axis.is_relative()),
        }
    }

    /// The three coordinates; `None` for a player, or while an axis is still relative.
    pub fn absolute(&self) -> Option<[f32; 3]> {
        let Self::Axes { axes, .. } = self else {
            return None;
        };

        let mut coordinates = [0.0; 3];
        for (coordinate, axis) in coordinates.iter_mut().zip(axes) {
            let Axis::Absolute(value) = axis else {
                return None;
            };
            *coordinate = *value;
        }

        Some(coordinates)
    }

    /// Every relative axis added to `origin`, whose scene the position then names.
    pub fn resolve(&self, origin: &Origin) -> Result<Self, Unresolved> {
        let Self::Axes { axes, scene } = self else {
            return Ok(self.clone());
        };
        if !self.is_relative() {
            return Ok(self.clone());
        }

        if let Some(scene) = *scene
            && scene != origin.scene
        {
            return Err(Unresolved::OtherScene { scene, current: origin.scene });
        }

        let mut resolved = *axes;
        for (axis, from) in resolved.iter_mut().zip(origin.pos) {
            *axis = Axis::Absolute(axis.resolve(from).ok_or(Unresolved::TooFar)?);
        }

        Ok(Self::Axes { axes: resolved, scene: Some(origin.scene) })
    }

    /// `@<uid>`, or the three axes and the scene id when there is one.
    pub(crate) fn canonical(&self, out: &mut Vec<String>) {
        match self {
            Self::Player(uid) => out.push(format!("@{uid}")),
            Self::Axes { axes, scene } => {
                out.extend(axes.iter().map(|axis| axis.canonical()));
                out.extend(scene.map(|scene| scene.to_string()));
            }
        }
    }
}

/// Where the caller stands, read on their own game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Origin {
    pub scene: u32,
    pub pos: [f32; 3],
}

/// Why a relative position could not be made absolute.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum Unresolved {
    #[error(
        "A position with ~ starts from your own, and the console, the CLI and the admin API have \
         none. Type the position as X Y Z."
    )]
    NoPosition,
    #[error("Your position could not be read for ~. Type the position as X Y Z.")]
    Unread,
    #[error(
        "A position with ~ is read in your scene {current}, so it cannot name scene {scene}. \
         Leave the scene out, or type the position as X Y Z."
    )]
    OtherScene { scene: u32, current: u32 },
    #[error("A coordinate with ~ goes past the largest value a coordinate can hold.")]
    TooFar,
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: Origin = Origin { scene: 3, pos: [100.0, 200.0, -50.0] };

    fn axes(axes: [Axis; 3], scene: Option<u32>) -> Position {
        Position::Axes { axes, scene }
    }

    #[test]
    fn an_axis_reads_a_finite_float_a_bare_tilde_or_a_tilde_offset() {
        let cases = [
            ("12.5", Axis::Absolute(12.5)),
            ("-3", Axis::Absolute(-3.0)),
            ("2e3", Axis::Absolute(2000.0)),
            ("~", Axis::Relative(0.0)),
            ("~-5", Axis::Relative(-5.0)),
            ("~0.25", Axis::Relative(0.25)),
        ];

        for (text, axis) in cases {
            assert_eq!(Axis::parse(text), Some(axis), "{text}");
        }
    }

    #[test]
    fn an_axis_refuses_infinity_nan_and_a_tilde_before_no_number() {
        for text in [
            "", "inf", "-inf", "NaN", "~inf", "~NaN", "~abc", "~~", "5~", "abc",
        ] {
            assert_eq!(Axis::parse(text), None, "{text}");
        }
    }

    #[test]
    fn an_axis_reads_back_from_its_canonical_word() {
        let cases = [
            (Axis::Relative(0.0), "~"),
            (Axis::Relative(-5.0), "~-5"),
            (Axis::Absolute(1.5), "1.5"),
            (Axis::Absolute(1e30), "1000000000000000000000000000000"),
        ];

        for (axis, word) in cases {
            assert_eq!(axis.canonical(), word);
            assert_eq!(Axis::parse(word), Some(axis), "{word}");
        }
    }

    #[test]
    fn a_position_writes_a_player_as_its_uid_and_axes_with_their_scene() {
        let mut player = Vec::new();
        Position::Player(Uid(100_000_002)).canonical(&mut player);
        let mut located = Vec::new();
        let relative = [
            Axis::Relative(0.0),
            Axis::Absolute(200.0),
            Axis::Relative(-5.0),
        ];
        axes(relative, Some(3)).canonical(&mut located);

        assert_eq!(player, ["@100000002"]);
        assert_eq!(located, ["~", "200", "~-5", "3"]);
    }

    #[test]
    fn relative_axes_add_to_the_origin_and_take_its_scene() {
        let mixed = axes(
            [
                Axis::Relative(0.0),
                Axis::Relative(10.0),
                Axis::Absolute(7.0),
            ],
            None,
        );

        let resolved = mixed.resolve(&ORIGIN).unwrap();

        let absolute = [
            Axis::Absolute(100.0),
            Axis::Absolute(210.0),
            Axis::Absolute(7.0),
        ];
        assert_eq!(resolved, axes(absolute, Some(3)));
        assert_eq!(resolved.absolute(), Some([100.0, 210.0, 7.0]));
        assert!(!resolved.is_relative());
    }

    #[test]
    fn a_relative_position_may_name_only_the_callers_scene() {
        let relative = [Axis::Relative(0.0); 3];

        assert_eq!(
            axes(relative, Some(5)).resolve(&ORIGIN),
            Err(Unresolved::OtherScene { scene: 5, current: 3 })
        );
        assert_eq!(
            axes(relative, Some(3)).resolve(&ORIGIN),
            Ok(axes([100.0, 200.0, -50.0].map(Axis::Absolute), Some(3)))
        );
    }

    #[test]
    fn an_absolute_position_resolves_to_itself_in_any_scene() {
        let absolute = axes([1.0, 2.0, 3.0].map(Axis::Absolute), Some(5));
        let player = Position::Player(Uid(7));

        assert_eq!(absolute.resolve(&ORIGIN), Ok(absolute.clone()));
        assert_eq!(player.resolve(&ORIGIN), Ok(player.clone()));
        assert_eq!(player.absolute(), None);
    }

    #[test]
    fn an_offset_past_the_float_range_is_refused() {
        let far = axes(
            [
                Axis::Relative(f32::MAX),
                Axis::Absolute(0.0),
                Axis::Absolute(0.0),
            ],
            None,
        );
        let at_the_edge = Origin { pos: [f32::MAX, 0.0, 0.0], ..ORIGIN };

        assert_eq!(far.resolve(&at_the_edge), Err(Unresolved::TooFar));
    }

    #[test]
    fn a_relative_position_has_no_absolute_coordinates_yet() {
        let relative = axes(
            [
                Axis::Relative(1.0),
                Axis::Absolute(0.0),
                Axis::Absolute(0.0),
            ],
            None,
        );

        assert_eq!(relative.absolute(), None);
    }
}
