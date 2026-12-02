//! Conversions between `f64` and custom IEEE 754 style formats, used by generated code for
//! floating point fields with `exponent_bit_length`, `mantissa_bit_length` or `unsigned`.
//!
//! A format has an optional sign bit (most significant), `exp` exponent bits with bias
//! `2^(exp - 1) - 1`, and `man` mantissa bits (implicit leading one). Like IEEE 754 it has
//! subnormals, infinities (exponent all ones, mantissa zero) and NaNs (exponent all ones,
//! mantissa non zero). `f32` fields convert through `f64`, which is exact in both directions
//! because a format that fits in an `f32` field never exceeds `f32`'s range or precision.

const F64_MAN: u32 = 52;
const F64_MAN_MASK: u64 = (1 << F64_MAN) - 1;
const F64_EXP_MASK: u64 = 0x7FF;
const F64_BIAS: i32 = 1023;

/// Shifts `x` right by `s`, rounding to nearest with ties to even.
const fn round_shift(x: u64, s: u32) -> u64 {
    if s == 0 {
        return x;
    }
    if s >= 64 {
        return 0;
    }
    let q = x >> s;
    let rem = x & ((1 << s) - 1);
    let half = 1 << (s - 1);
    if rem > half || (rem == half && q & 1 == 1) { q + 1 } else { q }
}

/// Encodes `v` into a format with `exp` exponent bits, `man` mantissa bits and a sign bit
/// when `signed`. The result occupies the low `signed + exp + man` bits.
///
/// Values are rounded to nearest (ties to even); values too large become infinity. NaN stays
/// NaN (quiet, with the top bits of its payload). Without a sign bit, negative values
/// (including negative infinity and `-0.0`) become `0`.
///
/// `exp` must be in `2..=11` and `man` in `1..=52`; the derive macro checks this.
#[must_use]
pub const fn encode_float(v: f64, exp: u32, man: u32, signed: bool) -> u64 {
    let bits = v.to_bits();
    let neg = bits >> 63 == 1;
    let fexp = ((bits >> F64_MAN) & F64_EXP_MASK) as i32;
    let fman = bits & F64_MAN_MASK;
    let exp_max = (1u64 << exp) - 1;
    let inf = exp_max << man;
    let sign = if signed && neg { 1u64 << (exp + man) } else { 0 };

    if fexp == F64_EXP_MASK as i32 && fman != 0 {
        // NaN: keep the top payload bits and force the quiet bit so the mantissa is non zero.
        let payload = (fman >> (F64_MAN - man)) | (1 << (man - 1));
        return sign | inf | payload;
    }
    if neg && !signed {
        return 0;
    }
    if fexp == F64_EXP_MASK as i32 {
        return sign | inf;
    }
    if fexp == 0 && fman == 0 {
        return sign;
    }

    // value = sig * 2^(e - 52), with bit 52 of `sig` set.
    let (mut sig, mut e) = if fexp == 0 { (fman, 1 - F64_BIAS) } else { (fman | (1 << F64_MAN), fexp - F64_BIAS) };
    while sig & (1 << F64_MAN) == 0 {
        sig <<= 1;
        e -= 1;
    }
    let bias = (1i32 << (exp - 1)) - 1;
    let biased = e + bias;
    if biased >= exp_max as i32 {
        return sign | inf;
    }
    let out = if biased >= 1 {
        // Normal: the rounded significand keeps its leading one at bit `man`, which adds the
        // `+ 1` to the exponent field. Rounding up to `2^(man + 1)` carries into the exponent.
        (((biased - 1) as u64) << man) + round_shift(sig, F64_MAN - man)
    } else {
        // Subnormal: rounding up to `2^man` gives the smallest normal number, as it should.
        round_shift(sig, F64_MAN - man + (1 - biased) as u32)
    };
    if out >= inf { sign | inf } else { sign | out }
}

/// Decodes the low `signed + exp + man` bits of `bits` (see [`encode_float`]) into an `f64`.
/// Exact for every value; NaNs keep their payload.
///
/// `exp` must be in `2..=11` and `man` in `1..=52`; the derive macro checks this.
#[must_use]
pub const fn decode_float(bits: u64, exp: u32, man: u32, signed: bool) -> f64 {
    let neg = signed && (bits >> (exp + man)) & 1 == 1;
    let sign = if neg { 1u64 << 63 } else { 0 };
    let fexp = (bits >> man) & ((1 << exp) - 1);
    let fman = bits & ((1 << man) - 1);

    if fexp == (1 << exp) - 1 {
        return f64::from_bits(sign | (F64_EXP_MASK << F64_MAN) | (fman << (F64_MAN - man)));
    }
    if fexp == 0 && fman == 0 {
        return f64::from_bits(sign);
    }
    let bias = (1i32 << (exp - 1)) - 1;
    // value = sig * 2^(e - man)
    let (sig, e) = if fexp == 0 { (fman, 1 - bias) } else { (fman | (1 << man), fexp as i32 - bias) };
    let top = 63 - sig.leading_zeros(); // position of the leading one, <= man
    let unbiased = e - man as i32 + top as i32;
    let out = if unbiased >= 1 - F64_BIAS {
        (((unbiased + F64_BIAS) as u64) << F64_MAN) | ((sig << (F64_MAN - top)) & F64_MAN_MASK)
    } else {
        // f64 subnormal: value = out * 2^-1074. Only reachable with 11 exponent bits.
        sig << (e - man as i32 + F64_BIAS - 1 + F64_MAN as i32) as u32
    };
    f64::from_bits(sign | out)
}
