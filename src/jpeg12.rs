//! Monochrome 12-bit extended sequential JPEG (T.81, SOF1, Huffman).
//! Decode the actual scan only. Never pad missing samples in a damaged scan.
use std::io::Read;

type Result<T> = std::result::Result<T, &'static str>;
const BAD: &str = "Invalid JPEG segment";
fn byte(s: &mut &[u8]) -> Result<u8> {
    let (&v, tail) = s.split_first().ok_or("Truncated JPEG")?;
    *s = tail;
    Ok(v)
}
fn word(s: &mut &[u8]) -> Result<u16> {
    Ok(u16::from_be_bytes([byte(s)?, byte(s)?]))
}
fn marker(s: &mut &[u8]) -> Result<u8> {
    if byte(s)? != 255 {
        return Err(BAD);
    }
    loop {
        let m = byte(s)?;
        if m != 255 {
            return Ok(m);
        }
    }
}
fn segment<'a>(s: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = word(s)?.checked_sub(2).ok_or(BAD)? as usize;
    let (head, tail) = s.split_at_checked(len).ok_or(BAD)?;
    *s = tail;
    Ok(head)
}

pub fn matches(mut data: &[u8]) -> bool {
    if marker(&mut data) != Ok(0xd8) {
        return false;
    }
    while let Ok(m) = marker(&mut data) {
        if !(matches!(m, 0xe0..=0xef | 0xfe | 0xdb | 0xc4 | 0xdd | 0xc1)) {
            break;
        }
        let Ok(s) = segment(&mut data) else { break };
        if m == 0xc1 {
            return s.first() == Some(&12);
        }
    }
    false
}

struct Bits<'a> {
    data: &'a [u8],
    value: u8,
    left: u8,
}
impl Bits<'_> {
    fn bit(&mut self) -> Result<i32> {
        if self.left == 0 {
            self.value = byte(&mut self.data)?;
            if self.value == 255 && byte(&mut self.data)? != 0 {
                return Err("Unexpected JPEG marker");
            }
            self.left = 8;
        }
        self.left -= 1;
        Ok(((self.value >> self.left) & 1) as i32)
    }
    fn amplitude(&mut self, n: u8) -> Result<i32> {
        if n > 15 {
            return Err(BAD);
        }
        if n == 0 {
            return Ok(0);
        }
        let mut v = 0;
        for _ in 0..n {
            v = 2 * v + self.bit()?;
        }
        if v < 1 << (n - 1) {
            v -= (1 << n) - 1;
        }
        Ok(v)
    }
}

#[derive(Default)]
struct Huffman {
    counts: [u8; 16],
    symbols: Vec<u8>,
}
impl Huffman {
    fn read(s: &mut &[u8]) -> Result<Self> {
        let mut table = Self::default();
        s.read_exact(&mut table.counts).map_err(|_| BAD)?;
        let mut room = 1;
        for count in table.counts {
            room = 2 * room - count as i32;
            if room <= 0 {
                return Err(BAD);
            }
            for _ in 0..count {
                table.symbols.push(byte(s)?)
            }
        }
        if table.symbols.len() > 256 {
            return Err(BAD);
        }
        Ok(table)
    }
    fn symbol(&self, b: &mut Bits) -> Result<u8> {
        let mut offset = 0;
        let mut code = 0;
        for count in self.counts {
            code = 2 * code + b.bit()?;
            if code < count as i32 {
                return Ok(self.symbols[offset + code as usize]);
            }
            code -= count as i32;
            offset += count as usize;
        }
        Err("Invalid JPEG Huffman code")
    }
}

const ZIG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

type Block = [[f64; 8]; 8];
fn transform(input: &Block, basis: &Block) -> Block {
    let mut result = [[0.; 8]; 8];
    for (out, row) in result.iter_mut().zip(basis) {
        for (v, src) in out.iter_mut().zip(input) {
            *v = row.iter().zip(src).map(|(a, b)| a * b).sum();
        }
    }
    result
}

struct Scan<'a> {
    dc: &'a Huffman,
    ac: &'a Huffman,
    q: &'a [u16; 64],
    interval: usize,
}
impl Scan<'_> {
    fn pixels(&self, data: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
        let mut b = Bits {
            data,
            value: 0,
            left: 0,
        };
        let mut predictor = 0i32;
        let mut pixels = vec![0; 2 * w * h];
        let basis: Block = std::array::from_fn(|x| {
            std::array::from_fn(|u| {
                if u == 0 {
                    std::f64::consts::FRAC_1_SQRT_2 / 2.
                } else {
                    (((2 * x + 1) * u) as f64 * std::f64::consts::PI / 16.).cos() / 2.
                }
            })
        });
        let mut index = 0;
        for y in (0..h).step_by(8) {
            for x in (0..w).step_by(8) {
                if self.interval != 0 && index > 0 && index % self.interval == 0 {
                    b.left = 0;
                    let rst = ((index / self.interval - 1) % 8) as u8;
                    if marker(&mut b.data)? != 0xd0 + rst {
                        return Err("Missing JPEG restart marker");
                    }
                    predictor = 0;
                }
                index += 1;
                let mut coeff = [[0.; 8]; 8];
                let n = self.dc.symbol(&mut b)?;
                predictor += b.amplitude(n)?;
                if !(-32768..=32767).contains(&predictor) {
                    return Err(BAD);
                }
                coeff[0][0] = predictor as f64 * self.q[0] as f64;
                let mut k = 1;
                while k < 64 {
                    let symbol = self.ac.symbol(&mut b)?;
                    if symbol == 0 {
                        break;
                    }
                    if symbol == 0xf0 {
                        k += 16;
                        if k > 64 {
                            return Err(BAD);
                        }
                        continue;
                    }
                    k += (symbol >> 4) as usize;
                    let n = symbol & 15;
                    if k >= 64 || n == 0 || n > 14 {
                        return Err(BAD);
                    }
                    let j = ZIG[k];
                    coeff[j / 8][j % 8] = b.amplitude(n)? as f64 * self.q[k] as f64;
                    k += 1;
                }
                // Exact DC scaling avoids floating-point tie errors on flat blocks.
                let block = if k == 1 {
                    [[coeff[0][0] / 8.0; 8]; 8]
                } else {
                    transform(&transform(&coeff, &basis), &basis)
                };
                for (dy, row) in block.iter().take(h - y).enumerate() {
                    for (dx, v) in row.iter().take(w - x).enumerate() {
                        let i = 2 * ((y + dy) * w + x + dx);
                        let sample = (v + 2048.).round().clamp(0., 4095.) as u16;
                        pixels[i..i + 2].copy_from_slice(&sample.to_le_bytes());
                    }
                }
            }
        }
        if marker(&mut b.data)? != 0xd9 {
            return Err("Missing JPEG end marker");
        }
        Ok(pixels)
    }
}

