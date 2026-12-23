//! `Args`: a parsed line's values by argument name, read with `?` and never a panic.

use open_shen_i18n::Locale;
use open_shen_types::Uid;
use serde::{Deserialize, Serialize};

use crate::arg::ArgValue;
use crate::arg::player::Caller;
use crate::arg::position::{Origin, Position, Unresolved};
use crate::error::Failure;

/// A handler that panics takes its whole world down, so every getter returns a `Failure`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Args {
    values: Vec<(Box<str>, ArgValue)>,
    literals: Vec<Box<str>>,
    /// The caller's locale, which every handler kind writes its reply in.
    #[serde(skip)]
    locale: Locale,
    /// Skipped too: a routed line's target game sets it again from the request.
    #[serde(skip)]
    caller: Caller,
}

impl Args {
    pub fn locale(&self) -> Locale {
        self.locale
    }

    pub fn with_locale(self, locale: Locale) -> Self {
        Self { locale, ..self }
    }

    pub fn caller(&self) -> Caller {
        self.caller
    }

    pub fn with_caller(self, caller: Caller) -> Self {
        Self { caller, ..self }
    }

    pub(crate) fn insert(&mut self, name: &str, value: ArgValue) {
        self.values.push((name.into(), value));
    }

    pub(crate) fn insert_literal(&mut self, name: &str) {
        self.literals.push(name.into());
    }

    pub fn get(&self, name: &str) -> Option<&ArgValue> {
        self.values
            .iter()
            .find(|(held, _)| held.as_ref() == name)
            .map(|(_, value)| value)
    }

