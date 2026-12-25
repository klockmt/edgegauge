//! One file of the history: an 8-byte header and then records, each with its own checksums.
//! The layout is written down in `docs/HISTORY.md`.

use super::codec::crc32;

/// Kept by every later version: these four bytes, then the version.
pub const MAGIC: [u8; 4] = *b"EGHS";
pub const VERSION: u16 = 1;
pub const HEADER_LEN: usize = 8;
const RECORD_MAGIC: [u8; 2] = *b"RG";
const RECORD_HEADER_LEN: usize = 32;

/// A record that names series.
pub const NAMES: u8 = 1;
/// A record that holds points.
pub const POINTS: u8 = 2;

pub fn file_header(level: usize) -> [u8; HEADER_LEN] {
    let [m0, m1, m2, m3] = MAGIC;
    let [v0, v1] = VERSION.to_le_bytes();
    [m0, m1, m2, m3, v0, v1, level as u8, 0]
}

/// What the first bytes of a file say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Header {
    Ours {
        level: usize,
    },
    /// Written by a later version: to be left as it is.
    Newer,
    /// Cut off before its header ended, or not a history file.
    Unreadable,
}

pub fn header(bytes: &[u8]) -> Header {
    let Some(&[m0, m1, m2, m3, v0, v1, level, _]) = bytes.first_chunk::<HEADER_LEN>() else {
        return Header::Unreadable;
    };
    if [m0, m1, m2, m3] != MAGIC {
        return Header::Unreadable;
    }
    match u16::from_le_bytes([v0, v1]) {
        VERSION => Header::Ours {
            level: usize::from(level),
        },
        0 => Header::Unreadable,
        _ => Header::Newer,
    }
}

/// A record ready to be appended: `first` and `last` are the times of its points.
pub fn record(kind: u8, first: i64, last: i64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(RECORD_HEADER_LEN + payload.len());
    out.extend(RECORD_MAGIC);
    out.extend([kind, 0]);
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(first.to_le_bytes());
    out.extend(last.to_le_bytes());
    out.extend(crc32(payload).to_le_bytes());
    out.extend(crc32(&out).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record<'a> {
    pub kind: u8,
    pub first: i64,
    pub last: i64,
    pub payload: &'a [u8],
    crc: u32,
}

impl Record<'_> {
    pub fn intact(&self) -> bool {
        crc32(self.payload) == self.crc
    }

    fn length(&self) -> usize {
        RECORD_HEADER_LEN + self.payload.len()
    }
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    let mut out = [0; N];
    out.copy_from_slice(&bytes[at..at + N]);
    out
}

/// The record that starts here, if its header is whole and all of it is in the file.
fn parse(bytes: &[u8]) -> Option<Record<'_>> {
    let head = bytes.get(..RECORD_HEADER_LEN)?;
    if head[..2] != RECORD_MAGIC || crc32(&head[..28]) != u32::from_le_bytes(number(head, 28)) {
        return None;
    }
    let length = u32::from_le_bytes(number(head, 4)) as usize;
    Some(Record {
        kind: head[2],
        first: i64::from_le_bytes(number(head, 8)),
        last: i64::from_le_bytes(number(head, 16)),
        payload: bytes.get(RECORD_HEADER_LEN..RECORD_HEADER_LEN.checked_add(length)?)?,
        crc: u32::from_le_bytes(number(head, 24)),
    })
}

/// The records of a file, oldest first. Damaged bytes are stepped over to the next record.
pub fn records(file: &[u8]) -> impl Iterator<Item = Record<'_>> {
    let mut rest = file.get(HEADER_LEN..).unwrap_or_default();
    std::iter::from_fn(move || {
        while !rest.is_empty() {
            if let Some(found) = parse(rest) {
                rest = &rest[found.length()..];
                return Some(found);
            }
            rest = &rest[1..];
        }
        None
    })
}

/// True if every byte of the file belongs to an intact record, so that more can follow.
pub fn is_whole(file: &[u8]) -> bool {
    let mut covered = HEADER_LEN;
    for found in records(file) {
        if !found.intact() {
            return false;
        }
        covered += found.length();
    }
    covered == file.len()
}

#[cfg(test)]
mod tests;
