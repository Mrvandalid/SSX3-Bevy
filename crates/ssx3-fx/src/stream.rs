//! The world's streaming, as far as it decides what is drawn
//! (`docs/code/loading.md`): the locations' states (the zone manager), the
//! pages and their slots (`cHullPage`), the reader's pace (`cStreamMan`),
//! the views that want pages by distance from each player's eye, the
//! section requests that load and activate an event's locations
//! (`SectionMan`, `docs/code/gameflow.md`), and the GameModule's wait while
//! a view isn't streamed in. The renderer's draw test (`0x229FB8`, patches
//! `0x22A118`) takes an instance or patch only while its location is
//! active and its leaf page loaded: [`Cache::drawn`].
//!
//! What a page holds isn't modelled, only how long it takes: a page is
//! read a 32 KB chunk at a time, its chunk count from `bam.ssb`
//! (`ssx3_formats::world::ssb::group_chunks`).

use glam::Vec3;
use ssx3_formats::world::sdb::Index;

/// How long an unwanted page lives (ticks): 60 × 0.1 (`gp−0x23CC`), the
/// cache's `+0x1BF0`.
pub const PAGE_LIFE: i32 = 6;

/// The priority of a leaf page whose box holds the eye (`gp−0x23C8`), and
/// the scale of one within the view's radius (`gp−0x23C4`).
pub const INSIDE_PRIORITY: f32 = 0.8;
pub const NEAR_PRIORITY: f32 = 0.8;

/// Frames a page freed waits before its blocks go (`hullpage_tick`: more
/// than 4 drawn since).
pub const FREE_FRAMES: i32 = 4;

/// The reader's rates by stream mode (`0x441D50`, bytes a second): one
/// view, two, a location loading, no event, a blocking load.
pub const RATES: [i32; 5] = [256_000, 460_800, 819_200, 819_200, 819_200];

/// The game manager's tick rate (`+0x10`).
pub const TICK_RATE: i32 = 60;

/// A section's priority by its class (`0x44BE08`): the events' and the
/// links' sections, `TRANSP`, the skies.
pub const SECTION_PRIORITIES: [f32; 3] = [0.9, 0.91, 0.92];

/// The views (zone manager `+0x240` + 0x50·k).
pub const VIEWS: usize = 2;

/// The set-up's far plane over which a split screen's view is held
/// (`cam_stream_prefetch`, `gp−0x6C68`), and the view's wait radius: a
/// third of the far plane less (`gp−0x6C64`, 0.6666667), held to 15,000
/// – 30,000 (`gp−0x6C60`, `gp−0x6C5C`).
pub const SPLIT_FAR: f32 = 15_000.0;
pub const WAIT_SCALE: f32 = 0.666_666_7;
pub const WAIT_MIN: f32 = 15_000.0;
pub const WAIT_MAX: f32 = 30_000.0;

/// A location's state (zone manager `+0x14` + 8·i; `zones_tick` `0x3A8DA8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// 0: not loaded.
    Unloaded,
    /// 1: asked for; its base page is wanted and pinned next tick.
    Asked,
    /// 2: its base page loading.
    Loading,
    /// 3: asked to go; its pages are released next tick.
    Leave,
    /// 4: going, until its pages are free.
    Leaving,
    /// 5: loaded.
    Loaded,
    /// 6: loaded and active: drawn, and counted in the views' loaded radius.
    Active,
}

/// A page slot's state (cache `+0x3F0` + 0x18·p).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Free,
    Wanted,
    Loading,
    Loaded,
    Freeing,
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    state: Page,
    /// `+0x04`: a loaded location's base page.
    pinned: bool,
    /// `+0x0C`.
    priority: f32,
    /// `+0x10`: the tick it was last wanted.
    wanted: i32,
    /// `+0x14`: the renderer's frame when it went to [`Page::Freeing`].
    freed: i32,
    /// When its blocks last arrived (the cache's count of pages read):
    /// `chunkresolve_block_loaded` (`0x3AA9B8`) inserts each patch block
    /// into the octree as it arrives, at the head of its nodes' lists.
    arrived: u64,
}

/// A view (zone manager `+0x240` + 0x50·k): an eye pages are wanted around.
#[derive(Debug, Clone, Copy, Default)]
pub struct View {
    /// `+0x240`, set by the camera's prefetch.
    pub on: bool,
    /// `+0x250`: the eye (cm, game axes; its w taken as 1).
    pub centre: Vec3,
    /// `+0x260`, `+0x270`: the box, the centre ∓ the radius.
    min: Vec3,
    max: Vec3,
    /// `+0x280`.
    pub radius: f32,
    /// `+0x284`: how far round the eye every active location's pages are
    /// in; `+0x288` the same over every loaded location.
    pub loaded: f32,
    pub loaded_all: f32,
}

/// The reader (`cStreamMan`, cache `+0x300`): one page at a time, paced.
#[derive(Debug, Clone, Copy)]
struct Reader {
    /// `+0x90`, `+0x94`: busy, and the page being read.
    page: Option<usize>,
    /// The page's chunks still to come.
    chunks: u32,
    /// `+0xD4`: paced; the GameModule clears it while the race waits.
    paced: bool,
    /// `+0xDC`: ticks per chunk; `+0xE0` the countdown; `+0xE4` the
    /// interrupt count last seen.
    per_chunk: f32,
    countdown: f32,
    seen: i32,
}

impl Reader {
    /// `stream_man_set_rate` (`0x3A6BA8`): at least 32 KB a second.
    fn set_rate(&mut self, rate: i32) {
        let rate = rate.max(0x8000);
        self.per_chunk = TICK_RATE as f32 / (rate as f32 * 3.051_757_8e-5);
    }
}

/// The world cache's streaming (`cWorldCache`): the locations, the page
/// slots, the views and the reader.
#[derive(Debug, Clone)]
pub struct Cache {
    index: Index,
    /// Each page's chunks on disc.
    chunks: Vec<u32>,
    zones: Vec<(Zone, f32)>,
    slots: Vec<Slot>,
    pub views: [View; VIEWS],
    reader: Reader,
    /// The game manager's ticks run (`+0x1C`) and timer interrupts (`+0x18`).
    ticks: i32,
    interrupts: i32,
    /// The renderer's frames drawn (`gfx` `+0x394`).
    frames: i32,
    /// Counts the changes to what the draw test passes.
    changes: u64,
    /// Pages read so far ([`Slot::arrived`]).
    arrivals: u64,
}

impl Cache {
    /// `worldcache_open` (`0x3A7B10`) on the index, with each page's chunk
    /// count; the reader reset (`stream_man_reset`: paced, 100 KB a second).
    pub fn new(index: Index, chunks: Vec<u32>) -> Self {
        let pages = index.pages.len();
        let zones = vec![(Zone::Unloaded, 0.0); index.locations.len()];
        let slot = Slot { state: Page::Free, pinned: false, priority: 0.0, wanted: 0, freed: 0, arrived: 0 };
        let mut reader = Reader { page: None, chunks: 0, paced: true, per_chunk: 0.0, countdown: 0.0, seen: 0 };
        reader.set_rate(100 * 1024);
        Cache { index, chunks, zones, slots: vec![slot; pages], views: [View::default(); VIEWS], reader, ticks: 0, interrupts: 0, frames: 0, changes: 0, arrivals: 0 }
    }

