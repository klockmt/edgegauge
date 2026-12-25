//! The bytes under the history file: CRC-32, variable-length integers and the column codec.
//!
//! A column is a list of numbers. It is kept as integers of a decimal scale, bit-packed either as
//! offsets from the smallest one or as steps from the one before, whichever is shorter.
//!
//! An exact column reads back bit for bit. Any other is rounded: to 0.001 when its largest number
//! is below 100 000 (an error of 0.0005 at most), else to integers (0.5 at most). Integers are
//! exact either way.

/// Tag of a column kept as plain `f64`, for numbers too large to scale.
const RAW: u8 = 7;
/// Tag bit of a column kept as steps from the value before.
const STEPS: u8 = 8;
/// Integers up to here are exact in an `f64` (2^53).
const EXACT: f64 = 9_007_199_254_740_992.0;
/// From this size on a column is rounded to integers: six digits are enough.
const LARGE: f64 = 100_000.0;
const POWERS: [f64; 7] = [1.0, 10.0, 100.0, 1e3, 1e4, 1e5, 1e6];
/// The decimals a rounded column keeps.
const ROUNDED_DECIMALS: usize = 3;

const TABLES: [[u32; 256]; 8] = tables();

const fn tables() -> [[u32; 256]; 8] {
    let mut table = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 * 8 {
        let (slice, byte) = (i / 256, i % 256);
        table[slice][byte] = if slice == 0 {
            remainder(byte as u32)
        } else {
            let previous = table[slice - 1][byte];
            (previous >> 8) ^ table[0][(previous & 255) as usize]
        };
        i += 1;
    }
    table
}

const fn remainder(mut c: u32) -> u32 {
    let mut bit = 0;
    while bit < 8 {
        c = if c & 1 == 1 {
            0xEDB8_8320 ^ (c >> 1)
        } else {
            c >> 1
        };
        bit += 1;
    }
    c
}

/// CRC-32 (IEEE), eight bytes at a time.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    let (words, tail) = bytes.as_chunks::<8>();
    for word in words {
        let mixed = u64::from_le_bytes(*word) ^ u64::from(crc);
        let byte = |i: usize| TABLES[7 - i][(mixed >> (8 * i)) as u8 as usize];
        crc = (0..8).fold(0, |acc, i| acc ^ byte(i));
    }
    for &byte in tail {
        crc = (crc >> 8) ^ TABLES[0][(crc as u8 ^ byte) as usize];
    }
    !crc
}

pub fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn unzigzag(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

/// Reads what was written, and gives `None` instead of going past the end.
#[derive(Debug, Clone, Copy)]
pub struct Cursor<'a>(pub &'a [u8]);

impl<'a> Cursor<'a> {
    pub fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(head)
    }

    pub fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    pub fn varint(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }
}

/// The scale an exact column needs, if a few decimals give every number back.
fn exact_decimals(values: &[f64]) -> Option<usize> {
    let gives_back = |power: f64| {
        let same = |v: &f64| (v * power).abs() < EXACT && (v * power).round() / power == *v;
        values.iter().all(same)
    };
    POWERS.iter().position(|power| gives_back(*power))
}

