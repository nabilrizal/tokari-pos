# Pengujian dan rilis

[Daftar isi](README.md)

## Target performa

Angka ini usulan, bukan standar industri.

| Aspek | Target usulan |
|---|---|
| Scan sampai tampil | < 100 ms pada 100.000 produk |
| Pencarian nama | < 200 ms |
| Simpan transaksi | < 300 ms |
| Mulai mencetak | < 1 detik |
| Buka aplikasi | < 5 detik dengan SSD |
| Pemakaian RAM | < 400 MB |
| Skala | 100.000 produk, 5 juta baris penjualan, 10 kasir per toko |
| Laporan bulanan | < 3 detik |
| Kehilangan data saat listrik padam | 0 transaksi yang sudah selesai |
| Waktu pulih ke PC baru | < 30 menit dari backup |
| Tahan nyala | 30 hari tanpa restart |
| Bahasa | Indonesia (default), Inggris, siap ditambah |
| Aksesibilitas | Skala teks 100–200%, kontras tinggi, tidak bergantung pada warna |
| Pemeliharaan | Log terstruktur, migrasi database otomatis dan teruji |

## Skenario uji utama

| # | Skenario | Lulus bila |
|---|---|---|
| U1 | Cabut listrik 100 kali di titik acak saat transaksi | Tidak ada nota selesai yang hilang, database utuh |
| U2 | Cabut internet 7 hari lalu sambungkan | Semua transaksi tersinkron, tidak ada yang ganda |
| U3 | Cabut kabel printer saat mencetak | Nota tersimpan, struk bisa dicetak ulang |
| U4 | Pasang update katalog 5.000 perubahan | Harga, modal, dan stok toko identik sebelum dan sesudah |
| U5 | Update katalog terputus di tengah | Kembali ke versi lama tanpa kerusakan |
| U6 | File katalog dimodifikasi | Ditolak karena tanda tangan salah |
| U7 | Jual 1 pcs saat stok hanya dus | Saldo berkurang 1 pcs, tampilan dus + pcs dan kartu stok benar |
| U8 | Dua kasir menjual stok terakhir bersamaan | Mengikuti kebijakan stok, mutasi lengkap |
| U9 | Retur sebagian dari nota berdiskon dan promo | Nilai retur proporsional dan benar |
| U10 | QRIS dibayar tepat saat batas waktu habis | Tidak ada pembayaran hilang atau ganda |
| U11 | Jumlah seluruh mutasi vs saldo stok | Selalu sama, diperiksa otomatis setiap malam |
| U12 | Restore ke PC baru | Berhasil dalam target waktu |
| U13 | 500 scan beruntun dengan cepat | Tidak ada scan yang terlewat |
| U14 | Kasir baru tanpa pelatihan | Menyelesaikan 5 transaksi dalam 15 menit pertama |

## Jenis uji

| Jenis | Fokus | Kapan |
|---|---|---|
| Unit | Harga, diskon, pajak, modal | Setiap perubahan |
| Uji data acak | Mutasi sama dengan saldo, pembagian diskon | Setiap perubahan |
| Integrasi | Database, migrasi, alur jual | Setiap perubahan |
| Cetak | Byte ESC/POS dan isi PDF dibandingkan dengan contoh | Setiap perubahan |
| Alur UI | Jual, retur, tutup kas | Sebelum rilis |
| Perangkat | Minimal 5 printer, 3 scanner | Sebelum 1.0 |
| Ketahanan | Cabut listrik, cabut jaringan | M2, M7, M10 |
| Beban | 100.000 produk, 5 juta baris jual | M5, M10 |

## Paket instalasi

**Ikut di installer:** aplikasi, SQLite, font, panduan offline, dan katalog awal (mulai M6).

