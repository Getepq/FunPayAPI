/// Defines a lazily parsed CSS selector.
///
/// Expands to a `pub(crate) static` of type `LazyLock<scraper::Selector>`
/// named `$name`. The selector is parsed from the hardcoded `$value` on first
/// access.
///
/// # Panics
///
/// Panics if `$value` is not a valid CSS selector.
macro_rules! selector {
    ($name:ident, $value:literal) => {
        pub(crate) static $name: std::sync::LazyLock<scraper::Selector> =
            std::sync::LazyLock::new(|| {
                scraper::Selector::parse($value).expect(concat!("invalid CSS selector: ", $value))
            });
    };
}

mod user;

pub(crate) use selector;
pub(crate) use user::*;
