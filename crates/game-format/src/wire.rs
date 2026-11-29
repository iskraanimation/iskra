//! The bytes under the sections: varints, floats, and a cursor that says where the file ended.

use crate::Error;

pub(crate) fn put_varint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

pub(crate) fn put_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn put_opt(out: &mut Vec<u8>, value: Option<u32>) {
    put_varint(out, value.map_or(0, |index| index + 1));
}

/// Reads one section, or the header: `what` names it in an error.
pub(crate) struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
    pub what: &'static str,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8], what: &'static str) -> Self {
        Cursor { bytes, at: 0, what }
    }

    pub fn is_empty(&self) -> bool {
        self.at == self.bytes.len()
    }

    pub fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(count).filter(|&end| end <= self.bytes.len()).ok_or(Error::Truncated(self.what))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn f32(&mut self) -> Result<f32, Error> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn varint(&mut self) -> Result<u32, Error> {
        let mut value: u32 = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.u8()?;
            let bits = u32::from(byte & 0x7f);
            if shift == 28 && bits > 0x0f {
                return Err(self.invalid("a number too large"));
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(self.invalid("a number too large"))
    }

    pub fn opt(&mut self) -> Result<Option<u32>, Error> {
        Ok(self.varint()?.checked_sub(1))
    }

    /// A count of things each at least `least` bytes long: one larger than what is left can
    /// only be a broken file, and is refused before anything is reserved for it.
    pub fn count(&mut self, least: usize) -> Result<usize, Error> {
        let count = self.varint()? as usize;
        if count.saturating_mul(least) > self.bytes.len() - self.at {
            return Err(Error::Truncated(self.what));
        }
        Ok(count)
    }

    pub fn invalid(&self, what: &str) -> Error {
        Error::Invalid(format!("{}: {what}", self.what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn varints_read_back(value: u32) {
            let mut bytes = Vec::new();
            put_varint(&mut bytes, value);
            prop_assert!(bytes.len() <= 5);
            let mut cursor = Cursor::new(&bytes, "test");
            prop_assert_eq!(cursor.varint().unwrap(), value);
            prop_assert!(cursor.is_empty());
        }
    }

    #[test]
    fn small_numbers_take_one_byte() {
        let mut bytes = Vec::new();
        put_varint(&mut bytes, 127);
        put_varint(&mut bytes, 128);
        assert_eq!(bytes, [0x7f, 0x80, 0x01]);
    }

    #[test]
    fn a_varint_past_32_bits_is_refused() {
        let mut cursor = Cursor::new(&[0xff, 0xff, 0xff, 0xff, 0x1f], "test");
        assert!(matches!(cursor.varint(), Err(Error::Invalid(_))));
        let mut cursor = Cursor::new(&[0x80, 0x80], "test");
        assert_eq!(cursor.varint(), Err(Error::Truncated("test")));
    }
}
