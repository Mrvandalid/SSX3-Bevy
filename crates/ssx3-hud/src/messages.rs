//! The message center (34, `112messagecenter`, vtable `0x473F58`; read
//! 2026-10-11, `docs/code/ui.md` *The message center*) and its message view
//! (`cOVState_ViewPopup`, `113ViewMessage`, vtable `0x473E88`), on the
//! pause menu's Messages. The list shows the character's messages newest
//! first, then the FAQ's folders ([`crate::mail`]); a message chosen opens
//! its view and is marked read, Square deletes it; a folder chosen opens or
//! closes.
//!
//! The center's fields: `+0x18` how it was opened (0 or 1 by the game's
//! request, gp−0x1024, with the message center's flag 7; 2 from the pause
//! menu), `+0x9C`… `UnreadMail0`–`7`, `+0xBC`… `FAQIcon0`–`7`, `+0xDC`…
//! `From0`–`7`, `+0xFC`… `Subject0`–`7`, `+0x11C`… `Number0`–`7`, `+0x13C`
//! `TotalMessagesLabel`, `+0x140` `UnreadMessagesLabel`, `+0x144`
//! `MenuFroms`, `+0x148` `NoMessage`, `+0x14C` `ps2sq`, `+0x150` `btext3`,
//! `+0x154` `ps2x`, `+0x158` `btext1`, `+0x15C` `arr_up`, `+0x160`
//! `arr_down`, `+0x164`–`+0x16C` the textures `folder`, `minus folder`,
//! `questmark`, `+0x170` a delete done (the misc sound), `+0x174` the
//! list's first row shown, `+0x17C` the screen. gp−0x102C, a switch to
//! list every FAQ message with numbered subjects, is never set (0).

use crate::mail::{KINDS, MESSAGES, Mailbox, first, place_in_group, sender_key, variant_subject};
use crate::ui::{self, Ctx, Screen, flag};
use ssx3_formats::lui::name_hash;

/// Rows on screen (`From0`–`7`).
const ROWS: usize = 8;

fn find(s: &Screen, name: &str) -> Option<usize> {
    s.find_name(name)
}

fn shown(s: &mut Screen, name: &str, on: bool) {
    if let Some(k) = find(s, name) {
        s.elements[k].set(flag::VISIBLE, on);
    }
}

fn shown_k(s: &mut Screen, k: Option<usize>, on: bool) {
    if let Some(k) = k {
        s.elements[k].set(flag::VISIBLE, on);
    }
}

/// What a center's event asks of the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CenterOut {
    None,
    /// A message chosen: its view opened (`0x1E5110`: pushed as a child),
    /// with the message and its number in the list.
    View(u32, i32),
    /// Back: `TransitionOut` alongside and the overlay closed
    /// (`uistack_close_top`); gp−0x1030 cleared.
    Close,
}

/// What a view's event asks: to be closed (the center told 0x14:
/// `0x1E4658` refills the list and its totals and closes the view).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ViewOut {
    None,
    Close,
}

/// The message center.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Center {
    /// `+0x18`.
    pub mode: u8,
    /// `+0x170`, `+0x174`.
    deleted: bool,
    first_row: u8,
    /// The open view, if any (its screen the state's last).
    pub view: Option<View>,
    /// A view to open, and the open one to close, for the overlay to load
    /// or drop its screen.
    pub opening: Option<View>,
    pub closing: bool,
    /// Activations asked (element, on), which need the state's owner.
    pub acts: Vec<(usize, bool)>,
}

/// The message view (0x70 bytes): `+0x48` `NumberLabel`, `+0x4C` `Number`,
/// `+0x50` `From`, `+0x54` `Subject`, `+0x58` `MessageLine0`, `+0x5C`
/// `ps2sq`, `+0x60` `MV_DeleteMessage`, `+0x64` `MV_KeepMessage`, `+0x68`
/// the message, `+0x6C` its number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct View {
    pub id: u32,
    pub number: i32,
}

