#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Sale screen prototype with sample products held in memory. Nothing is saved.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokari_domain::*;

slint::include_modules!();

const SAMPLES: [(&str, &str, i64); 5] = [
    ("0089686010947", "Indomie Goreng 85g", 3_500),
    ("8886008101053", "Aqua 600ml", 4_000),
    ("8999999036638", "Sabun Lifebuoy Merah 110g", 4_500),
    ("8992761002015", "Teh Botol Sosro 450ml", 6_000),
    ("GULA-1KG", "Gula Pasir 1kg", 17_500),
];

fn sample(input: &str) -> Option<SellableUnit> {
    let code = normalize_barcode(input)?;
    let wanted = code.to_lowercase();
    SAMPLES
        .iter()
        .find(|(barcode, _, _)| *barcode == code)
        .or_else(|| {
            SAMPLES
                .iter()
                .find(|(_, name, _)| name.to_lowercase().contains(&wanted))
        })
        .map(|(barcode, name, price)| SellableUnit {
            unit_id: barcode.to_string(),
            name: name.to_string(),
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: Money(*price),
        })
}

fn render(ui: &MainWindow, cart: &Cart) {
    let rows: Vec<LineRow> = cart
        .lines()
        .iter()
        .map(|line| LineRow {
            name: line.unit.name.as_str().into(),
            qty: (line.qty.0 / 1000).to_string().into(),
            price: format_rupiah(line.unit.price).into(),
            subtotal: line_subtotal(line.unit.price, line.qty)
                .map(format_rupiah)
                .unwrap_or_default()
                .into(),
        })
        .collect();
    let last = rows.len() as i32 - 1;
    ui.set_selected(ui.get_selected().clamp(last.min(0), last));
    ui.set_lines(ModelRc::new(VecModel::from(rows)));
    ui.set_line_count(cart.lines().len().to_string().into());
    ui.set_qty_count(cart.qty_units().to_string().into());
    ui.set_total(cart.total().map(format_rupiah).unwrap_or_default().into());
}

fn open(ui: &MainWindow, dialog: &str, text: SharedString) {
    ui.set_dialog_error("".into());
    ui.set_dialog_text(text);
    ui.set_dialog(dialog.into());
}

fn command(ui: &MainWindow, cart: &mut Cart, name: &str) {
    let selected = usize::try_from(ui.get_selected()).ok();
    let dialog = ui.get_dialog();
    ui.set_notice("".into());
    match name {
        "pay" if !cart.lines().is_empty() => open(ui, "pay", "".into()),
        "qty" => {
            if let Some(line) = selected.and_then(|i| cart.lines().get(i)) {
                open(ui, "qty", line.unit.name.as_str().into());
            }
        }
        "undo" => cart.undo_last_add(),
        "remove" => {
            selected.and_then(|i| cart.remove(i));
        }
        "up" => ui.set_selected((ui.get_selected() - 1).max(0)),
        "down" => ui.set_selected(ui.get_selected() + 1),
        "escape" if !dialog.is_empty() => open(ui, "", "".into()),
        "escape" if !cart.lines().is_empty() => open(ui, "clear", "".into()),
        "accept" => {
            if dialog == "clear" {
                cart.clear();
            }
            open(ui, "", "".into());
        }
        _ => {}
    }
    render(ui, cart);
}

fn pay(ui: &MainWindow, cart: &mut Cart, input: &str) {
    let total = cart.total().unwrap_or_default();
    let text = input.trim().replace('.', "");
    let tendered = if text.is_empty() {
        Ok(total.0)
    } else {
        text.parse::<i64>()
    };
    let Ok(tendered) = tendered else {
        ui.set_dialog_error("Isi uang dengan angka saja, contoh 50000.".into());
        return;
    };
    match check_cash(total, Money(tendered)) {
        Ok(change) => {
            cart.clear();
            open(ui, "done", format_rupiah(change).into());
            render(ui, cart);
        }
        Err(DomainError::NotEnoughCash) => {
            ui.set_dialog_error("Uang kurang dari total.".into());
        }
        Err(_) => ui.set_dialog_error("Nominal terlalu besar. Ketik ulang.".into()),
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    let cart = Rc::new(RefCell::new(Cart::default()));
    render(&ui, &cart.borrow());

    let (weak, state) = (ui.as_weak(), cart.clone());
    ui.on_scan(move |text| {
        let ui = weak.unwrap();
        let mut cart = state.borrow_mut();
        ui.set_notice("".into());
        match sample(&text) {
            Some(unit) => match cart.add(unit) {
                Ok(index) => ui.set_selected(index as i32),
                Err(_) => ui.set_notice("Jumlah barang sudah mencapai 9999.".into()),
            },
            None if text.trim().is_empty() => {}
            None => ui.set_notice(format!("Barang tidak dikenal: {text}").into()),
        }
        render(&ui, &cart);
    });

    let (weak, state) = (ui.as_weak(), cart.clone());
    ui.on_command(move |name| command(&weak.unwrap(), &mut state.borrow_mut(), &name));

    let (weak, state) = (ui.as_weak(), cart.clone());
    ui.on_pay(move |text| pay(&weak.unwrap(), &mut state.borrow_mut(), &text));

    let (weak, state) = (ui.as_weak(), cart.clone());
    ui.on_set_qty(move |text| {
        let ui = weak.unwrap();
        let mut cart = state.borrow_mut();
        let index = usize::try_from(ui.get_selected()).unwrap_or(usize::MAX);
        match text.trim().parse::<u32>() {
            Ok(units) if cart.set_qty(index, units).is_ok() => {
                open(&ui, "", "".into());
                render(&ui, &cart);
            }
            _ => ui.set_dialog_error("Isi angka 1 sampai 9999.".into()),
        }
    });

    ui.run()
}
