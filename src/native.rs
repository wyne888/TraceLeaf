//! Read names from the normal and delay-load import directories of a local
//! Windows image. Never load a module, execute a binary, or search PATH.
use crate::disk;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufReader, Read, Seek},
    path::{Path, PathBuf},
};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "无法识别或不完整的 Windows 映像",
    )
}
fn le16(b: &[u8], i: usize) -> usize {
    u16::from_le_bytes([b[i], b[i + 1]]) as usize
}
fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn read_at(f: &mut BufReader<File>, pos: u64, buf: &mut [u8]) -> io::Result<()> {
    let offset = pos as i64 - f.stream_position()? as i64;
    f.seek_relative(offset)?;
    f.read_exact(buf)
}
struct Section {
    start: u32,
    bytes: u32,
    offset: u32,
}
fn offset(st: &[Section], addr: u32, size: u32) -> io::Result<u64> {
    for s in st {
        if let Some(diff) = addr.checked_sub(s.start)
            && diff.checked_add(size).is_some_and(|end| end <= s.bytes)
        {
            return Ok(s.offset as u64 + diff as u64);
        }
    }
    Err(invalid())
}
pub struct Imports {
    pub direct: BTreeSet<String>,
    pub delayed: BTreeSet<String>,
}
pub fn imports(path: &Path) -> io::Result<Imports> {
    let mut f = BufReader::with_capacity(16384, disk::open(path, true)?);
    let mut dos = [0; 64];
    f.read_exact(&mut dos)?;
    if &dos[0..2] != b"MZ" {
        return Err(invalid());
    }
    let pe = le32(&dos, 60) as u64;
    let mut coff = [0; 24];
    read_at(&mut f, pe, &mut coff)?;
    let n = le16(&coff, 6);
    let length = le16(&coff, 20);
    if &coff[0..4] != b"PE\0\0" || !(1..=96).contains(&n) || !(96..=4096).contains(&length) {
        return Err(invalid());
    }
    let mut opt = vec![0; length];
    f.read_exact(&mut opt)?;
    let directories = match le16(&opt, 0) {
        0x10b => 96,
        0x20b => 112,
        _ => return Err(invalid()),
    };
    if length < directories {
        return Err(invalid());
    }
    let base = if directories == 96 {
        le32(&opt, 28) as u64
    } else {
        u64::from_le_bytes(opt[24..32].try_into().unwrap())
    };
    let count = le32(&opt, directories - 4) as usize;
    let mut secs = vec![];
    for _ in 0..n {
        let mut h = [0; 40];
        f.read_exact(&mut h)?;
        secs.push(Section {
            start: le32(&h, 12),
            bytes: le32(&h, 16),
            offset: le32(&h, 20),
        });
    }
    let mut result = Imports {
        direct: BTreeSet::new(),
        delayed: BTreeSet::new(),
    };
    for (index, stride, name_offset) in [(1, 20u32, 12), (13, 32u32, 4)] {
        if count <= index {
            continue;
        }
        let start = directories + index * 8;
        if start + 8 > length {
            return Err(invalid());
        }
        let addr = le32(&opt, start);
        if addr == 0 {
            continue;
        }
        let size = le32(&opt, start + 4);
        let mut terminated = false;
        for i in 0..(size / stride).min(2048) {
            let mut desc = [0; 32];
            let pos = offset(
                &secs,
                addr.checked_add(i * stride).ok_or_else(invalid)?,
                stride,
            )?;
            read_at(&mut f, pos, &mut desc[..stride as usize])?;
            if desc.iter().all(|b| *b == 0) {
                terminated = true;
                break;
            }
            let mut ptr = le32(&desc, name_offset);
            if index == 13 && le32(&desc, 0) & 1 == 0 {
                ptr = ptr
                    .checked_sub(base.try_into().map_err(|_| invalid())?)
                    .ok_or_else(invalid)?;
            }
            let mut bytes = [0; 256];
            let pos = offset(&secs, ptr, 1)?;
            let mut len = 0;
            loop {
                let Some(slot) = bytes.get_mut(len) else {
                    return Err(invalid());
                };
                read_at(&mut f, pos + len as u64, std::slice::from_mut(slot))?;
                if *slot == 0 {
                    break;
                }
                len += 1;
            }
            offset(&secs, ptr, len as u32 + 1)?;
            let name = std::str::from_utf8(&bytes[..len]).map_err(|_| invalid())?;
            if name.is_empty()
                || name.starts_with('.')
                || name.ends_with([' ', '.'])
                || name.contains(['\\', '/', ':', '|', '*', '?', '"', '<', '>'])
                || name.chars().any(char::is_control)
            {
                return Err(invalid());
            }
            let names = if index == 1 {
                &mut result.direct
            } else {
                &mut result.delayed
            };
            names.insert(name.to_ascii_lowercase());
        }
        if !terminated {
            return Err(invalid());
        }
    }
    Ok(result)
}

