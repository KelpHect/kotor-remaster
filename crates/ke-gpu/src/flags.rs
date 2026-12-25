/// Defines a set of flags that go together with `|`.
macro_rules! flags {
    ($(#[$doc:meta])* pub struct $name:ident: $bits:ty { $($(#[$flag_doc:meta])* const $flag:ident = $value:literal;)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name($bits);

        impl $name {
            $($(#[$flag_doc])* pub const $flag: Self = Self($value);)*

            /// No flag.
            pub const NONE: Self = Self(0);

            /// The flags that are not in `other`.
            pub const fn without(self, other: Self) -> Self {
                Self(self.0 & !other.0)
            }

            /// Whether no flag is set.
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }

            /// Whether all flags of `other` are set.
            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// Whether any flag of `other` is set.
            pub const fn intersects(self, other: Self) -> bool {
                self.0 & other.0 != 0
            }
        }

        impl std::ops::BitOr for $name {
            type Output = Self;

            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }

        impl std::ops::BitAnd for $name {
            type Output = Self;

            fn bitand(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }
        }

        /// Shows the names, as in `SAMPLED | STORAGE`.
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let names = [$((Self::$flag, stringify!($flag))),*];
                let set: Vec<&str> = names.iter().filter(|(flag, _)| self.contains(*flag)).map(|(_, name)| *name).collect();
                if set.is_empty() { f.write_str("NONE") } else { f.write_str(&set.join(" | ")) }
            }
        }
    };
}

pub(crate) use flags;

#[cfg(test)]
mod tests {
    flags! {
        /// Some colours.
        pub struct Colours: u8 {
            /// The first.
            const RED = 1;
            /// The second.
            const GREEN = 2;
            /// The third.
            const BLUE = 4;
        }
    }

    #[test]
    fn flags_go_together() {
        let warm = Colours::RED | Colours::GREEN;
        assert!(warm.contains(Colours::RED) && warm.contains(warm));
        assert!(!warm.contains(Colours::GREEN | Colours::BLUE), "one of them is missing");
        assert!(warm.intersects(Colours::GREEN | Colours::BLUE));
        assert!(!warm.intersects(Colours::BLUE));
        assert_eq!(format!("{warm:?}"), "RED | GREEN");
        assert_eq!(warm & (Colours::GREEN | Colours::BLUE), Colours::GREEN);
        assert!((warm & Colours::BLUE).is_empty());
        assert_eq!(warm.without(Colours::RED), Colours::GREEN);
        assert_eq!(format!("{:?}", Colours::NONE), "NONE");
    }
}
