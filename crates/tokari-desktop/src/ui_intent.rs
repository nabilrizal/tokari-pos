//! Turns what a screen reports into an [`Intent`].

use tokari_core::{Display, PrinterConfig, ZOOMS};
use tokari_data::shifts::CashKind;
use tokari_domain::{Method, Qty};
use tokari_print::Paper;

use crate::app::{Intent, ProductExtras, typed_qty};

pub fn parse(name: &str, args: &[String]) -> Option<Intent> {
    let arg = |i: usize| args.get(i).cloned();
    let index = |i: usize| arg(i).map(|a| a.parse::<usize>().unwrap_or(0));
    Some(match name {
        "recovery-noted" => Intent::RecoveryNoted,
        "login" => Intent::Login {
            user_id: arg(0)?,
            pin: arg(1)?,
        },
        "reset-pin" => Intent::ResetPin {
            user_id: arg(0)?,
            recovery: arg(1)?,
            new_pin: arg(2)?,
        },
        "logout" => Intent::Logout,
        "scan" => Intent::Scan(arg(0)?),
        "open-search" => Intent::OpenSearch,
        "search" => Intent::Search(arg(0)?),
        "pick" => Intent::Pick(index(0)?),
        "select" => Intent::SelectLine(index(0)?),
        "move" => Intent::MoveSelection(arg(0)?.parse().ok()?),
        "open-qty" => Intent::OpenQty,
        // Anything that is not a number is refused as quantity 0.
        "qty-set" => Intent::SetQty(typed_qty(&arg(0)?).unwrap_or(Qty(0))),
        "remove" => Intent::RemoveSelected,
        "next-unit" => Intent::NextUnit,
        "open-discount" => Intent::OpenDiscount,
        "toggle-discount" => Intent::ToggleDiscount,
        "set-discount" => Intent::SetDiscount(arg(0)?),
        "set-price" => Intent::SetPrice(arg(0)?),
        "open-buyer" => Intent::OpenBuyer,
        "remove-buyer" => Intent::RemoveBuyer,
        "exchange" => Intent::Exchange {
            reason: arg(0)?,
            pin: arg(1)?,
        },
        "customer-level" => Intent::CustomerLevel(index(0)?),
        "open-units" => Intent::OpenUnits(arg(0)?),
        "open-offers" => Intent::OpenOffers(arg(0)?),
        "move-term" => Intent::MoveTerm(arg(0)?.parse().ok()?),
        "pick-term" => Intent::PickTerm(index(0)?),
        "new-term" => Intent::NewTerm,
        "remove-term" => Intent::RemoveTerm,
        "save-unit" => Intent::SaveUnit {
            name: arg(0)?,
            size: arg(1)?,
            price: arg(2)?,
            barcodes: arg(3)?,
        },
        "toggle-trait" => Intent::ToggleTrait(index(0)?),
        "save-offer" => Intent::SaveOffer {
            unit: index(0)?,
            min_qty: arg(1)?,
            who: index(2)?,
            customer: arg(3)?,
            price: arg(4)?,
        },
        "add-tax-rate" => Intent::AddTaxRate {
            from: arg(0)?,
            rate: arg(1)?,
            base: arg(2)?,
        },
        "undo" => Intent::Undo,
        "escape" => Intent::Escape,
        "confirm-clear" => Intent::ConfirmClear,
        "confirm-zero" => Intent::ConfirmZeroPrice,
        "quick-add" => Intent::QuickAdd {
            name: arg(0)?,
            price: arg(1)?,
        },
        "open-pay" => Intent::OpenPay,
        "pay" => Intent::Pay(arg(0)?),
        "pay-part" => Intent::PayPartCash(arg(0)?),
        "pay-with" => Intent::PayWith {
            method: Method::from_code(&arg(0)?)?,
            amount: arg(1)?,
        },
        "pay-reference" => Intent::PayReference(arg(0)?),
        "toggle-pending" => Intent::TogglePending,
        "search-customer" => Intent::SearchCustomer(arg(0)?),
        "pick-customer" => Intent::PickCustomer(index(0)?),
        "move-customer" => Intent::MoveCustomer(arg(0)?.parse().ok()?),
        "open-new-customer" => Intent::OpenNewCustomer,
        "new-customer" => Intent::NewCustomer {
            name: arg(0)?,
            phone: arg(1)?,
        },
        "open-customers" => Intent::OpenCustomers,
        "save-customer" => Intent::SaveCustomer {
            id: arg(0)?,
            name: arg(1)?,
            phone: arg(2)?,
            limit: arg(3)?,
        },
        "open-debt-pay" => Intent::OpenDebtPay,
        "debt-method" => Intent::DebtMethod(index(0)?),
        "pay-debt" => Intent::PayDebt {
            amount: arg(0)?,
            reference: arg(1)?,
        },
        "open-debt-card" => Intent::OpenDebtCard,
        "open-erase" => Intent::OpenErase,
        "confirm-erase" => Intent::ConfirmErase,
        "confirm-payment" => Intent::ConfirmPayment,
        "next-refund-method" => Intent::NextRefundMethod,
        "open-x-report" => Intent::OpenXReport,
        "reprint" => Intent::Reprint,
        "save-pdf" => Intent::SavePdf,
        "close-done" => Intent::CloseDone,
        "open-products" => Intent::OpenProducts,
        "save-product" => Intent::SaveProduct {
            id: arg(0).filter(|id| !id.is_empty()),
            name: arg(1)?,
            price: arg(2)?,
            barcode: arg(3)?,
            extras: ProductExtras {
                pack_name: arg(4).unwrap_or_default(),
                pack_size: arg(5).unwrap_or_default(),
                pack_price: arg(6).unwrap_or_default(),
                pack_barcode: arg(7).unwrap_or_default(),
                min_stock: arg(8).unwrap_or_default(),
                alias: arg(9).unwrap_or_default(),
                quick: arg(10).as_deref() == Some("true"),
            },
        },
        "open-stock-in" => Intent::OpenStockIn(arg(0)?),
        "open-stock-count" => Intent::OpenStockCount(arg(0)?),
        "open-stock-card" => Intent::OpenStockCard(arg(0)?),
        "stock-unit" => Intent::StockUnit,
        "stock-in" => Intent::StockIn {
            count: arg(0)?,
            price: arg(1)?,
        },
        "stock-in-edited" => Intent::StockInEdited,
        "stock-in-anyway" => Intent::StockInAnyway,
        "stock-count" => Intent::StockCount {
            packs: arg(0)?,
            pieces: arg(1)?,
        },
        "toggle-low" => Intent::ToggleLow,
        "archive" => Intent::ArchiveProduct(arg(0)?),
        "open-settings" => Intent::OpenSettings,
        "back" => Intent::Back,
        "open-report" => Intent::OpenReport,
        "report-day" => Intent::ReportDay(arg(0)?.parse().ok()?),
        "select-sale" => Intent::SelectSale(index(0)?),
        "move-sale" => Intent::MoveSale(arg(0)?.parse().ok()?),
        "open-sale" => Intent::OpenSale,
        "open-find-note" => Intent::OpenFindNote,
        "find-note" => Intent::FindNote(arg(0)?),
        "open-void" => Intent::OpenVoid,
        "open-return" => Intent::OpenReturn,
        "move-return" => Intent::MoveReturn(arg(0)?.parse().ok()?),
        "return-qty" => Intent::ReturnQty {
            step: arg(0)?.parse().ok()?,
            line: arg(1).and_then(|n| n.parse().ok()),
        },
        "return-all" => Intent::ReturnAll,
        "toggle-restock" => Intent::ToggleRestock,
        "return-next" => Intent::ReturnNext,
        "approve" => Intent::Approve {
            reason: arg(0)?,
            pin: arg(1)?,
        },
        "open-cash" => Intent::OpenCash,
        "open-shift" => Intent::OpenShift(arg(0)?),
        "open-cash-move" => Intent::OpenCashMove {
            kind: match arg(0)?.as_str() {
                "in" => CashKind::In,
                "drop" => CashKind::Drop,
                _ => CashKind::Out,
            },
        },
        "cash-move" => Intent::CashMove {
            amount: arg(0)?,
            reason: arg(1)?,
        },
        "open-cash-count" => Intent::OpenCashCount,
        "cash-count" => Intent::CashCount(args.to_vec()),
        "close-shift" => Intent::CloseShift(arg(0)?),
        "select-shift" => Intent::SelectShift(index(0)?),
        "move-shift" => Intent::MoveShift(arg(0)?.parse().ok()?),
        "open-shift-report" => Intent::OpenShiftReport,
        "export-report" => Intent::ExportReport,
        "import-update" => Intent::SetImportUpdate(arg(0)? == "true"),
        "confirm-import" => Intent::ConfirmImport,
        "save-failures" => Intent::SaveImportFailures,
        "save-template" => Intent::SaveTemplate,
        "export-products" => Intent::ExportProducts,
        "backup-now" => Intent::BackupNow,
        "backup-off" => Intent::SetBackupFolder(None),
        "confirm-restore" => Intent::ConfirmRestore,
        "edit" => Intent::PickProduct(index(0)?),
        "next-approver" => Intent::NextApprover,
        "answer" => Intent::Answer {
            reason: arg(0)?,
            pin: arg(1)?,
        },
        "open-drawer" => Intent::OpenDrawer,
        "open-blind-return" => Intent::OpenBlindReturn,
        "open-hold" => Intent::OpenHold,
        "hold" => Intent::Hold(arg(0)?),
        "move-held" => Intent::MoveHeld(arg(0)?.parse().ok()?),
        "select-held" => Intent::SelectHeld(index(0)?),
        "recall" => Intent::Recall,
        "open-discard" => Intent::OpenDiscard,
        "confirm-discard" => Intent::ConfirmDiscard,
        "quick" => Intent::Quick(index(0)?),
        "open-hand-over" => Intent::OpenHandOver,
        "hand-over" => Intent::HandOver(arg(0)?),
        "open-balances" => Intent::OpenBalances,
        "open-users" => Intent::OpenUsers,
        "pick-user" => Intent::PickUser(index(0)?),
        "move-user" => Intent::MoveUser(arg(0)?.parse().ok()?),
        "new-user" => Intent::NewUser,
        "save-user" => Intent::SaveUser {
            id: arg(0)?,
            name: arg(1)?,
            role: arg(2)?.parse().ok()?,
            pin: arg(3)?,
        },
        "toggle-user" => Intent::ToggleUser,
        "toggle-access" => Intent::ToggleAccess(index(0)?),
        "open-office" => Intent::OpenOffice,
        "open-details" => Intent::OpenDetails(arg(0)?),
        "office-move" => Intent::OfficeMove(arg(0)?.parse().ok()?),
        "office-select" => Intent::OfficeSelect(index(0)?),
        "office-enter" => Intent::OfficeEnter(arg(0)?),
        "office-key" => Intent::OfficeKey(arg(0)?),
        "submit-form" => Intent::SubmitForm(args.to_vec()),
        "accept" => Intent::Accept,
        "setup-back" => Intent::SetupBack,
        "start-practice" => Intent::StartPractice,
        "end-practice" => Intent::EndPractice,
        "zoom" => Intent::Zoom(arg(0)?.parse().ok()?),
        "display" => Intent::SetDisplay(Display {
            zoom: *ZOOMS.get(index(0)?)?,
            contrast: arg(1)? == "true",
        }),
        "dismiss-print" => Intent::DismissPrintWarning,
        _ => return None,
    })
}

