# Rencana 0.6.0 sampai 1.0.0

Disusun 29 Desember 2026, setelah rilis 0.5.0. Kode seperti KSR-06 merujuk ke
[kebutuhan fitur](brief/04-kebutuhan-fitur.md).

## Ringkasan

| Versi | Tema | Hasil bagi toko |
|---|---|---|
| 0.6.0 | Pembayaran dan kasbon | Menerima QRIS, transfer, kartu, dan utang pelanggan |
| 0.7.0 | Kasir dan hak akses | Dipakai beberapa orang, nota bisa ditahan dan tidak hilang saat mati listrik |
| 0.8.0 | Harga dan diskon | Grosir, diskon, banyak satuan, barang timbang, dan PPN |
| 0.9.0 | Pembelian dan laporan | Utang supplier, opname, biaya, dan laba rugi bulanan |
| 0.10.0 | Produk, label, dan katalog | Label rak, ubah harga massal, dan barcode yang langsung dikenali |
| 0.11.0 | Siap dipasang | Orang awam bisa memasang, memperbarui, dan memulihkan sendiri |
| 1.0.0-rc | Pilot | Terbukti di toko sungguhan |
| 1.0.0 | Stabil | Rilis umum |

Setelah 0.9.0 nomornya menjadi 0.10.0, bukan 1.0.0. Nomor 1.0.0 disimpan untuk
versi yang sudah lulus pilot.

**Alasan urutannya**

- Pembayaran lebih dulu, karena retur, kas, dan laporan bergantung padanya.
- Hak akses sebelum diskon, karena batas diskon ditentukan per peran.
- Harga sebelum pembelian, karena saran harga jual membutuhkan mesin harga.
- Katalog setelah bentuk data produk tidak berubah lagi.

## Berlaku di setiap versi

1. Rancangan singkat di `docs/superpowers/specs/`, lalu tes, lalu kode.
2. Paling banyak satu perubahan skema, diuji dari semua skema sebelumnya, dan
   data disalin sebelum diubah.
3. Semua alur bisa dijalankan dari keyboard, dan muat di jendela 1000 x 600.
4. Tindakan sensitif masuk log audit.
5. Uji beban diulang. Batas: scan 100 ms dan simpan nota 300 ms pada 100.000
   barang.
6. Aplikasi rilis dicoba di salinan data uji, lalu installer diuji dengan
   pasang, timpa versi lama, dan copot.
7. README, catatan perubahan, dan daftar keterbatasan diperbarui sebelum rilis.

## 0.6.0 - Pembayaran dan kasbon

**Isi**

- Cara bayar: tunai, QRIS statis, transfer, dan kartu lewat mesin EDC, dengan
  nomor referensi (BYR-03, 05, 06)
- Bayar campuran dalam satu nota (BYR-02)
- Transfer berstatus menunggu sampai kasir menandainya sudah masuk
- Pelanggan: nama wajib, nomor HP boleh kosong, dan data pribadinya bisa
  dihapus (PLG-01, 07)
- Kasbon dengan limit dan jatuh tempo, kartu piutang, cicilan, dan umur piutang
  (BYR-07, PLG-02, 04)
- Uang kembali mengikuti cara bayar asal; retur nota kasbon mengurangi utangnya
  dulu (BYR-12)
- Kas: penjualan per cara bayar, laporan sementara (X), dan setoran di tengah
  sesi (KAS-03, 05)

**Keputusan rancangan**

- Tabel `payment` menampung beberapa baris per nota. Hanya bagian tunai yang
  dihitung di laci.
- Omzet dan laba dicatat saat barang terjual, termasuk yang belum dibayar.
  Cicilan kasbon menambah uang, bukan omzet.
- Kelebihan bayar hanya menjadi kembalian dari bagian tunai.
- Kasbon di atas limit ditolak. Setelah 0.7.0, pemilik bisa mengizinkan dengan PIN.
- Tidak ada biaya tambahan untuk QRIS, karena dilarang Bank Indonesia.
- Nomor kartu tidak pernah diminta atau disimpan.

**Selesai bila**

