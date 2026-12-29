//! For whoever releases Tokari: makes the key and describes an installer. Not
//! part of what shops install.

use std::error::Error;
use std::fs;
use std::path::Path;

use tokari_signed::{create_key, public_text, read_key};
use tokari_update::{LATEST, Release, trusted_key};

const HELP: &str = "\
Alat rilis Tokari

  tokari-rilis kunci <berkas>
      Membuat kunci penanda tangan rilis. Simpan berkasnya di luar repositori
      dan buat salinannya; tanpa berkas ini aplikasi yang sudah terpasang tidak
      bisa diperbarui lagi.

  tokari-rilis terbit <installer> --versi 0.11.0 --skema 9 --catatan <berkas>
               --kunci <berkas> --ke <folder>
      Menulis terbaru.tokari. Satu baris di berkas catatan menjadi satu catatan
      perubahan. Unggah installernya ke GitHub Releases lebih dulu.

  tokari-rilis lihat <berkas>
      Memeriksa tanda tangan dan menampilkan isinya.";

type Done = Result<(), Box<dyn Error>>;

fn publish(installer: &str, options: &[String]) -> Done {
    let needed = |name: &str| {
        let at = options.iter().position(|o| o == name);
        at.and_then(|at| options.get(at + 1))
            .ok_or(format!("{name} belum diisi"))
    };
    let key_file = needed("--kunci")?;
    let key = fs::read_to_string(key_file).map_err(|e| format!("{key_file}: {e}"))?;
    let key = read_key(&key).ok_or("berkas kunci tidak terbaca")?;
    if key.verifying_key() != trusted_key()? {
        return Err("Kunci ini bukan pasangan kunci publik di dalam Tokari.".into());
    }
    let notes = fs::read_to_string(needed("--catatan")?)?;
    let notes = notes.lines().map(str::trim).filter(|l| !l.is_empty());
    let file = Release::publish(
        needed("--versi")?,
        needed("--skema")?.parse()?,
        notes.map(String::from).collect(),
        &fs::read(installer).map_err(|e| format!("{installer}: {e}"))?,
        &key,
    )?;
    let dir = Path::new(needed("--ke")?);
    fs::create_dir_all(dir)?;
    fs::write(dir.join(LATEST), file)?;
    println!("Selesai: {}", dir.join(LATEST).display());
    Ok(())
}

fn main() -> Done {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["kunci", path] => {
            let key = create_key(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
            println!("Kunci disimpan di {path}. Jangan dibagikan.");
            println!("Kunci publik: {}", public_text(&key.verifying_key()));
            Ok(())
        }
        ["terbit", installer, ..] => publish(installer, &args[2..]),
        ["lihat", file] => {
            println!("{:#?}", Release::read(&fs::read(file)?, &trusted_key()?)?);
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}