impl Center {
    /// The setup (`0x1E3DA0`) after the screen is loaded with its thread 0
    /// and the HUD hidden (modes 0 and 1 also the PDA): the first row 0,
    /// the menu's count the messages and every FAQ message
    /// (`0x1E2C00(4, 1)`), the list (`0x1E48F8`), the totals
    /// (`0x1E47A0`), the buttons (`0x1E44A0`), the arrows (`0x1E46A0`).
    /// As its objects are made (`0x1E3F08`), `MessageView` and `NoMessage`
    /// are hidden.
    pub fn setup(ctx: &Ctx, screen: &mut Screen, mail: &Mailbox, mode: u8) -> Center {
        let mut c = Center { mode, ..Center::default() };
        for name in ["MessageView", "NoMessage"] {
            shown(screen, name, false);
        }
        if let Some(m) = find(screen, "MenuFroms") {
            screen.menu_set_count(m, (mail.count() + mail.faq_rows(true)) as u8);
        }
        c.fill(ctx, screen, mail);
        c.totals(ctx, screen, mail);
        c.buttons(screen, mail);
        c.arrows(screen, mail);
        c
    }

    /// The start (`0x1E41B0`): in modes 0 and 1 the menu on message 0x25
    /// (`0x1E36C8`) and its view opened (not reached in the port: only the
    /// pause menu opens it, mode 2); then the menu active.
    pub fn start(&mut self, screen: &mut Screen) {
        if let Some(m) = find(screen, "MenuFroms") {
            self.acts.push((m, true));
        }
    }

    fn selected(screen: &Screen) -> usize {
        find(screen, "MenuFroms").and_then(|m| match &screen.elements[m].data {
            ui::Data::Menu(menu) => Some(usize::from(menu.selected)),
            _ => None,
        }).unwrap_or(0)
    }

    /// `0x1E48F8`: the rows from `+0x174`: the messages newest first, then
    /// the FAQ's rows (a closed folder one row), each by `0x1E4CC0`; past
    /// them the row's parts hidden. With none at all the lists hidden,
    /// `NoMessages` shown and the buttons hidden. The menu's count set
    /// again (the FAQ's rows as listed), keeping its selection, shown from
    /// `+0x174`.
    pub fn fill(&mut self, ctx: &Ctx, screen: &mut Screen, mail: &Mailbox) {
        let faq = mail.faq_rows(false);
        let n = mail.count();
        let total = n + faq;
        let groups = ["MessageNumbers", "MessageFroms", "MessageSubjects", "UnreadMailBitmaps"];
        if total == 0 {
            for g in groups.into_iter().chain(["MessageHighlights"]) {
                shown(screen, g, false);
            }
            shown(screen, "NoMessages", true);
            for b in ["ps2x", "btext1", "ps2sq", "btext3"] {
                shown(screen, b, false);
            }
        } else {
            for g in groups {
                shown(screen, g, true);
            }
            shown(screen, "NoMessages", false);
            shown(screen, "ps2x", true);
            shown(screen, "btext1", true);
            for row in 0..ROWS {
                let k = n as i32 - i32::from(self.first_row) - (row as i32 + 1);
                if k >= 0 {
                    let (id, variant) = mail.entries[k as usize];
                    self.line(ctx, screen, mail, Some(k as usize), row, id as usize, variant);
                } else if k + faq as i32 >= 0 {
                    // `0x1E2CC8(4, !k, 1)`; the variant `0x1E4BC8`: 0xFF
                    // with gp−0x102C at 0.
                    if let Some(id) = mail.faq_at((-k - 1) as usize, true) {
                        self.line(ctx, screen, mail, None, row, id, 0xFF);
                    }
                } else {
                    for name in ["UnreadMail", "FAQIcon", "From", "Number", "Subject"] {
                        shown(screen, &format!("{name}{row}"), false);
                    }
                }
            }
        }
        if let Some(m) = find(screen, "MenuFroms") {
            let sel = match &screen.elements[m].data {
                ui::Data::Menu(menu) => menu.selected,
                _ => 0,
            };
            screen.menu_set_count(m, total as u8);
            if let ui::Data::Menu(menu) = &mut screen.elements[m].data {
                menu.selected = sel;
                menu.first = self.first_row;
            }
        }
    }

