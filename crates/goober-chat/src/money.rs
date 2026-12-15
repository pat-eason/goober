//! Money in whole millionths of a US dollar.
//!
//! No floating point anywhere. A cost that does not come out even is rounded
//! up, and one that is too large to hold becomes the largest amount, so a
//! limit is never compared with less than the real cost.

use std::fmt;

/// An amount in millionths of a US dollar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct MicroUsd(u64);

impl MicroUsd {
    pub const ZERO: Self = Self(0);
    /// The largest amount, which is also the largest the database can hold.
    pub const MAX: Self = Self(i64::MAX as u64);

    pub fn new(micro_usd: u64) -> Self {
        Self(micro_usd.min(Self::MAX.0))
    }

    pub fn get(self) -> u64 {
        self.0
    }

    pub(crate) fn plus(self, other: Self) -> Self {
        Self::new(self.0.saturating_add(other.0))
    }

    pub(crate) fn minus(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

/// As dollars, in full: `$0.000012`, `$2.00`.
impl fmt::Display for MicroUsd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fraction = format!("{:06}", self.0 % 1_000_000);
        let short = fraction.trim_end_matches('0');
        write!(f, "${}.{short:0<2}", self.0 / 1_000_000)
    }
}

/// What a million tokens cost, in millionths of a US dollar. One dollar per
/// million tokens is one millionth per token, so six decimals are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rate(u64);

/// A price that is not a plain decimal number of dollars with at most six
/// decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadRate;

impl fmt::Display for BadRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("price_not_a_number")
    }
}

impl std::error::Error for BadRate {}

impl Rate {
    /// Reads dollars per million tokens as they stand on a price page, such as
    /// `0.375`.
    pub fn parse(dollars: &str) -> Result<Self, BadRate> {
        let (whole, fraction) = dollars.split_once('.').unwrap_or((dollars, "0"));
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        if !digits(whole) || !digits(fraction) || fraction.len() > 6 {
            return Err(BadRate);
        }
        let whole: u64 = whole.parse().map_err(|_| BadRate)?;
        let fraction: u64 = format!("{fraction:0<6}").parse().map_err(|_| BadRate)?;
        whole
            .checked_mul(1_000_000)
            .and_then(|micro| micro.checked_add(fraction))
            .map(Self)
            .ok_or(BadRate)
    }

    pub fn micro_usd_per_million(self) -> u64 {
        self.0
    }

    /// This rate times a fraction, rounded up.
    pub(crate) fn times(self, numerator: u32, denominator: u32) -> Self {
        let exact = u128::from(self.0) * u128::from(numerator);
        Self(u64::try_from(exact.div_ceil(u128::from(denominator.max(1)))).unwrap_or(u64::MAX))
    }
}

/// What these tokens cost together. Rounded up once, at the end, after taking
/// `percent` of the sum.
pub(crate) fn cost(parts: &[(u64, Rate)], percent: u32) -> MicroUsd {
    let sum = parts.iter().fold(0_u128, |sum, (tokens, rate)| {
        sum.saturating_add(u128::from(*tokens) * u128::from(rate.0))
    });
    let micro = sum
        .saturating_mul(u128::from(percent))
        .div_ceil(1_000_000 * 100);
    MicroUsd::new(u64::try_from(micro).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(dollars: &str) -> Rate {
        Rate::parse(dollars).expect("a price")
    }

    #[test]
    fn rates_are_read_exactly() {
        for (text, micro) in [
            ("8", 8_000_000),
            ("8.00", 8_000_000),
            ("0.375", 375_000),
            ("0.0046875", 0),
            ("0.003", 3_000),
            ("0.000001", 1),
        ] {
            let read = Rate::parse(text);
            if micro == 0 {
                assert_eq!(read, Err(BadRate), "{text}");
            } else {
                assert_eq!(read.expect("a price").micro_usd_per_million(), micro);
            }
        }
        for bad in [
            "",
            ".",
            "1.",
            ".5",
            "-1",
            "+1",
            "1e3",
            "1,5",
            " 1",
            "NaN",
            "1.2.3",
            "\u{661}",
            "99999999999999999999",
            "18446744073710",
        ] {
            assert_eq!(Rate::parse(bad), Err(BadRate), "{bad:?}");
        }
    }

    #[test]
    fn costs_are_rounded_up_and_never_overflow() {
        // 1 token at $0.10 per million is a tenth of a millionth.
        assert_eq!(cost(&[(1, rate("0.10"))], 100), MicroUsd::new(1));
        assert_eq!(cost(&[(10, rate("0.10"))], 100), MicroUsd::new(1));
        assert_eq!(cost(&[(11, rate("0.10"))], 100), MicroUsd::new(2));
        assert_eq!(cost(&[(0, rate("8"))], 100), MicroUsd::ZERO);
        assert_eq!(cost(&[], 100), MicroUsd::ZERO);
        // Parts are added before rounding.
        let tenth = (1, rate("0.10"));
        assert_eq!(cost(&[tenth, tenth, tenth, tenth], 100), MicroUsd::new(1));
        assert_eq!(
            cost(&[(1_000_000, rate("8"))], 110),
            MicroUsd::new(8_800_000)
        );
        assert_eq!(cost(&[(1, rate("1"))], 110), MicroUsd::new(2));
        let huge = (u64::MAX, Rate(u64::MAX));
        assert_eq!(cost(&[huge, huge, huge, huge], u32::MAX), MicroUsd::MAX);
        assert_eq!(MicroUsd::MAX.plus(MicroUsd::MAX), MicroUsd::MAX);
        assert_eq!(MicroUsd::new(u64::MAX), MicroUsd::MAX);
        assert_eq!(MicroUsd::ZERO.minus(MicroUsd::MAX), MicroUsd::ZERO);
        assert_eq!(Rate(u64::MAX).times(2, 1), Rate(u64::MAX));
        assert_eq!(rate("0.000001").times(5, 4), rate("0.000002"));
    }

    #[test]
    fn amounts_are_shown_in_dollars() {
        for (micro, shown) in [
            (0, "$0.00"),
            (12, "$0.000012"),
            (500_000, "$0.50"),
            (2_000_000, "$2.00"),
            (12_345_678, "$12.345678"),
        ] {
            assert_eq!(MicroUsd::new(micro).to_string(), shown);
        }
    }
}
