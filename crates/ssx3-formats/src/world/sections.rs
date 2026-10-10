//! The section manager's sections (`docs/code/gameflow.md`, *Sections*):
//! the back end's areas (`0x43DE54`, 24 bytes each: a name, a type, an id),
//! 0–16 the events' courses (type 0), 17–21 the stations (1), 22–42 the
//! links between them (2), 43 `TRANSP` (3) and 44–48 the skies (4). The
//! section records (`0x441D68`, 16 bytes: the index, the location's id, a
//! state, a priority class) take each section's location at run time: the
//! stream index's location of the same name (`bam.sdb`,
//! [`super::sdb::location_names`]); record 49, the debug track, is location
//! 0 in the image. A location's section (`0x22E0D0`: the first record whose
//! id is the location, 50 when none) is what the rider keeps at `+0x434`
//! (`rider_tick_effects`, `0x1218D0`).

/// The sections' names, by index.
pub const SECTIONS: [&str; 49] = [
    "ARA1", "BRA2", "CRA3", "DRA4", "ERA5", "ASS1", "DSS2", "ESS3", "ABA1", "CBA2", "EBA3", "BHP1", "CHP2", "EHP3", "ABC1", "DBC2", "EBC3", "A", "B", "C", "D", "E", "EBC3_E", "E_ERA5", "E_ESS3", "E_EHP3", "E_EBA3", "ERA5_C", "C_CRA3",
    "C_CHP2", "C_CBA2", "CRA3_D", "DBC2_D", "D_DRA4", "D_DSS2", "DRA4_A", "ABC1_A", "A_ARA1", "A_ASS1", "A_ABA1", "ARA1_B", "B_BRA2", "B_BHP1", "TRANSP", "ASKY", "BSKY", "CSKY", "DSKY", "ESKY",
];

/// The debug track's record, whose location is 0 in the image.
pub const DEBUG_TRACK: u8 = 49;

/// `0x22E0D0`'s answer for a location no record names.
pub const NONE: u8 = 50;

/// The section named `name`, if any.
pub fn section(name: &str) -> Option<u8> {
    SECTIONS.iter().position(|&s| s == name).and_then(|i| u8::try_from(i).ok())
}

/// Each location's section (`0x22E0D0`), by location index, from the
/// stream index's location names: the section of its name, else
/// [`DEBUG_TRACK`] for location 0, else [`NONE`].
pub fn by_location(names: &[String]) -> Vec<u8> {
    names.iter().enumerate().map(|(i, n)| section(n).unwrap_or(if i == 0 { DEBUG_TRACK } else { NONE })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_take_the_section_of_their_name() {
        let names: Vec<String> = ["dbg", "ESKY", "ARA1", "ARA1_B", "nothing"].iter().map(|s| s.to_string()).collect();
        assert_eq!(by_location(&names), vec![DEBUG_TRACK, 48, 0, 40, NONE]);
    }
}