pub fn decode(mut data: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
    if marker(&mut data)? != 0xd8
        || w == 0
        || h == 0
        || w.checked_mul(h).is_none_or(|n| n > 100_000_000)
    {
        return Err(BAD);
    }
    let mut tables: [[Huffman; 4]; 2] = Default::default();
    let mut quant = [[0u16; 64]; 4];
    let mut frame = None;
    let mut interval = 0;
    loop {
        let m = marker(&mut data)?;
        let mut s = segment(&mut data)?;
        match m {
            0xe0..=0xef | 0xfe => (),
            0xdd if s.len() == 2 => interval = word(&mut s)? as usize,
            0xdb => {
                while !s.is_empty() {
                    let spec = byte(&mut s)?;
                    let q = quant.get_mut((spec & 15) as usize).ok_or(BAD)?;
                    for v in q {
                        *v = match spec >> 4 {
                            0 => byte(&mut s)? as u16,
                            1 => word(&mut s)?,
                            _ => return Err(BAD),
                        };
                        if *v == 0 {
                            return Err(BAD);
                        }
                    }
                }
            }
            0xc4 => {
                while !s.is_empty() {
                    let spec = byte(&mut s)?;
                    let table = tables
                        .get_mut((spec >> 4) as usize)
                        .and_then(|t| t.get_mut((spec & 15) as usize))
                        .ok_or(BAD)?;
                    *table = Huffman::read(&mut s)?;
                }
            }
            0xc1 => {
                if frame.is_some() || s.len() != 9 || s[0] != 12 || s[5] != 1 || s[7] != 0x11 {
                    return Err("Expected monochrome 12-bit SOF1");
                }
                if u16::from_be_bytes([s[1], s[2]]) as usize != h
                    || u16::from_be_bytes([s[3], s[4]]) as usize != w
                {
                    return Err("JPEG/DICOM dimensions differ");
                }
                frame = Some((s[6], s[8] as usize));
            }
            0xda => {
                let (id, t) = frame.ok_or(BAD)?;
                if s.len() != 6 || s[0] != 1 || s[1] != id || s[3..] != [0, 63, 0] {
                    return Err(BAD);
                }
                let q = quant.get(t).ok_or(BAD)?;
                if q[0] == 0 {
                    return Err(BAD);
                }
                return Scan {
                    dc: tables[0].get((s[2] >> 4) as usize).ok_or(BAD)?,
                    ac: tables[1].get((s[2] & 15) as usize).ok_or(BAD)?,
                    q,
                    interval,
                }
                .pixels(data, w, h);
            }
            _ => return Err(BAD),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut v = vec![255, 216, 255, 219, 0, 67, 0];
        v.extend([8; 64]);
        v.extend([255, 196, 0, 38]);
        for (id, symbol) in [(0, 11), (16, 0)] {
            v.extend([id, 1]);
            v.extend([0; 15]);
            v.push(symbol);
        }
        v.extend([
            255, 193, 0, 11, 12, 0, 3, 0, 9, 1, 1, 17, 0, 255, 221, 0, 4, 0, 1,
        ]);
        v.extend([
            255, 218, 0, 8, 1, 1, 0, 0, 63, 0, 0x40, 0x07, 255, 208, 0x3f, 0xf7, 255, 217,
        ]);
        v
    }
    #[test]
    fn polarity_restart_and_edge_blocks() {
        let v = fixture();
        assert!(matches(&v));
        let px = decode(&v, 9, 3).unwrap();
        for (i, p) in px.chunks_exact(2).enumerate() {
            assert_eq!(
                u16::from_le_bytes([p[0], p[1]]),
                if i % 9 == 8 { 1024 } else { 3072 }
            );
        }
    }
    #[test]
    fn reject_damage_and_mismatched_dimensions() {
        let mut v = fixture();
        for i in 0..v.len() {
            assert!(decode(&v[..i], 9, 3).is_err());
        }
        assert!(decode(&v, 8, 3).is_err());
        let n = v.len();
        v[n - 5] = 209;
        assert!(decode(&v, 9, 3).is_err());
    }
}
