//! Packages, signatures, installing, going back, and downloads.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::thread;

use ed25519_dalek::SigningKey;
use tokari_catalog::{
    BUILT_IN, CatalogError, Change, Entry, Index, Store, Update, full, newer, pack, read_csv,
    read_manifest, trusted_key, unpack, update,
};
use tokari_domain::is_gtin;

const APP: &str = "0.10.0";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn gtin(n: u32) -> String {
    (0..10)
        .map(|check| format!("8991{n:08}{check}"))
        .find(|code| is_gtin(code))
        .unwrap()
}

fn entry(n: u32) -> Entry {
    Entry {
        gtin: gtin(n),
        name: format!("Barang {n}"),
        brand: "Merek".into(),
        category: "Camilan".into(),
        unit: "pcs".into(),
        source: "buatan sendiri".into(),
        updated: "2026-12-29".into(),
        ..Entry::default()
    }
}

fn entries(n: u32) -> Vec<Entry> {
    (0..n).map(entry).collect()
}

fn first(n: u32) -> Vec<u8> {
    full(&entries(n), "2026.12.1", APP, &key()).unwrap()
}

fn next(package: &[u8], entries: &[Entry], version: &str) -> Vec<u8> {
    let earlier = unpack(package, &key().verifying_key()).unwrap();
    update(&earlier, entries, version, APP, &key()).unwrap()
}

fn open(dir: &Path, built_in: &[u8]) -> Store {
    Store::open(dir, built_in, key().verifying_key(), APP).unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_barcode_is_known_from_the_first_start() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path(), &first(3));
    assert_eq!(store.version().as_deref(), Some("2026.12.1"));
    assert_eq!(store.count().unwrap(), 3);
    assert_eq!(store.find(&gtin(2)).unwrap(), Some(entry(2)));
    assert_eq!(store.find(&gtin(9)).unwrap(), None);
    assert_eq!(store.find(" ").unwrap(), None);
    let found = store.search("mer 2", 10).unwrap();
    assert_eq!(found, [entry(2)]);
    assert_eq!(store.search("", 2).unwrap().len(), 2);
    assert!(store.search("100%", 10).unwrap().is_empty());
}

#[test]
fn an_update_carries_only_what_changed() {
    let dir = tempfile::tempdir().unwrap();
    let old = first(2_000);
    let mut store = open(dir.path(), &old);
    let mut list = entries(2_001);
    list[5].name = "Barang lima".into();
    list[6].discontinued = true;
    list.remove(7);
    let new = next(&old, &list, "2026.12.2");
    assert!(new.len() * 10 < old.len(), "{} of {}", new.len(), old.len());

    let manifest = store.install(&new).unwrap();
    assert_eq!(
        (manifest.added, manifest.changed, manifest.discontinued),
        (1, 1, 1)
    );
    assert_eq!(store.version().as_deref(), Some("2026.12.2"));
    assert_eq!(store.count().unwrap(), 2_000);
    assert_eq!(store.find(&gtin(5)).unwrap().unwrap().name, "Barang lima");
    // Still on some shelf, so still known.
    assert!(store.find(&gtin(6)).unwrap().unwrap().discontinued);
    assert_eq!(store.find(&gtin(7)).unwrap(), None);
    assert!(store.find(&gtin(2_000)).unwrap().is_some());
    // The same as if the whole catalog had been installed.
    let whole = tempfile::tempdir().unwrap();
    let other = open(
        whole.path(),
        &full(&list, "2026.12.2", APP, &key()).unwrap(),
    );
    assert_eq!(
        store.search("", 9_999).unwrap(),
        other.search("", 9_999).unwrap()
    );
}

