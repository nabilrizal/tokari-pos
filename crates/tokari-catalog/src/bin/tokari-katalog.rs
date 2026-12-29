//! For the curator: makes the signing key, checks the list, and turns it into
//! packages. Not part of what shops install.

use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use tokari_catalog::{
    CatalogError, Entry, INDEX, Index, Package, UPDATES_KEPT, Update, full, key_text, public_text,
    read_csv, read_file, read_key, trusted_key, unpack, update, version_parts,
};

const HELP: &str = "\
Alat kurator katalog Tokari

  tokari-katalog kunci <berkas>
      Membuat kunci penanda tangan. Simpan berkasnya di luar repositori dan
      buat salinannya; tanpa berkas ini katalog tidak bisa diperbarui lagi.

  tokari-katalog periksa <daftar.csv>
      Memeriksa daftar tanpa membuat apa pun.

  tokari-katalog terbit <daftar.csv> --versi 2026.12.29 --kunci <berkas> --ke <folder>
      Membuat paket penuh, paket bertahap dari versi-versi sebelumnya di folder
      itu, dan indeksnya. --app 0.10.0 menentukan versi Tokari paling lama.

  tokari-katalog lihat <paket>
      Memeriksa tanda tangan sebuah paket dan menampilkan isinya.";

type Done = Result<(), Box<dyn Error>>;

fn entries(path: &str) -> Result<Vec<Entry>, Box<dyn Error>> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    read_csv(&text).map_err(|mistakes| {
        format!("{} kesalahan:\n  {}", mistakes.len(), mistakes.join("\n  ")).into()
    })
}

fn make_key(path: &str) -> Done {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
    let key = seed.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let key = read_key(&key).ok_or("kunci tidak bisa dibuat")?;
    // Never over a key that is already there.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{path}: {e}"))?;
    writeln!(file, "{}", key_text(&key))?;
    println!("Kunci disimpan di {path}. Jangan dibagikan.");
    println!("Kunci publik: {}", public_text(&key.verifying_key()));
    Ok(())
}

/// The whole catalogs already published, the newest first.
fn published(dir: &Path, before: &str) -> Result<Vec<Package>, Box<dyn Error>> {
    let trusted = trusted_key()?;
    let mut found = Vec::new();
    for file in fs::read_dir(dir)? {
        let path = file?.path();
        if path.extension().is_none_or(|e| e != "katalog") {
            continue;
        }
        let package =
            unpack(&read_file(&path)?, &trusted).map_err(|e| format!("{}: {e}", path.display()))?;
        if package.manifest.from_version.is_none() && package.manifest.to_version != before {
            found.push(package);
        }
    }
    found.sort_by_key(|p| std::cmp::Reverse(version_parts(&p.manifest.to_version)));
    Ok(found)
}

fn publish(list: &str, options: &[String]) -> Done {
    let option = |name: &str| -> Option<&String> {
        let at = options.iter().position(|o| o == name)?;
        options.get(at + 1)
    };
    let needed = |name: &str| option(name).ok_or(format!("{name} belum diisi"));
    let version = needed("--versi")?;
    if version_parts(version).is_none() {
        return Err("--versi harus seperti 2026.12.29".into());
    }
    let key_file = needed("--kunci")?;
    let key = fs::read_to_string(key_file).map_err(|e| format!("{key_file}: {e}"))?;
    let key = read_key(&key).ok_or("berkas kunci tidak terbaca")?;
    if key.verifying_key() != trusted_key()? {
        return Err("Kunci ini bukan pasangan kunci publik di dalam Tokari.".into());
    }
    let app = option("--app").map_or(env!("CARGO_PKG_VERSION"), |s| s);
    let dir = PathBuf::from(needed("--ke")?);
    fs::create_dir_all(&dir)?;
    let entries = entries(list)?;

    let earlier = published(&dir, version)?;
    if let Some(latest) = earlier.first()
        && version_parts(&latest.manifest.to_version) > version_parts(version)
    {
        return Err(CatalogError::NotNewer(latest.manifest.to_version.clone()).into());
    }
    let name = |from: Option<&str>| match from {
        Some(from) => format!("id-retail_{from}_{version}.katalog"),
        None => format!("id-retail_{version}.katalog"),
    };
    let mut index = Index {
        latest: version.clone(),
        full: name(None),
        updates: Vec::new(),
    };
    fs::write(dir.join(&index.full), full(&entries, version, app, &key)?)?;
    println!("{}: {} barang", index.full, entries.len());
    for package in earlier.iter().take(UPDATES_KEPT) {
        let from = &package.manifest.to_version;
        let file = name(Some(from));
        let bytes = update(package, &entries, version, app, &key)?;
        println!("{file}: {} bita", bytes.len());
        fs::write(dir.join(&file), bytes)?;
        index.updates.push(Update {
            from: from.clone(),
            file,
        });
    }
    // Last, so that it never names a file that is not there yet.
    let text = serde_json::to_string_pretty(&index)?;
    fs::write(dir.join(INDEX), text + "\n")?;
    println!("Selesai. Unggah isi {} seluruhnya.", dir.display());
    Ok(())
}

fn main() -> Done {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["kunci", path] => make_key(path),
        ["periksa", list] => {
            println!("{} barang, tidak ada kesalahan.", entries(list)?.len());
            Ok(())
        }
        ["terbit", list, ..] => publish(list, &args[2..]),
        ["lihat", file] => {
            let package = unpack(&read_file(Path::new(file))?, &trusted_key()?)?;
            println!("{:#?}", package.manifest);
            println!("{} perubahan", package.changes.len());
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}
