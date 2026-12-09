macro_rules! id {
    ($(#[$meta:meta])* $name:ident($inner:ty)) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        #[cfg_attr(feature = "serde", serde(transparent))]
        pub struct $name(pub $inner);

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }

        impl From<$inner> for $name {
            fn from(value: $inner) -> Self {
                Self(value)
            }
        }

        impl From<$name> for $inner {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

// Keep in sync with `shared_prefix` in open-shen-protobuf-compiler.
/// `PROP_` for `PROP_NONE` and `PROP_LEVEL`; empty for one name or if stripping empties one.
pub fn shared_prefix<'a>(names: &[&'a str]) -> &'a str {
    let [first, rest @ ..] = names else {
        return "";
    };
    if rest.is_empty() {
        return "";
    }

    let common = rest.iter().fold(first.len(), |len, name| {
        let pairs = first.bytes().zip(name.bytes()).take(len);
        pairs.take_while(|(a, b)| a == b).count()
    });
    let end = first.as_bytes()[..common]
        .iter()
        .rposition(|&byte| byte == b'_')
        .map_or(0, |at| at + 1);
    if names.iter().any(|name| name.len() == end) {
        return "";
    }

    &first[..end]
}

/// One table per enum keeps the variant, the client's code and the excel string in agreement.
macro_rules! code_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident: $code:ty {
            $zero:ident = 0 => $zero_name:literal,
            $($variant:ident = $value:literal => $excel:literal,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum $name {
            #[default]
            $zero,
            $($variant,)*
            /// Unrecognised string. Encodes as the zero code, which the client ignores.
            Unknown,
        }

        impl $name {
            /// Known variants, in code order.
            pub const ALL: &'static [Self] = &[Self::$zero, $(Self::$variant),*];

            pub const fn code(self) -> $code {
                match self {
                    Self::$zero | Self::Unknown => 0,
                    $(Self::$variant => $value,)*
                }
            }

            /// Never returns `Unknown`.
            pub const fn from_code(code: $code) -> Option<Self> {
                match code {
                    0 => Some(Self::$zero),
                    $($value => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub const fn excel_name(self) -> &'static str {
                match self {
                    Self::$zero => $zero_name,
                    $(Self::$variant => $excel,)*
                    Self::Unknown => "UNKNOWN",
                }
            }

            /// Any case, by excel or variant name, the shared prefix optional: `hp`, `HpPercent`.
            pub fn from_name(name: &str) -> Option<Self> {
                const RUST_NAMES: &[&str] = &[stringify!($zero), $(stringify!($variant)),*];
                let full = Self::ALL.iter().zip(RUST_NAMES).find(|(variant, rust_name)| {
                    variant.excel_name().eq_ignore_ascii_case(name)
                        || rust_name.eq_ignore_ascii_case(name)
                });
                if let Some((&variant, _)) = full {
                    return Some(variant);
                }

                let prefix = Self::name_prefix();
                Self::ALL.iter().copied().find(|variant| {
                    variant.excel_name()[prefix.len()..].eq_ignore_ascii_case(name)
                })
            }

            /// The excel name less the shared prefix if `from_name` takes it, for completion.
            pub fn short_name(self) -> &'static str {
                let full = self.excel_name();
                match full.strip_prefix(Self::name_prefix()) {
                    Some(short) if Self::from_name(short) == Some(self) => short,
                    _ => full,
                }
            }

            fn name_prefix() -> &'static str {
                let names: Vec<&'static str> = Self::ALL.iter().map(|it| it.excel_name()).collect();
                crate::macros::shared_prefix(&names)
            }

            pub fn from_excel_name(name: &str) -> Self {
                match name {
                    $zero_name => Self::$zero,
                    $($excel => Self::$variant,)*
                    _ => Self::Unknown,
                }
            }
        }

        #[cfg(feature = "serde")]
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.excel_name())
            }
        }

        #[cfg(feature = "serde")]
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let name = <String as serde::Deserialize>::deserialize(deserializer)?;
                Ok(Self::from_excel_name(&name))
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::shared_prefix;

    #[test]
    fn shared_prefix_ends_at_an_underscore_and_never_empties_a_name() {
        assert_eq!(shared_prefix(&["PROP_NONE", "PROP_LEVEL"]), "PROP_");
        assert_eq!(shared_prefix(&["PROP_A", "PROP_AB"]), "PROP_");
        assert_eq!(shared_prefix(&["A_B_C", "A_B_D", "A_E"]), "A_");
        assert_eq!(shared_prefix(&["FOO_BAR"]), "");
        assert_eq!(shared_prefix(&["FOO_", "FOO_BAR"]), "");
        assert_eq!(shared_prefix(&["None", "Fire"]), "");
        assert_eq!(shared_prefix(&[]), "");
    }
}