    /// When page `page`'s blocks last arrived, in pages read (0: never):
    /// the later, the nearer the head of the patch octree's lists its
    /// patches are (`chunkresolve_block_loaded` `0x3AA9B8`). A page freed
    /// and wanted again before its blocks went keeps them where they were.
    pub fn arrived(&self, page: i16) -> u64 {
        usize::try_from(page).ok().and_then(|p| self.slots.get(p)).map_or(0, |s| s.arrived)
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    pub fn zone(&self, location: usize) -> Option<Zone> {
        self.zones.get(location).map(|z| z.0)
    }

    pub fn page(&self, page: usize) -> Option<Page> {
        self.slots.get(page).map(|s| s.state)
    }

    /// A count that moves whenever what the draw test passes may have
    /// changed (a location activated or let go, a page in or out).
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// The draw test's streaming half (`0x229FB8`): an instance's location
    /// byte (`+0x7D`) 0xFF passes; else its location must be active and its
    /// leaf page (`+0x7E`) loaded.
    pub fn instance_drawn(&self, location: u8, page: i16) -> bool {
        location == 0xFF || self.drawn(location, page)
    }

    /// The patches' (`world_patch_cull` `0x22A118`, from `+0x155`,
    /// `+0x156`): a negative page fails.
    pub fn patch_drawn(&self, location: u8, page: i16) -> bool {
        self.drawn(location, page)
    }

    fn drawn(&self, location: u8, page: i16) -> bool {
        self.zone(usize::from(location)) == Some(Zone::Active) && usize::try_from(page).ok().and_then(|p| self.page(p)) == Some(Page::Loaded)
    }

    /// The renderer has drawn a frame.
    pub fn frame_drawn(&mut self) {
        self.frames += 1;
    }

    /// `zones_location_load` (`0x3A9418`): the priority kept; 0 → 1, 3 → 5
    /// (the unload undone); refused while going.
    pub fn location_load(&mut self, priority: f32, location: usize) -> bool {
        let Some(z) = self.zones.get_mut(location) else { return true };
        z.1 = priority;
        match z.0 {
            Zone::Unloaded => z.0 = Zone::Asked,
            Zone::Leave => z.0 = Zone::Loaded,
            Zone::Leaving => return false,
            _ => {}
        }
        true
    }

    /// `zones_location_unload` (`0x3A94A8`): 1 → 0, 5 or 6 → 3; refused
    /// while its base page loads.
    pub fn location_unload(&mut self, location: usize) -> bool {
        let Some(z) = self.zones.get_mut(location) else { return true };
        match z.0 {
            Zone::Asked => z.0 = Zone::Unloaded,
            Zone::Loading => return false,
            Zone::Loaded | Zone::Active => {
                z.0 = Zone::Leave;
                self.changes += 1;
            }
            _ => {}
        }
        true
    }

    /// `zones_location_activate` (`0x3A9528`): 5 → 6 (its patches marked,
    /// `worldcache_location_mark_patches`).
    pub fn location_activate(&mut self, location: usize) -> bool {
        match self.zones.get_mut(location) {
            Some(z) if z.0 == Zone::Loaded => {
                z.0 = Zone::Active;
                self.changes += 1;
                true
            }
            Some(z) => z.0 == Zone::Active,
            None => false,
        }
    }

    /// `zones_location_is_loaded` (5 or 6).
    pub fn location_is_loaded(&self, location: usize) -> bool {
        matches!(self.zone(location), Some(Zone::Loaded | Zone::Active))
    }

    /// `zones_location_is_unloaded` (0).
    pub fn location_is_unloaded(&self, location: usize) -> bool {
        matches!(self.zone(location), Some(Zone::Unloaded) | None)
    }

    /// `hullpage_want` (`0x3A7F98`): the tick and priority kept, unpinned;
    /// a free page wanted, a freeing one kept.
    fn want(&mut self, priority: f32, page: usize) {
        let ticks = self.ticks;
        let s = &mut self.slots[page];
        s.wanted = ticks;
        s.priority = priority;
        s.pinned = false;
        match s.state {
            Page::Free => s.state = Page::Wanted,
            Page::Freeing => {
                s.state = Page::Loaded;
                self.changes += 1;
            }
            _ => {}
        }
    }

    /// `hullpage_release` (`0x3A8018`): unpinned, and stale at once.
    fn release(&mut self, page: usize) {
        let ticks = self.ticks;
        let s = &mut self.slots[page];
        s.pinned = false;
        s.wanted = ticks - PAGE_LIFE;
    }

    /// Every leaf page of a location's tree (`zones_release_pages`
    /// `0x3A90A8`), depth first, child a first.
    fn leaf_pages(&self, root: usize, out: &mut Vec<usize>) {
        let n = &self.index.nodes[root];
        if let Ok(p) = usize::try_from(n.page) {
            out.push(usize::from(self.index.pages[p].index));
        }
        for c in n.children {
            if let Ok(c) = usize::try_from(c) {
                self.leaf_pages(c, out);
            }
        }
    }

    /// One tick of the world (`world_tick` `0x3A6478` → `worldcache_tick`
    /// `0x3A7DE0`): the zones, the pages, the reader. `interrupts` is the
    /// timer's count since the last tick.
    pub fn tick(&mut self, interrupts: i32) {
        self.ticks += 1;
        self.interrupts += interrupts;
        self.zones_tick();
        self.pages_tick();
        self.reader_tick();
    }

    /// `zones_tick` (`0x3A8DA8`).
    fn zones_tick(&mut self) {
        for i in 0..self.zones.len() {
            let base = self.index.locations[i].base_page as usize;
            let root = self.index.locations[i].root as usize;
            match self.zones[i].0 {
                Zone::Asked => {
                    // Its memory opened (`worldcache_location_open`).
                    self.want(self.zones[i].1, base);
                    self.slots[base].pinned = true;
                    self.zones[i].0 = Zone::Loading;
                }
                Zone::Loading if self.slots[base].state == Page::Loaded => {
                    // The renderer told (`gfx` `+0x334`).
                    self.zones[i].0 = Zone::Loaded;
                }
                Zone::Leave => {
                    self.release(base);
                    let mut leaves = Vec::new();
                    self.leaf_pages(root, &mut leaves);
                    for p in leaves {
                        self.release(p);
                    }
                    self.zones[i].0 = Zone::Leaving;
                }
                Zone::Leaving if self.slots[base].state == Page::Free => {
                    let mut leaves = Vec::new();
                    self.leaf_pages(root, &mut leaves);
                    if leaves.iter().all(|&p| self.slots[p].state == Page::Free) {
                        // Its memory closed, the riders' references refreshed.
                        self.zones[i].0 = Zone::Unloaded;
                    }
                }
                _ => {}
            }
        }
        for k in 0..VIEWS {
            self.view_refresh(k);
        }
    }

    /// `zones_view_set` (`0x3A91A8`): the view's eye and radius (no less
    /// than 0), its box, the loaded radii cleared.
    pub fn view_set(&mut self, k: usize, radius: f32, centre: Vec3) {
        let v = &mut self.views[k];
        v.centre = centre;
        v.radius = radius.max(0.0);
        v.min = centre - Vec3::splat(radius);
        v.max = centre + Vec3::splat(radius);
        v.loaded = 0.0;
        v.loaded_all = 0.0;
    }

    /// `zones_view_radius` (`0x3A9230`): the view refreshed, and its loaded
    /// radius less 0.5, when positive.
    pub fn view_radius(&mut self, k: usize) -> Option<f32> {
        if !self.views[k].on {
            return None;
        }
        self.view_refresh(k);
        let r = self.views[k].loaded - 0.5;
        (r > 0.0).then_some(r)
    }

    /// `zones_view_radius_all` (`0x3A92C0`): the same over every loaded
    /// location's pages (`+0x288`).
    pub fn view_radius_all(&mut self, k: usize) -> Option<f32> {
        if !self.views[k].on {
            return None;
        }
        self.view_refresh(k);
        let r = self.views[k].loaded_all - 0.5;
        (r > 0.0).then_some(r)
    }

    /// `zones_view_refresh` (`0x3A98B0`): both loaded radii start at the
    /// radius; each loaded location's tree is walked.
    fn view_refresh(&mut self, k: usize) {
        if !self.views[k].on {
            return;
        }
        let r = self.views[k].radius;
        self.views[k].loaded = r;
        self.views[k].loaded_all = r;
        for i in 0..self.zones.len() {
            let z = self.zones[i].0;
            if matches!(z, Zone::Loaded | Zone::Active) {
                self.view_walk(self.index.locations[i].root as usize, k, z == Zone::Active);
            }
        }
    }

    /// `zones_view_walk` (`0x3A9B78`): a node whose box misses the view's
    /// is skipped with its children; a leaf's page is wanted by its
    /// distance from the eye, which lowers the loaded radius while the page
    /// isn't in; child a is walked when the view box's min lies on its side
    /// of plane a, child b when its max lies on b's.
    fn view_walk(&mut self, node: usize, k: usize, active: bool) {
        let n = &self.index.nodes[node];
        let (lo, hi) = (Vec3::from(n.min), Vec3::from(n.max));
        let v = self.views[k];
        if !(v.min.x <= hi.x && lo.x <= v.max.x && v.min.y <= hi.y && lo.y <= v.max.y && v.min.z <= hi.z && lo.z <= v.max.z) {
            return;
        }
        let (planes, children, page) = (n.planes, n.children, n.page);
        if let Ok(p) = usize::try_from(page) {
            let page = usize::from(self.index.pages[p].index);
            let d = box_distance(v.centre, lo, hi);
            let mut loaded = v.loaded;
            let priority;
            if d < 0.0 {
                priority = INSIDE_PRIORITY;
                if self.slots[page].state != Page::Loaded {
                    loaded = 0.0;
                }
            } else {
                if v.radius < d {
                    return;
                }
                priority = (1.0 - d / v.radius) * NEAR_PRIORITY;
                if d < loaded && self.slots[page].state != Page::Loaded {
                    loaded = d;
                }
            }
            if active {
                self.views[k].loaded = loaded;
            }
            if loaded < self.views[k].loaded_all {
                self.views[k].loaded_all = loaded;
            }
            self.want(priority, page);
        }
        let side = |plane: [f32; 4], p: Vec3| plane[0] * p.x + plane[1] * p.y + plane[2] * p.z + plane[3] < 0.0;
        if let Ok(a) = usize::try_from(children[0])
            && side(planes[0], v.min)
        {
            self.view_walk(a, k, active);
        }
        if let Ok(b) = usize::try_from(children[1])
            && side(planes[1], v.max)
        {
            self.view_walk(b, k, active);
        }
    }

    /// `hullpage_tick` (`0x3A81B8`): stale pages dropped or freed, freed
    /// ones unloaded after the renderer's frames, and the best wanted page
    /// read when the reader is idle.
    fn pages_tick(&mut self) {
        let mut best: Option<usize> = None;
        let mut best_priority = -1.0;
        for p in 0..self.slots.len() {
            let s = self.slots[p];
            let stale = !s.pinned && self.ticks - s.wanted >= PAGE_LIFE;
            match s.state {
                Page::Wanted if stale => self.slots[p].state = Page::Free,
                Page::Wanted if s.priority > best_priority => {
                    best = Some(p);
                    best_priority = s.priority;
                }
                Page::Loaded if stale => {
                    self.slots[p].state = Page::Freeing;
                    self.slots[p].freed = self.frames;
                    self.changes += 1;
                }
                Page::Freeing if self.frames - s.freed > FREE_FRAMES => self.slots[p].state = Page::Free,
                _ => {}
            }
        }
        if let Some(p) = best
            && self.reader.page.is_none()
        {
            // `stream_man_request`: the read starts, its countdown cleared.
            self.reader.page = Some(p);
            self.reader.chunks = self.chunks.get(p).copied().unwrap_or(1).max(1);
            self.reader.countdown = 0.0;
            self.slots[p].state = Page::Loading;
        }
    }

    /// `hullpage_flush_unwanted` (`0x3A83F8`): every page not wanted this
    /// tick dropped at once, a freeing one too.
    pub fn flush_unwanted(&mut self) {
        for s in &mut self.slots {
            let stale = !s.pinned && s.wanted < self.ticks;
            match s.state {
                Page::Wanted | Page::Loaded if stale => {
                    self.changes += u64::from(s.state == Page::Loaded);
                    s.state = Page::Free;
                }
                Page::Freeing => s.state = Page::Free,
                _ => {}
            }
        }
    }

    /// `stream_man_tick` (`0x3A6BE8`): paced, a chunk once the countdown
    /// (the timer's interrupts) runs out, the countdown then set to the
    /// ticks per chunk; unpaced, every chunk the drive has ready, taken
    /// here as the rest of the page. When the last chunk is in the page is
    /// loaded (`hullpage_set_loaded`) and the reader idle.
    fn reader_tick(&mut self) {
        let Some(page) = self.reader.page else { return };
        let r = &mut self.reader;
        if r.paced {
            if r.seen != self.interrupts {
                r.countdown -= (self.interrupts - r.seen) as f32;
                r.seen = self.interrupts;
            }
            if r.countdown > 0.0 {
                return;
            }
            r.countdown = r.per_chunk;
            r.chunks -= 1;
        } else {
            r.countdown = r.per_chunk;
            r.chunks = 0;
        }
        if r.chunks == 0 {
            r.page = None;
            self.arrivals += 1;
            self.slots[page].state = Page::Loaded;
            self.slots[page].arrived = self.arrivals;
            self.changes += 1;
        }
    }

    /// The reader paced (`+0xD4`) or not.
    pub fn set_paced(&mut self, paced: bool) {
        self.reader.paced = paced;
    }

    /// `stream_man_set_rate`.
    pub fn set_rate(&mut self, rate: i32) {
        self.reader.set_rate(rate);
    }

    /// Every location active and every page in at once: the viewer's own
    /// way of looking round the mountain (no game does).
    pub fn all_in(&mut self) {
        for z in &mut self.zones {
            z.0 = Zone::Active;
        }
        for s in &mut self.slots {
            s.state = Page::Loaded;
            s.pinned = true;
            s.arrived = self.arrivals + 1;
            self.arrivals += 1;
        }
        self.changes += 1;
    }
}

/// `zones_box_distance` (`0x3A99A0`): −1 with `p` inside the box, else its
/// distance to it, a single axis's gap taken as it is, two or three
/// through their squares' root.
pub fn box_distance(p: Vec3, lo: Vec3, hi: Vec3) -> f32 {
    let inside = |a: usize| lo[a] <= p[a] && p[a] <= hi[a];
    let (x, y, z) = (inside(0), inside(1), inside(2));
    if x && y && z {
        return -1.0;
    }
    let gap = |a: usize| {
        let g = p[a] - hi[a];
        if g < 0.0 { lo[a] - p[a] } else { g }
    };
    let out = [!x, !y, !z];
    if out.iter().filter(|&&o| o).count() == 1 {
        return gap(out.iter().position(|&o| o).unwrap_or(0));
    }
    let mut sum = 0.0;
    for (a, &o) in out.iter().enumerate() {
        if o {
            let g = gap(a);
            sum += g * g;
        }
    }
    sum.sqrt()
}

/// The sections (`SectionMan`, `docs/code/gameflow.md`; the records at
/// `0x441D68`): which locations an event loads and activates.
#[derive(Debug, Clone)]
pub struct Sections {
    /// Each section's location (its record's id; `None`, −1, when the
    /// stream index has no location of its name), state and class.
    records: Vec<(Option<usize>, Request, usize)>,
    /// The sections queued for the tick (`0x22E288`), in order.
    queue: Vec<usize>,
    /// `+0x1BC` the event loaded ([`NO_EVENT`] from the reset), `+0x1C0`
    /// its load blocks.
    pub event: usize,
    load_blocks: bool,
    /// `+0x1C4` the stream mode, `+0x1D0` nothing blocking.
    pub mode: usize,
    pub unblocked: bool,
    /// `+0x1B4` the event change's phase (0 none; 1 streamed, 2 its free
    /// ride, 3 loaded, 4 waiting on the start sequence) and `+0x1B8` its
    /// kind (`0x442424` by the event).
    pub change: u8,
    change_kind: i32,
    /// `+0x1C8`: the transport's relocation pending (state 14's phase 2
    /// sets it, state 11 clears it).
    pub relocating: bool,
    /// The skies' hand-over: `+0x1AC` the sky section handed over last
    /// (`None`, −1, after a swap), `+0x1A8` its swap pending, and `+0x1A4`
    /// the swap allowed (state 10's tick sets it once the transport's
    /// flight that was playing as it entered is over; `section_stream_event`
    /// clears it).
    sky: Option<usize>,
    sky_pending: bool,
    pub sky_start: bool,
    /// The `SkyBox`'s location (the GameModule's `+0x14`, its `+0x10`):
    /// the sky drawn. The race's load sets it; a swap changes it.
    pub skybox: Option<usize>,
}

/// What an event change asks of the GameModule from `section_tick`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// `section_event_ready` (`0x22DF40`): state 11 at once, the race
    /// setup's event the one loaded (`+0x1BC`), committed, and state 10's
    /// start sequence as the side state.
    Ready(usize),
    /// `section_change_restart` (`0x22DFE0`): the event's light codes
    /// (`0x22E170`), then state 10 (not at once).
    Restart,
}

