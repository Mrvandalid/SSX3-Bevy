//! The race's state in its wire form (`ssx3_formats::wire`; the `online`
//! mod's catch-up, `docs/online.md`, *Taking a rider back*): what it shares
//! with the loaded course (the course, the riders' animations, the scripts'
//! origins, reach and code) isn't written; read back, it is this machine's
//! own, given by a [`Link`] for the read ([`Link::scope`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::line::Course;
use crate::scripted::Scripts;

/// What a state read back shares with this machine's race.
#[derive(Clone, Default)]
pub struct Link {
    pub course: Arc<Course>,
    pub anims: Option<Arc<ssx3_rider::anim::Library>>,
    origins: Arc<Vec<ssx3_script::world::Origin>>,
    reach_keys: Arc<Vec<(u8, u32, ssx3_fx::octree::Key)>>,
    runtimes: HashMap<u8, ssx3_script::world::Statics>,
}

thread_local! {
    static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
}

impl Link {
    /// This machine's race and scripts.
    pub fn of(race: &crate::race::Race, scripts: Option<&Scripts>) -> Link {
        let mut l = Link { course: race.course.clone(), anims: race.anims.clone(), ..Link::default() };
        if let Some(s) = scripts {
            l.origins = s.origins.clone();
            l.reach_keys = s.reach_keys.clone();
            l.runtimes = s.runtimes.iter().map(|(&k, rt)| (k, rt.statics())).collect();
        }
        l
    }

    /// `f` (a read) with this link, the scripts' own
    /// ([`ssx3_script::world::wire_link`]) and the tables' numbering fresh
    /// ([`ssx3_script::vm::wire_scope`]).
    pub fn scope<R>(&self, f: impl FnOnce() -> R) -> R {
        let was = LINK.with(|l| l.replace(Some(self.clone())));
        let r = ssx3_script::world::wire_link(self.runtimes.clone(), || ssx3_script::vm::wire_scope(f));
        LINK.with(|l| *l.borrow_mut() = was);
        r
    }

    fn get<T>(f: impl FnOnce(&Link) -> T) -> Option<T> {
        LINK.with(|l| l.borrow().as_ref().map(f))
    }
}

/// `f` (a write of the state) with the scripts' tables numbered afresh
/// ([`ssx3_script::vm::wire_scope`]).
pub fn write_scope<R>(f: impl FnOnce() -> R) -> R {
    ssx3_script::vm::wire_scope(f)
}

pub(crate) fn course() -> Arc<Course> {
    Link::get(|l| l.course.clone()).unwrap_or_default()
}

pub(crate) fn anims() -> Option<Arc<ssx3_rider::anim::Library>> {
    Link::get(|l| l.anims.clone()).flatten()
}

pub(crate) fn origins() -> Arc<Vec<ssx3_script::world::Origin>> {
    Link::get(|l| l.origins.clone()).unwrap_or_default()
}

pub(crate) fn reach_keys() -> Arc<Vec<(u8, u32, ssx3_fx::octree::Key)>> {
    Link::get(|l| l.reach_keys.clone()).unwrap_or_default()
}