/// The scale a rounded column is kept in. `None` when the numbers are too large for one.
fn rounded_decimals(values: &[f64]) -> Option<usize> {
    let largest = values.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if !(values.iter().all(|v| v.is_finite()) && largest < EXACT) {
        return None;
    }
    if largest >= LARGE {
        return Some(0);
    }
    let whole = |power: f64| {
        let scaled = |v: &f64| (v * power - (v * power).round()).abs() < 1e-6;
        values.iter().all(scaled)
    };
    let fewer = (0..ROUNDED_DECIMALS).find(|&e| whole(POWERS[e]));
    Some(fewer.unwrap_or(ROUNDED_DECIMALS))
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Numbers divided by what they all share, and the bits the largest of them needs.
struct Packed {
    factor: u64,
    width: u32,
    values: Vec<u64>,
}

impl Packed {
    fn of(numbers: &[i64], store: fn(i64) -> u64) -> Packed {
        let shared = numbers.iter().fold(0, |g, n| gcd(g, n.unsigned_abs()));
        let factor = shared.max(1);
        let scaled = |n: &i64| store(n / factor as i64);
        let values: Vec<u64> = numbers.iter().map(scaled).collect();
        let largest = values.iter().fold(0, |m, v| m | v);
        Packed {
            factor,
            width: u64::BITS - largest.leading_zeros(),
            values,
        }
    }

    fn bits(&self) -> usize {
        self.values.len() * self.width as usize
    }

    fn put(&self, out: &mut Vec<u8>) {
        out.push(self.width as u8);
        if self.width == 0 {
            return;
        }
        put_varint(out, self.factor);
        let (mut pending, mut held) = (0u128, 0);
        for &value in &self.values {
            pending |= u128::from(value) << held;
            held += self.width;
            while held >= 8 {
                out.push(pending as u8);
                (pending, held) = (pending >> 8, held - 8);
            }
        }
        if held > 0 {
            out.push(pending as u8);
        }
    }
}

/// The `count` numbers a [`Packed::put`] wrote, multiplied back by their factor.
fn unpack(input: &mut Cursor, count: usize, load: fn(u64) -> i64) -> Option<Vec<i64>> {
    let width = u32::from(input.u8()?);
    if width == 0 {
        return Some(vec![0; count]);
    }
    if width > 63 {
        return None;
    }
    let factor = input.varint()? as i64;
    let mut bytes = input.take((count * width as usize).div_ceil(8))?.iter();
    let (mut pending, mut held) = (0u128, 0);
    let mut next = || {
        while held < width {
            pending |= u128::from(*bytes.next()?) << held;
            held += 8;
        }
        let value = pending as u64 & ((1u64 << width) - 1);
        (pending, held) = (pending >> width, held - width);
        load(value).checked_mul(factor)
    };
    (0..count).map(|_| next()).collect()
}

fn put_scaled(out: &mut Vec<u8>, scale: usize, numbers: &[i64]) {
    let lowest = numbers.iter().copied().min().unwrap_or(0);
    let offsets: Vec<i64> = numbers.iter().map(|n| n - lowest).collect();
    let steps: Vec<i64> = numbers.windows(2).map(|w| w[1] - w[0]).collect();
    let from_lowest = Packed::of(&offsets, |n| n as u64);
    let from_previous = Packed::of(&steps, zigzag);
    let (tag, base, packed) = if from_previous.bits() < from_lowest.bits() {
        (scale as u8 | STEPS, numbers[0], from_previous)
    } else {
        (scale as u8, lowest, from_lowest)
    };
    out.push(tag);
    put_varint(out, zigzag(base));
    packed.put(out);
}

/// Appends a column. An empty one takes no bytes.
pub fn put_column(out: &mut Vec<u8>, values: &[f64], exact: bool) {
    if values.is_empty() {
        return;
    }
    let decimals = if exact {
        exact_decimals(values)
    } else {
        rounded_decimals(values)
    };
    let Some(scale) = decimals else {
        out.push(RAW);
        out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        return;
    };
    let scaled = |v: &f64| (v * POWERS[scale]).round() as i64;
    let numbers: Vec<i64> = values.iter().map(scaled).collect();
    put_scaled(out, scale, &numbers);
}

fn get_raw(input: &mut Cursor, count: usize) -> Option<Vec<f64>> {
    let bytes = input.take(count.checked_mul(8)?)?;
    let (values, _) = bytes.as_chunks::<8>();
    Some(values.iter().map(|v| f64::from_le_bytes(*v)).collect())
}

fn get_numbers(input: &mut Cursor, tag: u8, count: usize) -> Option<Vec<i64>> {
    let base = unzigzag(input.varint()?);
    if tag & STEPS == 0 {
        let offsets = unpack(input, count, |v| v as i64)?;
        return offsets.iter().map(|o| base.checked_add(*o)).collect();
    }
    let mut last = base;
    let mut numbers = vec![base];
    for step in unpack(input, count - 1, unzigzag)? {
        last = last.checked_add(step)?;
        numbers.push(last);
    }
    Some(numbers)
}

/// The column of `count` values at the cursor.
pub fn get_column(input: &mut Cursor, count: usize) -> Option<Vec<f64>> {
    if count == 0 {
        return Some(Vec::new());
    }
    let tag = input.u8()?;
    if tag == RAW {
        return get_raw(input, count);
    }
    let power = *POWERS.get(usize::from(tag & !STEPS))?;
    let numbers = get_numbers(input, tag, count)?;
    Some(numbers.iter().map(|n| *n as f64 / power).collect())
}

#[cfg(test)]
mod tests;
