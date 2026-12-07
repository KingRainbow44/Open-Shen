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
            /// Unrecognised string.
            ///
            /// Encodes as the zero code, which the client ignores.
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
