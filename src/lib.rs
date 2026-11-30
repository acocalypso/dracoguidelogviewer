pub mod guiding;

use std::{io::{self, Read}, fs::File, path::Path};

#[derive(Debug)]
pub struct Record {
    pub kind: u16,
    pub timestamp: u64,
    pub payload: Vec<u8>,
}

pub fn read_records(path: &Path) -> io::Result<Vec<Record>> {
    parse(File::open(path)?)
}

pub fn parse(mut reader: impl Read) -> io::Result<Vec<Record>> {
    let mut records = Vec::new();
    loop {
        let mut h = [0u8; 32];
        if reader.read(&mut h[..1])? == 0 { break; }
        reader.read_exact(&mut h[1..])?;
        if h[..2] != [0x88, 0x55] {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid record magic"));
        }
        let kind = u16::from_le_bytes(h[2..4].try_into().unwrap());
        let timestamp = u64::from_le_bytes(h[4..12].try_into().unwrap());
        let len = u32::from_le_bytes(h[12..16].try_into().unwrap()) as usize;
        if len > 64 * 1024 * 1024 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Record too large"));
        }
        let mut payload = vec![0; len];
        reader.read_exact(&mut payload)?;
        records.push(Record { kind, timestamp, payload });
    }
    Ok(records)
}

pub fn doubles(r: &Record) -> Vec<f64> {
    r.payload.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect()
}

pub fn floats(r: &Record) -> Vec<f64> {
    r.payload.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()) as f64).collect()
}

pub fn jpeg(r: &Record) -> Option<&[u8]> {
    if r.kind != 0x44 { return None; }
    let start = r.payload.windows(2).position(|b| b == [0xff, 0xd8])?;
    let end = r.payload.windows(2).rposition(|b| b == [0xff, 0xd9])? + 2;
    if end <= start { return None; }
    Some(&r.payload[start..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_record() {
        let mut h = [0u8;32];
        h[..2].copy_from_slice(&[0x88,0x55]);
        h[2..4].copy_from_slice(&0x44u16.to_le_bytes());
        h[4..12].copy_from_slice(&123u64.to_le_bytes());
        h[12..16].copy_from_slice(&4u32.to_le_bytes());
        let mut bytes = h.to_vec();
        bytes.extend([0xff,0xd8,0xff,0xd9]);
        let r = parse(&bytes[..]).unwrap();
        assert_eq!(r[0].timestamp,123);
        assert_eq!(jpeg(&r[0]).unwrap().len(),4);
        assert!(parse(&bytes[..35]).is_err());
    }
    #[test]
    fn rejects_bad_magic() { assert!(parse(&[0u8;32][..]).is_err()); }
}
