//! HIP ZIP32 with stored (v1/v2) and deflated (v2) entries, ASCII names and CRC32.
//! No entry name is ever used as a filesystem path.
use std::collections::BTreeMap;
use std::io::{Read, Write};
pub type Files = BTreeMap<String, Vec<u8>>;
pub const LIMIT: usize = 256 * 1024 * 1024;
fn u16le(b: &mut Vec<u8>, v: usize) {
    b.extend((v as u16).to_le_bytes());
}
fn u32le(b: &mut Vec<u8>, v: usize) {
    b.extend((v as u32).to_le_bytes());
}
fn header(name: &str, data: &[u8], packed: usize, method: usize, offset: Option<usize>) -> Vec<u8> {
    let mut out = vec![];
    if offset.is_some() {
        u32le(&mut out, 0x02014b50);
        u16le(&mut out, 20);
    } else {
        u32le(&mut out, 0x04034b50);
    }
    for v in [20, 0, method, 0, 33] {
        u16le(&mut out, v);
    }
    u32le(&mut out, crc32fast::hash(data) as usize);
    u32le(&mut out, packed);
    {
        u32le(&mut out, data.len());
    }
    u16le(&mut out, name.len());
    u16le(&mut out, 0);
    if let Some(at) = offset {
        out.extend([0; 10]);
        u32le(&mut out, at);
    }
    out.extend(name.as_bytes());
    out
}
fn finish(mut dir: Vec<u8>, offset: usize, n: usize) -> Vec<u8> {
    let size = dir.len();
    u32le(&mut dir, 0x06054b50);
    for v in [0, 0, n, n] {
        u16le(&mut dir, v);
    }
    u32le(&mut dir, size);
    u32le(&mut dir, offset);
    u16le(&mut dir, 0);
    dir
}
pub fn encode(files: &Files) -> Result<Vec<u8>, String> {
    if files.len() > 2048 {
        return Err(tr!("HIP 항목 수 초과", "Too many ZIP entries").into());
    }
    let mut data = vec![];
    let mut dir = vec![];
    for (name, bytes) in files {
        let method = if name.ends_with(".dcm") || name.ends_with(".json") { 8 } else { 0 };
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        let packed = if method == 8 {
            enc.write_all(bytes).map_err(|e| e.to_string())?;
            enc.finish().map_err(|e| e.to_string())?
        } else {
            Vec::new()
        };
        let payload = if method == 8 { &packed } else { bytes };
        dir.extend(header(name, bytes, payload.len(), method, Some(data.len())));
        data.extend(header(name, bytes, payload.len(), method, None));
        if data.len() + payload.len() + dir.len() + 22 > LIMIT {
            return Err(tr!("HIP 파일이 256 MB를 초과합니다.", "HIP exceeds 256 MiB").into());
        }
        data.extend(payload);
    }
    data.extend(finish(dir, data.len(), files.len()));
    Ok(data)
}
pub fn decode(data: &[u8]) -> Result<Files, String> {
    let err = tr!("지원하지 않거나 손상된 HIP ZIP입니다.", "Unsupported or damaged HIP ZIP");
    if data.len() > LIMIT {
        return Err(err.into());
    }
    let mut i = 0;
    let mut remaining = LIMIT;
    let mut files = Files::new();
    let mut dir = vec![];
    while data[i..].starts_with(b"PK\x03\x04") {
        if files.len() >= 2048 {
            return Err(err.into());
        }
        let h = data.get(i..i + 30).ok_or(err)?;
        let len = u32::from_le_bytes(h[18..22].try_into().unwrap()) as usize;
        let n = u16::from_le_bytes([h[26], h[27]]) as usize;
        if n > 96 {
            return Err(err.into());
        }
        let j = i + 30 + n;
        let name = std::str::from_utf8(data.get(i + 30..j).ok_or(err)?).map_err(|_| err)?;
        let raw = u32::from_le_bytes(h[22..26].try_into().unwrap()) as usize;
        remaining = remaining.checked_sub(raw).ok_or(err)?;
        let method = h[8] as usize;
        let input = data.get(j..j + len).ok_or(err)?;
        let mut bytes = Vec::new();
        match method {
            8 => {
                let mut dec = flate2::read::DeflateDecoder::new(input);
                (&mut dec).take(raw as u64 + 1).read_to_end(&mut bytes).map_err(|_| err)?;
                if dec.total_in() != len as u64 {
                    return Err(err.into());
                }
            }
            0 if raw == len => bytes.extend(input),
            _ => return Err(err.into()),
        }
        if bytes.len() != raw {
            return Err(err.into());
        }
        if files.contains_key(name) || data[i..j] != header(name, &bytes, len, method, None) {
            return Err(err.into());
        }
        dir.extend(header(name, &bytes, len, method, Some(i)));
        files.insert(name.to_string(), bytes);
        i = j + len;
    }
    if data[i..] != finish(dir, i, files.len()) {
        return Err(err.into());
    }
    Ok(files)
}
#[test]
fn rejects_corruption() {
    let files = Files::from([("manifest.json".into(), b"abc".to_vec())]);
    let mut z = encode(&files).unwrap();
    assert_eq!(decode(&z).unwrap(), files);
    assert!(decode(&z[..z.len() - 1]).is_err());
    z[43] ^= 1;
    assert!(decode(&z).is_err());
}
