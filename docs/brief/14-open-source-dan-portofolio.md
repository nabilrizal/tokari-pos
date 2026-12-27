# Open source dan portofolio

[Daftar isi](README.md)

## Lisensi

| Bagian | Lisensi | Status |
|---|---|---|
| Kode aplikasi | AGPL-3.0 | Disetujui 27 Desember 2026 |
| Data katalog | ODbL-1.0 | Disetujui 27 Desember 2026 |

**Kenapa pilihan Slint memengaruhi lisensi**

Slint tersedia dengan tiga lisensi: GPLv3, gratis bersyarat (*royalty-free*), dan komersial.

- Lisensi gratis bersyarat **melarang** pemakaian di sistem *embedded*. FAQ Slint menyebut "a point-of-sale terminal" sebagai contohnya.
- FAQ yang sama mengecualikan aplikasi yang dipasang di komputer umum bersama aplikasi lain. Tokari mungkin masuk kelompok ini, tetapi PC khusus kasir berada di wilayah abu-abu.
- Jalur GPLv3 gratis di semua platform, asalkan produk utuhnya open source.

Tokari memakai **jalur GPLv3**, sehingga pertanyaan itu tidak perlu dijawab. AGPL-3.0 bisa dipakai karena pasal 13 GPLv3 mengizinkan penggabungan dengan kode AGPLv3.

| Bila Anda memilih | Akibatnya |
|---|---|
| **AGPL-3.0** (dipilih) | Versi modifikasi tetap terbuka, termasuk yang dijadikan layanan cloud |
| GPL-3.0 | Sama, tetapi layanan cloud tertutup masih mungkin |
| Apache-2.0 | Kode Anda bebas dipakai, tetapi aplikasi jadinya tetap tunduk pada GPLv3 selama memakai jalur ini |

Semua pilihan membolehkan orang lain menjual aplikasinya. Mengganti lisensi setelah ada banyak kontributor itu sulit, jadi putuskan sebelum menerima kontribusi pertama.

Bagian ini hasil membaca dokumen lisensi, bukan nasihat hukum.

## Isi repositori

```text
tokari-pos/
|- README.md
|- LICENSE                   teks resmi AGPL-3.0
|- CONTRIBUTING.md
|- CODE_OF_CONDUCT.md
|- SECURITY.md               cara melapor celah secara privat
|- CHANGELOG.md
|- .github/workflows/ci.yml
|- .github/ISSUE_TEMPLATE/   bug, fitur, printer
|- docs/brief/
|- crates/  tools/  installer/

tokari-product-catalog/      dibuat di M6
|- data/sembako.csv, minuman.csv, ...
|- SUMBER.md                 asal dan izin tiap sumber
```

