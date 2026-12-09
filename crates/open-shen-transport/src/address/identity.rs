use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::address::subject::{SubjectError, is_word};

/// The 44 bits above hold start milliseconds, which run out in the year 2527.
const INCARNATION_RANDOM_BITS: u32 = 20;

/// Lowercase token naming a region.
///
/// `global` is reserved for sdk and dispatch.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Region(Arc<str>);

impl Region {
    pub const MAX_LEN: usize = 32;

    pub fn new(name: &str) -> Result<Self, SubjectError> {
        if name == "global" {
            return Err(SubjectError::ReservedRegion);
        }
        if name.len() > Self::MAX_LEN || !is_word(name) {
            return Err(SubjectError::BadToken(name.to_owned()));
        }

        Ok(Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Global,
    Region(Region),
}

impl Scope {
    /// The subject's first token.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Global => "global",
            Self::Region(region) => region.as_str(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ServiceKind {
    Sdk = 1,
    Dispatch = 2,
    Gate = 3,
    Node = 4,
    Game = 5,
    Dbgate = 6,
    Multi = 7,
    Admin = 8,
}

impl ServiceKind {
    pub const ALL: [Self; 8] = [
        Self::Sdk,
        Self::Dispatch,
        Self::Gate,
        Self::Node,
        Self::Game,
        Self::Dbgate,
        Self::Multi,
        Self::Admin,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sdk => "sdk",
            Self::Dispatch => "dispatch",
            Self::Gate => "gate",
            Self::Node => "node",
            Self::Game => "game",
            Self::Dbgate => "dbgate",
            Self::Multi => "multi",
            Self::Admin => "admin",
        }
    }

    pub const fn is_global(self) -> bool {
        matches!(self, Self::Sdk | Self::Dispatch)
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.label() == label)
    }

    pub fn from_u8(value: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u8 == value)
    }
}

/// Unique per (scope, kind).
///
/// Taken from config `server.id`, never 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ServerId(NonZeroU32);

impl ServerId {
    pub const fn new(value: u32) -> Option<Self> {
        match NonZeroU32::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// New per process start, so a restart under the same `ServerId` is told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Incarnation(NonZeroU64);

impl Incarnation {
    /// Start time in milliseconds above 20 random bits, so a later process compares higher.
    pub fn random() -> Self {
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
        let start_ms = since_epoch.map_or(0, |since| since.as_millis() as u64);

        Self::from_parts(start_ms, rand::random())
    }

    fn from_parts(start_ms: u64, random: u32) -> Self {
        let random = u64::from(random) & ((1 << INCARNATION_RANDOM_BITS) - 1);
        let value = start_ms << INCARNATION_RANDOM_BITS | random;

        Self(NonZeroU64::new(value).unwrap_or(NonZeroU64::MIN))
    }

    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    pub scope: Scope,
    pub kind: ServiceKind,
    pub id: ServerId,
    pub incarnation: Incarnation,
}

impl Identity {
    /// Fails when `scope` is `Global` for a regional kind or a region for a global kind.
    pub fn new(scope: Scope, kind: ServiceKind, id: ServerId) -> Result<Self, IdentityError> {
        check_kind_scope(&scope, kind)?;
        Ok(Self {
            scope,
            kind,
            id,
            incarnation: Incarnation::random(),
        })
    }
}

pub(crate) fn check_kind_scope(scope: &Scope, kind: ServiceKind) -> Result<(), IdentityError> {
    match (scope, kind.is_global()) {
        (Scope::Region(_), true) => Err(IdentityError::GlobalKindInRegion(kind)),
        (Scope::Global, false) => Err(IdentityError::RegionalKindWithoutRegion(kind)),
        _ => Ok(()),
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdentityError {
    #[error("{0:?} is global and takes no region")]
    GlobalKindInRegion(ServiceKind),
    #[error("{0:?} belongs to a region")]
    RegionalKindWithoutRegion(ServiceKind),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev() -> Scope {
        Scope::Region(Region::new("dev").unwrap())
    }

    fn id(value: u32) -> ServerId {
        ServerId::new(value).unwrap()
    }

    #[test]
    fn service_kind_labels_and_discriminants_round_trip() {
        let labels = ServiceKind::ALL.map(ServiceKind::label);
        assert_eq!(
            labels,
            [
                "sdk", "dispatch", "gate", "node", "game", "dbgate", "multi", "admin"
            ]
        );
        for (index, kind) in ServiceKind::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, index + 1);
            assert_eq!(ServiceKind::from_u8(kind as u8), Some(kind));
            assert_eq!(ServiceKind::from_label(kind.label()), Some(kind));
        }

        assert_eq!(ServiceKind::from_u8(0), None);
        assert_eq!(ServiceKind::from_u8(9), None);
        assert_eq!(ServiceKind::from_label("Game"), None);
        let global: Vec<_> = ServiceKind::ALL
            .into_iter()
            .filter(|kind| kind.is_global())
            .collect();
        assert_eq!(global, [ServiceKind::Sdk, ServiceKind::Dispatch]);
    }

    #[test]
    fn region_named_global_is_reserved() {
        assert_eq!(Region::new("global"), Err(SubjectError::ReservedRegion));
        assert_eq!(Region::new("dev").unwrap().as_str(), "dev");
        assert_eq!(Region::new("eu_2").unwrap().as_str(), "eu_2");
    }

    #[test]
    fn region_is_a_lowercase_token_of_at_most_32_bytes() {
        assert!(Region::new(&"r".repeat(32)).is_ok());
        for bad in ["", "Dev", "2eu", "_eu", "e.u", "e-u", &"r".repeat(33)] {
            assert_eq!(
                Region::new(bad),
                Err(SubjectError::BadToken(bad.to_owned())),
                "{bad}"
            );
        }
    }

    #[test]
    fn server_id_zero_is_rejected() {
        assert_eq!(ServerId::new(0), None);
        assert_eq!(ServerId::new(7).map(ServerId::get), Some(7));
    }

    #[test]
    fn incarnation_zero_is_rejected() {
        assert_eq!(Incarnation::new(0), None);
        assert_eq!(
            Incarnation::new(u64::MAX).map(Incarnation::get),
            Some(u64::MAX)
        );
    }

    #[test]
    fn a_later_start_has_the_higher_incarnation_whatever_its_random_bits() {
        let start_ms = 1_763_300_000_000;
        let earlier = Incarnation::from_parts(start_ms, u32::MAX);
        let later = Incarnation::from_parts(start_ms + 1, 0);
        assert!(later > earlier);
    }

    #[test]
    fn the_start_time_sits_above_twenty_random_bits() {
        let year_2500_ms = 16_725_225_600_000;
        let incarnation = Incarnation::from_parts(year_2500_ms, 0xabc_dead);
        assert_eq!(incarnation.get() >> 20, year_2500_ms);
        assert_eq!(incarnation.get() & 0xf_ffff, 0xc_dead);
    }

    #[test]
    fn an_incarnation_is_never_zero_even_on_a_clock_before_1970() {
        assert_eq!(Incarnation::from_parts(0, 0).get(), 1);
    }

    #[test]
    fn identity_rejects_a_scope_that_does_not_match_its_kind() {
        assert_eq!(
            Identity::new(dev(), ServiceKind::Sdk, id(1)),
            Err(IdentityError::GlobalKindInRegion(ServiceKind::Sdk))
        );
        assert_eq!(
            Identity::new(Scope::Global, ServiceKind::Game, id(1)),
            Err(IdentityError::RegionalKindWithoutRegion(ServiceKind::Game))
        );
        let game = Identity::new(dev(), ServiceKind::Game, id(3)).unwrap();
        assert_eq!(
            (game.scope, game.kind, game.id),
            (dev(), ServiceKind::Game, id(3))
        );
        assert!(Identity::new(Scope::Global, ServiceKind::Dispatch, id(1)).is_ok());
    }
}