    /// `0x1E4CC0`: a row. A FAQ row: a folder's first message its folder
    /// icon (`minus folder` open, `folder` shut), the others `questmark`;
    /// the icon shown, the unread mark hidden. A message: the unread mark
    /// while not read. The number: "%d." of the row's place, a folder's
    /// "+" (shut) or "-" (open), its messages " >"; the sender's name (and
    /// the message in `From<n>`'s `+0x18`); the subject, numbered by the
    /// variant for the messages that take one (`0x1E4FB8`).
    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, ctx: &Ctx, screen: &mut Screen, mail: &Mailbox, entry: Option<usize>, row: usize, id: usize, variant: u8) {
        let Some(msg) = MESSAGES.get(id) else { return };
        let kind = usize::from(msg.kind);
        let folder = KINDS[kind].folder;
        let header = id == first(kind);
        let unread = find(screen, &format!("UnreadMail{row}"));
        let icon = find(screen, &format!("FAQIcon{row}"));
        match entry {
            None => {
                if folder
                    && let Some(k) = icon
                {
                    let name = if !header {
                        "questmark"
                    } else if mail.flag(kind as u32) {
                        "minus folder"
                    } else {
                        "folder"
                    };
                    if let ui::Data::Icon(i) = &mut screen.elements[k].data {
                        i.texture = ctx.lui.texture(name).copied();
                        i.loaded = None;
                    }
                }
                shown_k(screen, unread, false);
                shown_k(screen, icon, true);
            }
            Some(k) => {
                shown_k(screen, unread, !mail.is_read(k));
                shown_k(screen, icon, false);
            }
        }
        if let Some(k) = find(screen, &format!("Number{row}")) {
            let text = if !folder {
                format!("{}.", usize::from(self.first_row) + row + 1)
            } else if header {
                if mail.flag(kind as u32) { "-".to_string() } else { "+".to_string() }
            } else {
                " >".to_string()
            };
            screen.set_text_raw(k, &text);
            screen.elements[k].set(flag::VISIBLE, true);
        }
        if let Some(k) = find(screen, &format!("From{row}")) {
            if let Some(key) = sender_key(msg.sender) {
                screen.set_text_key(k, name_hash(key));
            }
            screen.elements[k].set(flag::VISIBLE, true);
            screen.elements[k].value = id as u32;
        }
        if let Some(k) = find(screen, &format!("Subject{row}")) {
            let key = if msg.variant { variant_subject(id, variant) } else { Some(msg.subject.to_string()) };
            if let Some(key) = key {
                screen.set_text_key(k, name_hash(&key));
                screen.elements[k].set(flag::VISIBLE, true);
            }
        }
        let _ = ctx;
    }

    /// `0x1E47A0`: the totals, `kT_OVRCMNTotalMsg` of the messages and
    /// `kT_OVRCMNUnread` of the unread ones.
    pub fn totals(&mut self, ctx: &Ctx, screen: &mut Screen, mail: &Mailbox) {
        for (name, key, n) in [("TotalMessagesLabel", "kT_OVRCMNTotalMsg", mail.count()), ("UnreadMessagesLabel", "kT_OVRCMNUnread", mail.unread())] {
            if let (Some(k), Some(f)) = (find(screen, name), ctx.strings.get(name_hash(key))) {
                screen.set_text_raw(k, &f.replacen("%d", &n.to_string(), 1));
            }
        }
    }

    /// `0x1E44A0`: on a FAQ row Square and Delete hidden and Select's word
    /// `kT_BTNView`, or on a folder's row `kT_BTNExpand`/`kT_BTNCollapse`;
    /// on a message both shown, `kT_BTNView`.
    pub fn buttons(&mut self, screen: &mut Screen, mail: &Mailbox) {
        let sel = Self::selected(screen) as i32;
        let k = mail.count() as i32 - sel;
        let key = if k - 1 < 0 {
            shown(screen, "ps2sq", false);
            shown(screen, "btext3", false);
            match mail.faq_at((-k) as usize, true) {
                Some(id) => {
                    let kind = usize::from(MESSAGES[id].kind);
                    if id != first(kind) {
                        "kT_BTNView"
                    } else if mail.flag(kind as u32) {
                        "kT_BTNCollapse"
                    } else {
                        "kT_BTNExpand"
                    }
                }
                None => "kT_BTNView",
            }
        } else {
            shown(screen, "ps2sq", true);
            shown(screen, "btext3", true);
            "kT_BTNView"
        };
        if let Some(b) = find(screen, "btext1") {
            screen.set_text_key(b, name_hash(key));
        }
    }

    /// `0x1E46A0`: `arr_up` while the list is scrolled, `arr_down` while
    /// rows lie below the window.
    pub fn arrows(&mut self, screen: &mut Screen, mail: &Mailbox) {
        let rows = mail.count() + mail.faq_rows(false);
        shown(screen, "arr_up", self.first_row != 0);
        shown(screen, "arr_down", usize::from(self.first_row) + ROWS < rows);
    }

    /// The menu's questions (`0x1E45C0`): 4 (the window shown from
    /// `index`) the first row kept, the arrows and the list again; 5 the
    /// buttons; 6 and 7 the sound alone; 8 (misc) the sound after a
    /// delete; 9 nothing; else thread and sound.
    pub fn answer(&mut self, ctx: &Ctx, screen: &mut Screen, mail: &Mailbox, n: u32, index: u8) -> u32 {
        match n {
            4 => {
                self.first_row = index;
                self.arrows(screen, mail);
                self.fill(ctx, screen, mail);
                0x101
            }
            5 => {
                self.buttons(screen, mail);
                0x101
            }
            6 | 7 => 1,
            8 => u32::from(self.deleted),
            9 => 0,
            _ => 0x101,
        }
    }

    /// The element events (`0x1E4248`). Focus: every subject's text marked
    /// to be set again (`+0x2C` with 0, its bit 2). Chosen: a message's
    /// view (the entry marked read) or a FAQ message's; a folder's row its
    /// folder opened or shut (the kind's flag) and the list, arrows and
    /// buttons again. Back: closed. Square on a message: it deleted
    /// (`0x1E5190`: the selection kept on the list, the list, totals and
    /// arrows again), the misc sound's mark set; the buttons again.
    pub fn event(&mut self, ctx: &Ctx, screen: &mut Screen, mail: &mut Mailbox, element: usize, event: u32) -> CenterOut {
        let faq_all = mail.faq_rows(true) as i32;
        let n = mail.count() as i32;
        match event {
            1 => {
                for row in 0..ROWS {
                    if let Some(k) = find(screen, &format!("Subject{row}")) {
                        screen.elements[k].set(flag::READY, false);
                    }
                }
            }
            5 => {
                if faq_all + n < 1 {
                    return CenterOut::None;
                }
                let sel = Self::selected(screen) as i32;
                let k = n - sel - 1;
                let id = if k < 0 {
                    if k + faq_all < 0 {
                        return CenterOut::None;
                    }
                    let id = screen.elements[element].value as usize;
                    let kind = usize::from(MESSAGES.get(id).map_or(0, |m| m.kind));
                    if KINDS[kind].folder && id == first(kind) {
                        let open = mail.flag(kind as u32);
                        mail.set_flag(kind as u32, !open);
                        self.fill(ctx, screen, mail);
                        self.arrows(screen, mail);
                        self.buttons(screen, mail);
                        return CenterOut::None;
                    }
                    id as u32
                } else {
                    mail.set_read(k as usize, true);
                    mail.entries[k as usize].0
                };
                return CenterOut::View(id, sel + 1);
            }
            6 => return CenterOut::Close,
            7 => {
                self.deleted = false;
                if n >= 1 {
                    let k = n - Self::selected(screen) as i32 - 1;
                    if k >= 0 {
                        self.delete(ctx, screen, mail, k as usize);
                        self.deleted = true;
                    }
                }
                self.buttons(screen, mail);
            }
            _ => {}
        }
        CenterOut::None
    }

    /// `0x1E5190`: entry `k` taken out; the selection one up when it fell
    /// past the end; the list, totals, arrows again.
    fn delete(&mut self, ctx: &Ctx, screen: &mut Screen, mail: &mut Mailbox, k: usize) {
        mail.remove(k);
        let rows = mail.faq_rows(true) + mail.count();
        if let Some(m) = find(screen, "MenuFroms")
            && let ui::Data::Menu(menu) = &mut screen.elements[m].data
            && rows <= usize::from(menu.selected)
        {
            menu.selected = menu.selected.wrapping_sub(1);
        }
        self.fill(ctx, screen, mail);
        self.totals(ctx, screen, mail);
        self.arrows(screen, mail);
    }

    /// The view's news (`0x1E4658`, 0x14): the list and the totals again,
    /// the view closed.
    pub fn view_closed(&mut self, ctx: &Ctx, screen: &mut Screen, mail: &Mailbox) {
        self.fill(ctx, screen, mail);
        self.totals(ctx, screen, mail);
        self.view = None;
    }
}