- Jumlah pembayaran selalu sama dengan total nota, pada data acak
- Sisa utang selalu sama dengan jumlah mutasinya, pada data acak
- Nota lama terbaca sebagai tunai, dan uang kas lama tidak berubah

**Tidak termasuk:** QRIS dinamis dan pengingat WhatsApp.

## 0.7.0 - Kasir dan hak akses

**Isi**

- Banyak pengguna dengan peran pemilik, admin, supervisor, gudang, dan kasir,
  sesuai [tabel hak akses](brief/04-kebutuhan-fitur.md#hak-akses)
- Persetujuan di tempat: kasir meminta, supervisor atau pemilik mengetik PIN
- Harga modal dan laba tersembunyi dari kasir
- Tahan dan panggil nota, minimal 20, dengan nama atau catatan (KSR-06)
- Nota yang sedang dibuat pulih setelah listrik padam (KSR-13)
- `12*` lalu scan, tombol cepat untuk barang tanpa barcode, alias, dan pencarian
  yang tahan salah ketik (KSR-02, 03, 10)
- Bunyi berbeda untuk berhasil, tidak dikenal, dan ditolak (KSR-12)
- Retur tanpa nota dengan izin supervisor (sebagian KSR-16)
- Buka laci lewat printer struk, tercatat dengan alasan
- Serah terima kas dan riwayat selisih per kasir (KAS-06, 08)
- Tanggal usaha mengikuti sesi kas, untuk toko yang buka lewat tengah malam

**Keputusan rancangan**

- Izin diperiksa di `tokari-core`, bukan hanya disembunyikan di layar.
- Pengguna lama menjadi pemilik. Pemilik terakhir tidak bisa dinonaktifkan.
- Nota berjalan disimpan ke database tiap kali berubah.
- Kas tidak bisa ditutup selama masih ada nota yang ditahan.
- Tanpa sesi kas, tanggal usaha tetap tanggal kalender.

**Selesai bila**

- Tiap baris tabel hak akses punya tes, untuk yang boleh dan yang ditolak
- Proses dimatikan paksa saat menyusun nota, lalu nota kembali persis
- 500 scan beruntun tanpa ada yang terlewat (U13)

## 0.8.0 - Harga dan diskon

**Isi**

- Diskon per barang dan per nota, persen atau rupiah, dengan batas per peran
  (KSR-07)
- Harga grosir, bertingkat menurut jumlah, member, dan khusus pelanggan
  (KSR-08, PRD-03, 04)
- Lebih dari dua satuan dan banyak barcode per produk; ganti satuan di baris
  nota (KSR-04, PRD-01, 02)
- Barang timbang dengan jumlah desimal, dan barang harga terbuka (KSR-09)
- Pembulatan tunai sebagai baris tersendiri (BYR-09)
- PPN: status PKP, harga termasuk atau belum termasuk pajak, barang bebas PPN,
  dan tarif dengan tanggal berlaku (PRD-19)
- Tukar barang dalam satu nota (KSR-16)

**Keputusan rancangan**

- Urutan hitung mengikuti [aturan bisnis nomor 5](brief/06-aturan-bisnis.md#uang-dan-jumlah).
- Diskon nota dibagi ke baris saat disimpan, tanpa sisa pembulatan.
- Tiap baris menyimpan harga asal, potongan, pajak, dan alasan harganya, supaya
  nota lama bisa dijelaskan.
- Bila beberapa harga cocok, dipakai yang terendah.
- Toko yang bukan PKP tidak menampilkan PPN di struk.

**Selesai bila**

- Jumlah baris selalu sama dengan total nota, pada data acak
- Retur sebagian dari nota berdiskon bernilai proporsional (U9), dan seluruh
  retur tidak pernah melebihi uang yang dibayar
- Contoh PPN di brief menghasilkan angka yang sama

**Tidak termasuk:** promo berjadwal, beli X gratis Y, dan campur varian.

## 0.9.0 - Pembelian dan laporan

**Isi**

- Supplier, faktur masuk dengan banyak barang, diskon bertingkat, bonus, ongkir,
  dan PPN masukan (PBL-03)
- Utang supplier, jatuh tempo, dan bayar sebagian (PBL-04)
- Koreksi harga beli yang salah, dan modal untuk stok minus (sebagian issue #32)
- Opname penuh dan per rak, penyesuaian dengan alasan, dan aturan stok minus per
  produk (STK-03, 06, 08)
- Kategori, merek, dan rak; riwayat harga beli dan jual (PRD-10, 13)
- Biaya operasional dan kategori uang keluar (KEU-01, KAS-02)
- Laporan per jam, hari, bulan, kasir, dan cara bayar; laba per produk, kategori,
  dan nota; nilai persediaan; void, diskon, retur, dan buka laci; utang piutang;
  laba rugi sederhana (LAP-01 s.d. 07)
- Ekspor Excel, CSV, dan PDF A4, dan tiap angka bisa dibuka sampai ke notanya
  (LAP-11, CTK-04)
- Pemeriksaan harian: saldo stok, utang, dan kas dicocokkan dengan mutasinya (U11)

**Keputusan rancangan**

- Koreksi pembelian menjadi mutasi baru. Laba nota yang sudah terjual tidak
  berubah.
- Bonus dan ongkir masuk ke modal per barang.
- Laporan dihitung dari nota, tidak dari angka ringkasan yang disimpan, selama
  targetnya tercapai.

**Selesai bila**

- Laporan sebulan kurang dari 3 detik pada 5 juta baris penjualan
- Total di setiap laporan cocok satu sama lain untuk periode yang sama
- Opname tetap benar bila ada penjualan di tengahnya

**Tidak termasuk:** PO, konsinyasi, batch, dan kedaluwarsa.

## 0.10.0 - Produk, label, dan katalog

**Isi**

- Label rak dan barcode sebagai PDF A4 dengan template siap pakai (PRD-14, CTK-05)
- Ubah harga dan kategori massal, dengan pratinjau dan pembatalan (PRD-11)
- Ekspor produk, impor dengan pilihan kolom, dan impor satuan besar (PRD-18,
  issue #31)
- Gambar produk dan tombol cepat bergambar
- Katalog: barcode yang belum terdaftar langsung menampilkan nama, kasir tinggal
  mengisi harga (KAT-01)
- Paket katalog penuh dan bertahap, bertanda tangan Ed25519, dipasang lewat
  unduhan atau flashdisk, dan bisa dikembalikan ke versi sebelumnya (KAT-02 s.d.
  06, 08)
- Alat pembuat paket untuk kurator

**Keputusan rancangan**

- Katalog disimpan di berkas database terpisah, jadi pembaruannya tidak bisa
  menyentuh harga dan stok toko.
- Setiap produk katalog wajib mencatat sumbernya. Tanpa sumber, tidak masuk.
- Kunci penanda tangan disimpan pemilik proyek, di luar repositori.
- Tokari hanya memeriksa pembaruan katalog bila pengguna mengizinkan.

**Selesai bila**

- 5.000 perubahan katalog tidak mengubah harga, modal, dan stok (U4)
- Pembaruan yang terputus kembali ke versi lama (U5), dan berkas yang diubah
  ditolak (U6)
- Barcode di label terbaca scanner fisik

**Butuh dari pemilik proyek:** sumber data yang berizin. Bila belum ada, fitur
katalog tetap dirilis dengan daftar kecil buatan sendiri.

## 0.11.0 - Siap dipasang

Tidak ada fitur jual baru di versi ini.

**Isi**

- Panduan awal: jenis usaha, profil toko, pajak, printer, pengguna, lalu
  transaksi latihan yang tidak masuk laporan
- Saldo awal stok, modal, utang, dan piutang
- Pembaruan aplikasi: diperiksa bila diizinkan, tidak berjalan saat kas terbuka,
  membuat backup dulu, dan bisa kembali bila gagal (INS-03, 04, 07)
- Installer dan aplikasi bertanda tangan digital lewat SignPath (INS-02)
- Pemulihan ke PC lain kurang dari 30 menit (U12), dan ekspor data penuh
- Bantuan offline di dalam aplikasi, dan berkas diagnosa tanpa data pelanggan
- Skala teks 100-200% dan kontras tinggi
- Printer yang dicabut lalu dipasang lagi langsung bisa dipakai

**Selesai bila**

- Uji U1, U3 sampai U7, U11, dan U12 lulus
- Issue #9, #10, #11, dan #12 (perangkat fisik, Windows bersih, cabut listrik,
  RAM 4 GB) selesai
- Orang awam memasang sampai transaksi pertama tanpa dibantu
- Peninjauan keamanan dan pemeriksaan lisensi pustaka selesai

## 1.0.0-rc - Pilot

Fitur dibekukan. Hanya perbaikan masalah yang masuk, dirilis sebagai rc.1, rc.2,
dan seterusnya.

| Minggu | Cara |
|---|---|
| 1 | Berdampingan dengan cara lama, omzet dan kas dicocokkan tiap hari |
| 2 | Dipakai penuh, cara lama menjadi cadangan |
| 3-4 | Toko berjalan sendiri |

**Yang dicatat:** waktu per transaksi, selisih kas, selisih stok, barcode yang
tidak dikenal, galat, dan pertanyaan yang berulang.

**Lanjut ke 1.0.0 bila**

- 14 hari berturut-turut tanpa kehilangan data
- Tidak ada masalah kritis atau tinggi yang terbuka
- Minimal 2 dari 3 toko mau terus memakai

## 1.0.0 - Stabil

- Seluruh [checklist rilis 1.0](brief/13-pengujian-dan-rilis.md#checklist-rilis-10) terpenuhi
- PPN, pembulatan, dan kebijakan privasi ditinjau konsultan
- Halaman unduh, panduan, dan video singkat
- Janji kecocokan data: setiap versi 1.x bisa membuka data versi 1.x sebelumnya
- Rilis bertahap: 10 toko, 50 toko, lalu umum

## Butuh pemilik proyek

Hal-hal ini tidak bisa dikerjakan dari kode, dan bisa menahan 1.0.0.

| Hal | Paling lambat | Bila belum ada |
|---|---|---|
| Datang ke 3-5 toko dan tanyakan kebutuhannya | Sebelum 0.8.0 | Aturan harga dibuat dari dugaan |
| Printer struk 58 atau 80 mm dan scanner | Sebelum 0.10.0 | Issue #9 dan #10 tetap terbuka |
| Satu toko mencoba berdampingan | Setelah 0.8.0 | Masalah besar baru terlihat di pilot |
| Sumber data katalog yang berizin | Sebelum 0.10.0 | Katalog hanya berisi daftar kecil |
| Mendaftar ke SignPath | Saat 0.9.0 selesai | Peringatan SmartScreen tetap muncul |
| PC lama RAM 4 GB dan Windows bersih | Sebelum 0.11.0 | Issue #11 dan #12 tetap terbuka |
| Tiga toko pilot | Sebelum 1.0.0-rc | 1.0.0 tertunda |
| Cek nama Tokari (DJKI, domain) | Sebelum 1.0.0-rc | Risiko ganti nama setelah dikenal |
| Konsultan pajak | Sebelum 1.0.0 | PPN dirilis nonaktif |

## Risiko

| Risiko | Tindakan |
|---|---|
| Fitur dibuat tanpa masukan toko | Coba di satu toko setelah 0.8.0, dan ubah urutan bila perlu |
| 0.8.0 mengubah cara hitung yang sudah benar | Hitungan nota lama disimpan sebagai tes dan harus tetap sama |
| 0.9.0 terlalu besar | Pecah menjadi 0.9.0 (pembelian dan opname) dan 0.9.1 (laporan) |
| Pilot menemukan masalah kritis | Kembali ke rc berikutnya, dan hitungan 14 hari diulang |

**Boleh ditunda bila perlu:** gambar produk, harga khusus pelanggan, serah terima
kasir, dan pilihan kolom impor.

**Tidak boleh dipangkas:** backup, log audit, tutup kas, ekspor data, dan uji
cabut listrik.

## Setelah 1.0

Banyak kasir dalam satu jaringan, QRIS dinamis, kedaluwarsa, promo berjadwal, PO,
aplikasi pemilik, dan bahasa Inggris. Rinciannya di
[rencana tahap](brief/12-rencana-tahap.md#setelah-10).