#[test]
fn going_back_is_possible_and_stays_that_way() {
    let dir = tempfile::tempdir().unwrap();
    let old = first(3);
    let new = next(&old, &entries(5), "2026.12.2");
    {
        let mut store = open(dir.path(), &old);
        assert_eq!(store.previous(), None);
        assert_eq!(store.roll_back(), Err(CatalogError::NoPrevious));
        store.install(&new).unwrap();
        assert_eq!(store.previous().as_deref(), Some("2026.12.1"));
        assert_eq!(store.roll_back().unwrap(), "2026.12.1");
        assert_eq!(store.count().unwrap(), 3);
        assert_eq!(store.skipped().as_deref(), Some("2026.12.2"));
    }
    // Not even a newer program brings it back by itself.
    let whole = full(&entries(5), "2026.12.2", APP, &key()).unwrap();
    let mut store = open(dir.path(), &whole);
    assert_eq!(store.version().as_deref(), Some("2026.12.1"));
    // But one after that is welcome.
    drop(store);
    let later = full(&entries(6), "2026.12.3", APP, &key()).unwrap();
    store = open(dir.path(), &later);
    assert_eq!(store.count().unwrap(), 6);
    assert_eq!(store.skipped(), None);
    assert_eq!(store.roll_back().unwrap(), "2026.12.1");
    assert_eq!(store.roll_back().unwrap(), "2026.12.3");
}

#[test]
fn a_changed_or_foreign_package_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let old = first(50);
    let mut store = open(dir.path(), &old);
    let good = next(&old, &entries(60), "2026.12.2");
    // Any byte, anywhere.
    for at in (0..good.len()).step_by(7).chain([good.len() - 1]) {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert!(store.install(&bad).is_err(), "byte {at}");
    }
    for cut in [0, 5, 40, good.len() / 2, good.len() - 1] {
        assert!(store.install(&good[..cut]).is_err(), "cut at {cut}");
    }
    let mut longer = good.clone();
    longer.push(0);
    assert_eq!(store.install(&longer), Err(CatalogError::Damaged));
    let stranger = SigningKey::from_bytes(&[8; 32]);
    let foreign = full(&entries(9), "2026.12.9", APP, &stranger).unwrap();
    assert_eq!(store.install(&foreign), Err(CatalogError::BadSignature));
    assert_eq!(
        store.install(b"SQLite format 3"),
        Err(CatalogError::NotPackage)
    );

    assert_eq!(store.version().as_deref(), Some("2026.12.1"));
    assert_eq!(store.count().unwrap(), 50);
    assert_eq!(names(dir.path()), ["katalog.db"]);
    store.install(&good).unwrap();
}

#[test]
fn a_package_that_does_not_fit_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let old = first(3);
    let mut store = open(dir.path(), &old);
    assert_eq!(
        store.install(&old),
        Err(CatalogError::NotNewer("2026.12.1".into()))
    );
    let second = full(&entries(4), "2026.12.2", APP, &key()).unwrap();
    let third = next(&second, &entries(5), "2026.12.3");
    assert_eq!(
        store.install(&third),
        Err(CatalogError::WrongBase {
            needs: "2026.12.2".into(),
            has: "2026.12.1".into()
        })
    );
    let later = full(&entries(4), "2026.12.2", "0.11.0", &key()).unwrap();
    assert_eq!(
        store.install(&later),
        Err(CatalogError::NewerApp("0.11.0".into()))
    );
    // Signed, but not what it says it is.
    let mut manifest = read_manifest(&second, &key().verifying_key()).unwrap();
    manifest.products = 9;
    let changes: Vec<Change> = entries(4)
        .into_iter()
        .map(|e| Change::Put(e.into()))
        .collect();
    let odd = pack(&manifest, &changes, &key()).unwrap();
    assert_eq!(store.install(&odd), Err(CatalogError::Damaged));
    assert_eq!(store.count().unwrap(), 3);
    assert_eq!(names(dir.path()), ["katalog.db"]);
}

