//! The PDA's message center (`docs/code/ui.md`, *The message center*; read
//! 2026-10-11): the messages a character has (a store of 25 in its record),
//! what each message is (the table the module's static constructor builds
//! at `0x4C6608`, and the 61 kinds at `0x441230`) and the flags that say
//! what has been sent; the game's reasons to send one are the back end's
//! (`ssx3_save::messages`), the overlay that shows them
//! [`crate::messages`].
//!
//! The store ([`Mailbox`]) is kept in the character's record
//! (`ssx3_save::messages`): `+0xE38` 25 entries of 8 bytes (the message's
//! id, `+4` its variant), `+0xF00` a bit per entry once read, `+0xF04` the
//! count; `+0xF08` the flags (a bit each, `0x1E3A78` and `0x1E3AC0` through
//! the Character interface's `0x147980`, `0x147A30`).

/// The store's entries (`msgcenter_add` drops the oldest at 25, `0x19`).
pub const MAX: usize = 25;

/// A message (`0x4C6608` + id × 0x18): `+0x04` its kind, `+0x08` 1 when its
/// subject is a numbered variant (picked as it is sent, `0x1E3148`), `+0x0C`
/// its sender (`0x1E2EE8`: 0–9 the characters, 10 the game, 11 DJ Atomica,
/// 12 the FAQ), `+0x10` and `+0x14` the subject's and the body's string
/// keys (their hashes in the game).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub kind: u8,
    pub variant: bool,
    pub sender: u8,
    pub subject: &'static str,
    pub body: &'static str,
}

/// A kind of message (`0x441230`, 61 records of 20 bytes): `+0x00` when it
/// is sent (4 the FAQ, listed always; 1 and 5 the foreshadowing, whose
/// sending `0x1E1590` is empty), `+0x04` its first message and `+0x08` how
/// many (both set at the message center's first tick, `0x1E1338`), `+0x0C`
/// its group (`0x1E2DA0`: 3 the rival challenges' results, 4 the
/// reminders, 5 the aggression, 8 the peaks beaten pick a numbered
/// subject), `+0x10` a folder in the list (the FAQ's, opened and closed by
/// the kind's flag).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Kind {
    pub when: u8,
    pub count: u8,
    pub group: u8,
    pub folder: bool,
}

const fn k(when: u8, count: u8, group: u8, folder: bool) -> Kind {
    Kind { when, count, group, folder }
}

const fn m(kind: u8, variant: u8, sender: u8, subject: &'static str, body: &'static str) -> Message {
    Message { kind, variant: variant == 1, sender, subject, body }
}

/// The kinds, their counts as `0x1E1338` sets them.
pub const KINDS: [Kind; 61] = {
    let mut t = [k(1, 0, 0, false); 61];
    let mut i = 1;
    while i < 61 {
        t[i] = match i {
            1..=6 => k(2, 6, 1, false),
            7 => k(4, 11, 2, true),
            8 => k(4, 17, 2, true),
            9 => k(4, 7, 2, true),
            10 => k(4, 6, 2, true),
            11 => k(4, 8, 2, true),
            12..=21 => k(1, 3, 5, false),
            22..=27 => k(2, 4, 3, false),
            28..=33 => k(2, 16, 4, false),
            34..=39 => k(2, 2, 6, false),
            40..=51 => k(3, 0, 7, false),
            52..=55 => k(1, 1, 8, false),
            _ => k(2, 1, 8, false),
        };
        i += 1;
    }
    t
};

/// A kind's first message (`+0x04`: the counts before it, `0x1E1338`).
pub fn first(kind: usize) -> usize {
    KINDS[..kind.min(61)].iter().map(|k| usize::from(k.count)).sum()
}