impl View {
    /// The view's setup (`0x1E5290`: `113ViewMessage` with its thread 0)
    /// and its objects as made (`0x1E5340`: every one shown, `MenuDummy`
    /// silent as it moves).
    pub fn setup(screen: &mut Screen, id: u32, number: i32) -> View {
        for e in screen.elements.iter_mut().skip(1) {
            e.set(flag::VISIBLE, true);
        }
        if let Some(m) = find(screen, "MenuDummy")
            && let ui::Data::Menu(menu) = &mut screen.elements[m].data
        {
            menu.flags |= 8;
        }
        View { id, number }
    }

    fn faq(&self) -> bool {
        MESSAGES.get(self.id as usize).is_some_and(|m| KINDS[usize::from(m.kind)].when == 4)
    }

    /// Its transition in (`0x1E5318`), entering again: `0x1E5470`. A FAQ
    /// message hides Square and Delete and labels the other answer
    /// `kT_BTNKeepMsg`; the number `kT_MSGFAQNumber` of its place among the
    /// FAQ (`0x1E2E08`), else "%d" of its row; the sender; the subject
    /// (`0x1E5618`: numbered by the entry's variant, `0x1E5680`); the body
    /// (`0x1E57C8`: wrapped, shown). Never done.
    pub fn transition_in(&self, ctx: &Ctx, screen: &mut Screen, mail: &Mailbox, again: bool) -> bool {
        if !again {
            return false;
        }
        let Some(msg) = MESSAGES.get(self.id as usize) else { return false };
        if self.faq() {
            shown(screen, "ps2sq", false);
            shown(screen, "MV_DeleteMessage", false);
            if let Some(k) = find(screen, "MV_KeepMessage") {
                screen.set_text_key(k, name_hash("kT_BTNKeepMsg"));
            }
        }
        if let Some(k) = find(screen, "Number") {
            if self.faq() {
                if let Some(f) = ctx.strings.get(name_hash("kT_MSGFAQNumber")) {
                    screen.set_text_raw(k, &f.replacen("%d", &place_in_group(self.id as usize).to_string(), 1));
                }
            } else {
                screen.set_text_raw(k, &self.number.to_string());
            }
        }
        if let (Some(k), Some(key)) = (find(screen, "From"), sender_key(msg.sender)) {
            screen.set_text_key(k, name_hash(key));
        }
        if let Some(k) = find(screen, "Subject") {
            let key = if msg.variant {
                // The entry's variant (`0x1E33D0`, `0x1E3698`; a FAQ
                // message has no entry and reads before the store, which
                // the port takes as 0xFF).
                let variant = mail.find(self.id).map_or(0xFF, |i| mail.entries[i].1);
                variant_subject(self.id as usize, variant)
            } else {
                Some(msg.subject.to_string())
            };
            if let Some(key) = key {
                screen.set_text_key(k, name_hash(&key));
            }
        }
        if let Some(k) = find(screen, "MessageLine0") {
            screen.elements[k].set(flag::WRAP, true);
            screen.set_text_key(k, name_hash(msg.body));
            screen.elements[k].set(flag::VISIBLE, true);
        }
        false
    }

    /// Its events (`0x1E5848`): chosen or back close it; Square deletes the
    /// message (`0x1E32B0`; not a FAQ message's) and closes it.
    pub fn event(&self, mail: &mut Mailbox, event: u32) -> ViewOut {
        match event {
            5 | 6 => ViewOut::Close,
            7 if !self.faq() => {
                mail.remove_id(self.id);
                ViewOut::Close
            }
            _ => ViewOut::None,
        }
    }

    /// Its answers (`0x1E5A60`): 8 (misc) the sound unless a FAQ message,
    /// 9 nothing, 6 and 7 the sound, else thread and sound.
    pub fn answer(&self, n: u32) -> u32 {
        match n {
            8 => u32::from(!self.faq()),
            9 => 0,
            6 | 7 => 1,
            _ => 0x101,
        }
    }
}