/// Stops an installation after each of its steps, as a power cut would.
#[test]
fn an_interrupted_update_leaves_the_version_from_before() {
    let old = first(3);
    let new = next(&old, &entries(5), "2026.12.2");
    let read = |dir: &Path, name: &str| fs::read(dir.join(name)).unwrap();
    let done = tempfile::tempdir().unwrap();
    let mut store = open(done.path(), &old);
    let before = read(done.path(), "katalog.db");
    store.install(&new).unwrap();
    let after = read(done.path(), "katalog.db");
    drop(store);

    let half = &after[..after.len() / 2];
    let stops: [&[(&str, &[u8])]; 6] = [
        // Copying, writing, and renaming the new one.
        &[("katalog.db", &before), ("katalog.baru.db", half)],
        &[
            ("katalog.db", &before),
            ("katalog.baru.db", &after),
            ("katalog.baru.db-journal", half),
        ],
        &[("katalog.lama.db", &before), ("katalog.baru.db", &after)],
        // Going back from the new one.
        &[("katalog.tukar.db", &before), ("katalog.lama.db", &after)],
        &[("katalog.db", &before), ("katalog.tukar.db", &after)],
        &[
            ("katalog.db", &before),
            ("katalog.lama.db", &after),
            ("katalog.tukar.db", &after),
        ],
    ];
    for (n, files) in stops.iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes) in *files {
            fs::write(dir.path().join(name), bytes).unwrap();
        }
        let mut store = open(dir.path(), &old);
        assert_eq!(store.version().as_deref(), Some("2026.12.1"), "stop {n}");
        assert_eq!(store.count().unwrap(), 3, "stop {n}");
        let left = names(dir.path());
        assert!(
            left.iter()
                .all(|f| ["katalog.db", "katalog.lama.db"].contains(&f.as_str())),
            "stop {n}: {left:?}"
        );
        store.install(&new).unwrap();
        assert_eq!(store.count().unwrap(), 5, "stop {n}");
    }
}

#[test]
fn a_broken_catalog_is_replaced_by_the_one_that_came_along() {
    let own = first(3);
    let dir = tempfile::tempdir().unwrap();
    drop(open(dir.path(), &own));
    let file = dir.path().join("katalog.db");
    let whole = fs::read(&file).unwrap();
    let mut torn = whole.clone();
    let middle = whole.len() / 2;
    torn[middle..].fill(0xff);
    for broken in [&b"not a database"[..], b"", &torn] {
        fs::write(&file, broken).unwrap();
        let store = open(dir.path(), &own);
        assert_eq!(store.count().unwrap(), 3);
    }
}

#[test]
fn the_catalog_that_comes_along_is_signed_with_the_real_key() {
    let dir = tempfile::tempdir().unwrap();
    let app = env!("CARGO_PKG_VERSION");
    let store = Store::open(dir.path(), BUILT_IN, trusted_key().unwrap(), app).unwrap();
    assert!(store.count().unwrap() > 0);
    for entry in store.search("", 100_000).unwrap() {
        assert_eq!(entry.check(), Ok(()), "{entry:?}");
    }
}

#[test]
fn a_list_is_read_and_every_mistake_is_named() {
    let good = "\u{feff}gtin,nama_baku,satuan_jual,sumber,diperbarui_pada,merek,status\n\
                089686386219, Bumbu  Racik ,PCS,kemasan,2026-12-29,Indofood,\n\
                8886008101053,Air,pcs,kemasan,2026-12-29,,berhenti\n";
    let read = read_csv(good).unwrap();
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].gtin, "0089686386219");
    assert_eq!(
        (read[0].name.as_str(), read[0].unit.as_str()),
        ("Bumbu Racik", "pcs")
    );
    assert!(read[1].discontinued);

    let heading = "gtin,nama_baku,satuan_jual,sumber,diperbarui_pada\n";
    for (line, why) in [
        ("8886008101054,Air,pcs,x,2026-12-29", "bukan GTIN"),
        ("2900000000018,Gula,pcs,x,2026-12-29", "internal"),
        ("8886008101053,,pcs,x,2026-12-29", "Nama"),
        ("8886008101053,Air,,x,2026-12-29", "Satuan"),
        ("8886008101053,Air,pcs,,2026-12-29", "Sumber"),
        ("8886008101053,Air,pcs,x,29/12/2026", "Tanggal"),
    ] {
        let found = read_csv(&format!("{heading}{line}\n")).unwrap_err();
        assert_eq!(found.len(), 1);
        assert!(
            found[0].contains(why) && found[0].contains("Baris 2"),
            "{found:?}"
        );
    }
    let twice =
        format!("{heading}8886008101053,A,pcs,x,2026-12-29\n8886008101053,B,pcs,x,2026-12-29\n");
    assert!(read_csv(&twice).unwrap_err()[0].contains("Baris 3"));
    let missing = read_csv("gtin,nama_baku,harga\n").unwrap_err();
    assert_eq!(missing.len(), 4, "{missing:?}");
}

