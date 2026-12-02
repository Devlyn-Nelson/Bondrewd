//! Custom floating point formats: `exponent_bit_length`, `mantissa_bit_length`, `unsigned`.
use bondrewd::__private::{decode_float, encode_float};
use bondrewd::{Bitfields, BitfieldsSlice};

// ------------------------------------------------------------ conversion functions

/// Value of a pattern computed the slow way, independent of `decode_float`.
fn reference(bits: u64, exp: u32, man: u32, signed: bool) -> f64 {
    let neg = signed && (bits >> (exp + man)) & 1 == 1;
    let e = (bits >> man) & ((1 << exp) - 1);
    let m = bits & ((1 << man) - 1);
    let bias = (1i32 << (exp - 1)) - 1;
    let mag = if e == (1 << exp) - 1 {
        if m == 0 { f64::INFINITY } else { f64::NAN }
    } else if e == 0 {
        // Two steps so the power of two itself never underflows.
        m as f64 * 2f64.powi(-bias) * 2f64.powi(1 - man as i32)
    } else {
        (1.0 + m as f64 / 2f64.powi(man as i32)) * 2f64.powi(e as i32 - bias)
    };
    if neg { -mag } else { mag }
}

const SMALL_FORMATS: &[(u32, u32)] = &[(2, 1), (3, 2), (4, 3), (5, 2), (5, 10), (8, 7), (6, 9), (11, 4)];

#[test]
fn decode_matches_reference_exhaustively() {
    for &(exp, man) in SMALL_FORMATS {
        for signed in [true, false] {
            let width = exp + man + u32::from(signed);
            for bits in 0..1u64 << width {
                let got = decode_float(bits, exp, man, signed);
                let want = reference(bits, exp, man, signed);
                if want.is_nan() {
                    assert!(got.is_nan(), "{exp}/{man} {bits:#x}");
                } else {
                    assert_eq!(got.to_bits(), want.to_bits(), "{exp}/{man}/{signed} {bits:#x}");
                }
            }
        }
    }
}

#[test]
fn encode_round_trips_and_rounds_to_nearest_even() {
    for &(exp, man) in SMALL_FORMATS {
        for signed in [true, false] {
            let inf = ((1u64 << exp) - 1) << man;
            // Every non-NaN pattern survives decode -> encode.
            for bits in 0..1u64 << (exp + man + u32::from(signed)) {
                let v = decode_float(bits, exp, man, signed);
                let back = encode_float(v, exp, man, signed);
                if v.is_nan() {
                    assert!(decode_float(back, exp, man, signed).is_nan());
                } else {
                    assert_eq!(back, bits, "{exp}/{man}/{signed} {bits:#x}");
                }
            }
            // Midpoints between neighbours go to the even one; anything off the midpoint goes
            // to the nearer one. The midpoint above the largest finite value overflows.
            for lo in 0..inf {
                let a = decode_float(lo, exp, man, signed);
                let step = if lo + 1 == inf {
                    a - decode_float(lo - 1, exp, man, signed)
                } else {
                    decode_float(lo + 1, exp, man, signed) - a
                };
                let mid = a + step / 2.0;
                if mid.is_infinite() {
                    continue; // overflow midpoint of an 11 bit exponent is beyond f64
                }
                let even = if lo & 1 == 0 { lo } else { lo + 1 };
                assert_eq!(encode_float(mid, exp, man, signed), even.min(inf), "{exp}/{man} mid {lo:#x}");
                assert_eq!(encode_float(mid.next_down(), exp, man, signed), lo, "{exp}/{man} below {lo:#x}");
                assert_eq!(encode_float(mid.next_up(), exp, man, signed), lo + 1, "{exp}/{man} above {lo:#x}");
                if signed {
                    let s = 1u64 << (exp + man);
                    assert_eq!(encode_float(-mid.next_up(), exp, man, signed), s | (lo + 1));
                }
            }
        }
    }
}

#[test]
fn known_half_and_bfloat_values() {
    let half = |v: f64| encode_float(v, 5, 10, true);
    assert_eq!(half(1.0), 0x3C00);
    assert_eq!(half(-2.0), 0xC000);
    assert_eq!(half(0.1), 0x2E66);
    assert_eq!(half(65504.0), 0x7BFF);
    assert_eq!(half(65519.99), 0x7BFF);
    assert_eq!(half(65520.0), 0x7C00); // rounds to infinity
    assert_eq!(half(1e300), 0x7C00);
    assert_eq!(half(f64::NEG_INFINITY), 0xFC00);
    assert_eq!(half(2f64.powi(-24)), 0x0001);
    assert_eq!(half(2f64.powi(-25)), 0x0000); // tie, rounds to even (zero)
    assert_eq!(half(-0.0), 0x8000);
    assert_eq!(half(f64::MIN_POSITIVE / 4.0), 0); // f64 subnormal input
    assert_eq!(decode_float(half(f64::NAN), 5, 10, true).to_bits() >> 51 & 1, 1);

    // bfloat16 is the top half of an f32, rounded to nearest even.
    let mut x = 0x0123_4567u32;
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let f = f32::from_bits(x);
        if f.is_nan() {
            continue;
        }
        let want = (x + 0x7FFF + ((x >> 16) & 1)) >> 16;
        assert_eq!(encode_float(f64::from(f), 8, 7, true), u64::from(want), "{x:#x}");
    }
}

#[test]
fn native_formats_are_identity() {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let d = f64::from_bits(x);
        let f = f32::from_bits(x as u32);
        if !d.is_nan() {
            assert_eq!(encode_float(d, 11, 52, true), x);
            assert_eq!(decode_float(x, 11, 52, true).to_bits(), x);
        }
        if !f.is_nan() {
            assert_eq!(encode_float(f64::from(f), 8, 23, true), u64::from(x as u32));
            assert_eq!((decode_float(u64::from(x as u32), 8, 23, true) as f32).to_bits(), x as u32);
        }
    }
}