/// The event loaded after the section manager's reset (`+0x1BC` 22, one
/// past the events; `sectionman_reset`, `0x22CD30`): none of them.
pub const NO_EVENT: usize = 22;

/// Each event's change kind (`0x442420`, 8 bytes an event: its id, then
/// the kind `section_stream_event` and `section_load_event` take for 7):
/// the races 2, slope style 3, big air 4, half pipe 5, the back country 6,
/// the stations 1.
pub const CHANGE_KINDS: [i32; 22] = [2, 2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6, 1, 1, 1, 1, 1];

/// A section's state (`0x441D70` + 16·i).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Idle,
    Loaded,
    Active,
    Load,
    LoadActivate,
    Unload,
    Loading,
    Unloading,
    LoadingActivate,
}

impl Sections {
    /// `sectionman_reset`: the 50 sections, located by name among the
    /// stream index's locations, the last of a name winning (sections 0–48
    /// as `crate::sky::SECTIONS`; 49, the debug track, is location 0);
    /// classes 0 but `TRANSP` (1) and the skies (2); the event loaded 22
    /// ([`NO_EVENT`]).
    pub fn new(index: &Index) -> Self {
        let mut records: Vec<_> = crate::sky::SECTIONS
            .iter()
            .enumerate()
            .map(|(s, name)| {
                let class = match s {
                    43 => 1,
                    44..=48 => 2,
                    _ => 0,
                };
                (index.locations.iter().rposition(|l| l.name == *name), Request::Idle, class)
            })
            .collect();
        records.push((Some(0), Request::Idle, 0));
        Sections {
            records,
            queue: Vec::new(),
            event: NO_EVENT,
            load_blocks: false,
            mode: 0,
            unblocked: true,
            change: 0,
            change_kind: 0,
            relocating: false,
            sky: None,
            sky_pending: false,
            sky_start: false,
            skybox: None,
        }
    }