Baca [daftar yang tidak boleh masuk repositori](10-keamanan.md#yang-tidak-boleh-masuk-repositori).

## Urutan mulai

1. Cek nama.
2. Buat repositori berisi README, LICENSE, dan brief ini.
3. Wajibkan CI lulus untuk cabang `main`.
4. Kerjakan M2 sampai scan, simpan, dan cetak berjalan.
5. Rilis `0.1.0` di GitHub Releases.
6. Buka 5-10 issue kecil berlabel `good first issue`, lalu umumkan.

Tunda mengundang banyak kontributor sampai langkah 5. Arsitektur yang belum stabil membuat kontribusi mereka terbuang.

## Tanda tangan digital

SignPath Foundation menandatangani proyek open source secara gratis. Syarat yang tertulis per 27 Desember 2026:

- Semua komponen berlisensi open source yang diakui OSI, tanpa lisensi ganda komersial
- Tidak ada komponen tertutup
- Proyek aktif dan **sudah pernah dirilis**
- Fungsinya dijelaskan di halaman unduh

Karena syarat ketiga, pengajuan dilakukan setelah `0.1.0`. Nama penerbit yang tampil adalah SignPath Foundation, bukan Anda. Dokumen syaratnya masih berstatus draf, jadi cek lagi sebelum mengajukan.

## Supaya kuat sebagai portofolio

| Yang dilihat perekrut | Yang disiapkan |
|---|---|
| README dalam 1 menit | GIF alur jual, daftar fitur yang sudah jadi, tombol unduh |
| Kode jalan | Rilis dengan installer dan CI hijau |
| Kualitas | Uji hitungan uang dan stok, uji mati paksa saat menyimpan |
| Cara berpikir | Catatan keputusan teknis satu halaman di `docs/` |
| Konsistensi | CHANGELOG, issue, dan commit yang rapi |

Siapkan README dalam bahasa Inggris dan Indonesia.

**Topik yang perlu bisa Anda jelaskan saat wawancara**

- Kenapa uang tidak memakai floating point
- Bagaimana nota tetap aman saat listrik padam
- Kenapa stok disimpan sebagai mutasi
- Kenapa logika kasir dipisah dari layar
- Kenapa memilih Rust dan Slint, serta kekurangannya

## Templat

Templat ini belum dijalankan. Salin ke lokasinya saat repositori dibuat.

<details>
<summary><b>README.md</b></summary>

````markdown
# Tokari POS

Aplikasi kasir gratis dan open source untuk toko di Indonesia.
Berjalan di Windows, tetap bisa jualan tanpa internet.

> **Status: tahap awal.** Belum siap dipakai untuk toko sungguhan.

## Yang sudah bisa

- (isi hanya fitur yang sudah jadi)

## Rencana

Lihat [rencana tahap](docs/brief/12-rencana-tahap.md).

## Menjalankan dari kode sumber

Butuh Windows 10/11, Rust stable, dan Visual Studio Build Tools (C++).

```powershell
git clone https://github.com/USERNAME/tokari-pos.git
cd tokari-pos
cargo test --workspace
cargo run -p tokari-desktop
```

## Ikut membantu

Tidak harus bisa coding. Kami juga butuh data barcode, uji printer,
panduan, dan cerita dari pemilik toko. Lihat [CONTRIBUTING.md](CONTRIBUTING.md).

## Privasi

Aplikasi tidak mengirim data toko ke mana pun tanpa persetujuan.

## Lisensi

AGPL-3.0. Tampilan dibuat dengan Slint (GPLv3).
````

</details>

<details>
<summary><b>CONTRIBUTING.md</b></summary>

```markdown
# Panduan kontribusi

## Melapor masalah
Sertakan versi aplikasi, versi Windows, merek printer, dan langkah kejadian.
Hapus data pelanggan dari tangkapan layar.
Celah keamanan jangan ditulis di issue; ikuti SECURITY.md.

## Mengirim kode
1. Bicarakan dulu di issue untuk perubahan besar
2. Buat cabang dari `main`
3. Tambahkan uji, wajib untuk hitungan uang dan stok
4. Jalankan `cargo fmt`, `cargo clippy`, dan `cargo test --workspace`
5. Kirim pull request yang fokus pada satu hal
6. Tanda tangani commit dengan `git commit -s` (DCO)

Nama di kode memakai bahasa Inggris.
Teks di layar tersedia dalam bahasa Indonesia dan Inggris.

## Mengirim data produk
- Ambil dari kemasan yang Anda pegang sendiri
- Jangan menyalin dari database berbayar atau aplikasi lain
- Jangan menyertakan harga modal atau data toko
```

</details>

<details>
<summary><b>.github/workflows/ci.yml</b></summary>

```yaml
name: ci
on:
  push:
    branches: [main]
  pull_request:

permissions:
  contents: read

jobs:
  build:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
      - run: rustup toolchain install stable --profile minimal --component rustfmt,clippy
      - run: cargo fmt --all --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo test --workspace
      - run: cargo build --release -p tokari-desktop
```

</details>
