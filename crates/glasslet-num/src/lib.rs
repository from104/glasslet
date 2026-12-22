//! Number conversions, in place of `as`.
//!
//! `as` between integers wraps: `300 as u8` is 44 and `-1 as usize` is a huge
//! index. Here a value the target cannot hold stops at the target's nearest
//! end. Floats behave as with `as`: the fraction is cut, out of range stops
//! at the end, NaN is 0. Where the low bits are what is wanted, mask first
//! (`to_int::<u8>(x & 0xff)`).

use num_traits::{AsPrimitive, Bounded, Num, NumCast};

/// `v` as the integer `T`, stopping at `T`'s ends.
#[must_use]
pub fn to_int<T: NumCast + Bounded + Num>(v: impl NumCast + PartialOrd + Num + Copy) -> T {
    if let Some(t) = T::from(v) {
        return t;
    }
    match v.partial_cmp(&num_traits::zero()) {
        Some(std::cmp::Ordering::Less) => T::min_value(),
        Some(_) => T::max_value(),
        None => T::zero(),
    }
}

/// `v` as an index. A negative number is no index: it becomes `usize::MAX`,
/// so `get` finds nothing there (never the first item).
#[must_use]
pub fn to_index(v: impl NumCast) -> usize {
    <usize as NumCast>::from(v).unwrap_or(usize::MAX)
}

/// `v` as the nearest `f32`.
#[must_use]
pub fn to_f32(v: impl AsPrimitive<f32>) -> f32 {
    v.as_()
}

/// `v` as the nearest `f64`; `f64::from` where that is exact.
#[must_use]
pub fn to_f64(v: impl AsPrimitive<f64>) -> f64 {
    v.as_()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_stop_at_the_ends() {
        assert_eq!(to_int::<u8>(300_i64), 255);
        assert_eq!(to_int::<u8>(-1_i32), 0);
        assert_eq!(to_int::<usize>(-1_i32), 0);
        assert_eq!(to_int::<i8>(-200_i64), -128);
        assert_eq!(to_int::<i64>(u64::MAX), i64::MAX);
        assert_eq!(to_int::<i64>(u128::MAX), i64::MAX);
        assert_eq!(to_int::<u32>(7_usize), 7);
    }

    #[test]
    fn a_negative_index_finds_nothing() {
        assert_eq!([1, 2].get(to_index(1_i32)), Some(&2));
        assert_eq!([1, 2].get(to_index(-1_i32)), None);
    }

    #[test]
    fn floats_as_with_as() {
        assert_eq!(to_int::<i32>(2.9_f64), 2);
        assert_eq!(to_int::<i32>(-2.9_f32), -2);
        assert_eq!(to_int::<u32>(-0.5_f32), 0);
        assert_eq!(to_int::<u32>(-3.0_f32), 0);
        assert_eq!(to_int::<i32>(1e20_f64), i32::MAX);
        assert_eq!(to_int::<i32>(f64::NEG_INFINITY), i32::MIN);
        assert_eq!(to_int::<i32>(f32::NAN), 0);
        assert_eq!(to_f32(0.5_f64).to_bits(), 0.5_f32.to_bits());
        assert_eq!(to_f64(3_usize).to_bits(), 3.0_f64.to_bits());
    }
}