    /// `section_sky_loaded` (`0x22DE48`): a sky section loaded or active
    /// (area type 4) becomes the one handed over, asked for and activated
    /// (`0x22D468`), its swap pending; nothing when it already is.
    fn sky_loaded(&mut self, s: usize, cache: &mut Cache) {
        if self.sky != Some(s) {
            self.sky = Some(s);
            self.request_activate(s, cache);
            self.sky_pending = true;
        }
    }

    /// `section_sky_swap` (`0x22DE88`): with a swap pending and allowed
    /// (`+0x1A4`), every other sky section (44–48) let go, the `SkyBox`
    /// given the sky's location unless it shows it already
    /// (`skybox_clear`, `skybox_set_location`), and the three fields
    /// cleared; else nothing.
    fn sky_swap(&mut self) {
        if !self.sky_pending || !self.sky_start {
            return;
        }
        for s in 44..=48 {
            if self.sky != Some(s) {
                self.request_unload(s);
            }
        }
        let location = self.sky.and_then(|s| self.records.get(s)).and_then(|r| r.0);
        if self.skybox != location {
            self.skybox = location;
        }
        self.sky_start = false;
        self.sky = None;
        self.sky_pending = false;
    }

    /// `section_change_start` (`0x22D630`): with a kind and no change under
    /// way, the change begins (phase 1).
    fn change_start(&mut self, kind: i32) {
        if kind != 0 && self.change == 0 {
            self.change_kind = kind;
            self.change = 1;
        }
    }

