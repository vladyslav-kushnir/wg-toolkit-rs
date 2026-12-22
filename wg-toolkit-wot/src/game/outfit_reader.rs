//! Reading and writing the primitives of the client's outfit serializer: the little endian
//! base 128 varints and the length prefixed strings of `ComponentBinSerializer` and
//! `ComponentBinDeserializer` (`common/serialization/component_bin_serializer.py:19-65`,
//! `component_bin_deserializer.py:25-105`).

use super::outfit_error::OutfitError;


/// Reads an outfit's bytes front to back.
pub struct OutfitReader<'a> {
    /// What is left to read.
    data: &'a [u8],
}

impl<'a> OutfitReader<'a> {

    /// A reader of these bytes.
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    /// Whether everything was read.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// How many bytes are left.
    pub fn remaining(&self) -> usize {
        self.data.len()
    }

    /// The next varint: seven bits per byte, the lowest first, the high bit of a byte
    /// telling that another follows. It must fit 64 bits.
    pub fn varint(&mut self) -> Result<u64, OutfitError> {

        let mut value = 0u64;

        for index in 0..10 {

            let byte = *self.data.first().ok_or(OutfitError::new("the outfit stops inside a number"))?;
            self.data = &self.data[1..];

            let bits = u64::from(byte & 0x7F);
            if index == 9 && bits > 1 {
                return Err(OutfitError::new("a number of the outfit does not fit 64 bits"));
            }

            value |= bits << (7 * index);
            if byte & 0x80 == 0 {
                return Ok(value);
            }

        }

        Err(OutfitError::new("a number of the outfit does not fit 64 bits"))

    }

    /// The next string: its length as a varint, then its bytes.
    pub fn text(&mut self) -> Result<Vec<u8>, OutfitError> {

        let length = usize::try_from(self.varint()?).map_err(|_| OutfitError::new("a string of the outfit is too long"))?;
        if length > self.data.len() {
            return Err(OutfitError::new("the outfit stops inside a string"));
        }

        let text = self.data[..length].to_vec();
        self.data = &self.data[length..];

        Ok(text)

    }

}

/// Write a varint, as `varint.encode` does: the shortest form.
pub fn write_varint(out: &mut Vec<u8>, mut value: u64) {

    loop {

        let low = (value & 0x7F) as u8;
        value >>= 7;

        if value == 0 {
            out.push(low);
            return;
        }
        out.push(low | 0x80);

    }

}

/// Write a string: its length as a varint, then its bytes.
pub fn write_text(out: &mut Vec<u8>, text: &[u8]) {
    write_varint(out, text.len() as u64);
    out.extend_from_slice(text);
}

#[cfg(test)]
mod tests {

    use super::*;

    /// Varints round trip, in the shortest form, and the client's known values hold.
    #[test]
    fn varints() {

        let cases: [(u64, &[u8]); 7] = [
            (0, &[0x00]),
            (5, &[0x05]),
            (127, &[0x7F]),
            (128, &[0x80, 0x01]),
            (300, &[0xAC, 0x02]),
            (16_384, &[0x80, 0x80, 0x01]),
            (u64::MAX, &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]),
        ];

        for case in cases {

            let mut written = Vec::new();
            write_varint(&mut written, case.0);
            assert_eq!(written, case.1, "writing {}", case.0);
            assert_eq!(OutfitReader::new(case.1).varint(), Ok(case.0), "reading {}", case.0);

        }

    }

    #[test]
    fn broken_numbers_and_strings() {

        assert!(OutfitReader::new(&[]).varint().is_err());
        assert!(OutfitReader::new(&[0x80]).varint().is_err());
        assert!(OutfitReader::new(&[0xFF; 10]).varint().is_err());
        assert!(OutfitReader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x02]).varint().is_err());

        assert_eq!(OutfitReader::new(&[2, b'h', b'i']).text(), Ok(b"hi".to_vec()));
        assert!(OutfitReader::new(&[3, b'h', b'i']).text().is_err());
        assert!(OutfitReader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).text().is_err());

    }

}
