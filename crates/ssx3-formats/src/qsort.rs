//! The C library's `qsort` as the game links it (`0x418AE8`), for the sorts
//! whose order among equal entries shows (the events' ranks, the draw's).

/// The library's `qsort` (`0x418AE8`), the BSD one (Bentley and McIlroy's):
/// fewer than seven entries by insertion; else the pivot the middle entry
/// (with more than seven the median of the first, middle and last, each a
/// median of three itself past forty) swapped to the front, the rest split
/// three ways, the equal ones gathered at both ends and swapped into the
/// middle; with no swap in the split, insertion over the whole; then the
/// lower part sorted by recursion and the upper by the loop. Not stable:
/// the order of equal entries is this algorithm's.
pub fn qsort<T>(a: &mut [T], cmp: &impl Fn(&T, &T) -> std::cmp::Ordering) {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let mut a = a;
    loop {
        let n = a.len();
        if n < 7 {
            insertion(a, cmp);
            return;
        }
        let med3 = |a: &[T], x: usize, y: usize, z: usize| {
            if cmp(&a[x], &a[y]) == Less {
                if cmp(&a[y], &a[z]) == Less {
                    y
                } else if cmp(&a[x], &a[z]) == Less {
                    z
                } else {
                    x
                }
            } else if cmp(&a[y], &a[z]) == Greater {
                y
            } else if cmp(&a[x], &a[z]) == Less {
                x
            } else {
                z
            }
        };
        let mut pm = n / 2;
        if n > 7 {
            let (mut pl, mut pn) = (0, n - 1);
            if n > 40 {
                let d = n / 8;
                pl = med3(a, pl, pl + d, pl + 2 * d);
                pm = med3(a, pm - d, pm, pm + d);
                pn = med3(a, pn - 2 * d, pn - d, pn);
            }
            pm = med3(a, pl, pm, pn);
        }
        a.swap(0, pm);
        let (mut pa, mut pb) = (1isize, 1isize);
        let (mut pc, mut pd) = (n as isize - 1, n as isize - 1);
        let mut swapped = false;
        loop {
            while pb <= pc {
                let r = cmp(&a[pb as usize], &a[0]);
                if r == Greater {
                    break;
                }
                if r == Equal {
                    swapped = true;
                    a.swap(pa as usize, pb as usize);
                    pa += 1;
                }
                pb += 1;
            }
            while pb <= pc {
                let r = cmp(&a[pc as usize], &a[0]);
                if r == Less {
                    break;
                }
                if r == Equal {
                    swapped = true;
                    a.swap(pc as usize, pd as usize);
                    pd -= 1;
                }
                pc -= 1;
            }
            if pb > pc {
                break;
            }
            a.swap(pb as usize, pc as usize);
            swapped = true;
            pb += 1;
            pc -= 1;
        }
        if !swapped {
            insertion(a, cmp);
            return;
        }
        let n = n as isize;
        let r = pa.min(pb - pa);
        swap_runs(a, 0, (pb - r) as usize, r as usize);
        let r = (pd - pc).min(n - pd - 1);
        swap_runs(a, pb as usize, (n - r) as usize, r as usize);
        let low = (pb - pa) as usize;
        if low > 1 {
            qsort(&mut a[..low], cmp);
        }
        let high = (pd - pc) as usize;
        if high <= 1 {
            return;
        }
        a = &mut a[n as usize - high..];
    }
}

/// `qsort`'s insertion: each entry moved down past the ones above it.
fn insertion<T>(a: &mut [T], cmp: &impl Fn(&T, &T) -> std::cmp::Ordering) {
    for m in 1..a.len() {
        let mut l = m;
        while l > 0 && cmp(&a[l - 1], &a[l]) == std::cmp::Ordering::Greater {
            a.swap(l, l - 1);
            l -= 1;
        }
    }
}

/// `qsort`'s `vecswap`: `n` entries from `i` swapped with `n` from `j`.
fn swap_runs<T>(a: &mut [T], i: usize, j: usize, n: usize) {
    for k in 0..n {
        a.swap(i + k, j + k);
    }
}