    /// `section_change_load` (`0x22D658`): with a kind, no change → 3 (the
    /// kind kept), 1 → 3, 2 → 4.
    fn change_load(&mut self, kind: i32) {
        if kind == 0 {
            return;
        }
        match self.change {
            0 => {
                self.change_kind = kind;
                self.change = 3;
            }
            1 => self.change = 3,
            2 => self.change = 4,
            _ => {}
        }
    }

    /// `section_in` (`0x22E068`): loaded or active.
    fn is_in(&self, s: usize) -> bool {
        matches!(self.records.get(s).map(|r| r.1), Some(Request::Loaded | Request::Active))
    }

    /// `section_event_in` (`0x22D268`): the event's sections, its sky and
    /// `TRANSP` all in (the sky and `TRANSP` only when their records have
    /// a location; every section has one on the disc, and a test's index
    /// without one counts it in).
    pub fn event_in(&self, event: usize) -> bool {
        let Some(&(sky, sections)) = crate::sky::EVENTS.get(event) else { return false };
        sections.iter().map(|&s| usize::from(s)).chain([usize::from(sky), 43]).all(|s| self.records.get(s).is_none_or(|r| r.0.is_none()) || self.is_in(s))
    }

    /// `section_stream_event` (`0x22CE98`, the transport's and native 68's):
    /// every section but the event's, `TRANSP` and the skies let go; the
    /// event's asked for (not activated, nothing blocking: `+0x1C0` 0), its
    /// sky and `TRANSP`; the change begun with `kind` (7: the event's,
    /// [`CHANGE_KINDS`]).
    pub fn stream_event(&mut self, event: usize, kind: i32) {
        let Some(&(sky, sections)) = crate::sky::EVENTS.get(event) else { return };
        let kind = if kind == 7 { CHANGE_KINDS[event] } else { kind };
        for s in 0..self.records.len() {
            if !sections.contains(&(s as u8)) && !Self::kept(s) {
                self.request_unload(s);
            }
        }
        self.event = event;
        self.load_blocks = false;
        for &s in sections {
            self.request_load(usize::from(s));
        }
        self.sky_start = false;
        self.request_load(usize::from(sky));
        self.request_load(43);
        self.change_start(kind);
    }

    pub fn state(&self, section: usize) -> Option<Request> {
        self.records.get(section).map(|r| r.1)
    }

    /// `section_queue_push` (`0x22E288`): any node of the section taken
    /// out, then the section appended at the end.
    fn queue(&mut self, s: usize) {
        self.queue.retain(|&q| q != s);
        self.queue.push(s);
    }

    /// `0x22D3C8`: a section asked for: 0 or 7 → 3, 5 → 1.
    pub fn request_load(&mut self, s: usize) {
        let Some(r) = self.records.get_mut(s).filter(|r| r.0.is_some()) else { return };
        r.1 = match r.1 {
            Request::Idle | Request::Unloading => Request::Load,
            Request::Unload => Request::Loaded,
            _ => return,
        };
        self.queue(s);
    }

    /// `0x22D468`: a section asked for and activated: 0, 3 or 7 → 4 (a
    /// blocking load); 6 → 8; 1 or 5 → 2, activated at once.
    pub fn request_activate(&mut self, s: usize, cache: &mut Cache) {
        let Some(r) = self.records.get_mut(s) else { return };
        let Some(location) = r.0 else { return };
        r.1 = match r.1 {
            Request::Idle | Request::Load | Request::Unloading => Request::LoadActivate,
            Request::Loaded | Request::Unload => {
                cache.location_activate(location);
                Request::Active
            }
            Request::Loading => Request::LoadingActivate,
            _ => return,
        };
        self.queue(s);
    }

    /// `0x22D588`: a section let go: 1, 2 or 6 → 5; 3 → 0.
    pub fn request_unload(&mut self, s: usize) {
        let Some(r) = self.records.get_mut(s).filter(|r| r.0.is_some()) else { return };
        r.1 = match r.1 {
            Request::Loaded | Request::Active | Request::Loading => Request::Unload,
            Request::Load => Request::Idle,
            _ => return,
        };
        self.queue(s);
    }

    /// The sections every event keeps: `TRANSP` and the skies.
    fn kept(s: usize) -> bool {
        (43..=48).contains(&s)
    }

    /// `section_load_event` (`0x22D078`): every section but the event's,
    /// `TRANSP` and the skies let go; the event's activated (blocking), then
    /// its sky and `TRANSP`; then `section_change_load` with `kind` (the
    /// race's load passes 0, state 11's 7: the event's, [`CHANGE_KINDS`]).
    pub fn load_event(&mut self, event: usize, kind: i32, cache: &mut Cache) {
        // (The game would read past its table for event 22; nothing loads
        // it before an event is streamed.)
        let Some(&(sky, sections)) = crate::sky::EVENTS.get(event) else { return };
        let kind = if kind == 7 { CHANGE_KINDS[event] } else { kind };
        for s in 0..self.records.len() {
            if !sections.contains(&(s as u8)) && !Self::kept(s) {
                self.request_unload(s);
            }
        }
        self.load_blocks = true;
        self.event = event;
        for &s in sections {
            self.request_activate(usize::from(s), cache);
        }
        self.request_activate(usize::from(sky), cache);
        self.request_activate(43, cache);
        self.change_load(kind);
    }

