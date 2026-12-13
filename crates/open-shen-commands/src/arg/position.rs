//! Positions: a player to go to, or three axes, each absolute or relative to the caller.

use std::fmt;

use open_shen_i18n::Locale;
use open_shen_types::Uid;
use serde::{Deserialize, Serialize};

use crate::arg::lookup::LookupKey;
use crate::arg::player::{self, is_decimal};
use crate::arg::{ArgType, ArgValue};
use crate::error::ErrorKind;
use crate::parse::{Fail, FailKind, State, Walk, argument};
use crate::reader::Word;
use crate::tree::NodeId;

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
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unresolved {
    NoPosition,
    Unread,
    OtherScene { scene: u32, current: u32 },
    TooFar,
    OtherWorld { uid: Uid },
    Offline { uid: Uid },
}

impl Unresolved {
    pub fn message(self, locale: Locale) -> String {
        match self {
            Self::NoPosition => locale.text("commands-unresolved-no-position"),
            Self::Unread => locale.text("commands-unresolved-unread"),
            Self::OtherScene { scene, current } => locale.format(
                "commands-unresolved-other-scene",
                &[("current", current.into()), ("scene", scene.into())],
            ),
            Self::TooFar => locale.text("commands-unresolved-too-far"),
            Self::OtherWorld { uid } => locale.format(
                "commands-unresolved-other-world",
                &[("uid", uid.to_string().into())],
            ),
            Self::Offline { uid } => locale.format(
                "commands-unresolved-offline",
                &[("uid", uid.to_string().into())],
            ),
        }
    }
}

impl fmt::Display for Unresolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Locale::EnUs))
    }
}

impl std::error::Error for Unresolved {}

