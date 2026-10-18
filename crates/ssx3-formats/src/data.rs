//! The game's data as one read-only file system (`docs/install-plan.md`, step 1).
//!
//! Files are named by the paths `ssx3-extract extract` writes under
//! `extracted/` (`DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb`, `SLES_516.97`), and
//! come either from such a folder (the dev path) or straight from the disc
//! image: ISO 9660 directories indexed once, the `.BIG` archives (and the
//! archives nested in them, RefPack-compressed or not) indexed the first time
//! a path goes into them, members decompressed when read and kept in a
//! bounded cache. Only the files `extract` converts (`.wav`, `.mpg`, `.png`,
//! `.json`, split speech `.asf`) aren't there.
//!
//! The game builds its paths as before, from a root (`--world`'s folder six
//! levels up). [`install`] makes one source the process's: the free functions
//! here ([`read`], [`exists`], [`read_dir`], [`open`] …) then resolve a path
//! under that root from it, and any other path (settings, saves, traces) from
//! the disk, so they replace `std::fs`'s for every reader of game data. With
//! nothing installed they are `std::fs`'s.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use crate::{big, iso, refpack};

/// The root the game's paths start from when the data is a disc image: a name
/// no folder can have on Windows, so it never meets a real one.
pub const DISC_ROOT: &str = "<disc>";

/// Files bigger than this aren't kept in the cache (the music and movies are
/// streamed with [`open`]).
const CACHE_FILE_MAX: usize = 64 << 20;
/// What the cache holds at most.
const CACHE_BUDGET: usize = 384 << 20;

/// Where the game's data comes from.
pub struct GameData {
    root: PathBuf,
    source: Source,
}

enum Source {
    Dir,
    Iso(IsoSource),
}

impl GameData {
    /// An extracted folder: its files as they are on the disk.
    pub fn dir(dir: impl Into<PathBuf>) -> Self {
        Self { root: dir.into(), source: Source::Dir }
    }

    /// The disc image at `iso`, its paths under [`DISC_ROOT`].
    pub fn iso(iso: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self { root: PathBuf::from(DISC_ROOT), source: Source::Iso(IsoSource::open_image(iso.as_ref())?) })
    }

    /// The folder the game's paths start from: the extracted folder, or [`DISC_ROOT`].
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The image's path, if the data is one.
    pub fn iso_path(&self) -> Option<&Path> {
        match &self.source {
            Source::Iso(s) => Some(&s.path),
            Source::Dir => None,
        }
    }

    /// The file at data path `rel` (`DATA/CONFIG/MIX.INF`).
    pub fn read_rel(&self, rel: &str) -> io::Result<Arc<[u8]>> {
        self.read(&self.root.join(rel))
    }

    /// The file at `path` (under [`root`](Self::root), or anywhere on the disk).
    pub fn read(&self, path: &Path) -> io::Result<Arc<[u8]>> {
        match self.on_disc(path) {
            Some((iso, parts)) => iso.read(&parts),
            None => std::fs::read(path).map(Arc::from),
        }
    }

    pub fn exists(&self, path: &Path) -> bool {
        match self.on_disc(path) {
            Some((iso, parts)) => iso.lookup(&parts).is_some(),
            None => path.exists(),
        }
    }

    pub fn is_file(&self, path: &Path) -> bool {
        match self.on_disc(path) {
            Some((iso, parts)) => iso.lookup(&parts).is_some_and(|id| !iso.is_dir(id)),
            None => path.is_file(),
        }
    }

    pub fn is_dir(&self, path: &Path) -> bool {
        match self.on_disc(path) {
            Some((iso, parts)) => iso.lookup(&parts).is_some_and(|id| iso.is_dir(id)),
            None => path.is_dir(),
        }
    }

    /// A file's length in bytes (decompressed).
    pub fn len(&self, path: &Path) -> io::Result<u64> {
        match self.on_disc(path) {
            Some((iso, parts)) => iso.open(&parts).map(|r| r.len()),
            None => std::fs::metadata(path).map(|m| m.len()),
        }
    }

    /// A folder's entries: on the disk in the order the system gives them, on
    /// the disc in the order NTFS lists an extracted folder's (by uppercased name).
    pub fn read_dir(&self, path: &Path) -> io::Result<ReadDir> {
        let entries: Vec<io::Result<DirEntry>> = match self.on_disc(path) {
            Some((iso, parts)) => {
                let names = iso.list(&parts).ok_or_else(|| not_found(path))?;
                names.into_iter().map(|name| Ok(DirEntry { path: path.join(&name), name })).collect()
            }
            None => std::fs::read_dir(path)?.map(|e| e.map(|e| DirEntry { path: e.path(), name: e.file_name().to_string_lossy().into_owned() })).collect(),
        };
        Ok(ReadDir(entries.into_iter()))
    }

    /// A file to read in pieces (music, movies): on the disc, a stored
    /// file's bytes are read from the image as asked, a compressed one whole.
    pub fn open(&self, path: &Path) -> io::Result<DataReader> {
        match self.on_disc(path) {
            Some((iso, parts)) => iso.open(&parts),
            None => {
                let file = File::open(path)?;
                let len = file.metadata()?.len();
                Ok(DataReader { inner: Inner::File(io::BufReader::new(file)), len })
            }
        }
    }

    /// `path`'s components below the root, if the disc holds it.
    fn on_disc(&self, path: &Path) -> Option<(&IsoSource, Vec<String>)> {
        let Source::Iso(iso) = &self.source else { return None };
        let rest = path.strip_prefix(&self.root).ok()?;
        let mut parts: Vec<String> = Vec::new();
        for c in rest.components() {
            match c {
                Component::Normal(p) => parts.push(p.to_string_lossy().into_owned()),
                Component::ParentDir => {
                    parts.pop();
                }
                _ => {}
            }
        }
        Some((iso, parts))
    }
}