    /// `section_tick` (`0x22D8C8`), its streaming: the queued sections
    /// moved on, loads started when nothing is unloading, the stream mode
    /// and the reader's rate; then the event change (`+0x1B4`): phase 1 and
    /// 3 make the event ready ([`Change::Ready`]; 1 → 2, 3 → 4), phase 4
    /// waits until nothing blocks and the start sequence (the side state)
    /// is done (`side_done`, `0x22DFC0`), then restarts ([`Change::Restart`],
    /// the change over); phases 3 and 4 block. The skies' hand-over: a
    /// pending swap is tried first, even with nothing queued
    /// ([`Self::sky_swap`]); a sky section found loaded or active is handed
    /// over ([`Self::sky_loaded`]), an active one's swap tried at once.
    pub fn tick(&mut self, cache: &mut Cache, side_done: bool) -> Option<Change> {
        if self.sky_pending {
            self.sky_swap();
        }
        if self.queue.is_empty() && self.change == 0 {
            return None;
        }
        let (mut unloading, mut loading, mut to_start, mut blocking) = (false, false, false, false);
        let queue = std::mem::take(&mut self.queue);
        let mut kept = Vec::with_capacity(queue.len());
        for &s in &queue {
            let (location, state, _) = self.records[s];
            let location = location.unwrap_or(usize::MAX);
            let mut done = false;
            match state {
                Request::Idle => done = true,
                Request::Loaded | Request::Active => {
                    if crate::sky::is_sky_section(s) {
                        self.sky_loaded(s, cache);
                    }
                    if state == Request::Active && self.sky_pending {
                        self.sky_swap();
                    }
                    done = true;
                }
                Request::Load => to_start = true,
                Request::LoadActivate => {
                    to_start = true;
                    blocking = true;
                }
                Request::Unload => {
                    if cache.location_unload(location) {
                        self.records[s].1 = Request::Unloading;
                    }
                    unloading = true;
                }
                Request::Loading => {
                    if cache.location_is_loaded(location) {
                        self.records[s].1 = Request::Loaded;
                    } else {
                        loading = true;
                    }
                }
                Request::Unloading => {
                    if cache.location_is_unloaded(location) {
                        self.records[s].1 = Request::Idle;
                    } else {
                        unloading = true;
                    }
                }
                Request::LoadingActivate => {
                    if cache.location_is_loaded(location) {
                        self.records[s].1 = Request::Active;
                        cache.location_activate(location);
                    } else {
                        loading = true;
                        blocking = true;
                    }
                }
            }
            if !done {
                kept.push(s);
            }
        }
        // What the hand-over queued meanwhile goes after what stays.
        for s in std::mem::replace(&mut self.queue, kept) {
            self.queue(s);
        }
        if !unloading && to_start {
            for &s in &self.queue {
                let (Some(location), state, class) = self.records[s] else { continue };
                let started = match state {
                    Request::Load => Request::Loading,
                    Request::LoadActivate => {
                        blocking = true;
                        Request::LoadingActivate
                    }
                    _ => continue,
                };
                if cache.location_load(SECTION_PRIORITIES[class], location) {
                    self.records[s].1 = started;
                    loading = true;
                }
            }
        }
        self.mode = if loading {
            2
        } else if !self.load_blocks {
            3
        } else if cache.views[0].on && cache.views[1].on {
            1
        } else {
            0
        };
        let mut held = false;
        let mut change = None;
        match self.change {
            1 => {
                change = Some(Change::Ready(self.event));
                self.change = 2;
            }
            3 => {
                held = true;
                change = Some(Change::Ready(self.event));
                self.change = 4;
            }
            4 => {
                if !blocking && side_done {
                    change = Some(Change::Restart);
                    self.change = 0;
                    self.change_kind = 0;
                } else {
                    held = true;
                }
            }
            _ => {}
        }
        self.unblocked = !(blocking || held);
        if !self.unblocked {
            self.mode = 4;
        }
        cache.set_rate(RATES[self.mode]);
        change
    }
}

/// The GameModule's streaming (`gamemodule_tick` `0x2306A8`, its draw
/// `0x22AFF8`): the world's tick, the section tick, and the race held while
/// a view isn't streamed in or a blocking load runs.
#[derive(Debug, Clone)]
pub struct Streaming {
    pub cache: Cache,
    pub sections: Sections,
    /// Each player camera's view slot, and whether its view is streamed in
    /// (the camera object's `+0xB0`, `+0xB4`).
    ready: Vec<bool>,
    /// `+0x9C` a wait under way, `+0xA0` its start still to handle.
    waiting: bool,
    starting: bool,
    /// The GameModule's side state done (`gamemodule_side_state_done`,
    /// `0x22DFC0`), as the state step last left it, for the event change.
    pub side_done: bool,
    /// What the event change asked of the GameModule (`section_tick`'s
    /// calls), in order, for the state step to take.
    pub changes: Vec<Change>,
}

/// A player camera for the prefetch: its eye (cm, game axes) and far plane.
#[derive(Debug, Clone, Copy)]
pub struct Eye {
    pub eye: Vec3,
    pub far: f32,
}

impl Streaming {
    pub fn new(cache: Cache, players: usize) -> Self {
        let sections = Sections::new(cache.index());
        Streaming { cache, sections, ready: vec![false; players.clamp(1, VIEWS)], waiting: false, starting: false, side_done: true, changes: Vec::new() }
    }

    /// `section_tick`, its change's calls kept for the state step.
    fn section_tick(&mut self) {
        if let Some(c) = self.sections.tick(&mut self.cache, self.side_done) {
            self.changes.push(c);
        }
    }

    /// Whether a blocking load (or an event change's) holds the race: the
    /// GameModule then runs only its state step (and `section_tick`).
    pub fn blocking(&self) -> bool {
        !self.sections.unblocked
    }

    /// `0x22E910`: every player's view streamed in.
    pub fn ready(&self) -> bool {
        self.ready.iter().all(|&r| r)
    }

    /// The game module's tick, its streaming part: true when the game ticks
    /// (the race isn't held). Held, the reader isn't paced, the world
    /// ticks, a blocking load's sections tick, and the wait's first tick
    /// asks for the views again and drops what isn't wanted
    /// (`hullpage_flush_unwanted`).
    pub fn tick(&mut self, eyes: &[Eye]) -> bool {
        if self.ready() && self.sections.unblocked {
            self.cache.set_paced(true);
            self.waiting = false;
            self.starting = false;
            self.cache.tick(1);
            self.section_tick();
            return true;
        }
        self.cache.set_paced(false);
        self.cache.tick(1);
        if !self.sections.unblocked {
            self.section_tick();
        }
        if !self.waiting && !self.ready() {
            self.starting = true;
        }
        self.waiting = true;
        if self.starting {
            self.prefetch_views(eyes);
            self.cache.flush_unwanted();
            self.starting = false;
        }
        false
    }

    /// The draw's prefetch (`0x22AFF8` → `0x22E8A8`): each camera's view
    /// asked for (`cam_stream_prefetch`); a view not streamed in starts the
    /// wait.
    pub fn draw(&mut self, eyes: &[Eye]) {
        self.prefetch_views(eyes);
        if !self.waiting && !self.ready() {
            self.starting = true;
            self.waiting = true;
        }
        self.cache.frame_drawn();
    }

    /// `cam_stream_prefetch` (`0x15ED08`) for each camera: the view on, at
    /// the eye with 1.5 × the far plane (one player's own, split screen's
    /// held to 15,000); streamed in when the loaded radius reaches the wait
    /// radius or the far plane.
    fn prefetch_views(&mut self, eyes: &[Eye]) {
        let players = self.ready.len();
        for (k, e) in eyes.iter().take(players).enumerate() {
            let d = if players == 1 { e.far } else if e.far >= 0.0 { e.far.min(SPLIT_FAR) } else { 0.0 };
            let t = d * WAIT_SCALE;
            let wait = if WAIT_MIN <= t { t.min(WAIT_MAX) } else { WAIT_MIN };
            self.cache.views[k].on = true;
            self.cache.view_set(k, d * 1.5, e.eye);
            self.ready[k] = self.cache.view_radius(k).is_some_and(|r| r >= wait || d <= r);
        }
    }

    /// The race's load (`gamemodule_load_world`, `0x22F6A0`): the event's
    /// sections asked for (`section_load_event`), the skies' swap allowed,
    /// then `section_tick` and
    /// the world's tick until all are in (`0x22D268`). How long that takes
    /// isn't kept (the race isn't there yet), so the reader isn't paced.
    pub fn load_sections(&mut self, event: usize) {
        self.sections.load_event(event, 0, &mut self.cache);
        // The skies' swap allowed (`+0x1A4` = 1, `0x22F960`): the sky's
        // section, loaded in the ticks below, gives the `SkyBox` its
        // location (`section_sky_swap`).
        self.sections.sky_start = true;
        let mut guard = 0;
        while !self.sections.unblocked || guard == 0 {
            self.cache.set_paced(false);
            self.sections.tick(&mut self.cache, true);
            self.cache.tick(1);
            guard += 1;
            if guard > 100_000 {
                break;
            }
        }
    }

