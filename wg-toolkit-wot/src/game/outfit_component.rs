//! A component of an outfit: one paint, camouflage, decal... with its fields, as the
//! client's `ComponentBinSerializer` writes it (`component_bin_serializer.py:24-43`): a
//! varint bitmask of the fields that differ from their default, then those fields.

use super::outfit_component_kind::{OutfitComponentKind, OutfitField, OutfitPlace};
use super::outfit_reader::{write_text, write_varint, OutfitReader};
use super::outfit_error::OutfitError;


/// The value of a field of a component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutfitValue {
    /// A varint's.
    Int(u64),
    /// A string's.
    Text(Vec<u8>),
}

/// A component of an outfit, with every field of its kind, those it does not say being
/// at their default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutfitComponent {
    /// What it is.
    kind: OutfitComponentKind,
    /// Its fields, in the order of its kind's.
    values: Vec<OutfitValue>,
}

impl OutfitComponent {

    /// A component of this kind with every field at its default.
    pub fn new(kind: OutfitComponentKind) -> Self {

        let values = kind.fields().iter()
            .map(|field| match field {
                OutfitField::Int(default) => OutfitValue::Int(*default),
                OutfitField::Text => OutfitValue::Text(Vec::new()),
            })
            .collect();

        Self { kind, values }

    }

    /// The same component with this field set to a number.
    pub fn with_int(mut self, field: usize, value: u64) -> Self {
        self.values[field] = OutfitValue::Int(value);
        self
    }

    /// The same component with this field set to a string.
    #[cfg(test)]
    pub fn with_text(mut self, field: usize, value: &[u8]) -> Self {
        self.values[field] = OutfitValue::Text(value.to_vec());
        self
    }

    /// The component of this kind that the reader is at, which holds its bitmask first.
    pub fn read(kind: OutfitComponentKind, reader: &mut OutfitReader<'_>) -> Result<Self, OutfitError> {

        let mask = reader.varint()?;
        let fields = kind.fields();
        if fields.len() < 64 && mask >> fields.len() != 0 {
            return Err(OutfitError::new("a component of the outfit has a field its kind does not"));
        }

        let mut component = Self::new(kind);

        for (index, field) in fields.iter().enumerate() {

            if mask & (1 << index) == 0 {
                continue;
            }

            component.values[index] = match field {
                OutfitField::Int(_) => OutfitValue::Int(reader.varint()?),
                OutfitField::Text => OutfitValue::Text(reader.text()?),
            };

        }

        Ok(component)

    }

    /// Write it, its bitmask first, only the fields that are not at their default.
    pub fn write(&self, out: &mut Vec<u8>) {

        let fields = self.kind.fields();
        let mut mask = 0u64;

        for (index, field) in fields.iter().enumerate() {
            if !self.is_default(index, field) {
                mask |= 1 << index;
            }
        }

        write_varint(out, mask);

        for (index, value) in self.values.iter().enumerate() {

            if mask & (1 << index) == 0 {
                continue;
            }

            match value {
                OutfitValue::Int(number) => write_varint(out, *number),
                OutfitValue::Text(text) => write_text(out, text),
            }

        }

    }

    /// Whether this field holds its default.
    fn is_default(&self, index: usize, field: &OutfitField) -> bool {
        match (&self.values[index], field) {
            (OutfitValue::Int(number), OutfitField::Int(default)) => number == default,
            (OutfitValue::Text(text), OutfitField::Text) => text.is_empty(),
            _ => false,
        }
    }

    /// Its kind.
    pub fn kind(&self) -> OutfitComponentKind {
        self.kind
    }

    /// The id of the item it is of, 0 for a kind that has none.
    pub fn item_id(&self) -> u64 {
        if self.kind.has_item_id() { self.number(0) } else { 0 }
    }

    /// The same component of another item.
    pub fn with_item_id(mut self, id: u64) -> Self {
        self.values[0] = OutfitValue::Int(id);
        self
    }

    /// The flags of the apply areas it is put on, or its slot, whichever its kind is put by,
    /// 0 for a kind that is not put anywhere.
    pub fn place(&self) -> u64 {
        match self.kind.place() {
            OutfitPlace::Areas(index) |
            OutfitPlace::Slot(index) => self.number(index),
            OutfitPlace::Nowhere => 0,
        }
    }

    /// The same component put on these areas, or in this slot.
    pub fn with_place(mut self, place: u64) -> Self {

        match self.kind.place() {
            OutfitPlace::Areas(index) |
            OutfitPlace::Slot(index) => self.values[index] = OutfitValue::Int(place),
            OutfitPlace::Nowhere => {}
        }

        self

    }

    /// Whether the two are the same component, wherever each is put.
    pub fn is_same_but_place(&self, other: &Self) -> bool {
        self.clone().with_place(0) == other.clone().with_place(0)
    }

    /// The number in this field, 0 if it holds a string.
    fn number(&self, index: usize) -> u64 {
        match self.values.get(index) {
            Some(OutfitValue::Int(number)) => *number,
            _ => 0,
        }
    }

}