/// A folder's entries, as `std::fs::ReadDir` gives them.
pub struct ReadDir(std::vec::IntoIter<io::Result<DirEntry>>);

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next()
    }
}

/// One file of the disc's data, as [`GameData::files`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscFile {
    /// Its path in the data, `/`-separated (`DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb`):
    /// where `ssx3-extract extract` writes it under its folder.
    pub path: String,
    /// The bytes it takes in the image (compressed, for a compressed
    /// member): the work of reading it, for a progress bar.
    pub stored: u64,
}

impl GameData {
    /// Every file of the disc's data, as `extract` lays it out (the
    /// converted audio and movies aren't among them), in listing order;
    /// empty for an extracted folder. Indexes every archive (about a
    /// second and a half for the retail disc).
    pub fn files(&self) -> Vec<DiscFile> {
        let mut out = Vec::new();
        if let Source::Iso(iso) = &self.source {
            iso.walk(0, "", &mut out);
        }
        out
    }

    /// Writes every file of the disc's data under `out`, as
    /// `ssx3-extract extract` does (without its conversions): an install's
    /// one-time extraction. `progress(done, total)` counts stored bytes
    /// ([`DiscFile::stored`]) after each file; returning `false` stops.
    pub fn extract_to(&self, out: &Path, mut progress: impl FnMut(u64, u64) -> bool) -> io::Result<()> {
        let files = self.files();
        let total = files.iter().map(|f| f.stored).sum();
        let mut done = 0;
        for f in &files {
            let dest = out.join(&f.path);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut from = self.open(&self.root.join(&f.path))?;
            io::copy(&mut from, &mut io::BufWriter::new(File::create(&dest)?))?;
            done += f.stored;
            if !progress(done, total) {
                break;
            }
        }
        Ok(())
    }
}

/// One entry of [`read_dir`].
#[derive(Debug, Clone)]
pub struct DirEntry {
    path: PathBuf,
    name: String,
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    pub fn file_name(&self) -> OsString {
        OsString::from(&self.name)
    }
}

fn not_found(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("{}: not in the game's data", path.display()))
}

// ---------------------------------------------------------------------------
// The process's source.

static CURRENT: RwLock<Option<Arc<GameData>>> = RwLock::new(None);

/// Makes `data` the process's source for the free functions below.
pub fn install(data: GameData) -> Arc<GameData> {
    let data = Arc::new(data);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(data.clone());
    data
}