impl<H> Walk<'_, H> {
    /// A player or `x y z`; a location may add a scene after `x y z` only.
    pub(crate) fn position(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        ty: &ArgType,
    ) -> Result<State, Fail> {
        let reading = self
            .read_position(state)
            .map_err(|(pos, kind)| Fail::specific(pos, state.node, kind, argument(name)))?;

        match reading {
            Reading::Player(uid) => {
                let next = self.take_position(state, id, name, Position::Player(uid));
                self.walk(next)
                    .map_err(|stopped| self.past_player(stopped, state, name, ty))
            }
            Reading::Axes(axes) if *ty == ArgType::Location => {
                self.location_axes(state, id, name, axes)
            }
            Reading::Axes(axes) => {
                let position = Position::Axes { axes, scene: None };
                self.walk(self.take_position(state, id, name, position))
            }
        }
    }

    /// Three words that all read as axes, else one word as a player; the error's word on a miss.
    pub(crate) fn read_position(&self, state: &State) -> Result<Reading, (usize, ErrorKind)> {
        let words = self.axis_words(state);
        if let [Some(x), Some(y), Some(z)] = words.iter().map(axis_of).collect::<Vec<_>>()[..] {
            return Ok(Reading::Axes([x, y, z]));
        }

        let Some(first) = words.first() else {
            return Err((state.pos, ErrorKind::Incomplete));
        };
        let meant_axes = (!first.quoted && first.text.starts_with('~')) || axis_of(first).is_some();
        // A uid alone is a player, never one coordinate of three.
        let lone_uid = words.len() == 1 && !first.quoted && is_decimal(&first.text);

        match player::one(first, self.cx.caller, self.cx.players) {
            Ok(uid) => Ok(Reading::Player(uid)),
            Err(kind) if !meant_axes || lone_uid => Err((state.pos, kind)),
            Err(_) => Err(self.not_axes(state)),
        }
    }

    /// Up to three words from `state`, those a position may read as `x y z`.
    fn axis_words(&self, state: &State) -> &[Word] {
        let rest = &self.words[state.pos..];

        &rest[..rest.len().min(AXES.len())]
    }

    /// Why the words meant as `x y z` are not: the first that is no axis, else too few of them.
    fn not_axes(&self, state: &State) -> (usize, ErrorKind) {
        let words = self.axis_words(state);
        match words.iter().position(|word| axis_of(word).is_none()) {
            Some(at) => {
                let got = words[at].text.as_str().into();
                (
                    state.pos + at,
                    ErrorKind::NotACoordinate { axis: AXES[at], got },
                )
            }
            None => (
                state.pos + words.len(),
                ErrorKind::ShortPosition { got: words.len() },
            ),
        }
    }

    /// `x y z`, then a scene when the next word reads as one, else none.
    fn location_axes(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        axes: [Axis; 3],
    ) -> Result<State, Fail> {
        let mut fails = Vec::new();
        let at = state.pos + AXES.len();
        if let Some(word) = self.words.get(at).filter(|word| !self.looks_named(word)) {
            match self.scene(word, state) {
                Ok(scene) => {
                    let position = Position::Axes { axes, scene: Some(scene) };
                    match self.walk(self.take_position(state, id, name, position)) {
                        Ok(done) => return Ok(done),
                        Err(fail) => fails.push(fail),
                    }
                }
                Err(kind) => fails.push(Fail::specific(at, state.node, kind, argument("scene"))),
            }
        }

        let position = Position::Axes { axes, scene: None };
        match self.walk(self.take_position(state, id, name, position)) {
            Ok(done) => Ok(done),
            Err(fail) => {
                fails.push(fail);
                Err(Fail::furthest(fails))
            }
        }
    }

    /// A scene id or name, through the same lookup a `scene` argument uses.
    pub(crate) fn scene(&self, word: &Word, state: &State) -> Result<u32, ErrorKind> {
        let scene = ArgType::lookup(LookupKey::Scene);

        match self.parse_value(&scene, "scene", word, state)? {
            ArgValue::Id(id) => Ok(id),
            _ => Err(ErrorKind::BadId {
                key: LookupKey::Scene,
                got: word.text.as_str().into(),
            }),
        }
    }

    /// The word past a player was nothing the tree takes: more axes, or a location's scene.
    fn past_player(&self, stopped: Fail, state: &State, name: &str, ty: &ArgType) -> Fail {
        let at = state.pos + 1;
        let unread = matches!(stopped.kind, FailKind::Weak(_)) && stopped.pos == at;
        let Some(word) = self.words.get(at).filter(|_| unread) else {
            return stopped;
        };

        if axis_of(&self.words[state.pos]).is_some() && axis_of(word).is_some() {
            let (pos, kind) = self.not_axes(state);
            return Fail::specific(pos, state.node, kind, argument(name));
        }
        if *ty != ArgType::Location {
            return stopped;
        }

        let kind = ErrorKind::SceneAfterPlayer { got: word.text.as_str().into() };
        Fail::specific(at, stopped.node, kind, argument("scene"))
    }

    /// On the position's node, past the one, three or four words `position` was read from.
    pub(crate) fn take_position(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        position: Position,
    ) -> State {
        let words = match &position {
            Position::Player(_) => 1,
            Position::Axes { scene, .. } => AXES.len() + usize::from(scene.is_some()),
        };

        let mut next = state.enter(id, state.pos + words);
        let value = ArgValue::Position(position);
        value.canonical(&mut next.canonical);
        next.args.insert(name, value);

        next
    }
}

/// A quoted word is text, as the `Player` type and completion read it, never an axis.
pub(crate) fn axis_of(word: &Word) -> Option<Axis> {
    match word.quoted {
        true => None,
        false => Axis::parse(&word.text),
    }
}

/// What a position slot's words read as, before a location looks for its scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reading {
    Player(Uid),
    Axes([Axis; 3]),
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
    fn a_player_outside_the_callers_world_is_pointed_at_the_player_form() {
        let refused = Unresolved::OtherWorld { uid: Uid(100_000_002) };

        assert_eq!(
            refused.to_string(),
            "Player 100000002 is not in your world, so ~ cannot place them. Use tp @100000002 @s \
             to bring them to you."
        );
    }

    #[test]
    fn an_offline_player_is_told_offline_rather_than_pointed_at_the_player_form() {
        let refused = Unresolved::Offline { uid: Uid(100_000_002) };

        assert_eq!(
            refused.to_string(),
            "Player 100000002 is offline. This command needs an online player."
        );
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
