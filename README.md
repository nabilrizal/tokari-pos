# Tokari POS

*Open-source checkout for every shop.*

Aplikasi kasir Windows yang tetap bisa jualan tanpa internet. Satu installer
berisi semuanya: aplikasi, database, dan pembuat struk.

> **Status: pre-release, belum untuk toko sungguhan.**

## Yang sudah ada di 0.1.0

- Pengaturan awal toko, login PIN, dan kode pemulihan
- Produk sederhana: nama, harga, barcode
- Jual tunai lewat scan atau pencarian
- Struk ke printer ESC/POS (printer Windows atau LAN) dan ke PDF
- Pratinjau dan cetak ulang struk
- Log audit

Belum ada: stok, multi-satuan, kasbon, shift, retur, laporan, dan katalog
barang. Lihat [rencana tahap](docs/brief/12-rencana-tahap.md).

## Belum diuji

- Printer struk fisik, termasuk pengiriman lewat spooler Windows yang berhasil.
  Jalur LAN baru diuji dengan printer tiruan.
- Laci uang (belum didukung)
- Scanner barcode fisik
- PC dengan RAM 4 GB
- Cabut listrik saat menyimpan. Yang sudah diuji: proses dimatikan paksa.
- Pemasangan dan pencopotan installer, termasuk di Windows bersih

## Tombol

| Tombol | Fungsi |
|---|---|
| Enter | Tambah barang, bayar, atau nota baru |
| F2 | Cari barang |
| F3 | Ubah jumlah |
| F9 | Cetak ulang nota terakhir |
| F12 | Bayar |
| Ctrl+Z | Batalkan penambahan terakhir |
| Del | Hapus baris terpilih |
| Esc | Tutup dialog, atau kosongkan nota |
| Ctrl+S | Simpan struk sebagai PDF |
| Ctrl+P | Produk |
| Ctrl+, | Pengaturan |
| Ctrl+L | Keluar ke layar login |

Di kolom uang dan harga, angka yang tampak seperti barcode ditolak. Bila
angkanya memang sebesar itu, pakai titik, contoh `10.000.000`.

## Data

Data toko ada di `%LOCALAPPDATA%\TokariPOS\tokari.db`. Uninstall tidak
menghapusnya. Struk PDF disimpan di `Documents\Tokari\struk`, dan catatan galat
di `%LOCALAPPDATA%\TokariPOS\log`. Belum ada backup
otomatis: salin file itu sendiri saat aplikasi ditutup.

## Menjalankan dari kode sumber

Butuh Windows 10/11, Rust stable, dan Visual Studio Build Tools (C++).

```powershell
cargo test --workspace
cargo run -p tokari-desktop
```

Untuk mencoba tanpa menyentuh data asli, arahkan `TOKARI_DATA_DIR` ke folder
lain. Uji beban dijalankan terpisah:

```powershell
cargo test --release -p tokari-data --test load -- --ignored
```

Membuat installer (butuh Inno Setup 6):

```powershell
cargo build --release -p tokari-desktop
ISCC.exe installer\tokari.iss
```

## Dokumen

- [Brief](docs/brief/README.md)
- [Rancangan 0.1.0](docs/superpowers/specs/2026-12-27-tokari-0.1.0-design.md)
- [Catatan perubahan](CHANGELOG.md)

## Lisensi

AGPL-3.0-only. Tampilan dibuat dengan [Slint](https://slint.dev) lewat jalur
GPL-3.0. Huruf pada struk PDF: JetBrains Mono (SIL Open Font License 1.1).