/// The installed source, if any.
pub fn current() -> Option<Arc<GameData>> {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The root the game's paths start from, if a source is installed.
pub fn root() -> Option<PathBuf> {
    current().map(|d| d.root.clone())
}

/// `std::fs::read`, through the installed source.
pub fn read(path: impl AsRef<Path>) -> io::Result<Arc<[u8]>> {
    match current() {
        Some(d) => d.read(path.as_ref()),
        None => std::fs::read(path).map(Arc::from),
    }
}

/// `std::fs::read_to_string`, through the installed source.
pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    let bytes = read(path)?;
    String::from_utf8(bytes.to_vec()).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// `Path::exists`, through the installed source.
pub fn exists(path: impl AsRef<Path>) -> bool {
    match current() {
        Some(d) => d.exists(path.as_ref()),
        None => path.as_ref().exists(),
    }
}

/// `Path::is_file`, through the installed source.
pub fn is_file(path: impl AsRef<Path>) -> bool {
    match current() {
        Some(d) => d.is_file(path.as_ref()),
        None => path.as_ref().is_file(),
    }
}

/// `Path::is_dir`, through the installed source.
pub fn is_dir(path: impl AsRef<Path>) -> bool {
    match current() {
        Some(d) => d.is_dir(path.as_ref()),
        None => path.as_ref().is_dir(),
    }
}

/// `std::fs::read_dir`, through the installed source.
pub fn read_dir(path: impl AsRef<Path>) -> io::Result<ReadDir> {
    match current() {
        Some(d) => d.read_dir(path.as_ref()),
        None => GameData::dir(PathBuf::new()).read_dir(path.as_ref()),
    }
}

/// `File::open` for reading, through the installed source.
pub fn open(path: impl AsRef<Path>) -> io::Result<DataReader> {
    match current() {
        Some(d) => d.open(path.as_ref()),
        None => GameData::dir(PathBuf::new()).open(path.as_ref()),
    }
}

/// A file's length in bytes, through the installed source.
pub fn len(path: impl AsRef<Path>) -> io::Result<u64> {
    match current() {
        Some(d) => d.len(path.as_ref()),
        None => std::fs::metadata(path).map(|m| m.len()),
    }
}

/// A path given in a dump (`extracted/DATA/WORLDS/…`) as a path in the data:
/// from its `DATA` folder on (a path without one as it is).
pub fn data_path(path: &Path) -> PathBuf {
    let comps: Vec<Component> = path.components().collect();
    let at = comps.iter().position(|c| c.as_os_str().eq_ignore_ascii_case("DATA")).unwrap_or(0);
    comps[at..].iter().collect()
}

/// Installs the disc image `iso` and returns `world` (a path in the data or
/// in a dump) as a path in it: the tools' `--iso`.
pub fn install_iso(iso: &Path, world: &Path) -> io::Result<PathBuf> {
    let d = install(GameData::iso(iso)?);
    Ok(d.root().join(data_path(world)))
}

/// A relative path with only normal components, as `extract` writes a
/// member's name: no `..`, roots or drive letters, and `_` for the
/// characters Windows rejects (some archives name nested archives `*.mpf`).
pub fn safe_components(name: &str) -> impl Iterator<Item = String> + '_ {
    name.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != "..").map(|p| p.replace([':', '*', '?', '"', '<', '>', '|'], "_"))
}

// ---------------------------------------------------------------------------
// Reading in pieces.

/// A file opened with [`open`]: `Read + Seek`, and its length.
pub struct DataReader {
    inner: Inner,
    len: u64,
}

enum Inner {
    File(io::BufReader<File>),
    Mem(io::Cursor<Arc<[u8]>>),
    Range { file: Arc<File>, start: u64, pos: u64 },
}

impl DataReader {
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Read for DataReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.inner {
            Inner::File(f) => f.read(buf),
            Inner::Mem(c) => c.read(buf),
            Inner::Range { file, start, pos } => {
                let n = (self.len.saturating_sub(*pos)).min(buf.len() as u64) as usize;
                if n == 0 {
                    return Ok(0);
                }
                read_at(file, &mut buf[..n], *start + *pos)?;
                *pos += n as u64;
                Ok(n)
            }
        }
    }
}