/// `kind`: 0 none, 1 Windows receipt printer, 2 network, 3 ordinary printer. `paper`: 0 is 58 mm, 1 is 80 mm.
pub fn printer_config(kind: i32, name: &str, host: &str, port: &str, paper: i32) -> PrinterConfig {
    let paper = if paper == 1 { Paper::Mm80 } else { Paper::Mm58 };
    match kind {
        1 => PrinterConfig::Windows {
            name: name.to_string(),
            paper,
        },
        2 => PrinterConfig::Lan {
            host: host.trim().to_string(),
            // 0 is refused when the settings are saved.
            port: port.trim().parse().unwrap_or(0),
            paper,
        },
        3 => PrinterConfig::Sheet {
            name: name.to_string(),
            paper,
        },
        _ => PrinterConfig::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokari_print::Paper;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn named_actions_become_intents() {
        assert!(matches!(parse("scan", &args(&["123"])), Some(Intent::Scan(s)) if s == "123"));
        assert!(matches!(
            parse("select", &args(&["-1"])),
            Some(Intent::SelectLine(0))
        ));
        assert!(matches!(
            parse("qty-set", &args(&["x"])),
            Some(Intent::SetQty(Qty(0)))
        ));
        assert!(matches!(
            parse("save-product", &args(&["", "Teh", "3000", ""])),
            Some(Intent::SaveProduct { id: None, .. })
        ));
        assert!(matches!(
            parse("display", &args(&["2", "true"])),
            Some(Intent::SetDisplay(Display {
                zoom: 125,
                contrast: true
            }))
        ));
        assert!(parse("display", &args(&["9", "true"])).is_none());
        assert!(parse("scan", &[]).is_none());
        assert!(parse("nope", &[]).is_none());
    }

    #[test]
    fn printer_form_becomes_config() {
        assert_eq!(printer_config(0, "A", "h", "1", 0), PrinterConfig::None);
        assert_eq!(
            printer_config(1, "Struk", "", "", 1),
            PrinterConfig::Windows {
                name: "Struk".into(),
                paper: Paper::Mm80
            }
        );
        assert_eq!(
            printer_config(3, "Epson", "", "", 0),
            PrinterConfig::Sheet {
                name: "Epson".into(),
                paper: Paper::Mm58
            }
        );
        assert_eq!(
            printer_config(2, "", " 10.0.0.5 ", "9100", 0),
            PrinterConfig::Lan {
                host: "10.0.0.5".into(),
                port: 9100,
                paper: Paper::Mm58
            }
        );
    }
}
