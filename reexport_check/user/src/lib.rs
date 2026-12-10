//! Derives every kind of field through `#[bondrewd(crate = "...")]` in a crate that does not
//! depend on `bondrewd`. If the generated code hardcoded `::bondrewd`, this would not compile.
#![allow(dead_code)]

use bondrewd_reexport_protocol::protocol::bondrewd::{Bitfields, BitfieldsSlice};

#[derive(Bitfields, BitfieldsSlice, Clone, Copy, PartialEq, Eq, Debug)]
#[bondrewd(crate = "bondrewd_reexport_protocol/protocol", id_bit_length = 3, endianness = "be")]
pub enum Kind {
    A,
    B {
        #[bondrewd(bit_length = 5)]
        x: u8,
    },
    Other {
        #[bondrewd(capture_id)]
        id: u8,
    },
}

#[derive(Bitfields, BitfieldsSlice, Clone, Copy, PartialEq, Eq, Debug)]
#[bondrewd(crate = "bondrewd_reexport_protocol::protocol", endianness = "ale")]
pub struct Inner {
    flag: bool,
    #[bondrewd(bit_length = 7)]
    level: u8,
}

#[derive(Bitfields, BitfieldsSlice, Clone, Copy, PartialEq, Debug)]
#[bondrewd(crate = "bondrewd_reexport_protocol/protocol", endianness = "le", reverse)]
pub struct Outer {
    #[bondrewd(bit_length = 8)]
    kind: Kind,
    #[bondrewd(bit_length = 8)]
    inner: Inner,
    #[bondrewd(element_bit_length = 4)]
    nibbles: [u8; 3],
    #[bondrewd(block_bit_length = 20)]
    block: [u8; 3],
    #[bondrewd(exponent_bit_length = 5, mantissa_bit_length = 10)]
    half: f32,
    #[bondrewd(bit_length = 3)]
    small: i8,
}

#[cfg(test)]
mod tests {
    use super::*;
    use bondrewd_reexport_protocol::protocol::bondrewd::BitfieldsDyn;

    #[test]
    fn round_trips_through_the_reexport() {
        let v = Outer {
            kind: Kind::B { x: 9 },
            inner: Inner { flag: true, level: 42 },
            nibbles: [1, 2, 3],
            block: [0x0a, 0xbc, 0xde],
            half: 1.5,
            small: -2,
        };
        let bytes = v.into_bytes();
        assert_eq!(Outer::from_bytes(bytes), v);
        assert_eq!(Outer::read_small(&bytes), -2);
        let checked = Outer::check_slice(&bytes).unwrap();
        assert_eq!(checked.read_inner(), v.inner);
        let mut buf = bytes.to_vec();
        buf.push(0xff);
        assert_eq!(Outer::take_from_vec(&mut buf).unwrap(), v);
        assert_eq!(buf, [0xff]);
        assert!(Outer::from_slice(&[0u8; 2]).is_err());
    }
}