**Tidak ikut:** driver printer. Alasannya ada di [perangkat dan cetak](08-perangkat-dan-cetak.md#printer-termal).

| ID | Kebutuhan | P |
|---|---|---|
| INS-01 | Installer tunggal, bisa dipasang tanpa internet | P0 |
| INS-02 | Installer dan aplikasi ditandatangani digital | P0 |
| INS-03 | Update tidak pernah berjalan saat shift terbuka | P0 |
| INS-04 | Backup otomatis sebelum update dan rollback bila gagal | P0 |
| INS-05 | Kanal Stabil dan Uji Coba | P1 |
| INS-06 | Catatan perubahan dalam bahasa sederhana | P1 |
| INS-07 | Versi aplikasi, skema database, dan katalog dilacak terpisah | P0 |

INS-08 dan INS-09 dihapus karena Tokari tidak memakai aktivasi lisensi.

**Tanda tangan digital:** sebelum disetujui SignPath, sertakan hash SHA-256 di setiap rilis dan jelaskan peringatan Windows secara jujur. Syaratnya ada di [open source dan portofolio](14-open-source-dan-portofolio.md#tanda-tangan-digital). Bila pengajuan belum disetujui menjelang 1.0, putuskan antara menunda rilis atau membeli sertifikat.

## Onboarding

- **Wizard awal:** jenis usaha → profil toko → pajak → printer → paket katalog → pengguna → transaksi latihan.
- **Migrasi** dari Excel/CSV, dengan laporan baris gagal beserta alasannya.
- **Saldo awal:** stok, modal, utang, dan piutang.
- **Mulai tanpa stok lengkap:** toko langsung jualan, stok dilengkapi sambil jalan.
- **Bantuan offline** di dalam aplikasi.
- **Tombol kirim diagnosa** yang tidak memuat data pelanggan.

## Irama rilis

| Jenis | Isi | Irama |
|---|---|---|
| Perbaikan darurat | Kehilangan data, salah hitung, keamanan | Segera |
| Rilis kecil | Perbaikan bug | Bulanan |
| Rilis fitur | Fitur baru | Per 2-3 bulan |
| Katalog | Produk baru dan koreksi | Dua mingguan |

| Tingkat masalah | Contoh | Tindakan |
|---|---|---|
| Kritis | Tidak bisa jualan, data hilang | Hentikan rilis, kerjakan sekarang |
| Tinggi | Salah hitung, printer umum gagal | Rilis berikutnya |
| Sedang | Ada jalan lain | Dijadwalkan |
| Rendah | Tampilan | Daftar tunggu |

## Checklist rilis 1.0

**Fungsi**

- [ ] Scan, cari, jual, bayar, dan cetak berjalan tanpa internet dan tanpa mouse
- [ ] Multi-satuan benar, termasuk jual pcs dari stok dus
- [ ] Retur, void, dan kasbon benar
- [ ] Tutup kas buta dan laporan Z terkunci
- [ ] Struk, laporan, dan label bisa menjadi PDF
- [ ] Impor dan ekspor Excel berfungsi

**Katalog**

- [ ] Katalog awal terpasang dan asal data tercatat
- [ ] Update delta, update flashdisk, dan rollback teruji
- [ ] Harga dan stok toko terbukti tidak tersentuh update
- [ ] Atribusi dan lisensi sudah ditinjau

**Keandalan**

- [ ] Uji cabut listrik lulus
- [ ] Restore ke PC lain lulus
- [ ] Printer, laci, dan scanner tersambung ulang otomatis

**Keamanan dan hukum**

- [ ] Perubahan pada log audit terdeteksi
- [ ] Tidak ada data kartu yang tersimpan
- [ ] Hitungan PPN dan pembulatan ditinjau konsultan
- [ ] Tidak ada opsi biaya tambahan QRIS
- [ ] Kebijakan privasi tersedia
- [ ] Lisensi semua pustaka dan font tercantum

**Operasional**

- [ ] Installer ditandatangani digital
- [ ] Panduan offline dan video tersedia
- [ ] Jalur dukungan aktif
- [ ] Ekspor data penuh berfungsi