// A byte-identical launcher in a version folder is evidence of a possible
// search location. It is not a guarantee about the runtime loader's decision.
fn same_file_content(a: &Path, b: &Path) -> io::Result<bool> {
    let first = fs::symlink_metadata(a)?;
    let second = fs::symlink_metadata(b)?;
    if first.len() != second.len()
        || first.len() > 128 * 1024 * 1024
        || !second.is_file()
        || disk::remote_or_link(&second)
    {
        return Ok(false);
    }
    let (mut x, mut y) = (disk::open(a, true)?, disk::open(b, true)?);
    let mut buf = [0u8; 32768];
    let mut other = [0u8; 32768];
    let mut left = first.len();
    while left > 0 {
        let n = left.min(buf.len() as u64) as usize;
        x.read_exact(&mut buf[..n])?;
        y.read_exact(&mut other[..n])?;
        if buf[..n] != other[..n] {
            return Ok(false);
        }
        left -= n as u64
    }
    Ok(true)
}
fn version_folders(path: &Path) -> Vec<PathBuf> {
    let (Some(base), Some(name)) = (path.parent(), path.file_name()) else {
        return vec![];
    };
    if base.parent().is_none() {
        return vec![];
    }
    let Ok(entries) = fs::read_dir(base) else {
        return vec![];
    };
    let mut locations = vec![];
    let mut checked = 0;
    for e in entries.flatten().take(4096) {
        let label = e.file_name();
        let Some(s) = label.to_str() else { continue };
        if !s.contains('.') || !s.split('.').all(|n| n.parse::<u32>().is_ok()) {
            continue;
        }
        if !e
            .metadata()
            .is_ok_and(|m| m.is_dir() && !disk::remote_or_link(&m))
        {
            continue;
        }
        checked += 1;
        if checked > 8 {
            break;
        }
        if same_file_content(path, &e.path().join(name)).unwrap_or(false) {
            locations.push(e.path())
        }
    }
    locations
}
pub fn inspect(path: &Path) -> Option<Value> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    if !matches!(ext.as_str(), "exe" | "dll" | "pyd" | "node" | "sys") {
        return None;
    }
    let Ok(table) = imports(path) else {
        return Some(json!({"error":"无法完整读取依赖表，不能判为无依赖"}));
    };
    let dir = path.parent()?;
    let mut candidates = BTreeMap::new();
    let mut locations = vec![dir.to_owned()];
    if ext == "exe" {
        locations.extend(version_folders(path))
    }
    for name in table.direct.union(&table.delayed) {
        let options: Vec<_> = locations
            .iter()
            .map(|d| d.join(name))
            .filter(|p| {
                fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && !disk::remote_or_link(&m))
            })
            .collect();
        if !options.is_empty() {
            candidates.insert(name, options);
        }
    }
    Some(json!({"direct":table.direct,"delayed":table.delayed,"local_candidates":candidates}))
}

// The name in an import table does not prove which file the loader picked.
// Limit the reverse search to adjacent executables, never the whole machine.
pub fn nearby_consumers(path: &Path) -> Option<Value> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if !name.ends_with(".dll") {
        return None;
    }
    let mut skipped = 0u64;
    let mut tested = 0u64;
    let mut hits = Vec::new();
    let mut limited = false;
    let Ok(list) = fs::read_dir(path.parent()?) else {
        return Some(json!({"read_errors":1,"matches":[]}));
    };
    for item in list {
        let Ok(e) = item else {
            skipped += 1;
            continue;
        };
        let file = e.path();
        if !file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        if tested + skipped >= 48 {
            limited = true;
            break;
        }
        if !e
            .metadata()
            .is_ok_and(|meta| meta.is_file() && !disk::remote_or_link(&meta))
        {
            skipped += 1;
            continue;
        }
        let Ok(t) = imports(&file) else {
            skipped += 1;
            continue;
        };
        tested += 1;
        if t.direct.contains(&name) || t.delayed.contains(&name) {
            hits.push(json!({"path":file,"direct":t.direct.contains(&name),"delayed":t.delayed.contains(&name)}));
        }
    }
    Some(json!({"checked":tested,"read_errors":skipped,"limited":limited,"matches":hits}))
}
