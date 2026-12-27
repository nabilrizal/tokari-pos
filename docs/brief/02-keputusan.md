# Keputusan

[Daftar isi](README.md)

## Sudah Anda putuskan

| Keputusan | Akibatnya |
|---|---|
| Open source di GitHub | Lisensi berbayar, aktivasi, dan paket beli putus dihapus |
| Semua dalam satu paket | Windows Service terpisah dihapus; database dan logika berjalan di dalam aplikasi |
| Proyek dipakai untuk CV | Kode, uji, dokumentasi, dan rilis ikut menjadi hasil kerja |
| UI native, bukan web view | Tauri dan Electron tidak dipakai |
| Mendukung printer, uji fisik menyusul | Cetak diuji lewat printer virtual dulu |
| Bisa membuat PDF | PDF masuk sejak `0.1.0` |

## Keputusan teknis

Disetujui pada 27 Desember 2026.

| # | Keputusan | Alasan |
|---|---|---|
| K-1 | Rust + Slint + SQLite | Native, satu file `.exe`, dan sesuai keinginan memakai Rust |
| K-2 | Lisensi kode AGPL-3.0 | Versi modifikasi tetap terbuka, dan cocok dengan jalur GPLv3 milik Slint. Lihat [lisensi](14-open-source-dan-portofolio.md#lisensi) |
| K-3 | Lisensi katalog ODbL-1.0 | Lebih mudah memenuhi syarat Open Food Facts |
| K-4 | Satu saldo stok dalam satuan terkecil | Menjual pcs dari stok dus tidak butuh langkah "buka kemasan" |
| K-5 | Uang memakai satuan terkecil mata uang, plus kode mata uang | Siap untuk negara lain |
| K-6 | Modal rata-rata disimpan sebagai bilangan bulat berskala | Tipe `NUMERIC` di SQLite bisa menyimpan pecahan sebagai floating point |
| K-7 | Installer memakai Inno Setup | Satu file, offline, dan umum dipakai |
| K-8 | M2 boleh dimulai bersamaan dengan kunjungan toko (M0) | Fondasi scan, simpan, cetak dibutuhkan toko mana pun |

## Masih terbuka

| # | Pertanyaan | Batas waktu |
|---|---|---|
| 1 | Nama Tokari aman dipakai? | Sebelum repositori dipublikasikan |
| 2 | Membuat baru atau berkontribusi ke proyek yang ada? | Sebelum M2 selesai |
| 3 | Toko mana yang menjadi pilot? | Sebelum M4 |
| 4 | Sumber data katalog awal? [Contoh acuan](05-katalog-produk.md#contoh-acuan-api-product-indonesia) sudah ada, tetapi datanya belum berizin | Sebelum M6 |
| 5 | Merek printer dan scanner untuk uji? | Sebelum M8 |
| 6 | Penyedia QRIS dinamis? | Sebelum M11 |

**Tentang nama:** pencarian GitHub pada 27 Desember 2026 menemukan beberapa repositori kecil bernama Tokari, antara lain situs e-commerce. Tidak ada aplikasi kasir di hasil teratas. Domain, DJKI, dan WIPO belum dicek. Ada nama yang mirip, yaitu Tokkoo dan TokoPOS.

## Yang berubah dari brief lama

| Bagian | Dulu | Sekarang |
|---|---|---|
| Bahasa dan UI | C#, .NET, WPF | Rust, Slint |
| Susunan | Aplikasi + layanan lokal ASP.NET Core | Satu aplikasi; mode server menyusul di M10 |
| Nama kode | `Kasir.*` dan `Tokari.*` tercampur | `tokari-*` |
| Pendapatan | Beli putus dan langganan | Gratis; donasi, jasa pasang, dan cloud opsional |
| Lisensi aplikasi (INS-08, INS-09) | Aktivasi offline | Dihapus |
| Tanda tangan installer | Beli sertifikat | Ajukan ke SignPath Foundation setelah ada rilis |
| PDF | Hanya ekspor laporan | Struk, laporan, faktur, dan label |
| Buka kemasan otomatis (D6, U7) | Dus dipecah oleh sistem | Satu saldo, tampil sebagai "2 dus 5 pcs" |

Beberapa prioritas di brief lama saling bertentangan. Hasil penyelesaiannya:

| Fitur | Pertentangan | Hasil |
|---|---|---|
| Alias nama | KSR-02 P0, D20 P1 | P0 |
| Grosir campur varian | PRD-04 P0, D16 P1 | P1 |
| Opname cicilan | STK-06 P0, D11 P1 | P1 |
| Harga dari jadwal promo | KSR-08 P0, PRM-02 P1 | P1 |
| Editor template label | PRD-14 P0, tetapi pertama dipangkas di rencana | Template siap pakai P0, editor P1 |
| Bonus supplier dalam modal | PBL-03 P0, D22 P1 | P0 |
