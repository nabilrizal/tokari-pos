//! Labels for shelves and goods.

use std::path::{Path, PathBuf};

use chrono::Duration;
use tokari_data::audit;
use tokari_data::products::{self, Goods, GoodsRow};
use tokari_domain::format_rupiah;
use tokari_print::{Label, LabelSheet, label_pdf};

use crate::files::write_new;
use crate::{Core, CoreError, Right, Session};

/// How a list of labels is printed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LabelPaper {
    pub sheet: LabelSheet,
    /// Labels already gone from the first sheet.
    pub used: usize,
    /// Lines to cut along, for plain paper.
    pub guides: bool,
}

pub fn label_of(row: &GoodsRow) -> Label {
    Label {
        name: row.name.clone(),
        unit: match row.unit_name.as_str() {
            "pcs" => String::new(),
            unit => unit.into(),
        },
        price: format_rupiah(row.price),
        code: row.barcode.clone(),
        shelf: row.shelf.clone(),
    }
}

impl Core {
    /// The goods to make labels for. A category, brand, or shelf gives the
    /// smallest units only.
    pub fn label_goods(&self, goods: &Goods) -> Result<Vec<GoodsRow>, CoreError> {
        let mut rows = products::goods(self.db.read(), goods)?;
        if matches!(goods, Goods::In(..) | Goods::All) {
            rows.retain(|r| r.is_base);
        }
        Ok(rows)
    }

    /// What is new or has a new price since the start of the day `days` ago.
    pub fn changed_goods(&self, days: u32) -> Result<Vec<GoodsRow>, CoreError> {
        let since = self.day_start(self.today() - Duration::days(days.into()));
        self.label_goods(&Goods::ChangedSince(since))
    }

    /// Gives goods without a barcode one of the shop's own. Returns how many
    /// got one.
    pub fn give_barcodes(&mut self, s: &Session, units: &[&str]) -> Result<usize, CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let now = self.clock.now();
        Ok(self.db.write(|c| {
            let mut given = 0;
            for unit in units {
                let row = products::goods(c, &Goods::Unit(unit.to_string()))?;
                let Some(row) = row.first().filter(|r| r.barcode.is_none()) else {
                    continue;
                };
                let code = products::give_shop_barcode(c, unit)?;
                let detail = format!("{} {} barcode={code}", row.product_id, row.name);
                audit::append(c, now, Some(&s.user_id), "product.barcode", Some(&detail))?;
                given += 1;
            }
            Ok(given)
        })?)
    }

    /// Writes the labels, each as often as wanted, and returns where.
    pub fn save_labels(
        &self,
        labels: &[(Label, u32)],
        paper: LabelPaper,
        dir: &Path,
    ) -> Result<PathBuf, CoreError> {
        let all: Vec<Label> = labels
            .iter()
            .flat_map(|(label, copies)| std::iter::repeat_n(label.clone(), *copies as usize))
            .collect();
        if all.is_empty() {
            return Err(CoreError::InvalidInput("Belum ada barang di daftar."));
        }
        let bytes = label_pdf(&all, paper.sheet, paper.used, paper.guides)
            .map_err(|e| CoreError::File(e.to_string()))?;
        let name = format!("label-{}", self.today().format("%Y-%m-%d"));
        write_new(dir, &name, "pdf", &bytes)
    }
}