/// Serves files until dropped, and tells what was asked for.
fn serve(
    files: Vec<(&'static str, Vec<u8>)>,
    requests: usize,
) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let home = format!("http://{}/", listener.local_addr().unwrap());
    let served = thread::spawn(move || {
        let mut asked = Vec::new();
        for _ in 0..requests {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            let path = head.split(' ').nth(1).unwrap().trim_start_matches('/');
            let (status, body) = match files.iter().find(|(name, _)| *name == path) {
                Some((_, body)) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", &b""[..]),
            };
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(body).unwrap();
            asked.push(head);
        }
        asked
    });
    (home, served)
}

#[test]
fn a_newer_catalog_is_fetched_as_small_as_possible() {
    let index = Index {
        latest: "2026.12.2".into(),
        full: "penuh.katalog".into(),
        updates: vec![Update {
            from: "2026.12.1".into(),
            file: "bertahap.katalog".into(),
        }],
    };
    let files = vec![
        ("indeks.json", serde_json::to_vec(&index).unwrap()),
        ("penuh.katalog", b"penuh".to_vec()),
        ("bertahap.katalog", b"bertahap".to_vec()),
    ];
    let (home, served) = serve(files, 6);
    let get = |current, skip| newer(&home, current, skip).unwrap();
    assert_eq!(get("2026.12.1", None).unwrap(), b"bertahap");
    assert_eq!(get("2026.11.1", None).unwrap(), b"penuh");
    assert_eq!(get("2026.12.2", None), None);
    assert_eq!(get("2026.12.1", Some("2026.12.2")), None);
    let asked = served.join().unwrap();
    // Nothing goes out but the name of the file.
    for head in &asked {
        assert!(head.starts_with("GET /"), "{head}");
        assert!(!head.to_lowercase().contains("cookie"), "{head}");
    }
}

#[test]
fn a_download_that_fails_says_so() {
    let (home, served) = serve(vec![("indeks.json", b"<html>".to_vec())], 1);
    assert!(matches!(
        newer(&home, "2026.12.1", None),
        Err(CatalogError::NotReachable(_))
    ));
    served.join().unwrap();
    let index = br#"{"latest":"2026.12.2","full":"../rahasia","updates":[]}"#;
    let (home, served) = serve(vec![("indeks.json", index.to_vec())], 1);
    assert!(newer(&home, "2026.12.1", None).is_err());
    served.join().unwrap();
    let (home, served) = serve(Vec::new(), 1);
    assert!(newer(&home, "2026.12.1", None).is_err());
    served.join().unwrap();
    // Nobody there.
    assert!(newer(&home, "2026.12.1", None).is_err());
}

#[test]
fn what_comes_along_is_what_was_published_last() {
    let published = Path::new("../../katalog/terbit");
    let index = fs::read(published.join("indeks.json")).unwrap();
    let index: Index = serde_json::from_slice(&index).unwrap();
    assert_eq!(fs::read(published.join(&index.full)).unwrap(), BUILT_IN);
    let trusted = trusted_key().unwrap();
    for update in &index.updates {
        let file = fs::read(published.join(&update.file)).unwrap();
        let manifest = read_manifest(&file, &trusted).unwrap();
        assert_eq!(manifest.from_version.as_ref(), Some(&update.from));
        assert_eq!(manifest.to_version, index.latest);
    }
    // And the published one is the list next to it.
    let list = fs::read_to_string("../../katalog/daftar.csv").unwrap();
    let package = unpack(BUILT_IN, &trusted).unwrap();
    let listed: Vec<Change> = read_csv(&list)
        .unwrap()
        .into_iter()
        .map(|e| Change::Put(e.into()))
        .collect();
    assert_eq!(package.changes, listed);
}
