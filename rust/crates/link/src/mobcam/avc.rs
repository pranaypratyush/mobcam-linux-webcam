//! AVCDecoderConfigurationRecord and length-prefixed H.264 access units.

use super::wire::invalid;
use std::io;

const START: &[u8] = &[0, 0, 0, 1];
// Close the picture in the streaming parser before the next packet arrives.
const AUD: &[u8] = &[0, 0, 0, 1, 9, 0xf0];

pub(super) struct Avc {
    length: usize,
    sets: Vec<Vec<u8>>,
}

fn take<'a>(bytes: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (part, rest) = bytes.split_at_checked(n).ok_or_else(|| invalid("Truncated AVC data"))?;
    *bytes = rest;
    Ok(part)
}

fn nal<'a>(bytes: &mut &'a [u8], length: usize) -> io::Result<&'a [u8]> {
    let size = take(bytes, length)?.iter().fold(0usize, |n, &b| n * 256 + b as usize);
    let data = take(bytes, size)?;
    if matches!(data, [10] | [11]) {
        return Ok(data);
    }
    if data.len() < 2 || data[0] & 0x80 != 0 || data[0] & 31 == 0 {
        return Err(invalid("Invalid AVC NAL unit"));
    }
    if matches!(data[0] & 31, 5 | 7 | 8) && data[0] & 0x60 == 0 {
        return Err(invalid("Invalid AVC reference NAL unit"));
    }
    Ok(data)
}

impl Avc {
    pub(super) fn parse(mut record: &[u8]) -> io::Result<Self> {
        let head = take(&mut record, 6)?;
        let length = usize::from(head[4] & 3) + 1;
        if head[0] != 1 || length == 3 {
            return Err(invalid("Invalid AVC configuration"));
        }
        let mut sets = Vec::<Vec<u8>>::new();
        for kind in [7, 8] {
            let count = if kind == 7 { head[5] & 31 } else { take(&mut record, 1)?[0] };
            if count == 0 {
                return Err(invalid("Missing AVC parameter sets"));
            }
            for _ in 0..count {
                let set = nal(&mut record, 2)?;
                if set[0] & 31 != kind {
                    return Err(invalid("Wrong AVC parameter set type"));
                }
                if !sets.iter().any(|s| s == set) {
                    sets.push(set.to_vec());
                }
            }
        }
        // High profiles can carry chroma format, bit depths and a count of SPS extensions.
        if !record.is_empty() && matches!(head[1], 100 | 110 | 122 | 144) {
            let ext = take(&mut record, 4)?;
            if ext[3] != 0 {
                return Err(invalid("Unsupported AVC configuration extension"));
            }
        }
        if !record.is_empty() {
            return Err(invalid("Trailing AVC configuration data"));
        }
        Ok(Self { length, sets })
    }

    /// Keep one packet per picture. Neither a standalone SPS nor a sync flag proves there's an IDR.
    pub(super) fn picture(&self, mut bytes: &[u8], waiting: bool) -> io::Result<Option<Vec<u8>>> {
        let mut units = Vec::new();
        let mut idr = false;
        let mut slice = false;
        while !bytes.is_empty() {
            // Bound both the list and the growth from replacing short lengths with start codes.
            if units.len() == 4096 {
                return Err(invalid("Too many AVC NAL units"));
            }
            let unit = nal(&mut bytes, self.length)?;
            match unit[0] & 31 {
                1..=4 => slice = true,
                5 => idr = true,
                7 | 8 if !self.sets.iter().any(|s| s == unit) => return Err(invalid("AVC parameters changed. Restart the stream")),
                _ => {}
            }
            units.push(unit);
        }
        if !idr && (waiting || !slice) {
            return Ok(None);
        }
        let mut out = Vec::with_capacity(units.iter().map(|u| u.len() + START.len()).sum::<usize>() + AUD.len());
        let mut sent = Vec::new();
        let mut pending = self.sets.iter().peekable();
        for unit in units {
            // Count header-only end markers toward the cap, but leave them out of the picture.
            if unit.len() == 1 {
                continue;
            }
            let kind = unit[0] & 31;
            // Supply missing sets before the first slice, and always put SPS before PPS.
            if idr && matches!(kind, 1..=5 | 8) {
                while let Some(set) = pending.next_if(|s| kind != 8 || s[0] & 31 == 7) {
                    append_set(&mut out, &mut sent, set);
                }
            }
            if matches!(kind, 7 | 8) {
                append_set(&mut out, &mut sent, unit);
            } else {
                out.extend_from_slice(START);
                out.extend_from_slice(unit);
            }
        }
        out.extend_from_slice(AUD);
        Ok(Some(out))
    }
}

fn append_set<'a>(out: &mut Vec<u8>, sent: &mut Vec<&'a [u8]>, set: &'a [u8]) {
    if !sent.contains(&set) {
        sent.push(set);
        out.extend_from_slice(START);
        out.extend_from_slice(set);
    }
}
