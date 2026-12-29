//! How long a big catalog takes. Run with `--ignored`, in release.

use std::time::Instant;

use ed25519_dalek::SigningKey;
use tokari_catalog::{Entry, Store, full, unpack, update};

const MANY: u64 = 100_000;

fn entries(name: &str) -> Vec<Entry> {
    (0..MANY)
        .map(|n| {
            let body = format!("8991{n:08}");
            let gtin = (0..10)
                .map(|check| format!("{body}{check}"))
                .find(|code| tokari_domain::is_gtin(code))
                .unwrap();
            Entry {
                gtin,
                name: format!("{name} {n} 250 ml"),
                brand: format!("Merek {}", n % 900),
                category: "Minuman".into(),
                unit: "pcs".into(),
                source: "buatan sendiri".into(),
                updated: "2026-12-29".into(),
                ..Entry::default()
            }
        })
        .collect()
}

#[test]
#[ignore = "slow; for measuring"]
fn a_hundred_thousand_products_are_installed_in_the_background_of_a_sale() {
    let key = SigningKey::from_bytes(&[7; 32]);
    let first = full(&entries("Teh"), "2026.12.1", "0.10.0", &key).unwrap();
    let earlier = unpack(&first, &key.verifying_key()).unwrap();
    let next = update(&earlier, &entries("Kopi"), "2026.12.2", "0.10.0", &key).unwrap();
    println!(
        "packages: {} KB, {} KB",
        first.len() / 1024,
        next.len() / 1024
    );
    let dir = tempfile::tempdir().unwrap();
    let timed = |what: &str, started: Instant| println!("{what}: {:?}", started.elapsed());
    let started = Instant::now();
    let mut store = Store::open(dir.path(), &first, key.verifying_key(), "0.10.0").unwrap();
    timed("first start", started);
    let started = Instant::now();
    store.install(&next).unwrap();
    timed("update of every product", started);
    let started = Instant::now();
    assert!(store.find(&entries("Kopi")[77_777].gtin).unwrap().is_some());
    timed("find (with making the list)", started);
    let started = Instant::now();
    store.search("kopi 9999", 200).unwrap();
    timed("search", started);
    let started = Instant::now();
    store.roll_back().unwrap();
    timed("roll back", started);
}
