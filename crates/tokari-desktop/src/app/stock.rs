//! Larger units and stock on the products screen.

use tokari_core::{CoreError, PackForm, Right, Session, unlikely_cost};
use tokari_data::products::ProductRow;
use tokari_data::stock::MoveKind;
use tokari_domain::{
    Money, Qty, SellableUnit, UnitCost, format_qty, format_rupiah, format_stock, normalize_barcode,
};

use super::approval::Asked;
use super::pricing::typed_qty;
use super::{App, Dialog, Intent, ProductView, product_view};

/// The rest of the product form, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProductExtras {
    pub pack_name: String,
    pub pack_size: String,
    pub pack_price: String,
    pub pack_barcode: String,
    pub min_stock: String,
    /// Other names, separated by commas.
    pub alias: String,
    pub quick: bool,
}

impl ProductExtras {
    pub(super) fn of(row: &ProductRow) -> ProductExtras {
        let min_stock = match row.min_stock.0 / 1000 {
            0 => String::new(),
            n => n.to_string(),
        };
        let Some(pack) = &row.pack else {
            return ProductExtras {
                min_stock,
                alias: row.alias.clone(),
                quick: row.quick,
                ..Default::default()
            };
        };
        ProductExtras {
            pack_name: pack.name.clone(),
            pack_size: pack.size.to_string(),
            pack_price: format_rupiah(pack.price),
            pack_barcode: pack.barcode.clone().unwrap_or_default(),
            min_stock,
            alias: row.alias.clone(),
            quick: row.quick,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveView {
    pub time: String,
    pub kind: String,
    pub qty: String,
    pub balance: String,
    pub user: String,
}

pub(super) enum StockTask {
    In,
    Count,
    Card,
}

/// One way to sell a product found by searching.
pub(super) struct SearchHit {
    pub unit: SellableUnit,
    row: ProductRow,
    size: u32,
}

impl SearchHit {
    pub fn view(&self) -> ProductView {
        let mut view = product_view(&self.row);
        view.price = match self.unit.open_price {
            true => "diketik".into(),
            false => format_rupiah(self.unit.price),
        };
        if self.size > 1 {
            view.name = format!("{} ({} isi {})", view.name, self.unit.unit_name, self.size);
        }
        view
    }
}

/// A product as sold: pieces go without saying.
pub(super) fn unit_label(name: &str, unit: &str) -> String {
    match unit {
        "pcs" => name.into(),
        _ => format!("{name} ({unit})"),
    }
}

pub(super) fn stock_text(row: &ProductRow) -> String {
    if !row.tracked {
        return String::new();
    }
    let pack = row.pack.as_ref().map(|p| (p.name.as_str(), p.size));
    format_stock(row.stock, &row.unit_name, pack)
}

impl App {
    /// Each unit of each product found, the one whose barcode was given first.
    pub(super) fn find(&self, query: &str) -> Result<Vec<SearchHit>, CoreError> {
        let code = normalize_barcode(query);
        let mut hits = Vec::new();
        for row in self.core.search(query)? {
            let units = self.core.units(&row.product_id)?;
            let sold = self.core.units_like(&row.unit_id)?;
            for (unit, sold) in units.into_iter().zip(sold) {
                let hit = SearchHit {
                    unit: sold,
                    row: row.clone(),
                    size: unit.size,
                };
                match &code {
                    Some(code) if unit.barcodes.contains(code) => hits.insert(0, hit),
                    _ => hits.push(hit),
                }
            }
        }
        Ok(hits)
    }

    /// A count from a field; `None` if left empty. Scanned barcodes are too long
    /// to pass; a short product code may well be a count.
    pub(super) fn typed_count(text: &str, hint: &'static str) -> Result<Option<u32>, CoreError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let digits = text.bytes().all(|b| b.is_ascii_digit());
        if !digits || text.len() > 5 {
            return Err(CoreError::InvalidInput(hint));
        }
        Ok(text.parse().ok())
    }

    pub(super) fn typed_pack(&self, extras: &ProductExtras) -> Result<Option<PackForm>, CoreError> {
        let typed = [
            &extras.pack_name,
            &extras.pack_size,
            &extras.pack_price,
            &extras.pack_barcode,
        ];
        if typed.iter().all(|t| t.trim().is_empty()) {
            return Ok(None);
        }
        const SIZE: &str = "Isi berapa pcs dalam satu satuan besar, contoh 40.";
        const PRICE: &str = "Isi harga jual satuan besar, contoh 130000.";
        let size =
            Self::typed_count(&extras.pack_size, SIZE)?.ok_or(CoreError::InvalidInput(SIZE))?;
        let price = self.typed_amount(&extras.pack_price, PRICE)?;
        if price == 0 {
            return Err(CoreError::InvalidInput(PRICE));
        }
        let name = match extras.pack_name.trim() {
            "" => "dus",
            name => name,
        };
        Ok(Some(PackForm {
            name: name.into(),
            size,
            price: Money(price),
            barcode: extras.pack_barcode.clone(),
        }))
    }

    pub(super) fn open_stock(&mut self, id: &str, task: StockTask) -> Result<(), CoreError> {
        let Some(row) = self.editing.as_ref().filter(|p| p.product_id == id) else {
            return Err(CoreError::InvalidInput("Pilih barang dari daftar dulu."));
        };
        self.dialog = match task {
            StockTask::In => Dialog::StockIn {
                in_pack: row.pack.is_some(),
            },
            StockTask::Count => Dialog::StockCount,
            StockTask::Card => {
                self.stock_card = self
                    .core
                    .stock_card(id)?
                    .iter()
                    .map(|m| MoveView {
                        time: self.core.local_time(m.at),
                        kind: match m.kind {
                            MoveKind::Sale => "Terjual",
                            MoveKind::Receive => "Barang masuk",
                            MoveKind::Count => "Hitung stok",
                            MoveKind::Void => "Nota batal",
                            MoveKind::Return => "Retur",
                        }
                        .into(),
                        qty: match m.qty.0 > 0 {
                            true => format!("+{}", format_qty(m.qty)),
                            false => format_qty(m.qty),
                        },
                        balance: format_qty(m.balance),
                        user: m.user.clone(),
                    })
                    .collect();
                Dialog::StockCard
            }
        };
        Ok(())
    }

    /// Why a purchase price looks wrong, if it does: often the price of the
    /// other unit.
    fn doubt(&self, price: Money, in_pack: bool) -> Result<Option<String>, CoreError> {
        let Some(row) = &self.editing else {
            return Ok(None);
        };
        let size = match &row.pack {
            Some(pack) if in_pack => pack.size,
            _ => 1,
        };
        let cost = UnitCost::per_base(price, size)?.rupiah();
        if row.price == Money(0) || !unlikely_cost(cost, row.price) {
            return Ok(None);
        }
        Ok(Some(format!(
            "Harga beli {} berarti modal {} per {}, padahal dijual {}. Periksa harga dan satuannya.",
            format_rupiah(price),
            format_rupiah(cost),
            row.unit_name,
            format_rupiah(row.price)
        )))
    }

    pub(super) fn stock_dialog(&mut self, s: &Session, intent: Intent) -> Result<(), CoreError> {
        let Some(id) = self.editing.as_ref().map(|p| p.product_id.clone()) else {
            self.dialog = Dialog::None;
            return Ok(());
        };
        let row = match (&self.dialog, intent) {
            (_, Intent::Escape) => {
                self.doubted = None;
                self.dialog = Dialog::None;
                return Ok(());
            }
            (Dialog::StockIn { in_pack }, Intent::StockUnit) => {
                let has_pack = self.editing.as_ref().is_some_and(|p| p.pack.is_some());
                self.doubted = None;
                self.dialog = Dialog::StockIn {
                    in_pack: has_pack && !in_pack,
                };
                return Ok(());
            }
            (Dialog::StockIn { .. }, Intent::StockInEdited) => {
                self.doubted = None;
                return Ok(());
            }
            (Dialog::StockIn { in_pack }, Intent::StockInAnyway) => {
                let Some((count, price)) = self.doubted.take() else {
                    return Ok(());
                };
                self.core
                    .receive_stock(s, &id, count, *in_pack, Some(price))?
            }
            (Dialog::StockIn { in_pack }, Intent::StockIn { count, price }) => {
                self.doubted = None;
                const COUNT: &str = "Isi jumlah yang masuk, 1 sampai 99999.";
                let count = typed_qty(&count)
                    .filter(|n| n.0 > 0)
                    .ok_or(CoreError::InvalidInput(COUNT))?;
                let price = match price.trim() {
                    "" => None,
                    text => Some(Money(self.typed_amount(
                        text,
                        "Isi harga beli dengan angka saja, atau kosongkan.",
                    )?)),
                };
                if let Some(price) = price
                    && let Some(why) = self.doubt(price, *in_pack)?
                {
                    self.doubted = Some((count, price));
                    self.error = why;
                    return Ok(());
                }
                self.core.receive_stock(s, &id, count, *in_pack, price)?
            }
            (Dialog::StockCount, Intent::StockCount { packs, pieces }) => {
                const COUNT: &str = "Isi jumlah yang ada di rak, 0 bila habis.";
                let packs = Self::typed_count(&packs, COUNT)?;
                let pieces = match pieces.trim() {
                    "" => None,
                    text => Some(typed_qty(text).ok_or(CoreError::InvalidInput(COUNT))?),
                };
                if packs.is_none() && pieces.is_none() {
                    return Err(CoreError::InvalidInput(COUNT));
                }
                let (packs, pieces) = (packs.unwrap_or(0), pieces.unwrap_or(Qty(0)));
                if !self.core.may(s, Right::Count) {
                    return self.ask(s, Right::Count, Asked::Count { packs, pieces });
                }
                self.core.count_stock(s, &id, packs, pieces)?
            }
            _ => return Ok(()),
        };
        self.stock_changed(row)
    }

    /// Says what the stock is now and closes the dialog.
    pub(super) fn stock_changed(&mut self, row: ProductRow) -> Result<(), CoreError> {
        let average = row.average.filter(|_| self.rights().cost);
        let average = average.map_or(String::new(), |c| {
            format!(
                ", modal {} per {}",
                format_rupiah(c.rupiah()),
                row.unit_name
            )
        });
        self.notice = format!("Stok {} sekarang {}{average}.", row.name, stock_text(&row));
        self.editing = Some(row);
        self.dialog = Dialog::None;
        self.refresh_products()
    }
}