impl Seek for DataReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match &mut self.inner {
            Inner::File(f) => f.seek(to),
            Inner::Mem(c) => c.seek(to),
            Inner::Range { pos, .. } => {
                let next = match to {
                    SeekFrom::Start(n) => Some(n),
                    SeekFrom::End(d) => self.len.checked_add_signed(d),
                    SeekFrom::Current(d) => pos.checked_add_signed(d),
                };
                *pos = next.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
                Ok(*pos)
            }
        }
    }
}

/// Fills `buf` from `file` at `offset`, without moving a shared cursor.
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.read_exact_at(buf, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let (mut done, mut offset) = (0, offset);
        while done < buf.len() {
            match file.seek_read(&mut buf[done..], offset)? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => {
                    done += n;
                    offset += n as u64;
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// The disc image.

/// Where a file's bytes are, before decompression.
#[derive(Clone, Copy, Debug)]
enum Src {
    /// A range of the image.
    Disc { offset: u64, len: u64 },
    /// A range of another node's (decompressed) contents: a nested archive's member.
    In { parent: usize, offset: u32, len: u32 },
}

#[derive(Clone, Copy, Debug)]
struct Loc {
    src: Src,
    /// An archive member: RefPack-compressed if it starts like it. A file on
    /// the disc itself is written as it is.
    member: bool,
}

#[derive(Debug)]
enum State {
    /// A folder, or an archive whose index is read: children by lowercased name.
    Dir(HashMap<String, usize>),
    /// Not yet looked at: a file, or an archive (`BIGF`/`BIG4`) to index.
    Unknown,
    File,
    /// A member `extract` couldn't write (it doesn't decompress, or its archive doesn't parse).
    Gone,
}

#[derive(Debug)]
struct Node {
    name: String,
    loc: Option<Loc>,
    state: State,
}

struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    /// `name`'s node under `dir`, made as `make` if missing.
    fn child(&mut self, dir: usize, name: &str, make: impl FnOnce() -> Node) -> usize {
        let key = name.to_ascii_lowercase();
        if let State::Dir(children) = &self.nodes[dir].state
            && let Some(&id) = children.get(&key)
        {
            return id;
        }
        let id = self.nodes.len();
        self.nodes.push(make());
        if let State::Dir(children) = &mut self.nodes[dir].state {
            children.insert(key, id);
        }
        id
    }
}

struct IsoSource {
    path: PathBuf,
    file: Arc<File>,
    tree: RwLock<Tree>,
    cache: Mutex<Cache>,
}

impl IsoSource {
    fn open_image(path: &Path) -> io::Result<Self> {
        let mut disc = iso::Iso::open(io::BufReader::new(File::open(path)?)).map_err(io::Error::other)?;
        let entries = disc.walk().map_err(io::Error::other)?;
        let file = Arc::new(disc.into_inner().into_inner());
        let mut tree = Tree { nodes: vec![Node { name: String::new(), loc: None, state: State::Dir(HashMap::new()) }] };
        for e in entries {
            let mut dir = 0;
            let parts: Vec<&str> = e.path.split('/').collect();
            for (i, part) in parts.iter().enumerate() {
                let last = i + 1 == parts.len();
                let loc = (last && !e.is_dir).then_some(Loc { src: Src::Disc { offset: e.offset(), len: e.size.into() }, member: false });
                dir = tree.child(dir, part, || Node {
                    name: part.to_string(),
                    loc,
                    state: if loc.is_some() { State::Unknown } else { State::Dir(HashMap::new()) },
                });
            }
        }
        Ok(Self { path: path.to_path_buf(), file, tree: RwLock::new(tree), cache: Mutex::new(Cache::default()) })
    }

    /// The node at `parts`, indexing archives on the way.
    fn lookup(&self, parts: &[String]) -> Option<usize> {
        let mut id = 0;
        for part in parts {
            self.settle(id);
            let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
            let State::Dir(children) = &tree.nodes[id].state else { return None };
            id = *children.get(&part.to_ascii_lowercase())?;
        }
        self.settle(id);
        let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
        (!matches!(tree.nodes[id].state, State::Gone)).then_some(id)
    }

    fn is_dir(&self, id: usize) -> bool {
        self.settle(id);
        matches!(self.tree.read().unwrap_or_else(|e| e.into_inner()).nodes[id].state, State::Dir(_))
    }

    /// Decides whether an unknown node is a file or an archive (indexing it).
    fn settle(&self, id: usize) {
        let loc = {
            let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
            let node = &tree.nodes[id];
            match (&node.state, node.loc) {
                (State::Unknown, Some(loc)) => loc,
                _ => return,
            }
        };
        let (state, members) = match self.probe(id, loc) {
            Ok(Some((members, base))) => (State::Dir(HashMap::new()), Some((members, base))),
            Ok(None) => (State::File, None),
            Err(_) => (State::Gone, None),
        };
        let mut tree = self.tree.write().unwrap_or_else(|e| e.into_inner());
        if !matches!(tree.nodes[id].state, State::Unknown) {
            return;
        }
        tree.nodes[id].state = state;
        let Some((members, base)) = members else { return };
        for m in members {
            // Empty members named like `*.mpf` are placeholders, not files.
            if m.size == 0 && m.name.contains('*') {
                continue;
            }
            let src = match base {
                Some(offset) => Src::Disc { offset: offset + u64::from(m.offset), len: m.size.into() },
                None => Src::In { parent: id, offset: m.offset, len: m.size },
            };
            let parts: Vec<String> = safe_components(&m.name).collect();
            let mut dir = id;
            for (i, part) in parts.iter().enumerate() {
                let last = i + 1 == parts.len();
                if !matches!(tree.nodes[dir].state, State::Dir(_)) {
                    break; // A file where `extract` needed a folder: it couldn't write this one.
                }
                let next = tree.child(dir, part, || Node { name: part.clone(), loc: None, state: State::Dir(HashMap::new()) });
                if last {
                    // A later member of the same name overwrites an earlier one.
                    let node = &mut tree.nodes[next];
                    if node.loc.is_some() || matches!(&node.state, State::Dir(c) if c.is_empty()) {
                        node.loc = Some(Loc { src, member: true });
                        node.state = State::Unknown;
                    }
                }
                dir = next;
            }
        }
        // The cached contents of what was settled are kept: its members read from them.
    }

    /// An archive's members, and the image offset its members are at when
    /// it is stored in the image as it is (`None`: they're in its contents).
    #[allow(clippy::type_complexity)]
    fn probe(&self, id: usize, loc: Loc) -> io::Result<Option<(Vec<big::Member>, Option<u64>)>> {
        if let (Src::Disc { offset, len }, false) = (loc.src, loc.member) {
            // A file on the disc: an archive if its first bytes say so; only its header is read.
            let mut first = vec![0u8; len.min(16) as usize];
            read_at(&self.file, &mut first, offset)?;
            if !(first.starts_with(b"BIGF") || first.starts_with(b"BIG4")) {
                return Ok(None);
            }
            let header_len = big::header_len(&first).map_err(io::Error::other)?;
            let mut header = vec![0u8; header_len.min(len as usize)];
            read_at(&self.file, &mut header, offset)?;
            let index = big::parse_index(&header).map_err(io::Error::other)?;
            return Ok(Some((index.members, Some(offset))));
        }
        let data = self.data(id, loc)?;
        if !(data.starts_with(b"BIGF") || data.starts_with(b"BIG4")) {
            return Ok(None);
        }
        let index = big::parse_index(&data).map_err(io::Error::other)?;
        // `extract` skips a member that overruns its archive.
        let members = index.members.into_iter().filter(|m| (m.offset as usize).checked_add(m.size as usize).is_some_and(|end| end <= data.len())).collect();
        Ok(Some((members, None)))
    }

    /// A node's contents, decompressed, from the cache if there.
    fn data(&self, id: usize, loc: Loc) -> io::Result<Arc<[u8]>> {
        if let Some(d) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            return Ok(d);
        }
        let raw: Vec<u8> = match loc.src {
            Src::Disc { offset, len } => {
                let mut buf = vec![0u8; len as usize];
                read_at(&self.file, &mut buf, offset)?;
                buf
            }
            Src::In { parent, offset, len } => {
                let ploc = self.tree.read().unwrap_or_else(|e| e.into_inner()).nodes[parent].loc.ok_or_else(|| io::Error::other("an archive without contents"))?;
                let pdata = self.data(parent, ploc)?;
                pdata.get(offset as usize..offset as usize + len as usize).ok_or_else(|| io::Error::other("a member overruns its archive"))?.to_vec()
            }
        };
        let data: Arc<[u8]> = if loc.member && refpack::is_refpack(&raw) { refpack::decompress(&raw).map_err(io::Error::other)?.into() } else { raw.into() };
        if data.len() <= CACHE_FILE_MAX {
            self.cache.lock().unwrap_or_else(|e| e.into_inner()).put(id, data.clone());
        }
        Ok(data)
    }

    fn file_loc(&self, parts: &[String]) -> io::Result<(usize, Loc)> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, format!("{}: not on the disc", parts.join("/")));
        let id = self.lookup(parts).ok_or_else(missing)?;
        let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
        match (&tree.nodes[id].state, tree.nodes[id].loc) {
            (State::File, Some(loc)) => Ok((id, loc)),
            (State::Dir(_), _) => Err(io::Error::other(format!("{}: a folder", parts.join("/")))),
            _ => Err(missing()),
        }
    }

    fn read(&self, parts: &[String]) -> io::Result<Arc<[u8]>> {
        let (id, loc) = self.file_loc(parts)?;
        self.data(id, loc)
    }

    fn open(&self, parts: &[String]) -> io::Result<DataReader> {
        let (id, loc) = self.file_loc(parts)?;
        if let Src::Disc { offset, len } = loc.src {
            let mut first = [0u8; 5];
            if len >= 5 {
                read_at(&self.file, &mut first, offset)?;
            }
            // Stored as it is (a file on the disc, or a member that isn't compressed): read in place.
            if !(loc.member && refpack::is_refpack(&first)) {
                return Ok(DataReader { inner: Inner::Range { file: self.file.clone(), start: offset, pos: 0 }, len });
            }
        }
        let data = self.data(id, loc)?;
        Ok(DataReader { len: data.len() as u64, inner: Inner::Mem(io::Cursor::new(data)) })
    }

    /// Every file under `id` (settling every archive), depth first in listing order.
    fn walk(&self, id: usize, prefix: &str, out: &mut Vec<DiscFile>) {
        self.settle(id);
        let children: Vec<(String, usize)> = {
            let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
            let State::Dir(children) = &tree.nodes[id].state else { return };
            let mut c: Vec<(String, usize)> = children.values().map(|&c| (tree.nodes[c].name.clone(), c)).collect();
            c.sort_by_key(|(n, _)| n.to_ascii_uppercase());
            c
        };
        for (name, c) in children {
            let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            self.settle(c);
            let (state_is_dir, loc) = {
                let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
                (matches!(tree.nodes[c].state, State::Dir(_)), (matches!(tree.nodes[c].state, State::File)).then_some(tree.nodes[c].loc).flatten())
            };
            if state_is_dir {
                self.walk(c, &path, out);
            } else if let Some(loc) = loc {
                let stored = match loc.src {
                    Src::Disc { len, .. } => len,
                    Src::In { len, .. } => len.into(),
                };
                out.push(DiscFile { path, stored });
            }
        }
    }

    fn list(&self, parts: &[String]) -> Option<Vec<String>> {
        let id = self.lookup(parts)?;
        self.settle(id);
        let child_ids: Vec<usize> = {
            let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
            let State::Dir(children) = &tree.nodes[id].state else { return None };
            children.values().copied().collect()
        };
        // The entries aren't settled here (listing a folder of nested
        // archives would decompress them all): a member found not to
        // decompress (`extract` didn't write it; none on the retail disc,
        // `tests/data_retail.rs`) is left out once something has tried it.
        let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
        let mut names: Vec<String> = child_ids.iter().filter(|&&c| !matches!(tree.nodes[c].state, State::Gone)).map(|&c| tree.nodes[c].name.clone()).collect();
        names.sort_by_key(|n| n.to_ascii_uppercase());
        Some(names)
    }
}