    /// Which locations a race's load leaves loaded
    /// (`zones_location_is_loaded`): the event of the section the race's
    /// location `race` is in, its sections loaded as
    /// [`Streaming::load_sections`] loads them; `None` when the location is
    /// no event's. What the riding's collision holds (only the event's
    /// locations, as only their blocks are in memory), for the tools that
    /// ride without the game (`ride-sim`, `ride-trace`).
    pub fn race_locations(index: Index, race: u8) -> Option<Vec<bool>> {
        let name = index.locations.get(usize::from(race))?.name.clone();
        let event = crate::sky::section(&name).and_then(crate::sky::event_of)?;
        let chunks = vec![1; index.pages.len()];
        let mut s = Streaming::new(Cache::new(index, chunks), 1);
        s.load_sections(event);
        Some((0..s.cache.index().locations.len()).map(|l| s.cache.location_is_loaded(l)).collect())
    }

    /// When each location's blocks arrived in a race's load
    /// ([`Streaming::race_locations`]): the cache's count of pages read
    /// when its base page came in ([`Cache::arrived`]), 0 for one not
    /// loaded. The order its patches and instances are filed in the octree
    /// (`chunkresolve_block_loaded` `0x3AA9B8`).
    pub fn race_arrivals(index: Index, race: u8) -> Option<Vec<u64>> {
        let name = index.locations.get(usize::from(race))?.name.clone();
        let event = crate::sky::section(&name).and_then(crate::sky::event_of)?;
        let chunks = vec![1; index.pages.len()];
        let mut s = Streaming::new(Cache::new(index, chunks), 1);
        s.load_sections(event);
        let c = &s.cache;
        Some((0..c.index().locations.len()).map(|l| if c.location_is_loaded(l) { c.arrived(i16::try_from(c.index().locations[l].base_page).unwrap_or(-1)) } else { 0 }).collect())
    }

