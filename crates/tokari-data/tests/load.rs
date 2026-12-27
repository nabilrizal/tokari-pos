use std::time::{Duration, Instant};

use chrono::Utc;
use tokari_data::Db;
use tokari_data::products::{self, ProductInput};
use tokari_domain::Money;

/// Run with `cargo test --release -p tokari-data --test load -- --ignored --nocapture`.
#[test]
#[ignore = "slow: inserts 100 000 products"]
fn barcode_lookup_under_100ms_with_100k_products() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("load.db")).unwrap();
    db.write(|c| {
        for i in 0..100_000 {
            products::insert(
                c,
                &ProductInput {
                    name: format!("Barang {i:06}"),
                    price: Money(1000 + i),
                    barcode: Some(format!("899{i:010}")),
                },
                Utc::now(),
            )?;
        }
        Ok(())
    })
    .unwrap();

    let mut slowest = Duration::ZERO;
    for i in (0..100_000).step_by(997) {
        let code = format!("899{i:010}");
        let start = Instant::now();
        let found = products::find_by_barcode(db.read(), &code).unwrap();
        slowest = slowest.max(start.elapsed());
        assert!(found.is_some(), "{code}");
    }
    let start = Instant::now();
    assert_eq!(
        products::search(db.read(), "Barang 0999", 50)
            .unwrap()
            .len(),
        50
    );
    let search = start.elapsed();
    println!("slowest barcode lookup {slowest:?}, name search {search:?}");
    assert!(slowest < Duration::from_millis(100), "{slowest:?}");
}
