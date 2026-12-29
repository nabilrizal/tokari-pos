//! Kills a process that is saving sales and checks that what it reported as
//! saved is still there and complete.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::Utc;
use tokari_data::products::{self, ProductInput};
use tokari_data::sales::{self, NewSale};
use tokari_data::{Db, audit, users};
use tokari_domain::{CartLine, Money, Qty, SellableUnit, Tender};

const CHILD: &str = "TOKARI_CRASH_DB";

/// Thirty, or `TOKARI_CRASH_ROUNDS`: a release is tried a hundred times.
fn rounds() -> u64 {
    let asked = std::env::var("TOKARI_CRASH_ROUNDS").ok();
    asked.and_then(|n| n.parse().ok()).unwrap_or(30)
}

/// Saves sales until killed, printing each number after its commit.
fn child(path: &Path) -> ! {
    let mut db = Db::open(path).unwrap();
    let row = products::find_by_barcode(db.read(), "555")
        .unwrap()
        .unwrap();
    let lines = [CartLine {
        unit: SellableUnit {
            unit_id: row.unit_id,
            name: row.name,
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: row.price,
            ..Default::default()
        },
        qty: Qty::units(2),
        ..Default::default()
    }];
    let user = users::list_active(db.read()).unwrap().remove(0).id;
    let out = std::io::stdout();
    loop {
        let sale = sales::save(
            &mut db,
            &NewSale {
                terminal: "K01",
                business_date: Utc::now().date_naive(),
                created_at: Utc::now(),
                user_id: &user,
                currency: "IDR",
                lines: &lines,
                tenders: &[Tender::cash(Money(10_000))],
                customer: None,
                queue_print: true,
                terms: Default::default(),
            },
        )
        .unwrap();
        let mut out = out.lock();
        writeln!(out, "SALE {}", sale.number).unwrap();
        out.flush().unwrap();
    }
}

fn seed(path: &Path) {
    let mut db = Db::open(path).unwrap();
    users::insert(
        db.read(),
        &users::UserRow {
            id: "u1".into(),
            name: "Admin".into(),
            role: "owner".into(),
            pin_hash: "h".into(),
            recovery_hash: None,
            failed_count: 0,
            locked_until: None,
        },
    )
    .unwrap();
    db.write(|c| {
        products::insert(
            c,
            &ProductInput {
                name: "Indomie".into(),
                price: Money(3500),
                barcode: Some("555".into()),
            },
            Utc::now(),
        )
    })
    .unwrap();
}

fn count(db: &Db, sql: &str) -> i64 {
    db.read().query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn killed_process_never_loses_acknowledged_sales() {
    if let Some(path) = std::env::var_os(CHILD) {
        child(Path::new(&path));
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crash.db");
    seed(&path);

    let mut random = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .subsec_nanos() as u64;
    let mut acknowledged: Vec<String> = Vec::new();

    for round in 0..rounds() {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "killed_process_never_loses_acknowledged_sales",
                "--nocapture",
            ])
            .env(CHILD, &path)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = process.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                // The test harness may print on the same line before the first.
                if let Some((_, number)) = line.split_once("SALE ") {
                    let _ = tx.send(number.to_string());
                }
            }
        });
        // Count the delay from the first sale, so every round has work to interrupt.
        let first = rx
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| panic!("round {round}: the child saved nothing"));
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        thread::sleep(Duration::from_millis(50 + (random >> 33) % 450));
        process.kill().unwrap();
        process.wait().unwrap();
        reader.join().unwrap();
        acknowledged.push(first);
        acknowledged.extend(rx.try_iter());

        let db = Db::open(&path).unwrap();
        for number in &acknowledged {
            let found: i64 = db
                .read()
                .query_row(
                    "SELECT count(*) FROM sale WHERE number = ?1",
                    [number],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "round {round}: {number} is missing");
        }
        let check: String = db
            .read()
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(check, "ok", "round {round}");
        let incomplete = "SELECT count(*) FROM sale s
             WHERE NOT EXISTS (SELECT 1 FROM sale_item l WHERE l.sale_id = s.id)
                OR NOT EXISTS (SELECT 1 FROM payment p WHERE p.sale_id = s.id)
                OR NOT EXISTS (SELECT 1 FROM print_job j WHERE j.sale_id = s.id)";
        assert_eq!(count(&db, incomplete), 0, "round {round}");
        assert_eq!(audit::verify(db.read()), Ok(()), "round {round}");
    }
    assert!(acknowledged.len() >= rounds() as usize);
    println!("{} acknowledged sales survived", acknowledged.len());
}
