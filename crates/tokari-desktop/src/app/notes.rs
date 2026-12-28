//! Notes set aside, several of a product at once, and the quick keys.

use tokari_core::{CoreError, Session};
use tokari_data::drafts::Held;
use tokari_domain::{Cart, Qty, format_rupiah, parse_decimal};

use super::{App, Dialog, Effect, Intent};

#[derive(Default)]
pub(super) struct Shelf {
    list: Vec<Held>,
    selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldView {
    pub name: String,
    pub what: String,
    pub total: String,
}

/// Splits `12*8991234` into how many and of what.
pub(super) fn split_times(text: &str) -> (Option<Qty>, &str) {
    let Some((n, rest)) = text.split_once('*') else {
        return (None, text);
    };
    let n = n.trim();
    let whole = n.split([',', '.']).next().unwrap_or("");
    match parse_decimal(n, 3) {
        Some(times) if whole.len() <= 4 => (Some(Qty(times)), rest.trim()),
        _ => (None, text),
    }
}

impl App {
    /// Starts a new note after the last one was sold, held, or taken back.
    pub(super) fn empty_note(&mut self) {
        self.cart.clear();
        self.kept.clear();
        self.exchange = None;
        self.selected = 0;
        self.times = None;
    }

    /// Writes the note down if it changed, so that a power cut does not lose it.
    pub(super) fn keep_note(&mut self) -> Result<(), CoreError> {
        let Some(s) = &self.session else {
            return Ok(());
        };
        if self.kept != self.cart {
            self.core.keep_note(s, &self.cart)?;
            self.kept = self.cart.clone();
        }
        Ok(())
    }

    /// Brings back the note that was open when the program stopped.
    pub(super) fn reopen_note(&mut self) -> Result<(), CoreError> {
        self.cart = self.core.open_note()?;
        self.kept = self.cart.clone();
        self.recovered = !self.kept.lines().is_empty();
        self.core.refresh_cart(&mut self.cart)?;
        Ok(())
    }

    pub(super) fn open_hold(&mut self) -> Result<(), CoreError> {
        if !self.cart.lines().is_empty() {
            self.dialog = Dialog::Hold;
            return Ok(());
        }
        self.load_shelf()?;
        match self.shelf.list.is_empty() {
            true => self.notice = "Tidak ada nota yang ditahan.".into(),
            false => self.dialog = Dialog::Held,
        }
        Ok(())
    }

    fn load_shelf(&mut self) -> Result<(), CoreError> {
        self.shelf.list = self.core.held_notes()?;
        let last = self.shelf.list.len().saturating_sub(1);
        self.shelf.selected = self.shelf.selected.min(last);
        Ok(())
    }

    fn name_of(&self, note: &Held) -> String {
        match note.label.as_str() {
            "" => format!("Nota {}", self.core.clock_time(note.at)),
            label => label.into(),
        }
    }

    pub(super) fn held_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        let last = self.shelf.list.len().saturating_sub(1);
        let chosen = |app: &App| app.shelf.list.get(app.shelf.selected).cloned();
        match (&self.dialog, intent) {
            (Dialog::ConfirmDiscard { .. }, Intent::Escape) => self.dialog = Dialog::Held,
            (_, Intent::Escape) => self.dialog = Dialog::None,
            (Dialog::Hold, Intent::Hold(label)) => {
                self.core.hold_note(s, &label, &self.cart)?;
                self.empty_note();
                self.dialog = Dialog::None;
                self.notice = "Nota ditahan. Tekan Ctrl+H untuk memanggilnya.".into();
            }
            (Dialog::Held, Intent::MoveHeld(step)) => {
                self.shelf.selected = self.shelf.selected.saturating_add_signed(step).min(last);
            }
            (Dialog::Held, Intent::SelectHeld(index)) => self.shelf.selected = index.min(last),
            (Dialog::Held, Intent::Recall) => {
                if let Some(note) = chosen(self) {
                    let (cart, changed): (Cart, bool) = self.core.recall_note(s, &note.id)?;
                    self.kept = cart.clone();
                    self.cart = cart;
                    self.selected = self.kept.lines().len().saturating_sub(1);
                    self.dialog = Dialog::None;
                    if changed {
                        self.notice =
                            "Harga atau nama barang berubah sejak nota ini ditahan.".into();
                    }
                }
            }
            (Dialog::Held, Intent::OpenDiscard) => {
                if let Some(note) = chosen(self) {
                    self.dialog = Dialog::ConfirmDiscard {
                        name: self.name_of(&note),
                    };
                }
            }
            (Dialog::ConfirmDiscard { .. }, Intent::ConfirmDiscard) => {
                if let Some(note) = chosen(self) {
                    self.core.discard_note(s, &note.id)?;
                    self.load_shelf()?;
                    self.notice = "Nota yang ditahan dihapus.".into();
                }
                self.dialog = match self.shelf.list.is_empty() {
                    true => Dialog::None,
                    false => Dialog::Held,
                };
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn held_view(&self) -> (Vec<HeldView>, usize) {
        if !matches!(self.dialog, Dialog::Held) {
            return (Vec::new(), 0);
        }
        let rows = self.shelf.list.iter().map(|note| HeldView {
            name: self.name_of(note),
            what: format!(
                "{} baris, {} oleh {}",
                note.cart.lines().len(),
                self.core.local_time(note.at),
                note.user
            ),
            total: format_rupiah(note.total),
        });
        (rows.collect(), self.shelf.selected)
    }
}

#[cfg(test)]
mod tests {
    use super::{Qty, split_times};

    #[test]
    fn a_count_before_a_star_is_split_off() {
        assert_eq!(split_times("12*8991234"), (Some(Qty::units(12)), "8991234"));
        assert_eq!(
            split_times(" 3 * teh botol"),
            (Some(Qty::units(3)), "teh botol")
        );
        assert_eq!(split_times("12*"), (Some(Qty::units(12)), ""));
        assert_eq!(split_times("1,25*beras"), (Some(Qty(1_250)), "beras"));
        assert_eq!(split_times("8991234"), (None, "8991234"));
        assert_eq!(split_times("ab*cd"), (None, "ab*cd"));
        assert_eq!(split_times("*5"), (None, "*5"));
        // A barcode with a star in it is not a count.
        assert_eq!(split_times("8991234567890*1"), (None, "8991234567890*1"));
    }
}
