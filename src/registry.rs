// Read software registrations only. Never invoke the registered commands.
use crate::disk;
use std::{
    collections::BTreeSet,
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::null_mut,
};
type Key = *mut c_void;
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(key: Key, sub: *const u16, opt: u32, access: u32, out: *mut Key) -> i32;
    fn RegCloseKey(key: Key) -> i32;
    fn RegEnumKeyExW(
        key: Key,
        index: u32,
        name: *mut u16,
        n: *mut u32,
        res: *mut u32,
        class: *mut u16,
        len: *mut u32,
        time: *mut c_void,
    ) -> i32;
    fn RegQueryValueExW(
        key: Key,
        name: *const u16,
        res: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        bytes: *mut u32,
    ) -> i32;
}
struct Opened(Key);
impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn open(k: Key, s: &[u16], mask: u32) -> Option<Opened> {
    let mut out = null_mut();
    (unsafe { RegOpenKeyExW(k, s.as_ptr(), 0, mask, &mut out) } == 0).then(|| Opened(out))
}
fn value(k: &Opened, name: &str) -> Option<String> {
    let mut b = [0u16; 4096];
    let mut bytes = size_of_val(&b) as u32;
    let mut kind = 0;
    if unsafe {
        RegQueryValueExW(
            k.0,
            wide(name).as_ptr(),
            null_mut(),
            &mut kind,
            b.as_mut_ptr().cast(),
            &mut bytes,
        )
    } != 0
        || !matches!(kind, 1 | 2)
    {
        return None;
    }
    let s = String::from_utf16(&b[..bytes as usize / 2]).ok()?;
    let s = s.trim_end_matches('\0').trim().trim_matches('"');
    (!s.is_empty() && !s.chars().any(char::is_control)).then(|| s.to_owned())
}
pub struct Apps {
    pub items: BTreeSet<(String, PathBuf, &'static str)>,
    pub failures: u32,
}
impl Apps {
    // Some installers publish a product key but no install location. Require
    // an independent uninstall entry, a matching folder name and a real EXE.
    fn product_folder(&mut self, hive: Key, view: u32, name: &str) {
        if name.contains(['\\', '/']) || name.len() > 256 {
            return;
        }
        let mut title = String::new();
        for word in name.split_whitespace() {
            if !title.is_empty()
                && word
                    .trim_start_matches(['v', 'V'])
                    .starts_with(|c: char| c.is_ascii_digit())
            {
                break;
            }
            if !title.is_empty() {
                title.push(' ')
            }
            title.push_str(word)
        }
        let norm = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        if norm(&title).len() < 3 {
            return;
        }
        let Some(key) = open(hive, &wide(&format!(r"Software\{title}")), view | 1) else {
            return;
        };
        for field in ["InstallPath", "InstallDir", "Path", "Path64"] {
            let Some(path) = value(&key, field).and_then(|s| disk::normalize(Path::new(""), &s))
            else {
                continue;
            };
            if path.components().count() < 3
                || path
                    .file_name()
                    .is_none_or(|leaf| norm(&leaf.to_string_lossy()) != norm(&title))
            {
                continue;
            }
            if !disk::plain(&path).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            if std::fs::read_dir(&path).is_ok_and(|it| {
                it.flatten().take(1024).any(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                        && entry
                            .metadata()
                            .is_ok_and(|md| md.is_file() && !disk::remote_or_link(&md))
                })
            }) {
                self.items
                    .insert((name.to_owned(), path, "ProductRegistry"));
                break;
            }
        }
    }
    // Python's uninstall icon often points at a cached installer, not its interpreter.
    fn python(&mut self, hive: Key, view: u32) {
        let branch = wide(r"Software\Python\PythonCore");
        let Some(dir) = open(hive, &branch, view | 8) else {
            return;
        };
        for i in 0..512 {
            let mut tag = [0u16; 512];
            let mut n = tag.len() as u32;
            let code = unsafe {
                RegEnumKeyExW(
                    dir.0,
                    i,
                    tag.as_mut_ptr(),
                    &mut n,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if code == 259 {
                break;
            }
            if code != 0 {
                self.failures += 1;
                break;
            }
            let Ok(tag) = String::from_utf16(&tag[..n as usize]) else {
                continue;
            };
            if !crate::rules::valid_name(&tag) {
                continue;
            }
            let key = wide(&format!(r"{tag}\InstallPath"));
            let Some(entry) = open(dir.0, &key, view | 1) else {
                continue;
            };
            let Some(path) = value(&entry, "").and_then(|v| disk::normalize(Path::new(""), &v))
            else {
                continue;
            };
            if path.components().count() < 3 {
                continue;
            }
            let exe = value(&entry, "ExecutablePath")
                .and_then(|v| disk::normalize(Path::new(""), &v))
                .unwrap_or_else(|| path.join("python.exe"));
            if exe
                .parent()
                .is_some_and(|dir| disk::key(dir) == disk::key(&path))
                && disk::plain(&exe).is_ok_and(|md| md.is_file())
            {
                self.items
                    .insert((format!("Python {tag}"), path, "PythonCore/InstallPath"));
            }
        }
    }
    pub fn load() -> Self {
        let mut a = Self {
            items: BTreeSet::new(),
            failures: 0,
        };
        let branch = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall");
        for hive in [0x80000001u32, 0x80000002u32] {
            for view in [0x100, 0x200] {
                a.python(hive as i32 as isize as Key, view);
                let Some(dir) = open(hive as i32 as isize as Key, &branch, view | 8) else {
                    a.failures += 1;
                    continue;
                };
                for i in 0..65536 {
                    let mut buf = [0u16; 512];
                    let mut n = buf.len() as u32;
                    let code = unsafe {
                        RegEnumKeyExW(
                            dir.0,
                            i,
                            buf.as_mut_ptr(),
                            &mut n,
                            null_mut(),
                            null_mut(),
                            null_mut(),
                            null_mut(),
                        )
                    };
                    if code == 259 {
                        break;
                    }
                    if code != 0 {
                        a.failures += 1;
                        break;
                    }
                    let Some(k) = open(dir.0, &buf, view | 1) else {
                        a.failures += 1;
                        continue;
                    };
                    let Some(name) = value(&k, "DisplayName") else {
                        continue;
                    };
                    let mut matched = false;
                    for field in ["InstallLocation", "DisplayIcon"] {
                        let Some(s) = value(&k, field) else { continue };
                        let raw = if field == "DisplayIcon" {
                            s.rsplit_once(',')
                                .filter(|(_, x)| x.trim().parse::<i32>().is_ok())
                                .map(|(p, _)| p)
                                .unwrap_or(&s)
                        } else {
                            &s
                        };
                        let Some(mut path) = disk::normalize(Path::new(""), raw) else {
                            continue;
                        };
                        if field == "DisplayIcon" {
                            if !path.extension().is_some_and(|x| {
                                x.eq_ignore_ascii_case("exe") || x.eq_ignore_ascii_case("ico")
                            }) {
                                continue;
                            }
                            path.pop();
                        }
                        let key = disk::key(&path);
                        if field == "DisplayIcon" && key.contains(r"\package cache\") {
                            continue;
                        }
                        if path.components().count() <= 2
                            || [
                                r"\program files",
                                r"\program files (x86)",
                                r"\windows",
                                r"\windows\system32",
                                r"\users",
                                r"\programdata",
                                r"\desktop",
                                r"\桌面",
                                r"\downloads",
                                r"\下载",
                            ]
                            .iter()
                            .any(|s| key.ends_with(s))
                        {
                            continue;
                        }
                        a.items.insert((name.clone(), path, field));
                        matched = true;
                        break;
                    }
                    if !matched {
                        a.product_folder(hive as i32 as isize as Key, view, &name);
                    }
                }
            }
        }
        a
    }
    pub fn for_path(&self, p: &Path) -> Vec<(&str, &Path, &str)> {
        let k = disk::key(p);
        self.items
            .iter()
            .filter(|(_, r, _)| Path::new(&k).starts_with(disk::key(r)))
            .map(|(name, path, field)| (name.as_str(), path.as_path(), *field))
            .collect()
    }
}
