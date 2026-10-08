//! Which sky a race shows (`docs/code/render.md`, *The sky*).
//!
//! The sky is the one instance of a sky location (`ASKY` … `ESKY`). Loading
//! an event (`section_load_event`, `0x22D078`) loads its sections, then its
//! sky section (the event record's word 2) and `TRANSP`; once the sky's
//! base page is in, the section tick hands it to `0x22DE48`, and when the
//! start allows (`0x22DE88`) every other sky is unloaded and the `SkyBox`
//! takes the sky location's first instance (`skybox_set_location`,
//! `0x3537B8`). `skybox_draw` (`0x3535D8`) then draws it at the camera.

/// The back end's areas (`0x43DE54`, 24 bytes each: a name, a type, an
/// id), which are the section manager's sections: 0–16 the events' courses
/// (type 0), 17–21 the stations (1), 22–42 the links between them (2),
/// 43 `TRANSP` (3) and 44–48 the skies (4). A section's location is the
/// stream index's location of the same name.
pub const SECTIONS: [&str; 49] = [
    "ARA1", "BRA2", "CRA3", "DRA4", "ERA5", "ASS1", "DSS2", "ESS3", "ABA1", "CBA2", "EBA3", "BHP1", "CHP2", "EHP3", "ABC1", "DBC2", "EBC3", "A", "B", "C", "D", "E", "EBC3_E", "E_ERA5", "E_ESS3", "E_EHP3", "E_EBA3", "ERA5_C", "C_CRA3",
    "C_CHP2", "C_CBA2", "CRA3_D", "DBC2_D", "D_DRA4", "D_DSS2", "DRA4_A", "ABC1_A", "A_ARA1", "A_ASS1", "A_ABA1", "ARA1_B", "B_BRA2", "B_BHP1", "TRANSP", "ASKY", "BSKY", "CSKY", "DSKY", "ESKY",
];

/// The first sky section (44–48, area type 4).
const FIRST_SKY: usize = 44;

/// The events (`0x442088`, 0x28 bytes each: the id, a section count, the sky
/// section, section 43, then the sections, the event's own first): each
/// event's sky section and its sections.
pub const EVENTS: [(u8, &[u8]); 22] = [
    (44, &[0, 37, 40]),
    (45, &[1, 41]),
    (46, &[2, 28, 31]),
    (47, &[3, 33, 35]),
    (48, &[4, 23, 27]),
    (44, &[5, 38]),
    (47, &[6, 34]),
    (48, &[7, 24]),
    (44, &[8, 39]),
    (46, &[9, 30]),
    (48, &[10, 26]),
    (45, &[11, 42]),
    (46, &[12, 29]),
    (48, &[13, 25]),
    (44, &[14, 36]),
    (47, &[15, 32]),
    (48, &[16, 22]),
    (44, &[17, 37, 38, 39, 35, 36]),
    (45, &[18, 41, 42, 40]),
    (46, &[19, 28, 29, 30, 27]),
    (47, &[20, 33, 34, 31, 32]),
    (48, &[21, 23, 24, 25, 26, 22]),
];

/// The section named `name`, if any.
pub fn section(name: &str) -> Option<usize> {
    SECTIONS.iter().position(|&s| s == name)
}

/// Whether section `s` is a sky (area type 4).
pub fn is_sky_section(s: usize) -> bool {
    (FIRST_SKY..SECTIONS.len()).contains(&s)
}

/// The event that rides section `s`: the event whose own section it is,
/// else the first that loads it (a link or `TRANSP` has no event of its
/// own; the game rides them only on the way between events).
pub fn event_of(s: usize) -> Option<usize> {
    EVENTS.iter().position(|(_, sections)| sections.first() == Some(&(s as u8))).or_else(|| EVENTS.iter().position(|(_, sections)| sections.contains(&(s as u8))))
}

/// The locations (by the stream index's names, `ssx3_formats::world::sdb`)
/// that are skies: never drawn by the world's lists, only by the `SkyBox`.
pub fn sky_locations(names: &[String]) -> Vec<u8> {
    names.iter().enumerate().filter(|(_, n)| section(n).is_some_and(is_sky_section)).filter_map(|(i, _)| u8::try_from(i).ok()).collect()
}

/// The location of the sky shown while riding `location`: its event's sky
/// section, by name. `None` when the location is no section of an event.
pub fn sky_location(names: &[String], location: u8) -> Option<u8> {
    let event = event_of(section(names.get(usize::from(location))?)?)?;
    let sky = SECTIONS[usize::from(EVENTS[event].0)];
    names.iter().position(|n| n == sky).and_then(|i| u8::try_from(i).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The disc's stream index, in location order.
    fn names() -> Vec<String> {
        [
            "TRANSP", "A", "A_ABA1", "A_ARA1", "A_ASS1", "ABA1", "ABC1", "ABC1_A", "ARA1", "ARA1_B", "ASKY", "ASS1", "B", "B_BHP1", "B_BRA2", "BHP1", "BRA2", "BSKY", "C", "C_CBA2", "C_CHP2", "C_CRA3", "CBA2", "CHP2", "CRA3", "CRA3_D", "CSKY", "D", "D_DRA4",
            "D_DSS2", "DBC2", "DBC2_D", "DRA4", "DRA4_A", "DSKY", "DSS2", "E", "E_EBA3", "E_EHP3", "E_ERA5", "E_ESS3", "EBA3", "EBC3", "EBC3_E", "EHP3", "ERA5", "ERA5_C", "ESKY", "ESS3",
        ]
        .map(String::from)
        .to_vec()
    }

    #[test]
    fn every_event_rides_its_own_section_first() {
        for (e, (sky, sections)) in EVENTS.iter().enumerate() {
            assert_eq!(usize::from(sections[0]), e);
            assert!(is_sky_section(usize::from(*sky)));
            assert_eq!(event_of(e), Some(e));
        }
    }

    #[test]
    fn snow_jam_shows_the_first_peaks_sky() {
        let n = names();
        // Snow Jam (ARA1, location 8) is event 0, whose sky is ASKY (location 10).
        assert_eq!(sky_location(&n, 8), Some(10));
        // The Throne's peak (E) and Ruthless (EBC3) show ESKY.
        assert_eq!(sky_location(&n, 36), Some(47));
        assert_eq!(sky_location(&n, 42), Some(47));
        // A link takes the first event that loads it: A_ARA1 is Snow Jam's.
        assert_eq!(sky_location(&n, 3), Some(10));
        assert_eq!(sky_location(&n, 0), None);
        assert_eq!(sky_locations(&n), [10, 17, 26, 34, 47]);
    }
}
