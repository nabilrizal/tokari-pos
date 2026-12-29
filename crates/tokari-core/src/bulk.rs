//! Changing many products at once: a preview, the change, and the way back.

use std::collections::HashSet;

use tokari_data::audit;
use tokari_data::bulk::{self, BulkRow, Field, Swap, Undone};
use tokari_data::products::{self, Goods, GoodsRow, Label};
use tokari_data::stock::By;
use tokari_domain::{Money, Qty, Shift, format_decimal, format_rupiah, line_cost, shifted};

use crate::{Core, CoreError, Right, Session};

/// What to do to the goods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BulkWhat {
    Price {
        shift: Shift,
        /// 0 for none.
        round_to: i64,
    },
    Move {
        label: Label,
        to: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkItem {
    pub name: String,
    pub unit_name: String,
    /// As shown.
    pub old: String,
    pub new: String,
    /// The new price is below what the goods cost. Only told to those who may
    /// see costs.
    pub loss: bool,
    swap: Swap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkPlan {
    pub title: String,
    pub field: Field,
    pub items: Vec<BulkItem>,
    /// Already as wanted.
    pub unchanged: usize,
    /// Would have been left without a sensible price.
    pub refused: usize,
    /// Goods that also have other prices, which stay as they are.
    pub offers: usize,
}

pub fn label_name(label: Label) -> &'static str {
    match label {
        Label::Category => "kategori",
        Label::Brand => "merek",
        Label::Shelf => "rak",
    }
}

fn goods_name(goods: &Goods) -> String {
    match goods {
        Goods::In(label, text) if text.is_empty() => format!("tanpa {}", label_name(*label)),
        Goods::In(label, text) => format!("{} {text}", label_name(*label)),
        _ => "semua barang".into(),
    }
}

fn title(goods: &Goods, what: &BulkWhat) -> String {
    let done = match what {
        BulkWhat::Price { shift, .. } => {
            let (up, amount) = match shift {
                Shift::Percent(n) => (*n > 0, format!("{}%", format_decimal(n.abs(), 2))),
                Shift::Amount(n) => (*n > 0, format!("Rp {}", format_rupiah(Money(n.abs())))),
            };
            format!("{} {amount}", if up { "Naik" } else { "Turun" })
        }
        BulkWhat::Move { label, to } if to.is_empty() => {
            format!("Kosongkan {}", label_name(*label))
        }
        BulkWhat::Move { label, to } => format!("Pindah ke {} {to}", label_name(*label)),
    };
    format!("{done}, {}", goods_name(goods))
}

/// Whether a unit now sells for less than it cost.
fn is_loss(row: &GoodsRow, price: Money) -> bool {
    let base = Qty(i64::from(row.size) * 1000);
    row.average
        .and_then(|a| line_cost(a, base).ok())
        .is_some_and(|cost| price < cost)
}

impl Core {
    /// What a change would do. Saves nothing.
    pub fn plan_bulk(
        &self,
        s: &Session,
        goods: &Goods,
        what: &BulkWhat,
    ) -> Result<BulkPlan, CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let rows = products::goods(self.db.read(), goods)?;
        if rows.is_empty() {
            return Err(CoreError::InvalidInput("Tidak ada barang yang cocok."));
        }
        let what = match what {
            BulkWhat::Move { label, to } => BulkWhat::Move {
                label: *label,
                to: self.tidy_label(to, *label)?,
            },
            price => price.clone(),
        };
        let mut plan = BulkPlan {
            title: title(goods, &what),
            field: match what {
                BulkWhat::Price { .. } => Field::Price,
                BulkWhat::Move { label, .. } => Field::Label(label),
            },
            items: Vec::new(),
            unchanged: 0,
            refused: 0,
            offers: 0,
        };
        let costs = self.may(s, Right::SeeCost);
        let mut offered = HashSet::new();
        for row in rows {
            let item = match &what {
                BulkWhat::Price { shift, round_to } => {
                    // Five hundred more for a piece is not five hundred more
                    // for the box it comes in.
                    let fits = row.is_base || matches!(shift, Shift::Percent(_));
                    if !fits || row.price.0 == 0 {
                        continue;
                    }
                    let Some(new) = shifted(row.price, *shift, *round_to) else {
                        plan.refused += 1;
                        continue;
                    };
                    if row.offers {
                        offered.insert(row.product_id.clone());
                    }
                    BulkItem {
                        old: format_rupiah(row.price),
                        new: format_rupiah(new),
                        loss: costs && is_loss(&row, new),
                        swap: Swap {
                            target_id: row.unit_id,
                            old: row.price.0.to_string(),
                            new: new.0.to_string(),
                        },
                        name: row.name,
                        unit_name: row.unit_name,
                    }
                }
                BulkWhat::Move { label, to } => {
                    if !row.is_base {
                        continue;
                    }
                    let old = match label {
                        Label::Category => row.category,
                        Label::Brand => row.brand,
                        Label::Shelf => row.shelf,
                    };
                    BulkItem {
                        old: old.clone(),
                        new: to.clone(),
                        loss: false,
                        swap: Swap {
                            target_id: row.product_id,
                            old,
                            new: to.clone(),
                        },
                        name: row.name,
                        unit_name: row.unit_name,
                    }
                }
            };
            if item.swap.old == item.swap.new {
                plan.unchanged += 1;
            } else {
                plan.items.push(item);
            }
        }
        plan.offers = offered.len();
        Ok(plan)
    }

    /// Makes the change. Returns how many could not be made because someone
    /// changed them since the preview.
    pub fn run_bulk(&mut self, s: &Session, plan: &BulkPlan) -> Result<usize, CoreError> {
        self.allow(s, Right::ChangePrice)?;
        if plan.items.is_empty() {
            return Err(CoreError::InvalidInput("Tidak ada yang berubah."));
        }
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let swaps: Vec<Swap> = plan.items.iter().map(|i| i.swap.clone()).collect();
        let done = self.db.write(|c| {
            let done = bulk::apply(c, &plan.title, plan.field, &swaps, by)?;
            let detail = format!("{} items={done}", plan.title);
            audit::append(c, now, Some(&s.user_id), "product.bulk", Some(&detail))?;
            Ok(done)
        })?;
        Ok(swaps.len() - done)
    }

    /// The latest changes, the newest first.
    pub fn bulk_changes(&self) -> Result<Vec<BulkRow>, CoreError> {
        Ok(bulk::list(self.db.read(), 200)?)
    }

    pub fn undo_bulk(&mut self, s: &Session, id: &str) -> Result<Undone, CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        Ok(self.db.write(|c| {
            let undone = bulk::undo(c, id, by)?;
            let detail = format!("{id} back={} left={}", undone.back, undone.left);
            audit::append(
                c,
                now,
                Some(&s.user_id),
                "product.bulk_undone",
                Some(&detail),
            )?;
            Ok(undone)
        })?)
    }
}