    /// Whether the line gave `name`, as a value or as a literal on its path.
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some() || self.literals.iter().any(|held| held.as_ref() == name)
    }

    pub fn i64(&self, name: &str) -> Result<i64, Failure> {
        match self.value(name)? {
            ArgValue::Int(value) => Ok(*value),
            _ => Err(self.mistyped(name, "commands-argument-as-int")),
        }
    }

    pub fn u32(&self, name: &str) -> Result<u32, Failure> {
        u32::try_from(self.i64(name)?).map_err(|_| self.mistyped(name, "commands-argument-as-u32"))
    }

    /// `default` when the line left the optional `name` out.
    pub fn u32_or(&self, name: &str, default: u32) -> Result<u32, Failure> {
        self.or(name, default, Self::u32)
    }

    pub fn i64_or(&self, name: &str, default: i64) -> Result<i64, Failure> {
        self.or(name, default, Self::i64)
    }

    pub fn f32_or(&self, name: &str, default: f32) -> Result<f32, Failure> {
        self.or(name, default, Self::f32)
    }

    pub fn id_or(&self, name: &str, default: u32) -> Result<u32, Failure> {
        self.or(name, default, Self::id)
    }

    pub fn str_or<'a>(&'a self, name: &str, default: &'a str) -> Result<&'a str, Failure> {
        self.or(name, default, Self::str)
    }

    fn or<'a, T>(
        &'a self,
        name: &str,
        default: T,
        read: fn(&'a Self, &str) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        match self.get(name) {
            Some(_) => read(self, name),
            None => Ok(default),
        }
    }

    pub fn f32(&self, name: &str) -> Result<f32, Failure> {
        match self.value(name)? {
            ArgValue::Float(value) => Ok(*value),
            _ => Err(self.mistyped(name, "commands-argument-as-float")),
        }
    }

    pub fn id(&self, name: &str) -> Result<u32, Failure> {
        match self.value(name)? {
            ArgValue::Id(id) => Ok(*id),
            _ => Err(self.mistyped(name, "commands-argument-as-id")),
        }
    }

    /// The ids of a repeated lookup.
    pub fn ids(&self, name: &str) -> Result<Vec<u32>, Failure> {
        self.list(name)?
            .iter()
            .map(|value| match value {
                ArgValue::Id(id) => Ok(*id),
                _ => Err(self.mistyped(name, "commands-argument-as-ids")),
            })
            .collect()
    }

    /// A word, a choice's name or the greedy text.
    pub fn str(&self, name: &str) -> Result<&str, Failure> {
        match self.value(name)? {
            ArgValue::Word(text) | ArgValue::Choice(text) | ArgValue::Text(text) => Ok(text),
            _ => Err(self.mistyped(name, "commands-argument-as-text")),
        }
    }

    /// The words of a repeated word or choice; an optional one left out has none.
    pub fn strs(&self, name: &str) -> Result<Vec<&str>, Failure> {
        let Some(_) = self.get(name) else {
            return Ok(Vec::new());
        };

        self.list(name)?
            .iter()
            .map(|value| match value {
                ArgValue::Word(text) | ArgValue::Choice(text) => Ok(text.as_ref()),
                _ => Err(self.mistyped(name, "commands-argument-as-words")),
            })
            .collect()
    }

    /// The numbers of a repeated int; an optional one left out has none.
    pub fn u32s(&self, name: &str) -> Result<Vec<u32>, Failure> {
        let Some(_) = self.get(name) else {
            return Ok(Vec::new());
        };

        self.list(name)?
            .iter()
            .map(|value| match value {
                ArgValue::Int(value) => u32::try_from(*value).ok(),
                _ => None,
            })
            .collect::<Option<_>>()
            .ok_or_else(|| self.mistyped(name, "commands-argument-as-u32"))
    }

    pub fn position(&self, name: &str) -> Result<&Position, Failure> {
        match self.value(name)? {
            ArgValue::Position(position) => Ok(position),
            _ => Err(self.mistyped(name, "commands-argument-as-position")),
        }
    }

    /// The players the line's positions name, who need `.others` like the target does.
    pub fn destinations(&self) -> Vec<Uid> {
        self.values
            .iter()
            .filter_map(|(_, value)| match value {
                ArgValue::Position(Position::Player(uid)) => Some(*uid),
                _ => None,
            })
            .collect()
    }

    pub fn holds_relative(&self) -> bool {
        let relative = |value: &ArgValue| matches!(value, ArgValue::Position(position) if position.is_relative());

        self.values.iter().any(|(_, value)| relative(value))
    }

    /// Adds `origin` to every relative axis; it's `None` for an operator or an unread position.
    pub fn resolve_positions(
        &mut self,
        caller: Caller,
        origin: Option<&Origin>,
    ) -> Result<(), Unresolved> {
        for (_, value) in &mut self.values {
            let ArgValue::Position(position) = value else {
                continue;
            };
            if !position.is_relative() {
                continue;
            }

            let origin = origin.ok_or(match caller {
                Caller::Operator => Unresolved::NoPosition,
                Caller::Player(_) => Unresolved::Unread,
            })?;
            *position = position.resolve(origin)?;
        }

        Ok(())
    }

    fn list(&self, name: &str) -> Result<&[ArgValue], Failure> {
        match self.value(name)? {
            ArgValue::List(values) => Ok(values),
            _ => Err(self.mistyped(name, "commands-argument-as-list")),
        }
    }

    fn value(&self, name: &str) -> Result<&ArgValue, Failure> {
        self.get(name).ok_or_else(|| {
            let args = [("name", name.to_owned().into())];
            Failure::internal(self.locale.format("commands-argument-missing", &args))
        })
    }

    /// `wanted` names one of the `commands-argument-as-*` messages.
    fn mistyped(&self, name: &str, wanted: &str) -> Failure {
        let args = [
            ("name", name.to_owned().into()),
            ("wanted", self.locale.text(wanted).into()),
        ];

        Failure::internal(self.locale.format("commands-argument-mistyped", &args))
    }
}

