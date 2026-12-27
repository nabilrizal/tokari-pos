# Brief Tokari POS

Versi 2.0 | 27 Desember 2026

Tokari POS adalah aplikasi kasir desktop Windows yang gratis, open source, dan tetap bisa dipakai jualan tanpa internet. Pengguna memasang satu aplikasi, dan semua yang dibutuhkan sudah ada di dalamnya.

## Ringkasan

| | |
|---|---|
| **Untuk siapa** | Toko kelontong, minimarket kecil, dan grosir di Indonesia |
| **Bentuk** | Satu installer, satu aplikasi native Windows, tanpa web view |
| **Teknologi** | Rust, Slint, SQLite |
| **Cetak** | Printer termal ESC/POS dan PDF |
| **Pembeda** | Katalog barcode terbuka yang bisa diperbarui tanpa mengubah harga dan stok toko |
| **Model** | Open source di GitHub, sekaligus portofolio |
| **Target pertama** | Versi `0.1.0`: scan, bayar tunai, simpan, cetak struk atau PDF |

## Isi folder

| File | Isi | Baca saat |
|---|---|---|
| [01-identitas-dan-tujuan.md](01-identitas-dan-tujuan.md) | Nama, sasaran, batas proyek | Pertama kali |
| [02-keputusan.md](02-keputusan.md) | Yang sudah diputuskan dan yang masih terbuka | Sebelum mulai coding |
| [03-riset-pengguna.md](03-riset-pengguna.md) | Keluhan pengguna, kompetitor, fitur pembeda | Menentukan prioritas |
| [04-kebutuhan-fitur.md](04-kebutuhan-fitur.md) | Semua kebutuhan dengan kode ID | Mengerjakan fitur |
| [05-katalog-produk.md](05-katalog-produk.md) | Katalog barcode dan cara memperbaruinya | Mengerjakan M6 |
| [06-aturan-bisnis.md](06-aturan-bisnis.md) | Aturan uang, stok, dan nota | Menulis hitungan |
| [07-arsitektur-dan-data.md](07-arsitektur-dan-data.md) | Teknologi, struktur kode, skema, backup | Menulis kode |
| [08-perangkat-dan-cetak.md](08-perangkat-dan-cetak.md) | Printer, PDF, scanner, laci | Mengerjakan cetak |
| [09-tampilan-dan-pintasan.md](09-tampilan-dan-pintasan.md) | Layar kasir dan tombol keyboard | Mengerjakan UI |
| [10-keamanan.md](10-keamanan.md) | PIN, log audit, anti-kecurangan | Login dan izin |
| [11-regulasi-indonesia.md](11-regulasi-indonesia.md) | PPN, PPh, QRIS, aturan harga | Pajak dan pembayaran |
| [12-rencana-tahap.md](12-rencana-tahap.md) | Tahap M0 sampai M13 dan risiko | Merencanakan kerja |
| [13-pengujian-dan-rilis.md](13-pengujian-dan-rilis.md) | Target performa, uji, installer, checklist | Sebelum rilis |
| [14-open-source-dan-portofolio.md](14-open-source-dan-portofolio.md) | Lisensi, isi repositori, kontribusi, CV | Menyiapkan GitHub |
| [15-sumber.md](15-sumber.md) | Tautan sumber dan status pengecekannya | Memeriksa klaim |

## Kode prioritas

| Kode | Arti |
|---|---|
| P0 | Wajib ada di versi 1.0 |
| P1 | Menyusul segera setelah 1.0 |
| P2 | Pembeda atau kebutuhan segmen tertentu |
| P3 | Opsional |

P0 berarti wajib untuk **1.0**, bukan untuk `0.1.0`. Isi `0.1.0` ada di [rencana tahap](12-rencana-tahap.md#m2---versi-010).

Brief ini menggantikan dua file `.txt` awal.
