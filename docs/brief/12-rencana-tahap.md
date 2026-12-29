# Rencana tahap

[Daftar isi](README.md)

> Urutan rilis sejak 0.6.0 ada di [rencana 0.6.0 sampai 1.0.0](../rencana-1.0.md). Kolom "Rilis" di bawah adalah rencana awal.

Ukuran S, M, dan L bersifat relatif. Setelah M2 selesai, bandingkan waktu nyatanya dengan ukuran itu untuk memperkirakan tahap berikutnya.

## Peta tahap

| Tahap | Isi | Ukuran | Bergantung pada | Rilis |
|---|---|---|---|---|
| M0 | Validasi kebutuhan di toko | S | - | - |
| M1 | Desain dan prototipe Slint | M | - | - |
| **M2** | **Fondasi: scan, simpan, cetak, PDF** | **M** | **M1** | **0.1.0** |
| M3 | Mesin harga, stok, dan uang | L | M2 | 0.2 |
| M4 | Kasir lengkap, shift, retur, kasbon | L | M0, M3 | 0.3 |
| M5 | Produk, pembelian, opname, laporan | L | M3 | 0.4 |
| M6 | Katalog produk dan update | L | M2 | 0.5 |
| M7 | Backup, installer lengkap, wizard | M | M4, M5 | 0.6 |
| M8 | Pilot di toko nyata | M | M6, M7 | 0.9 |
| M9 | Rilis stabil | S | M8 | 1.0.0 |
| M10 | Multi-kasir LAN | L | M9 | - |
| M11 | QRIS dinamis, kedaluwarsa, promo, pajak | L | M9 | - |
| M12 | Cloud dan aplikasi pemilik | L | M10 | - |
| M13 | Perluasan sesuai permintaan | - | M12 | - |

Bila dikerjakan sendirian, urutannya M4, M5, lalu M6.

## M0 - Validasi kebutuhan