    /// The race's load, then the views streamed in around the start (the
    /// GameModule's wait, before the race's first tick).
    pub fn load_event(&mut self, event: usize, eyes: &[Eye]) {
        self.load_sections(event);
        let mut guard = 0;
        self.draw(eyes);
        while !self.tick(eyes) {
            self.draw(eyes);
            guard += 1;
            if guard > 100_000 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::sdb::{self, Location, Node};

    /// Two locations: 0 with a base page (2) and a tree of two leaves
    /// (pages 0 and 1) split at x = 1000; 1 a base page (3) alone.
    fn index() -> Index {
        let leaf = |x0: f32, x1: f32, page: i32| Node { min: [x0, 0.0, 0.0], max: [x1, 1000.0, 1000.0], planes: [[0.0; 4]; 3], children: [-1, -1], page };
        // Child a when the view box's min has x < 1000, b when its max has
        // x > 1000.
        let root = Node { min: [0.0; 3], max: [2000.0, 1000.0, 1000.0], planes: [[1.0, 0.0, 0.0, -1000.0], [-1.0, 0.0, 0.0, 1000.0], [0.0; 4]], children: [1, 2], page: -1 };
        let solo = Node { min: [5000.0, 0.0, 0.0], max: [6000.0, 1000.0, 1000.0], planes: [[0.0; 4]; 3], children: [-1, -1], page: -1 };
        let loc = |name: &str, base: u32, root: u32| Location { name: name.into(), node_count: 0, page_count: 0, base_page: base, root, kinds: [0; sdb::KINDS] };
        let page = |i: u16| sdb::Page { blocks: 1, index: i, offset: 0, size: 0, kinds: [0; sdb::KINDS] };
        Index { shared: [0; sdb::KINDS], locations: vec![loc("ARA1", 2, 0), loc("TRANSP", 3, 3)], nodes: vec![root, leaf(0.0, 1000.0, 0), leaf(1000.0, 2000.0, 1), solo], pages: (0..4).map(page).collect() }
    }

    fn cache() -> Cache {
        Cache::new(index(), vec![2, 3, 4, 1])
    }

    #[test]
    fn distance_to_a_box() {
        let (lo, hi) = (Vec3::ZERO, Vec3::splat(10.0));
        assert_eq!(box_distance(Vec3::splat(5.0), lo, hi), -1.0);
        assert_eq!(box_distance(Vec3::new(-3.0, 5.0, 5.0), lo, hi), 3.0);
        assert_eq!(box_distance(Vec3::new(13.0, 14.0, 5.0), lo, hi), 5.0);
        assert_eq!(box_distance(Vec3::new(10.0, 10.0, 10.0), lo, hi), -1.0);
    }

    #[test]
    fn a_location_loads_and_its_base_page_is_read() {
        let mut c = cache();
        c.set_rate(256_000);
        assert!(c.location_load(0.9, 0));
        assert_eq!(c.zone(0), Some(Zone::Asked));
        // Asked → loading, the base page wanted, pinned and read at once.
        c.tick(1);
        assert_eq!((c.zone(0), c.page(2)), (Some(Zone::Loading), Some(Page::Loading)));
        // Four chunks at 7.68 ticks each: the first at once, then every 8.
        let mut ticks = 1;
        while c.page(2) != Some(Page::Loaded) {
            c.tick(1);
            ticks += 1;
        }
        assert_eq!(ticks, 1 + 3 * 8);
        c.tick(1);
        assert_eq!(c.zone(0), Some(Zone::Loaded));
        // Pinned: never stale.
        for _ in 0..20 {
            c.tick(1);
        }
        assert_eq!(c.page(2), Some(Page::Loaded));
        assert!(!c.instance_drawn(0, 0) && c.instance_drawn(0xFF, -1));
        assert!(c.location_activate(0) && c.location_activate(0));
        assert!(!c.location_activate(1));
    }

    #[test]
    fn views_want_pages_by_distance() {
        let mut c = cache();
        c.location_load(0.9, 0);
        c.set_paced(false);
        c.tick(1);
        c.tick(1);
        c.tick(1);
        assert!(c.location_activate(0));
        c.views[0].on = true;
        // The eye in leaf 0, 500 cm from leaf 1: both wanted, leaf 0 first.
        c.view_set(0, 600.0, Vec3::new(500.0, 500.0, 500.0));
        assert_eq!(c.view_radius(0), None);
        assert_eq!((c.page(0), c.page(1)), (Some(Page::Wanted), Some(Page::Wanted)));
        c.tick(1);
        assert_eq!((c.page(0), c.page(1)), (Some(Page::Loaded), Some(Page::Wanted)));
        assert!(c.patch_drawn(0, 0) && !c.patch_drawn(0, 1) && !c.patch_drawn(0, -1));
        // Leaf 1 out at 500 cm: the loaded radius is its distance.
        assert_eq!(c.view_radius(0), Some(499.5));
        c.tick(1);
        assert_eq!(c.view_radius(0), Some(599.5));
        // The eye moved away: unwanted pages go after 6 ticks, then 4 frames.
        c.view_set(0, 600.0, Vec3::new(9000.0, 500.0, 500.0));
        for _ in 0..PAGE_LIFE {
            c.tick(1);
        }
        assert_eq!(c.page(0), Some(Page::Freeing));
        for _ in 0..5 {
            c.frame_drawn();
        }
        c.tick(1);
        assert_eq!(c.page(0), Some(Page::Free));
    }

    #[test]
    fn unloading_releases_every_page() {
        let mut c = cache();
        c.location_load(0.9, 0);
        c.set_paced(false);
        for _ in 0..3 {
            c.tick(1);
        }
        c.location_activate(0);
        c.views[0].on = true;
        c.view_set(0, 600.0, Vec3::new(500.0, 500.0, 500.0));
        c.tick(1);
        c.tick(1);
        assert!(c.location_unload(0));
        c.tick(1);
        assert_eq!(c.zone(0), Some(Zone::Leaving));
        c.views[0].on = false;
        for _ in 0..10 {
            c.frame_drawn();
            c.tick(1);
        }
        assert_eq!((c.zone(0), c.page(0), c.page(2)), (Some(Zone::Unloaded), Some(Page::Free), Some(Page::Free)));
    }

    #[test]
    fn an_event_loads_activated_and_the_race_waits_for_its_view() {
        let mut s = Streaming::new(cache(), 1);
        // Snow Jam (event 0): ARA1 activated, TRANSP too; its links absent here.
        let eye = [Eye { eye: Vec3::new(500.0, 500.0, 500.0), far: 30_000.0 }];
        s.load_event(0, &eye);
        assert_eq!(s.sections.state(0), Some(Request::Active));
        assert_eq!(s.sections.state(43), Some(Request::Active));
        assert_eq!((s.cache.zone(0), s.cache.zone(1)), (Some(Zone::Active), Some(Zone::Active)));
        assert!(s.ready() && s.sections.unblocked);
        // Within the wait radius both leaves are in before the first tick.
        assert!(s.cache.instance_drawn(0, 0) && s.cache.instance_drawn(0, 1));
        assert_eq!(s.sections.mode, 0);
        assert!(s.tick(&eye));
    }

    #[test]
    fn an_event_streams_in_place_through_its_change() {
        // Snow Jam's ARA1 and TRANSP, and Metro-City's BRA2 (event 1).
        let mut ix = index();
        ix.locations.push(Location { name: "BRA2".into(), node_count: 0, page_count: 0, base_page: 4, root: 4, kinds: [0; sdb::KINDS] });
        ix.nodes.push(Node { min: [9000.0, 0.0, 0.0], max: [9500.0, 1000.0, 1000.0], planes: [[0.0; 4]; 3], children: [-1, -1], page: -1 });
        ix.pages.push(sdb::Page { blocks: 1, index: 4, offset: 0, size: 0, kinds: [0; sdb::KINDS] });
        let mut s = Streaming::new(Cache::new(ix, vec![2, 3, 4, 1, 2]), 1);
        let eye = [Eye { eye: Vec3::new(500.0, 500.0, 500.0), far: 30_000.0 }];
        s.load_event(0, &eye);
        // The transport streams Metro-City: Snow Jam let go, BRA2 asked for
        // (not activated), the change begun with the races' kind.
        s.sections.stream_event(1, 7);
        assert_eq!((s.sections.state(0), s.sections.state(1)), (Some(Request::Unload), Some(Request::Load)));
        assert_eq!((s.sections.change, s.sections.change_kind), (1, 2));
        // The next tick makes it ready (state 11) and goes on.
        s.side_done = false;
        assert!(s.tick(&eye));
        assert_eq!(s.changes, [Change::Ready(1)]);
        assert_eq!(s.sections.change, 2);
        let mut ticks = 0;
        while !s.sections.event_in(1) {
            assert!(s.tick(&eye));
            s.draw(&eye);
            ticks += 1;
            assert!(ticks < 200);
        }
        assert_eq!((s.cache.zone(0), s.cache.zone(2)), (Some(Zone::Unloaded), Some(Zone::Loaded)));
        // State 11 loads it (kind 7): activated at once, the change on to 4,
        // which blocks until the start sequence is done.
        s.sections.load_event(1, 7, &mut s.cache);
        assert_eq!((s.sections.state(1), s.sections.change), (Some(Request::Active), 4));
        s.changes.clear();
        // The tick that finds it blocking still runs (the GameModule asks
        // `+0x1D0` before `section_tick`); the next is held.
        assert!(s.tick(&eye) && s.blocking());
        assert!(!s.tick(&eye) && s.blocking());
        assert!(s.changes.is_empty());
        s.side_done = true;
        s.tick(&eye);
        assert_eq!(s.changes.last(), Some(&Change::Restart));
        assert_eq!(s.sections.change, 0);
        assert!(!s.blocking());
    }

    #[test]
    fn the_sky_is_handed_over_once_the_start_allows() {
        // Snow Jam (ASKY) and Metro-City (BSKY), each location a base page
        // alone.
        let mut ix = index();
        let names = ["BRA2", "ASKY", "BSKY"];
        for (k, n) in names.iter().enumerate() {
            let at = 9000.0 + 1000.0 * k as f32;
            ix.locations.push(Location { name: (*n).into(), node_count: 0, page_count: 0, base_page: 4 + k as u32, root: 4 + k as u32, kinds: [0; sdb::KINDS] });
            ix.nodes.push(Node { min: [at, 0.0, 0.0], max: [at + 500.0, 1000.0, 1000.0], planes: [[0.0; 4]; 3], children: [-1, -1], page: -1 });
            ix.pages.push(sdb::Page { blocks: 1, index: 4 + k as u16, offset: 0, size: 0, kinds: [0; sdb::KINDS] });
        }
        let mut s = Streaming::new(Cache::new(ix, vec![2, 3, 4, 1, 2, 2, 2]), 1);
        let eye = [Eye { eye: Vec3::new(500.0, 500.0, 500.0), far: 30_000.0 }];
        s.load_event(0, &eye);
        assert_eq!((s.sections.skybox, s.sections.state(44)), (Some(3), Some(Request::Active)));
        // The transport to Metro-City: BSKY loaded and handed over, its swap
        // waiting for the start's flag.
        s.sections.stream_event(1, 7);
        for _ in 0..60 {
            s.tick(&eye);
            s.draw(&eye);
        }
        assert_eq!((s.sections.state(45), s.sections.skybox, s.sections.sky_pending), (Some(Request::Active), Some(3), true));
        // State 10's tick allows it: ASKY let go, the SkyBox on BSKY.
        s.sections.sky_start = true;
        s.tick(&eye);
        assert_eq!((s.sections.skybox, s.sections.sky_pending, s.sections.sky_start), (Some(4), false, false));
        assert_eq!(s.sections.state(44), Some(Request::Unloading));
    }
}
