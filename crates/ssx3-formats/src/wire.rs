//! Helpers for the wire form of a race's state (the `online` mod's
//! catch-up, `docs/online.md`, *Taking a rider back*): the simulation's
//! structs derive serde's traits, and these keep their bytes the same
//! from one machine to another and from a value to its copy.
//!
//! - A hash map or set is written in its keys' order ([`sorted_map`],
//!   [`sorted_set`]): its own order is its hasher's, which is random per
//!   map, so a value written, read back and written again would differ.
//! - A `&'static str` (a name from a table of the game's) is read back
//!   interned ([`intern`]): each distinct string leaked once.
//! - What a field shares with the loaded course (shared, never changed
//!   by the race) is left out (`#[serde(skip)]`) and linked again from
//!   the receiver's own (each crate's `relink`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A hash map written in its keys' order.
pub fn sorted_map<K: Ord + Serialize, V: Serialize, H: BuildHasher, S: Serializer>(m: &HashMap<K, V, H>, s: S) -> Result<S::Ok, S::Error> {
    m.iter().collect::<BTreeMap<_, _>>().serialize(s)
}

/// A shared hash map written in its keys' order.
pub fn sorted_arc_map<K: Ord + Serialize, V: Serialize, H: BuildHasher, S: Serializer>(m: &std::sync::Arc<HashMap<K, V, H>>, s: S) -> Result<S::Ok, S::Error> {
    sorted_map(m, s)
}

/// A hash set written in its keys' order.
pub fn sorted_set<K: Ord + Serialize, H: BuildHasher, S: Serializer>(m: &HashSet<K, H>, s: S) -> Result<S::Ok, S::Error> {
    m.iter().collect::<BTreeSet<_>>().serialize(s)
}

/// An `Option` of a hash set written in its keys' order.
pub fn sorted_opt_set<K: Ord + Serialize, H: BuildHasher, S: Serializer>(m: &Option<HashSet<K, H>>, s: S) -> Result<S::Ok, S::Error> {
    m.as_ref().map(|m| m.iter().collect::<BTreeSet<_>>()).serialize(s)
}

/// `s` as a `&'static str`: the one leaked for its text before, or leaked
/// now (the game's names: a few hundred at most).
pub fn intern(s: &str) -> &'static str {
    static SEEN: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&k) = seen.get(s) {
        return k;
    }
    let k: &'static str = Box::leak(s.to_owned().into_boxed_str());
    seen.insert(k);
    k
}

/// A `&'static str` field (with [`static_str`]): spelt so, serde's derive
/// doesn't take it for a string borrowed from the input.
pub type Name = &'static str;

/// `#[serde(deserialize_with)]` for a `&'static str`.
pub fn static_str<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    Ok(intern(&String::deserialize(d)?))
}

/// For an `Option<&'static str>`.
pub fn opt_static_str<'de, D: Deserializer<'de>>(d: D) -> Result<Option<&'static str>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.map(|s| intern(&s)))
}

/// For a `Vec<&'static str>`.
pub fn vec_static_str<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<&'static str>, D::Error> {
    Ok(Vec::<String>::deserialize(d)?.iter().map(|s| intern(s)).collect())
}

/// For an `Option<(&'static str, u32)>`.
pub fn opt_static_str_u32<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(&'static str, u32)>, D::Error> {
    Ok(Option::<(String, u32)>::deserialize(d)?.map(|(s, n)| (intern(&s), n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_is_written_alike_whatever_its_order() {
        let a: HashMap<u32, u8> = (0..200).map(|k| (k * 7919 % 1000, k as u8)).collect();
        let mut b: HashMap<u32, u8> = HashMap::default();
        for (k, v) in a.iter().collect::<Vec<_>>().into_iter().rev() {
            b.insert(*k, *v);
        }
        let mut x = Vec::new();
        sorted_map(&a, &mut serde_json::Serializer::new(&mut x)).unwrap();
        let mut y = Vec::new();
        sorted_map(&b, &mut serde_json::Serializer::new(&mut y)).unwrap();
        assert_eq!(x, y);
    }

    #[test]
    fn interned_strings_are_one() {
        let a = intern(&String::from("Snow Jam"));
        let b = intern("Snow Jam");
        assert!(std::ptr::eq(a, b));
    }
}