- [ ] Amati 5-8 toko saat jam ramai; catat langkah kasir dan hambatannya
- [ ] Tanyakan aplikasi yang dipakai, alasan pindah, dan biaya yang wajar
- [ ] Kumpulkan contoh struk, faktur supplier, dan daftar barang
- [ ] Foto merek printer, scanner, dan spesifikasi PC mereka
- [ ] Tanyakan fitur berdasar "U" di [riset pengguna](03-riset-pengguna.md#fitur-pembeda): benar dibutuhkan atau tidak
- [ ] Cari 3 toko yang bersedia menjadi pilot
- [ ] Tanyakan apakah toko perlu tahu jumlah dus yang masih tersegel
- [ ] Coba [proyek serupa](03-riset-pengguna.md#proyek-serupa) dan catat hasilnya

**Syarat lanjut ke M4:** 3 toko bersedia menjadi pilot dan daftar P0 tidak bertambah lagi

## M1 - Desain dan prototipe

- [x] Prototipe layar jual dan bayar di Slint
- [x] Peta tombol keyboard
- [x] Skema database `0.1.0` dan contoh hitungan tertulis
- [ ] Minta beberapa orang mencoba prototipe tanpa dibantu

**Syarat lanjut:** 4 dari 5 orang menyelesaikan penjualan tanpa dibantu, dan layar terasa ringan di PC RAM 4 GB

## M2 - Versi 0.1.0

Satu alur tipis yang bekerja dari ujung ke ujung.

**Termasuk**

- [x] Repositori publik, CI, dan uji otomatis
- [x] SQLite, migrasi, dan log galat ke file
- [x] Login PIN dan log audit
- [x] Tambah produk sederhana: barcode, nama, harga
- [x] Scan, ubah qty, bayar tunai, dan hitung kembalian
- [x] Simpan nota, lalu cetak struk lewat ESC/POS (USB dan LAN), belum diuji di printer fisik
- [x] Struk PDF dan pratinjau di layar
- [x] Installer sederhana

**Belum termasuk:** multi-satuan, stok, kasbon, shift, laporan, dan katalog. Skemanya sudah menyiapkan multi-satuan.

**Syarat lanjut**

- Berjalan di PC RAM 4 GB
- Proses dimatikan paksa berulang kali saat menyimpan, tidak ada nota selesai yang hilang (lulus uji otomatis)
- Listrik dicabut 20 kali di PC uji, hasilnya sama
- Struk PDF dan ESC/POS memuat angka yang sama (keduanya dari susunan yang sama)
- Terpasang di Windows bersih tanpa mengunduh apa pun

## M3 - Mesin harga, stok, dan uang

- [ ] Tipe data uang dan qty untuk semua hitungan
- [x] Multi-satuan, multi-barcode, dan tampilan dus + pcs (0.8.0)
- [x] Harga eceran, grosir, member, dan bertingkat (0.8.0)
- [x] Diskon item dan nota, pembagian proporsional, pembulatan (0.8.0)
- [x] Buku mutasi stok dan modal rata-rata bergerak (0.4.0, koreksi di 0.9.0)
- [x] Kerangka tarif pajak berdasarkan tanggal berlaku (0.8.0)

**Syarat lanjut:** jumlah mutasi selalu sama dengan saldo pada uji data acak, dan contoh hitungan dari toko cocok

## M4 - Kasir lengkap

- [x] Cari toleran salah ketik, alias, tombol cepat (KSR-02, KSR-10)
- [x] Tahan dan panggil nota, undo, pemulihan nota (KSR-06, 11, 13)
- [x] Barang timbang dan harga terbuka (KSR-09) (0.8.0, barcode timbangan belum)
- [x] Bayar campuran, QRIS statis, catat EDC (BYR-01, 02, 03, 05) (0.6.0)
- [x] Buka dan tutup shift, kas buta, laporan X dan Z (KAS-01, 02, 04, 05) (0.6.0, kategori uang keluar di 0.9.0)
- [x] Retur, tukar, void dengan izin (KSR-16) (0.5.0, tukar di 0.8.0)
- [x] Kasbon, limit, dan cicilan (BYR-07, PLG-01, PLG-02) (0.6.0)
- [ ] Uji printer fisik 58 mm dan 80 mm, laci, dan koneksi COM

**Syarat lanjut:** transaksi 10 barang selesai tanpa mouse, dan 500 scan cepat tanpa ada yang terlewat

## M5 - Produk, pembelian, stok, laporan

- [x] Kelola produk, ubah massal, riwayat harga (0.9.0, ubah massal di 0.10.0, gambar produk ditunda)
- [x] Impor dan ekspor Excel dengan laporan baris gagal (0.3.0, pilihan kolom dan ekspor di 0.10.0)
- [x] Label rak dan barcode sebagai PDF (0.10.0, belum dicoba dengan scanner fisik)
- [x] Barang masuk, diskon bertingkat, bonus, utang supplier (0.4.0 dan 0.9.0)
- [x] Opname, penyesuaian, kartu stok, stok minimum (0.4.0, opname penuh di 0.9.0)
- [x] Laporan P0 (LAP-01 s.d. 06, 11) dan biaya operasional (0.9.0)

**Syarat lanjut:** impor 10.000 produk berhasil, dan setiap angka laporan bisa ditelusuri ke nota

## M6 - Katalog produk

- [ ] Tetapkan sumber data dan dapatkan izin tertulis
- [x] Skema katalog, terpisah dari data toko (0.10.0)
- [x] Alat input untuk kurator dengan validasi digit cek (0.10.0, lewat CSV)
- [x] CatalogBuilder: paket penuh, delta, hash, tanda tangan (0.10.0)
- [x] Pemasangan atomik, rollback, dan update lewat flashdisk (0.10.0)
- [x] Alur barcode asing: isi nama + harga (0.10.0)
- [ ] Isi awal dari barang yang benar-benar dijual toko pilot

**Syarat lanjut**

- 70% barcode di toko pilot dikenali
- 5.000 perubahan katalog tidak mengubah harga, modal, atau stok toko
- Paket yang dimodifikasi ditolak

## M7 - Siap dipasang

- [x] Backup otomatis, tujuan kedua, dan uji pulih (versi sederhana di 0.2.0)
- [x] Restore ke PC lain (0.11.0, dari langkah pertama panduan awal)
- [x] Update aplikasi dengan backup dan rollback (0.11.0)
- [ ] Ajukan tanda tangan digital ke SignPath Foundation
- [x] Wizard awal, uji perangkat, dan panduan offline (0.11.0)

**Syarat lanjut:** orang awam memasang sampai transaksi pertama tanpa bantuan, dan uji U1, U3-U7, U11, serta U12 lulus

## M8 - Pilot

| Langkah | Cara |
|---|---|
| Minggu 1 | Jalan berdampingan dengan cara lama; cocokkan omzet dan kas harian |
| Minggu 2 | Dipakai penuh, cara lama hanya cadangan |
| Minggu 3-4 | Dipakai mandiri; tim hanya merespons laporan |

**Yang diukur:** waktu per transaksi, selisih kas, selisih stok, barcode tidak dikenal, galat, dan pertanyaan yang berulang

**Syarat lanjut**

- 14 hari berturut-turut tanpa kehilangan data
- Tidak ada masalah kritis yang masih terbuka
- Minimal 2 dari 3 toko mau terus memakai

## M9 - Rilis 1.0

- [ ] Bekukan fitur; hanya perbaikan masalah
- [ ] Tinjauan pajak, lisensi data, dan privasi
- [ ] Halaman unduh, panduan, dan video singkat
- [ ] Jalur dukungan dan format laporan masalah
- [ ] Rilis bertahap: 10 toko, lalu 50, lalu umum

## Setelah 1.0

**M10 - Multi-kasir LAN**

- [ ] Mode server di `tokari.exe`
- [ ] Pemasangan kasir tambahan dengan kode
- [ ] Database lokal dan antrean transaksi di tiap kasir
- [ ] Kasir tetap jualan saat server mati

Syarat lanjut: server dimatikan saat 3 kasir aktif, lalu semua nota masuk tepat satu kali setelah server hidup.

**M11 - Pembayaran dan kontrol stok**

- [ ] QRIS dinamis, status otomatis, dan rekonsiliasi MDR
- [ ] Batch, kedaluwarsa, FEFO, dan pembacaan barcode GS1 2D
- [ ] Promo, PO, konsinyasi, dan titipan harian
- [ ] Antrean label rak dan pengawal margin
- [ ] Rekap PPN, ekspor Coretax, dan penghitung omzet

Syarat lanjut: uji QRIS habis waktu tidak menghasilkan bayar ganda.

**M12 - Cloud dan aplikasi pemilik**

- [ ] Sinkronisasi mutasi, bukan saldo
- [ ] Backup cloud terenkripsi
- [ ] Dashboard HP: omzet, laba, selisih, peringatan
- [ ] Kontribusi katalog dengan persetujuan toko

Syarat lanjut: 7 hari offline lalu tersambung, tanpa data ganda atau hilang.

**M13 - Perluasan**

Pilih dari permintaan pengguna aktif: multi-cabang, marketplace, PPOB, saran belanja, atau modul kafe, apotek, dan bengkel. Satu modul per rilis.

## Cara kerja

- Setiap iterasi menghasilkan versi yang bisa dicoba.
- `main` selalu bisa dibangun, dan cabang fitur berumur pendek.
- Keputusan teknis penting dicatat satu halaman di `docs/`.
- Ide baru masuk daftar tunggu.

**Pekerjaan selesai bila**

- [ ] Kriteria terima terpenuhi
- [ ] Ada uji otomatis untuk hitungan uang dan stok
- [ ] Berfungsi offline dan dengan keyboard
- [ ] Tindakan sensitif masuk log audit
- [ ] Migrasi database teruji dari versi sebelumnya
- [ ] Panduan pengguna diperbarui

## Bila harus memangkas sebelum 1.0

Tunda dengan urutan ini: editor template label, member, ubah massal lanjutan, lalu gambar produk.

**Jangan memangkas:** backup, log audit, tutup kas, ekspor data, dan uji cabut listrik.

## Risiko

| Risiko | Tanda awal | Tindakan |
|---|---|---|
| Cakupan membengkak | P0 bertambah setelah M0 | Satu masuk, satu keluar |
| Belajar Rust memperlambat | M1 jauh lebih lama dari perkiraan | Perkecil `0.1.0`, jangan menambah fitur |
| Komponen Slint kurang untuk tabel laporan | Prototipe tabel di M1 terasa berat | Buat tabel sendiri atau laporkan lewat PDF |
| Katalog tidak berizin | Asal data tidak bisa ditunjukkan | Jangan dimasukkan ke paket |
| Katalog cepat usang | Barcode tidak dikenal bertambah | Kontribusi toko dan distributor |
| Database rusak | Pemeriksaan harian gagal | Pulihkan dari backup yang sudah teruji |
| Printer bermasalah | Lebih dari 1 toko pilot gagal cetak | Batasi daftar printer resmi, pakai PDF sementara |
| Aturan pajak berubah | Pengumuman tarif baru | Ubah tarif bertanggal, bukan kode |
| Pengembang tunggal berhalangan | Tidak ada dokumentasi | Catat keputusan dan cara build |
| Toko pilot berhenti | Tidak dipakai 3 hari | Kunjungi, jangan tunggu laporan |

## Pos biaya

| Pos | Sifat | Mulai |
|---|---|---|
| PC uji spesifikasi rendah | Sekali | M2 |
| Printer 58 mm dan 80 mm, scanner, laci | Sekali | M4 |
| Hosting katalog | GitHub Releases dulu | M6 |
| Konsultasi pajak dan hukum | Per kasus | M6, M9 |
| Server cloud | Rutin | M12 |

## Langkah berikutnya

1. Jawab [pertanyaan yang masih terbuka](02-keputusan.md#masih-terbuka).
2. Tulis rancangan rinci `0.1.0`.
3. Pasang Rust (`rustup`) dan Visual Studio Build Tools untuk C++.
4. Buat prototipe layar jual di Slint.
5. Mulai M2.