/// The messages, as the static constructor (`0x212830`) fills `0x4C6608`.
pub const MESSAGES: [Message; 256] = [
    m(1, 0, 3, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Mac1"),
    m(1, 0, 3, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Mac2"),
    m(1, 0, 3, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Mac3"),
    m(1, 0, 5, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Grif1"),
    m(1, 0, 5, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Grif2"),
    m(1, 0, 5, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Grif3"),
    m(2, 0, 7, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Nate1"),
    m(2, 0, 7, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Nate2"),
    m(2, 0, 7, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Nate3"),
    m(2, 0, 4, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Zoe1"),
    m(2, 0, 4, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Zoe2"),
    m(2, 0, 4, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Zoe3"),
    m(3, 0, 8, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Psy1"),
    m(3, 0, 8, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Psy2"),
    m(3, 0, 8, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Psy3"),
    m(3, 0, 6, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Elise1"),
    m(3, 0, 6, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Elise2"),
    m(3, 0, 6, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Elise3"),
    m(4, 0, 3, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Mac1"),
    m(4, 0, 3, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Mac2"),
    m(4, 0, 3, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Mac3"),
    m(4, 0, 5, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Grif1"),
    m(4, 0, 5, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Grif2"),
    m(4, 0, 5, "kT_MSGSubjectBCReminder", "kT_MSGREMBC1Grif3"),
    m(5, 0, 7, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Nate1"),
    m(5, 0, 7, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Nate2"),
    m(5, 0, 7, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Nate3"),
    m(5, 0, 4, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Zoe1"),
    m(5, 0, 4, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Zoe2"),
    m(5, 0, 4, "kT_MSGSubjectBCReminder", "kT_MSGREMBC2Zoe3"),
    m(6, 0, 8, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Psy1"),
    m(6, 0, 8, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Psy2"),
    m(6, 0, 8, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Psy3"),
    m(6, 0, 6, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Elise1"),
    m(6, 0, 6, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Elise2"),
    m(6, 0, 6, "kT_MSGSubjectBCReminder", "kT_MSGREMBC3Elise3"),
    m(7, 0, 12, "kT_FAQGroupProgression", "kT_FAQGroupProgression"),
    m(7, 0, 10, "kT_FAQBEATPKGOALSQ", "kT_FAQBEATPKGOALSA"),
    m(7, 0, 10, "kT_FAQPRIMPROGRESSQ", "kT_FAQPRIMPROGRESSA"),
    m(7, 0, 10, "kT_FAQTROHIESQ", "kT_FAQTROHIESA"),
    m(7, 0, 10, "kT_FAQATTRIBUTEQ", "kT_FAQATTRIBUTEA"),
    m(7, 0, 10, "kT_FAQRIDERLVLSQ", "kT_FAQRIDERLVLSA"),
    m(7, 0, 10, "kT_FAQCAREERHIGHQ", "kT_FAQCAREERHIGHA"),
    m(7, 0, 10, "kT_FAQBOLTONSQ", "kT_FAQBOLTONSA"),
    m(7, 0, 10, "kT_FAQREWARDSQ", "kT_FAQREWARDSA"),
    m(7, 0, 10, "kT_FAQCASHQ", "kT_FAQCASHA"),
    m(7, 0, 10, "kT_FAQBRDSELECTQ", "kT_FAQBRDSELECTA"),
    m(8, 0, 12, "kT_FAQGroupBasics", "kT_FAQGroupBasics"),
    m(8, 0, 10, "kT_FAQXTOJUMPQ", "kT_FAQXTOJUMPA"),
    m(8, 0, 10, "kT_FAQPREWINDQ", "kT_FAQPREWINDA"),
    m(8, 0, 10, "kT_FAQBOARDPRSSQ", "kT_FAQBOARDPRSSA"),
    m(8, 0, 10, "kT_FAQRAILSLIDEQ", "kT_FAQRAILSLIDEA"),
    m(8, 0, 10, "kT_FAQTRKADRENCASHQ", "kT_FAQTRKADRENCASHA"),
    m(8, 0, 10, "kT_FAQTRICKSQ", "kT_FAQTRICKSA"),
    m(8, 0, 10, "kT_FAQUBERSQ", "kT_FAQUBERSA"),
    m(8, 0, 10, "kT_FAQHANDQ", "kT_FAQHANDA"),
    m(8, 0, 10, "kT_FAQTRANSITIONQ", "kT_FAQTRANSITIONA"),
    m(8, 0, 10, "kT_FAQSTALLQ", "kT_FAQSTALLA"),
    m(8, 0, 10, "kT_FAQCOMBATQ", "kT_FAQCOMBATA"),
    m(8, 0, 10, "kT_FAQBLOCKQ", "kT_FAQBLOCKA"),
    m(8, 0, 10, "kT_FAQUBERGRINDSQ", "kT_FAQUBERGRINDSA"),
    m(8, 0, 10, "kT_FAQGETTINGGATEQ", "kT_FAQGETTINGGATEA"),
    m(8, 0, 10, "kT_FAQWIPERECOVQ", "kT_FAQWIPERECOVA"),
    m(8, 0, 10, "kT_FAQTRICKVARQ", "kT_FAQTRICKVARA"),
    m(9, 0, 12, "kT_FAQGroupGameModes", "kT_FAQGroupGameModes"),
    m(9, 0, 10, "kT_FAQRACEQ", "kT_FAQRACEA"),
    m(9, 0, 10, "kT_FAQREESTCOMPQ", "kT_FAQREESTCOMPA"),
    m(9, 0, 10, "kT_FAQBIGCHALLQ", "kT_FAQBIGCHALLA"),
    m(9, 0, 10, "kT_FAQRIVALCHALLQ", "kT_FAQRIVALCHALLA"),
    m(9, 0, 10, "kT_FAQREERDEXPQ", "kT_FAQREERDEXPA"),
    m(9, 0, 10, "kT_FAQCOLLECTQ", "kT_FAQCOLLECTA"),
    m(10, 0, 12, "kT_FAQGroupGettingAround", "kT_FAQGroupGettingAround"),
    m(10, 0, 10, "kT_FAQMCOMMQ", "kT_FAQMCOMMA"),
    m(10, 0, 10, "kT_FAQMAPQ", "kT_FAQMAPA"),
    m(10, 0, 10, "kT_FAQMIDSTATIONQ", "kT_FAQMIDSTATIONA"),
    m(10, 0, 10, "kT_FAQSESSIONQ", "kT_FAQSESSIONA"),
    m(10, 0, 10, "kT_FAQWHERESAVEQ", "kT_FAQWHERESAVEA"),
    m(11, 0, 12, "kT_FAQGroupMisc", "kT_FAQGroupMisc"),
    m(11, 0, 10, "kT_FAQOUTBNDSQ", "kT_FAQOUTBNDSA"),
    m(11, 0, 10, "kT_FAQRADIOBQ", "kT_FAQRADIOBA"),
    m(11, 0, 10, "kT_FAQPTICONSXQ", "kT_FAQPTICONSXA"),
    m(11, 0, 10, "kT_FAQRIDEPROFQ", "kT_FAQRIDEPROFA"),
    m(11, 0, 10, "kT_FAQMYRULESQ", "kT_FAQMYRULESA"),
    m(11, 0, 10, "kT_FAQBRAGGINGQ", "kT_FAQBRAGGINGA"),
    m(11, 0, 10, "kT_FAQCONFIGUBERQ", "kT_FAQCONFIGUBERA"),
    m(12, 1, 0, "kT_OVRCMNAggression", "kT_MSGENMoby1"),
    m(12, 1, 0, "kT_OVRCMNAggression", "kT_MSGENMoby2"),
    m(12, 1, 0, "kT_OVRCMNAggression", "kT_MSGENMoby3"),
    m(13, 1, 1, "kT_OVRCMNAggression", "kT_MSGENKaori1"),
    m(13, 1, 1, "kT_OVRCMNAggression", "kT_MSGENKaori2"),
    m(13, 1, 1, "kT_OVRCMNAggression", "kT_MSGENKaori3"),
    m(14, 1, 2, "kT_OVRCMNAggression", "kT_MSGENAllegra1"),
    m(14, 1, 2, "kT_OVRCMNAggression", "kT_MSGENAllegra2"),
    m(14, 1, 2, "kT_OVRCMNAggression", "kT_MSGENAllegra3"),
    m(15, 1, 3, "kT_OVRCMNAggression", "kT_MSGENMac1"),
    m(15, 1, 3, "kT_OVRCMNAggression", "kT_MSGENMac2"),
    m(15, 1, 3, "kT_OVRCMNAggression", "kT_MSGENMac3"),
    m(16, 1, 4, "kT_OVRCMNAggression", "kT_MSGENZoe1"),
    m(16, 1, 4, "kT_OVRCMNAggression", "kT_MSGENZoe2"),
    m(16, 1, 4, "kT_OVRCMNAggression", "kT_MSGENZoe3"),
    m(17, 1, 5, "kT_OVRCMNAggression", "kT_MSGENGriff1"),
    m(17, 1, 5, "kT_OVRCMNAggression", "kT_MSGENGriff2"),
    m(17, 1, 5, "kT_OVRCMNAggression", "kT_MSGENGriff3"),
    m(18, 1, 6, "kT_OVRCMNAggression", "kT_MSGENElise1"),
    m(18, 1, 6, "kT_OVRCMNAggression", "kT_MSGENElise2"),
    m(18, 1, 6, "kT_OVRCMNAggression", "kT_MSGENElise3"),
    m(19, 1, 7, "kT_OVRCMNAggression", "kT_MSGENNate1"),
    m(19, 1, 7, "kT_OVRCMNAggression", "kT_MSGENNate2"),
    m(19, 1, 7, "kT_OVRCMNAggression", "kT_MSGENNate3"),
    m(20, 1, 8, "kT_OVRCMNAggression", "kT_MSGENPsymon1"),
    m(20, 1, 8, "kT_OVRCMNAggression", "kT_MSGENPsymon2"),
    m(20, 1, 8, "kT_OVRCMNAggression", "kT_MSGENPsymon3"),
    m(21, 1, 9, "kT_OVRCMNAggression", "kT_MSGENViggo1"),
    m(21, 1, 9, "kT_OVRCMNAggression", "kT_MSGENViggo2"),
    m(21, 1, 9, "kT_OVRCMNAggression", "kT_MSGENViggo3"),
    m(22, 1, 3, "kT_CMNBackCountry", "kT_MSGBCLOSS1Mac"),
    m(22, 1, 3, "kT_CMNBackCountry", "kT_MSGBCWIN1Mac"),
    m(22, 1, 5, "kT_CMNBackCountry", "kT_MSGBCLOSS1Griff"),
    m(22, 1, 5, "kT_CMNBackCountry", "kT_MSGBCWIN1Griff"),
    m(23, 1, 7, "kT_CMNBackCountry", "kT_MSGBCLOSS2Nate"),
    m(23, 1, 7, "kT_CMNBackCountry", "kT_MSGBCWIN2Nate"),
    m(23, 1, 4, "kT_CMNBackCountry", "kT_MSGBCLOSS2Zoe"),
    m(23, 1, 4, "kT_CMNBackCountry", "kT_MSGBCWIN2Zoe"),
    m(24, 1, 8, "kT_CMNBackCountry", "kT_MSGBCLOSS3Psy"),
    m(24, 1, 8, "kT_CMNBackCountry", "kT_MSGBCWIN3Psy"),
    m(24, 1, 6, "kT_CMNBackCountry", "kT_MSGBCLOSS3Elise"),
    m(24, 1, 6, "kT_CMNBackCountry", "kT_MSGBCWIN3Elise"),
    m(25, 1, 3, "kT_CMNBackCountry", "kT_MSGBCLOSS1Mac"),
    m(25, 1, 3, "kT_CMNBackCountry", "kT_MSGBCWIN1Mac"),
    m(25, 1, 5, "kT_CMNBackCountry", "kT_MSGBCLOSS1Griff"),
    m(25, 1, 5, "kT_CMNBackCountry", "kT_MSGBCWIN1Griff"),
    m(26, 1, 7, "kT_CMNBackCountry", "kT_MSGBCLOSS2Nate"),
    m(26, 1, 7, "kT_CMNBackCountry", "kT_MSGBCWIN2Nate"),
    m(26, 1, 4, "kT_CMNBackCountry", "kT_MSGBCLOSS2Zoe"),
    m(26, 1, 4, "kT_CMNBackCountry", "kT_MSGBCWIN2Zoe"),
    m(27, 1, 8, "kT_CMNBackCountry", "kT_MSGBCLOSS3Psy"),
    m(27, 1, 8, "kT_CMNBackCountry", "kT_MSGBCWIN3Psy"),
    m(27, 1, 6, "kT_CMNBackCountry", "kT_MSGBCLOSS3Elise"),
    m(27, 1, 6, "kT_CMNBackCountry", "kT_MSGBCWIN3Elise"),
    m(28, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Zoe2"),
    m(28, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Zoe1"),
    m(28, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Vig2"),
    m(28, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Vig1"),
    m(28, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Psy2"),
    m(28, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Psy1"),
    m(28, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Nate2"),
    m(28, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Nate1"),
    m(28, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Moby2"),
    m(28, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Moby1"),
    m(28, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Kaori2"),
    m(28, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Kaori1"),
    m(28, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Elise2"),
    m(28, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Elise1"),
    m(28, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Allegra2"),
    m(28, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTMAC1Allegra1"),
    m(29, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Allegra1"),
    m(29, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Allegra2"),
    m(29, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Elise1"),
    m(29, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Elise2"),
    m(29, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Kaori1"),
    m(29, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Kaori2"),
    m(29, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Moby1"),
    m(29, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Moby2"),
    m(29, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Nate1"),
    m(29, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Nate2"),
    m(29, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Psy1"),
    m(29, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Psy2"),
    m(29, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Vig1"),
    m(29, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Vig2"),
    m(29, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Zoe1"),
    m(29, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTGRF1Zoe2"),
    m(30, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Allegra1"),
    m(30, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Allegra2"),
    m(30, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Elise1"),
    m(30, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Elise2"),
    m(30, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Griff1"),
    m(30, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Griff2"),
    m(30, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Kaori1"),
    m(30, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Kaori2"),
    m(30, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Mac1"),
    m(30, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Mac2"),
    m(30, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Moby1"),
    m(30, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Moby2"),
    m(30, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Psy1"),
    m(30, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Psy2"),
    m(30, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Vig1"),
    m(30, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTNATE2Vig2"),
    m(31, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Allegra1"),
    m(31, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Allegra2"),
    m(31, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Elise1"),
    m(31, 1, 6, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Elise2"),
    m(31, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Griff1"),
    m(31, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Griff2"),
    m(31, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Kaori1"),
    m(31, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Kaori2"),
    m(31, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Mac1"),
    m(31, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Mac2"),
    m(31, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Moby1"),
    m(31, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Moby2"),
    m(31, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Psy1"),
    m(31, 1, 8, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Psy2"),
    m(31, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Vig1"),
    m(31, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTZOE2Vig2"),
    m(32, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Allegra1"),
    m(32, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Allegra2"),
    m(32, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Griff1"),
    m(32, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Griff2"),
    m(32, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Kaori1"),
    m(32, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Kaori2"),
    m(32, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Mac1"),
    m(32, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Mac2"),
    m(32, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Moby1"),
    m(32, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Moby2"),
    m(32, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Nate1"),
    m(32, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Nate2"),
    m(32, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Vig1"),
    m(32, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Vig2"),
    m(32, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Zoe1"),
    m(32, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTPSY3Zoe2"),
    m(33, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Allegra1"),
    m(33, 1, 2, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Allegra2"),
    m(33, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Griff1"),
    m(33, 1, 5, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Griff2"),
    m(33, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Kaori1"),
    m(33, 1, 1, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Kaori2"),
    m(33, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Mac1"),
    m(33, 1, 3, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Mac2"),
    m(33, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Moby1"),
    m(33, 1, 0, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Moby2"),
    m(33, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Nate1"),
    m(33, 1, 7, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Nate2"),
    m(33, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Vig1"),
    m(33, 1, 9, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Vig2"),
    m(33, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Zoe1"),
    m(33, 1, 4, "kT_TITLERivalChallenge", "kT_MSGABTELISE3Zoe2"),
    m(34, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK1RACEREP1"),
    m(34, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK1RACEREP2"),
    m(35, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK1FREEJREP1"),
    m(35, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK1FREEJREP2"),
    m(36, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK2RACEREP1"),
    m(36, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK2RACEREP2"),
    m(37, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK2FREEJREP1"),
    m(37, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK2FREEJREP2"),
    m(38, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK3RACEREP1"),
    m(38, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK3RACEREP2"),
    m(39, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK3FREEJREP1"),
    m(39, 0, 11, "kT_MSGSubjectPeakChallenge", "kT_MSGPK3FREEJREP2"),
    m(52, 1, 11, "kT_OVRCMNBeatPeak", "kT_OVRHELPEarnTropPassEarn"),
    m(53, 1, 11, "kT_OVRCMNBeatPeak", "kT_OVRHELPEarnTropPassEarn"),
    m(54, 1, 11, "kT_OVRCMNBeatPeak", "kT_OVRHELPEarnTropPassExp"),
    m(55, 1, 11, "kT_OVRCMNBeatPeak", "kT_OVRHELPEarnTropPassExp"),
    m(56, 1, 11, "kT_OVRCMNBeatPeak", "kT_MSGCONQUER"),
    m(57, 1, 11, "kT_OVRCMNBeatPeak", "kT_MSGBEATPK1"),
    m(58, 1, 11, "kT_OVRCMNBeatPeak", "kT_MSGBEATPK2"),
    m(59, 1, 11, "kT_OVRCMNBeatPeak", "kT_MSGBEATPK3"),
    m(60, 1, 11, "kT_OVRCMNBeatPeak", "kT_MSGCOMPLMTN"),
];

/// A message's group (its kind's `+0x0C`, `0x1E2DA0`).
pub fn group(id: usize) -> u8 {
    MESSAGES.get(id).map_or(0, |m| KINDS[usize::from(m.kind)].group)
}

/// The sender's name key (`0x1E2EE8`).
pub fn sender_key(sender: u8) -> Option<&'static str> {
    const NAMES: [&str; 13] = [
        "kT_CHARMoby",
        "kT_CHARKaori",
        "kT_CHARAllegra",
        "kT_CHARMac",
        "kT_CHARZoe",
        "kT_CHARGriff",
        "kT_CHARElise",
        "kT_CHARNate",
        "kT_CHARPsymon",
        "kT_CHARViggo",
        "kT_CMNGameTitle",
        "kT_CMNDJAtomica",
        "kT_FAQFolder",
    ];
    NAMES.get(usize::from(sender)).copied()
}

/// A numbered subject's key (`0x1E4FB8`, `0x1E5680`): the rival
/// challenges' results by the message (0x73–0x8A: odd lost, even won), the
/// aggression's, the reminders', the peaks beaten', with the variant.
pub fn variant_subject(id: usize, variant: u8) -> Option<String> {
    match group(id) {
        3 => match id {
            0x73..=0x8A if id % 2 == 1 => Some(format!("kT_MSGSubjectBCFinishLoss{variant}")),
            0x73..=0x8A => Some(format!("kT_MSGSubjectBCFinishWin{variant}")),
            _ => None,
        },
        5 => Some(format!("kT_MSGSubjectAggression{variant}")),
        4 => Some(format!("kT_MSGSubjectForeshadow{variant}")),
        8 => Some(format!("kT_MSGSubjectBeatThePeak{variant}")),
        _ => None,
    }
}

/// `0x1E3148`: a numbered subject's variant as a message is sent:
/// `rand_clock` by its group (3 and 4 of 10, 5 of 11, 8 of 4), else 0xFF.
pub fn pick_variant(id: usize, draw: &mut dyn FnMut() -> u32) -> u8 {
    let r = |draw: &mut dyn FnMut() -> u32, n: u32| (draw() % n) as u8;
    match group(id) {
        3 | 4 => r(draw, 10),
        5 => r(draw, 11),
        8 => (draw() & 3) as u8,
        _ => 0xFF,
    }
}

/// Every [`Mailbox::add`] so far in this run of the app: `msgcenter_add`
/// finds the HUD on the UI stack and sends it message 8, which the race
/// does for each add it sees counted (`ssx3-game`'s `ui/hud.rs`).
static ADDED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The count of messages added so far ([`Mailbox::add`]).
pub fn added() -> u32 {
    ADDED.load(std::sync::atomic::Ordering::Relaxed)
}

/// A character's messages and the message center's flags, as its record
/// holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mailbox {
    /// The entries, oldest first: the message and its variant.
    pub entries: Vec<(u32, u8)>,
    /// `+0xF00`: a bit per entry once read.
    pub read: u32,
    /// `+0xF08`: the flags.
    pub flags: [u32; 8],
}

impl Mailbox {
    /// `0x1E3430`.
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn is_read(&self, i: usize) -> bool {
        i < 32 && self.read >> i & 1 != 0
    }

    pub fn set_read(&mut self, i: usize, on: bool) {
        if i < 32 {
            self.read = if on { self.read | 1 << i } else { self.read & !(1 << i) };
        }
    }

    /// `0x1E3450`: the entries not read.
    pub fn unread(&self) -> usize {
        (0..self.count()).filter(|&i| !self.is_read(i)).count()
    }

    /// `0x1E33D0`: the entry holding a message, if any.
    pub fn find(&self, id: u32) -> Option<usize> {
        self.entries.iter().position(|e| e.0 == id)
    }

    /// `0x1E3200`: entry `i` taken out, the later ones (and their read
    /// bits) moved down.
    pub fn remove(&mut self, i: usize) {
        if i >= self.count() {
            return;
        }
        for k in i..self.count() - 1 {
            let r = self.is_read(k + 1);
            self.set_read(k, r);
        }
        self.entries.remove(i);
    }

    /// `0x1E32B0`: the first entry of a message taken out.
    pub fn remove_id(&mut self, id: u32) {
        if let Some(i) = self.find(id) {
            self.remove(i);
        }
    }

    /// `0x1E3310`: the entries of a kind taken out (its loop counts its
    /// steps against the count as it shrinks, so it can stop before the
    /// end once it has taken some out, as written).
    pub fn remove_kind(&mut self, kind: u8) {
        if self.count() == 0 {
            return;
        }
        let (mut steps, mut i) = (0, 0);
        loop {
            let id = self.entries.get(i).map_or(u32::MAX, |e| e.0) as usize;
            if MESSAGES.get(id).is_some_and(|m| m.kind == kind) {
                self.remove(i);
            } else {
                i += 1;
            }
            steps += 1;
            if self.count() <= steps {
                break;
            }
        }
    }

    /// `0x1E3A78`.
    pub fn flag(&self, k: u32) -> bool {
        k < 256 && self.flags[k as usize / 32] >> (k % 32) & 1 != 0
    }

    /// `0x1E3AC0`.
    pub fn set_flag(&mut self, k: u32, on: bool) {
        if k < 256 {
            let w = &mut self.flags[k as usize / 32];
            *w = if on { *w | 1 << (k % 32) } else { *w & !(1 << (k % 32)) };
        }
    }

    /// `msgcenter_add` (`0x1E3028`): with 25 held the oldest dropped; a
    /// numbered subject's variant picked (`0x1E3148`); the entry added
    /// unread. It also tells the HUD, when there is one, its message 8
    /// (the mail flash): the port counts the adds ([`added`]) and the race
    /// sends the message for those it sees.
    pub fn add(&mut self, id: u32, variant: u8, draw: &mut dyn FnMut() -> u32) {
        ADDED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.count() == MAX {
            self.remove(0);
        }
        let variant = if MESSAGES.get(id as usize).is_some_and(|m| m.variant) { pick_variant(id as usize, draw) } else { variant };
        let n = self.count();
        self.entries.push((id, variant));
        self.set_read(n, false);
    }

    /// `0x1E2C00(4, all)`: the FAQ's rows (the kinds sent "always", 4): a
    /// folder shows its messages when its kind's flag is set or `all`, else
    /// its one row.
    pub fn faq_rows(&self, all: bool) -> usize {
        (0..61)
            .filter(|&k| KINDS[k].when == 4)
            .map(|k| {
                let n = usize::from(KINDS[k].count);
                if all || (KINDS[k].folder && self.flag(k as u32)) { n } else { 1 }
            })
            .sum()
    }

    /// `0x1E2CC8(4, row, collapsed)`: the FAQ message at a row (a closed
    /// folder's row its first message), if any.
    pub fn faq_at(&self, row: usize, collapsed: bool) -> Option<usize> {
        let mut seen = 0;
        for k in (0..61).filter(|&k| KINDS[k].when == 4) {
            let n = usize::from(KINDS[k].count);
            let rows = if !collapsed || !KINDS[k].folder || self.flag(k as u32) { n } else { 1 };
            if row < seen + rows {
                return Some(first(k) + row - seen);
            }
            seen += rows;
        }
        None
    }
}

/// `0x1E2E08`: a message's place among its group's (0 the first), the FAQ
/// number shown in its view.
pub fn place_in_group(id: usize) -> i32 {
    let g = group(id);
    let mut n = 0;
    let mut at = 0;
    while at <= id && at < MESSAGES.len() {
        let kind = usize::from(MESSAGES[at].kind);
        let count = usize::from(KINDS[kind].count).max(1);
        let from = first(kind);
        if id < from + count {
            if KINDS[kind].group == g {
                n += 1 + (id - from) as i32;
            }
            break;
        }
        if KINDS[kind].group == g {
            n += count as i32;
        }
        at += count;
    }
    n - 1
}


#[cfg(test)]
mod tests {
    use super::*;

    /// The table's kinds hold as many messages as `0x1E1338` counts, in
    /// order.
    #[test]
    fn the_kinds_count_the_table() {
        for (id, m) in MESSAGES.iter().enumerate() {
            let k = usize::from(m.kind);
            assert!((first(k)..first(k) + usize::from(KINDS[k].count)).contains(&id), "{id}");
        }
        assert_eq!(first(61), 256);
    }

    #[test]
    fn subjects_by_group() {
        assert_eq!(variant_subject(0x73, 2).as_deref(), Some("kT_MSGSubjectBCFinishLoss2"));
        assert_eq!(variant_subject(0x74, 0).as_deref(), Some("kT_MSGSubjectBCFinishWin0"));
        assert_eq!(place_in_group(first(8)), 11);
        assert_eq!(place_in_group(first(7)), 0);
    }
}