#[test]
fn wide_formats_round_trip() {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    for &(exp, man) in &[(2, 52), (11, 51), (7, 45), (10, 30), (8, 22), (3, 50)] {
        for signed in [true, false] {
            let width = exp + man + u32::from(signed);
            for _ in 0..50_000 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let bits = x & ((1 << width) - 1);
                let v = decode_float(bits, exp, man, signed);
                if !v.is_nan() {
                    assert_eq!(encode_float(v, exp, man, signed), bits, "{exp}/{man}/{signed} {bits:#x}");
                }
            }
        }
    }
}

#[test]
fn unsigned_formats_clamp_negatives_to_zero() {
    for v in [-1.0, -0.0, -1e-300, f64::NEG_INFINITY] {
        assert_eq!(encode_float(v, 5, 10, false), 0);
    }
    assert_eq!(encode_float(1.0, 5, 10, false), 0x3C00);
    assert_eq!(encode_float(f64::INFINITY, 5, 10, false), 0x7C00);
    assert!(decode_float(encode_float(-f64::NAN, 5, 10, false), 5, 10, false).is_nan());
}

// ------------------------------------------------------------ derived fields

#[derive(Bitfields, BitfieldsSlice, Clone, PartialEq, Debug)]
#[bondrewd(endianness = "be")]
struct Floats {
    /// IEEE half precision.
    #[bondrewd(exponent_bit_length = 5, mantissa_bit_length = 10)]
    half: f32,
    /// 8 bits, no sign bit.
    #[bondrewd(unsigned, exponent_bit_length = 4, mantissa_bit_length = 4)]
    tiny: f32,
    /// An f64 stored as an f32.
    #[bondrewd(exponent_bit_length = 8, mantissa_bit_length = 23)]
    narrow: f64,
    /// Only the sign bit is dropped: 31 bits.
    #[bondrewd(unsigned)]
    positive: f32,
    /// Only the mantissa shrinks: 1 + 11 + 20 bits.
    #[bondrewd(mantissa_bit_length = 20)]
    coarse: f64,
    plain: f32,
}

#[test]
fn derived_custom_float_layout() {
    assert_eq!(Floats::BIT_SIZE, 16 + 8 + 32 + 31 + 32 + 32);
    let f = Floats { half: -2.0, tiny: 1.5, narrow: 1.5, positive: 3.0, coarse: -0.75, plain: 0.5 };
    let bytes = f.clone().into_bytes();
    // be: fields MSB first, in order.
    let mut want = [0u8; 19];
    let mut at = 0;
    for (value, width) in [
        (0xC000, 16),
        (0b0111_1000, 8), // 1.5 with bias 7: exponent 0111, mantissa 1000
        (u64::from(1.5f32.to_bits()), 32),
        (u64::from(3.0f32.to_bits()), 31),
        ((-0.75f64).to_bits() >> 32, 32),
        (u64::from(0.5f32.to_bits()), 32),
    ] {
        for i in (0..width).rev() {
            want[at / 8] |= (((value >> i) & 1) as u8) << (7 - at % 8);
            at += 1;
        }
    }
    assert_eq!(bytes, want);
    assert_eq!(Floats::from_bytes(bytes), f);
    assert_eq!(Floats::read_half(&bytes), -2.0);
    assert_eq!(Floats::read_slice_tiny(&bytes).unwrap(), 1.5);

    // Values are rounded on write.
    let mut bytes = bytes;
    Floats::write_half(&mut bytes, 0.1);
    assert_eq!(Floats::read_half(&bytes), 0.099_975_586);
    Floats::write_tiny(&mut bytes, -3.0);
    assert_eq!(Floats::read_tiny(&bytes), 0.0);
    Floats::write_tiny(&mut bytes, 1e9);
    assert_eq!(Floats::read_tiny(&bytes), f32::INFINITY);
    Floats::write_coarse(&mut bytes, 1.0 + 2f64.powi(-30));
    assert_eq!(Floats::read_coarse(&bytes), 1.0);
}

#[derive(Bitfields, BitfieldsSlice, Clone, PartialEq, Debug)]
#[bondrewd(endianness = "le")]
struct FloatArrayLe {
    #[bondrewd(exponent_bit_length = 5, mantissa_bit_length = 10)]
    halves: [f32; 2],
    #[bondrewd(bit_length = 4)]
    tail: u8,
}

#[derive(Bitfields, Clone, PartialEq, Debug)]
#[bondrewd(endianness = "ale")]
struct FloatAle {
    #[bondrewd(bit_length = 3)]
    head: u8,
    #[bondrewd(unsigned, exponent_bit_length = 3, mantissa_bit_length = 2)]
    small: f64,
}

#[test]
fn derived_float_arrays_and_endianness() {
    let a = FloatArrayLe { halves: [1.0, -65504.0], tail: 0xA };
    let bytes = a.clone().into_bytes();
    // le: each half is written as its little endian bytes.
    assert_eq!(bytes, [0x00, 0x3C, 0xFF, 0xFB, 0xA0]);
    assert_eq!(FloatArrayLe::from_bytes(bytes), a);

    // 5 bit unsigned float (bias 3): 1.75 = exponent 3, mantissa 0b11.
    let b = FloatAle { head: 0b101, small: 1.75 };
    let bytes = b.clone().into_bytes();
    assert_eq!(FloatAle::BIT_SIZE, 8);
    assert_eq!(bytes, [(0b0_1111 << 3) | 0b101]);
    assert_eq!(FloatAle::from_bytes(bytes), b);
}