/// The decompressed files read lately, up to [`CACHE_BUDGET`] bytes.
#[derive(Default)]
struct Cache {
    files: HashMap<usize, (Arc<[u8]>, u64)>,
    bytes: usize,
    clock: u64,
}

impl Cache {
    fn get(&mut self, id: usize) -> Option<Arc<[u8]>> {
        self.clock += 1;
        let (data, used) = self.files.get_mut(&id)?;
        *used = self.clock;
        Some(data.clone())
    }

    fn put(&mut self, id: usize, data: Arc<[u8]>) {
        self.clock += 1;
        self.bytes += data.len();
        if let Some((old, _)) = self.files.insert(id, (data, self.clock)) {
            self.bytes -= old.len();
        }
        while self.bytes > CACHE_BUDGET && self.files.len() > 1 {
            let (&oldest, _) = self.files.iter().min_by_key(|(_, (_, used))| *used).expect("not empty");
            let (old, _) = self.files.remove(&oldest).expect("present");
            self.bytes -= old.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_disc() -> PathBuf {
        // The synthetic disc of `iso.rs`, with `DATA/X.BIN` replaced by an
        // archive holding a stored member, a compressed one and a nested archive.
        let nested = big::build(&[("data\\inner.txt", b"inside")]);
        let packed = [0x10, 0xFB, 0, 0, 5, 0xE0, b'a', b'b', b'c', b'd', 0xFD, b'e'];
        let archive = big::build(&[("data/a.txt", b"hello"), ("data/b.bin", &packed), ("data/n.big", &nested), ("*.mpf", b"")]);
        let mut img = crate::iso::tests::tiny_iso();
        let s = iso::SECTOR as usize;
        // Point `DATA/X.BIN` (sector 21, record in sector 19) at the archive.
        img.resize(21 * s + archive.len().div_ceil(s) * s, 0);
        img[21 * s..21 * s + archive.len()].copy_from_slice(&archive);
        let dir = &mut img[19 * s..20 * s];
        let at = dir.windows(7).position(|w| w == b"X.BIN;1").unwrap() - 33;
        dir[at + 10..at + 14].copy_from_slice(&(archive.len() as u32).to_le_bytes());
        let path = std::env::temp_dir().join(format!("ssx3-data-test-{}.iso", std::process::id()));
        std::fs::write(&path, img).unwrap();
        path
    }

    #[test]
    fn reads_a_synthetic_disc() {
        let path = tiny_disc();
        let d = GameData::iso(&path).unwrap();
        let root = Path::new(DISC_ROOT);
        assert_eq!(&*d.read(&root.join("README.TXT")).unwrap(), b"hello");
        assert_eq!(&*d.read(&root.join("data/x.bin/data/a.txt")).unwrap(), b"hello");
        assert_eq!(&*d.read(&root.join("DATA/X.BIN/data/b.bin")).unwrap(), b"abcde");
        assert_eq!(&*d.read(&root.join("DATA/X.BIN/data/n.big/data/inner.txt")).unwrap(), b"inside");
        assert!(d.is_dir(&root.join("DATA/X.BIN/data/n.big")) && d.is_file(&root.join("DATA/X.BIN/data/a.txt")));
        assert!(!d.exists(&root.join("DATA/X.BIN/_.mpf")) && !d.exists(&root.join("DATA/NOPE")));
        let names: Vec<_> = d.read_dir(&root.join("DATA/X.BIN/data")).unwrap().flatten().map(|e| e.name).collect();
        assert_eq!(names, ["a.txt", "b.bin", "n.big"]);
        let mut r = d.open(&root.join("DATA/X.BIN/data/a.txt")).unwrap();
        r.seek(SeekFrom::Start(1)).unwrap();
        let mut s = String::new();
        r.read_to_string(&mut s).unwrap();
        assert_eq!((s.as_str(), r.len()), ("ello", 5));
        let files: Vec<_> = d.files().into_iter().map(|f| (f.path, f.stored)).collect();
        let want = [("DATA/X.BIN/data/a.txt", 5), ("DATA/X.BIN/data/b.bin", 12), ("DATA/X.BIN/data/n.big/data/inner.txt", 6), ("README.TXT", 5)];
        assert_eq!(files, want.map(|(p, n)| (p.to_string(), n)));
        let out = std::env::temp_dir().join(format!("ssx3-data-test-{}", std::process::id()));
        d.extract_to(&out, |_, _| true).unwrap();
        assert_eq!(std::fs::read(out.join("DATA/X.BIN/data/b.bin")).unwrap(), b"abcde");
        let _ = std::fs::remove_dir_all(out);
        // A path outside the root is the disk's.
        assert!(d.exists(&path));
        drop(d);
        let _ = std::fs::remove_file(path);
    }
}
