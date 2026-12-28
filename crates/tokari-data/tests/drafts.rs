//! Notes that are not paid yet, and what is left of them after a crash.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use chrono::Utc;
use tokari_data::products::{self, ProductInput};
use tokari_data::sales::{self, NewSale};
use tokari_data::stock::By;
use tokari_data::{DataError, Db, audit, drafts, users};
use tokari_domain::{Cart, CartLine, Money, Qty, SellableUnit, Tender};

const CHILD: &str = "TOKARI_DRAFT_DB";
/// Pieces on a note before it is sold.
const FULL: u32 = 20;

fn by() -> By<'static> {
    By {
        user_id: "u1",
        now: Utc::now(),
    }
}

fn seed(db: &mut Db) {
    let user = users::UserRow {
        id: "u1".into(),
        name: "Admin".into(),
        role: "owner".into(),
        pin_hash: "h".into(),
        recovery_hash: None,
        failed_count: 0,
        locked_until: None,
    };
    users::insert(db.read(), &user).unwrap();
    for (name, code) in [("Teh", "1"), ("Kopi", "2")] {
        let input = ProductInput {
            name: name.into(),
            price: Money(3500),
            barcode: Some(code.into()),
        };
        db.write(|c| products::insert(c, &input, Utc::now()))
            .unwrap();
    }
}

fn line(db: &Db, code: &str, n: u32) -> CartLine {
    let row = products::find_by_barcode(db.read(), code).unwrap().unwrap();
    CartLine {
        unit: SellableUnit {
            unit_id: row.unit_id,
            name: row.name,
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: row.price,
            ..Default::default()
        },
        qty: Qty::units(n),
        ..Default::default()
    }
}

fn note(lines: &[CartLine]) -> Cart {
    Cart::from_lines(lines.to_vec())
}

fn sell(db: &mut Db, lines: &[CartLine]) {
    let new = NewSale {
        terminal: "K01",
        business_date: Utc::now().date_naive(),
        created_at: Utc::now(),
        user_id: "u1",
        currency: "IDR",
        lines,
        tenders: &[Tender::cash(Money(1_000_000))],
        customer: None,
        queue_print: false,
        terms: Default::default(),
    };
    sales::save(db, &new).unwrap();
}

#[test]
fn the_open_note_is_kept_until_it_is_sold() {
    let mut db = Db::open_in_memory().unwrap();
    seed(&mut db);
    let lines = [line(&db, "2", 3), line(&db, "1", 1)];
    assert_eq!(drafts::open(db.read()).unwrap(), Cart::default());
    db.write(|c| drafts::save_open(c, &note(&lines[..1]), by()))
        .unwrap();
    db.write(|c| drafts::save_open(c, &note(&lines), by()))
        .unwrap();
    assert_eq!(drafts::open(db.read()).unwrap(), note(&lines));
    sell(&mut db, &lines);
    assert_eq!(drafts::open(db.read()).unwrap(), Cart::default());
}

#[test]
fn notes_are_set_aside_and_come_back_whole() {
    let mut db = Db::open_in_memory().unwrap();
    seed(&mut db);
    for n in 1..=20 {
        let lines = [line(&db, "1", n)];
        db.write(|c| drafts::save_open(c, &note(&lines), by()))
            .unwrap();
        db.write(|c| drafts::hold(c, &format!("Meja {n}"), &note(&lines), by()))
            .unwrap();
        assert_eq!(drafts::open(db.read()).unwrap(), Cart::default());
    }
    let held = drafts::held(db.read()).unwrap();
    assert_eq!(held.len(), 20);
    assert_eq!(
        (held[2].label.as_str(), held[2].total),
        ("Meja 3", Money(10_500))
    );

    // Selling another note leaves them alone.
    let other = [line(&db, "2", 1)];
    sell(&mut db, &other);
    assert_eq!(drafts::held_count(db.read()).unwrap(), 20);

    let back = db.write(|c| drafts::recall(c, &held[2].id, by())).unwrap();
    assert_eq!(back, held[2].cart);
    assert_eq!(drafts::open(db.read()).unwrap(), held[2].cart);
    assert!(matches!(
        db.write(|c| drafts::recall(c, &held[2].id, by())),
        Err(DataError::Stale)
    ));
    db.write(|c| drafts::discard(c, &held[3].id, by())).unwrap();
    assert_eq!(drafts::held_count(db.read()).unwrap(), 18);
    let log = audit::entries(db.read()).unwrap();
    assert_eq!(
        log.last().unwrap(),
        &(
            "note.discarded".into(),
            Some("lines=1 total=14000".to_string())
        )
    );
}

/// Adds a piece at a time to a note and sells it when full, printing how many
/// pieces are on it after each commit.
fn child(path: &Path) -> ! {
    let mut db = Db::open(path).unwrap();
    let mut n = drafts::open(db.read())
        .unwrap()
        .lines()
        .first()
        .map_or(0, |l| l.qty.0 / 1000) as u32;
    let say = |n: u32| {
        let mut out = std::io::stdout().lock();
        writeln!(out, "NOTE {n}").unwrap();
        out.flush().unwrap();
    };
    loop {
        if n == FULL {
            let lines = [line(&db, "1", n)];
            sell(&mut db, &lines);
            n = 0;
        } else {
            n += 1;
            let lines = [line(&db, "1", n)];
            db.write(|c| drafts::save_open(c, &note(&lines), by()))
                .unwrap();
        }
        say(n);
    }
}

#[test]
fn a_killed_process_leaves_the_note_as_it_was() {
    if let Some(path) = std::env::var_os(CHILD) {
        child(Path::new(&path));
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.db");
    seed(&mut Db::open(&path).unwrap());
    for round in 0..15u64 {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_killed_process_leaves_the_note_as_it_was",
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
                if let Some((_, n)) = line.split_once("NOTE ") {
                    let _ = tx.send(n.trim().parse::<u32>().unwrap());
                }
            }
        });
        let first = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        thread::sleep(Duration::from_millis(40 + round * 37 % 200));
        process.kill().unwrap();
        process.wait().unwrap();
        reader.join().unwrap();
        let said = rx.try_iter().last().unwrap_or(first);

        let db = Db::open(&path).unwrap();
        let note = drafts::open(db.read()).unwrap();
        let n = note.lines().first().map_or(0, |l| l.qty.0 / 1000) as u32;
        // One more step may have been saved without being said.
        let next = if said == FULL { 0 } else { said + 1 };
        assert!(n == said || n == next, "round {round}: said {said}, is {n}");
        let odd: i64 = db
            .read()
            .query_row(
                "SELECT count(*) FROM sale_item WHERE qty_milli <> ?1",
                [i64::from(FULL) * 1000],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(odd, 0);
    }
}