/// Values by name, so a handler test in another crate can build what a parse would.
impl<'a> FromIterator<(&'a str, ArgValue)> for Args {
    fn from_iter<I: IntoIterator<Item = (&'a str, ArgValue)>>(values: I) -> Self {
        let mut args = Self::default();
        for (name, value) in values {
            args.insert(name, value);
        }

        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arg::position::Axis;
    use crate::error::FailureKind;

    fn args() -> Args {
        let mut args = Args::default();
        args.insert("count", ArgValue::Int(10));
        args.insert("item", ArgValue::Id(202));
        args.insert(
            "avatars",
            ArgValue::List(vec![ArgValue::Id(1), ArgValue::Id(2)]),
        );
        args.insert("title", ArgValue::Word("Hi".into()));
        args.insert("negative", ArgValue::Int(-1));
        args.insert_literal("force");
        args
    }

    #[test]
    fn values_read_back_by_name() {
        let args = args();

        assert_eq!(args.u32("count"), Ok(10));
        assert_eq!(args.id("item"), Ok(202));
        assert_eq!(args.ids("avatars"), Ok(vec![1, 2]));
        assert_eq!(args.str("title"), Ok("Hi"));
        assert!(args.has("force"));
        assert!(!args.has("json"));
    }

    #[test]
    fn args_survive_json_with_their_literals() {
        let args = args();

        let json = serde_json::to_value(&args).unwrap();

        assert_eq!(
            json["values"][0],
            serde_json::json!(["count", { "int": 10 }])
        );
        assert_eq!(json["literals"], serde_json::json!(["force"]));
        assert_eq!(serde_json::from_value::<Args>(json).unwrap(), args);
    }

    #[test]
    fn an_empty_json_object_reads_as_no_args() {
        let args: Args = serde_json::from_str("{}").unwrap();

        assert_eq!(args, Args::default());
    }

    #[test]
    fn a_missing_optional_takes_its_default() {
        let args = args();

        assert_eq!(args.u32_or("level", 1), Ok(1));
        assert_eq!(args.u32_or("count", 1), Ok(10));
        assert_eq!(args.i64_or("negative", 0), Ok(-1));
        assert_eq!(args.f32_or("scale", 1.5), Ok(1.5));
        assert_eq!(args.id_or("item", 0), Ok(202));
        assert_eq!(args.str_or("body", "none"), Ok("none"));
        assert_eq!(args.strs("words"), Ok(Vec::new()));
    }

    #[test]
    fn an_optional_given_with_the_wrong_type_still_fails() {
        assert_eq!(
            args().id_or("title", 0).unwrap_err().kind,
            FailureKind::Internal
        );
    }

    #[test]
    fn args_collect_from_names_and_values() {
        let args: Args = [("item", ArgValue::Id(202)), ("count", ArgValue::Int(3))]
            .into_iter()
            .collect();

        assert_eq!(args.id("item"), Ok(202));
        assert_eq!(args.u32("count"), Ok(3));
    }

    fn relative() -> Position {
        let axes = [
            Axis::Relative(0.0),
            Axis::Relative(10.0),
            Axis::Absolute(5.0),
        ];
        Position::Axes { axes, scene: None }
    }

    fn with_positions() -> Args {
        let located = Position::Axes { axes: [Axis::Absolute(1.0); 3], scene: Some(3) };
        [
            ("to", ArgValue::Position(relative())),
            ("near", ArgValue::Position(Position::Player(Uid(7)))),
            ("at", ArgValue::Position(located)),
        ]
        .into_iter()
        .collect()
    }

    #[test]
    fn destinations_are_the_players_positions_name() {
        assert_eq!(with_positions().destinations(), [Uid(7)]);
        assert!(args().destinations().is_empty());
    }

    #[test]
    fn positions_survive_json() {
        let args = with_positions();

        let json = serde_json::to_string(&args).unwrap();

        assert_eq!(serde_json::from_str::<Args>(&json).unwrap(), args);
    }

    #[test]
    fn relative_positions_resolve_against_the_callers_origin() {
        let mut args = with_positions();
        let origin = Origin { scene: 3, pos: [100.0, 50.0, 0.0] };

        args.resolve_positions(Caller::Player(Uid(1)), Some(&origin))
            .unwrap();

        let resolved = Position::Axes {
            axes: [100.0, 60.0, 5.0].map(Axis::Absolute),
            scene: Some(3),
        };
        assert_eq!(args.position("to"), Ok(&resolved));
        assert_eq!(args.position("near"), Ok(&Position::Player(Uid(7))));
    }

    #[test]
    fn a_relative_position_without_an_origin_says_whose_is_missing() {
        let mut from_console = with_positions();
        let mut from_player = with_positions();

        let console = from_console.resolve_positions(Caller::Operator, None);
        let player = from_player.resolve_positions(Caller::Player(Uid(1)), None);

        assert_eq!(console, Err(Unresolved::NoPosition));
        assert_eq!(player, Err(Unresolved::Unread));
        assert_eq!(
            console.unwrap_err().to_string(),
            "A position with ~ starts from your own, and the console, the CLI and the admin API \
             have none. Type the position as X Y Z."
        );
    }

    #[test]
    fn absolute_positions_need_no_origin() {
        let mut args: Args = [("at", ArgValue::Position(Position::Player(Uid(7))))]
            .into_iter()
            .collect();

        assert_eq!(args.resolve_positions(Caller::Operator, None), Ok(()));
    }

    #[test]
    fn a_missing_or_mistyped_name_is_an_internal_failure_not_a_panic() {
        let args = args();
        let failures = [
            args.u32("missing").unwrap_err(),
            args.id("count").unwrap_err(),
            args.u32("negative").unwrap_err(),
            args.f32("item").unwrap_err(),
            args.ids("title").unwrap_err(),
            args.str("avatars").unwrap_err(),
            args.strs("avatars").unwrap_err(),
            args.position("item").unwrap_err(),
        ];

        for failure in failures {
            assert_eq!(failure.kind, FailureKind::Internal, "{failure}");
        }
    }
}
