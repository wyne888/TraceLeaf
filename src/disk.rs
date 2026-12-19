use std::ffi::{OsString, c_void};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::{
    ffi::{OsStrExt, OsStringExt},
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Component, Path, PathBuf};

pub type Id = (u64, [u8; 16]);
#[derive(Debug)]
pub struct Info {
    pub bytes: u64,
    pub allocated: u64,
    pub links: u32,
    pub id: Option<Id>,
}

#[repr(C)]
#[derive(Default)]
struct Standard {
    allocation: i64,
    eof: i64,
    links: u32,
    delete_pending: u8,
    directory: u8,
}
#[repr(C)]
#[derive(Default)]
struct FileId {
    volume: u64,
    id: [u8; 16],
}
type Handle = *mut c_void;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandleEx(h: Handle, class: u32, buf: *mut c_void, len: u32) -> i32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn FindFirstFileNameW(path: *const u16, flags: u32, n: *mut u32, buf: *mut u16) -> Handle;
    fn FindNextFileNameW(h: Handle, n: *mut u32, buf: *mut u16) -> i32;
    fn FindClose(h: Handle) -> i32;
}

pub(crate) fn open(p: &Path, content: bool) -> io::Result<File> {
    // FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL.
    File::options()
        .access_mode(if content { 0x80000000 } else { 0x80 })
        .custom_flags(0x00200000 | 0x00100000)
        .open(p)
}

pub fn info(p: &Path) -> io::Result<Info> {
    let f = open(p, false)?;
    let h = f.as_raw_handle();
    let mut s = Standard::default();
    // Both buffers are repr(C), live for the call, and the file owns the handle.
    if unsafe {
        GetFileInformationByHandleEx(
            h,
            1,
            (&mut s as *mut Standard).cast(),
            size_of::<Standard>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if s.links == 0 || s.directory != 0 || s.delete_pending != 0 || s.allocation < 0 || s.eof < 0 {
        return Err(io::Error::other("文件状态发生变化"));
    }
    let id = if s.links > 1 {
        let mut i = FileId::default();
        if unsafe {
            GetFileInformationByHandleEx(
                h,
                18,
                (&mut i as *mut FileId).cast(),
                size_of::<FileId>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Some((i.volume, i.id))
    } else {
        None
    };
    Ok(Info {
        bytes: s.eof as u64,
        allocated: s.allocation as u64,
        links: s.links,
        id,
    })
}

// Only for a single file query. A directory scan never enumerates other paths on the volume.
pub fn aliases(p: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let path: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
    let mut buf = vec![0u16; 32768];
    let mut n = buf.len() as u32;
    let h = unsafe { FindFirstFileNameW(path.as_ptr(), 0, &mut n, buf.as_mut_ptr()) };
    if h as isize == -1 {
        return out;
    }
    loop {
        let mut s = p.components().next().unwrap().as_os_str().to_os_string();
        let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        s.push(OsString::from_wide(&buf[..end]));
        out.push(PathBuf::from(s));
        n = buf.len() as u32;
        if out.len() == 32 || unsafe { FindNextFileNameW(h, &mut n, buf.as_mut_ptr()) } == 0 {
            break;
        }
    }
    unsafe {
        FindClose(h);
    }
    out
}
pub fn remote_or_link(m: &fs::Metadata) -> bool {
    m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
}
pub fn is_link(m: &fs::Metadata) -> bool {
    m.file_attributes() & 0x400 != 0
}

// Lexical only. Do not resolve a junction or query a UNC path supplied in a manifest.
pub fn normalize(base: &Path, input: &str) -> Option<PathBuf> {
    let raw = input.trim().trim_matches(['"', '\'']).replace('/', "\\");
    if raw.is_empty() || raw.starts_with('\\') || raw.contains(['\0', '*', '?', '<', '>', '|', '"'])
    {
        return None;
    }
    let path = Path::new(&raw);
    if raw.contains(':') && (!path.is_absolute() || raw.get(2..)?.contains(':')) {
        return None;
    }
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    let mut result = PathBuf::new();
    for c in full.components() {
        match c {
            Component::Prefix(x) if !matches!(x.kind(), std::path::Prefix::Disk(_)) => return None,
            Component::ParentDir => {
                if !result.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            Component::Normal(x) if x.to_string_lossy().ends_with([' ', '.']) => return None,
            _ => result.push(c.as_os_str()),
        }
    }
    result.is_absolute().then_some(result)
}
pub fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

pub fn plain(p: &Path) -> io::Result<fs::Metadata> {
    let Some(Component::Prefix(pr)) = p.components().next() else {
        return Err(io::Error::other("需要本机路径"));
    };
    let std::path::Prefix::Disk(letter) = pr.kind() else {
        return Err(io::Error::other("跳过网络或设备路径"));
    };
    let root = [letter as u16, 58, 92, 0];
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return Err(io::Error::other("跳过非本地磁盘"));
    }
    let mut m = None;
    for parent in p.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let md = fs::symlink_metadata(parent)?;
        if remote_or_link(&md) {
            return Err(io::Error::other("跳过目录链接、挂载点或离线文件"));
        }
        m = Some(md);
    }
    m.ok_or_else(|| io::Error::other("无效路径"))
}

pub fn read_small(p: &Path) -> io::Result<String> {
    const LIMIT: u64 = 512 * 1024;
    let m = fs::symlink_metadata(p)?;
    if !m.is_file() || remote_or_link(&m) || m.len() > LIMIT {
        return Err(io::Error::other("文件过大或不是普通文件"));
    }
    let mut s = String::new();
    open(p, true)?.take(LIMIT + 1).read_to_string(&mut s)?;
    if s.len() > LIMIT as usize || s.contains('\0') {
        return Err(io::Error::other("非 UTF-8 文本或超出限制"));
    }
    Ok(s.trim_start_matches('\u{feff}').to_string())
}
