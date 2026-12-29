# Catatan perubahan

## 0.11.0 - 2026-12-30

- Panduan awal lima langkah: jenis usaha, toko, uang dan pajak, printer, lalu
  nama dan PIN. Setelah itu halaman Langkah awal menunjukkan apa yang belum
- Latihan jualan di salinan toko. Tidak ada yang masuk laporan, dan struknya
  bertanda LATIHAN
- Saldo awal: kasbon pelanggan, utang supplier, dan stok dari sebelum memakai
  Tokari
- Pembaruan dari dalam aplikasi (Ctrl+O, Pembaruan). Diperiksa hanya bila
  diizinkan, ditolak selama kas terbuka atau ada nota, dan membuat backup dulu.
  Versi lama dikembalikan sendiri bila yang baru tidak mau terbuka
- Panduan di dalam aplikasi dengan F1, tanpa internet
- Tampilan 100% sampai 200% (Ctrl dan + atau -), layar penuh (F11), dan kontras
  tinggi. Jendela paling kecil sekarang 960 x 540
- Ekspor semua data toko ke satu berkas Excel, dan berkas diagnosa tanpa nama
  atau isi data toko
- Printer yang dicabut lalu dipasang di colokan lain langsung dikenali
- Daftar lisensi pustaka ikut terpasang. Lisensi dan celah pustaka diperiksa di
  setiap perubahan
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.10.0 tidak bisa membuka data 0.11.0

## 0.10.0 - 2026-12-29

- Label rak, stiker barcode, dan label promo sebagai PDF A4. Barangnya discan
  satu per satu, diambil per kategori, merek, atau rak, atau yang harganya baru
  berubah. Lembar stiker yang terpakai sebagian bisa dilanjutkan
- Barcode toko untuk barang yang tidak punya barcode
- Ubah massal: naikkan atau turunkan harga, atau pindahkan kategori, merek, dan
  rak banyak barang sekaligus. Hasilnya dilihat dulu, dan bisa dibatalkan
- Katalog barcode: nama, kategori, merek, dan satuan barang yang belum terdaftar
  terisi sendiri saat discan. Isi awalnya baru empat barang
- Paket katalog bertanda tangan, dipasang lewat unduhan atau berkas, dan bisa
  dikembalikan ke versi sebelumnya. Harga dan stok toko tidak tersentuh
- Impor menanyakan kolomnya bila judulnya tidak dikenal, dan sekarang memuat
  satuan besar, kategori, merek, rak, stok minimum, dan nama lain
- Ekspor semua barang ke Excel (Ctrl+E di Produk)
- Barcode 11 angka yang ditulis sebagai teks di Excel tidak lagi diberi angka 0
- Impor mengenali barang yang dulu dimasukkan tanpa barcode, jadi tidak ditambahkan
  dua kali
- Tulisan "Mengimpor" tidak lagi hilang sebelum impornya selesai
- Jumlah di tombol Stok menipis tidak lagi berhenti di 200
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.9.0 tidak bisa membuka data 0.10.0

## 0.9.0 - 2026-12-29

- Menu Toko (Ctrl+O): pembelian, supplier, biaya, opname, dan semua laporan
- Faktur supplier dengan banyak barang: diskon bertingkat seperti `10%+5%`,
  bonus, diskon faktur, PPN, dan ongkir. Semuanya masuk ke modal per barang
- Utang supplier: jatuh tempo, bayar sebagian, dan riwayat. Faktur yang salah
  bisa dikoreksi harganya atau dibatalkan
- Modal yang terlanjur salah bisa diubah dari rincian barang. Laba nota yang
  sudah terjual tidak berubah, selisihnya tampil di laba rugi
- Opname satu rak atau seluruh toko. Penjualan setelah barang dihitung ikut
  diperhitungkan
- Barang rusak, hilang, atau dipakai sendiri dicatat dengan sebabnya
- Kategori, merek, dan rak per barang, riwayat harga beli dan jual, dan aturan
  saat stok kurang: biarkan, beri peringatan, atau tolak
- Biaya toko dengan kategori. Uang keluar dari laci juga memakai kategori itu
- Laporan per jam, hari, bulan, kasir, cara bayar, nota, barang, kategori, dan
  merek; laba rugi; nilai stok; penyesuaian stok; kasbon; utang supplier; dan
  batal, retur, serta buka laci. Enter membuka rincian sampai ke notanya
- Ekspor Excel, PDF A4, dan CSV dari setiap laporan
- Pemeriksaan harian: stok, utang, dan kas dicocokkan dengan catatannya
- Tombol di Laporan tidak lagi terpotong di layar kecil
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.8.0 tidak bisa membuka data 0.9.0

## 0.8.0 - 2026-12-29

- Diskon per barang atau seluruh nota, persen atau rupiah (F5). Di atas batas
  kasir, bawaannya 5%, perlu PIN supervisor, admin, atau pemilik
- Harga khusus per barang: mulai jumlah tertentu, member, grosir, atau satu
  pelanggan. Kasir selalu mendapat harga termurah yang berlaku, dan alasannya
  tampil di barisnya
- Sebanyak apa pun satuan per barang, tiap satuan boleh punya beberapa barcode.
  Nama satuan dasar bisa diganti, misalnya kg. Ctrl+U di layar jual menukar satuan
- Barang timbang dengan jumlah desimal, dan barang yang harganya diketik kasir
- Pembeli di nota (Ctrl+M), untuk harga khusus dan kasbon
- PPN untuk toko PKP, termasuk atau di luar harga, dengan tarif menurut tanggal
- Pembulatan uang tunai ke 100, 500, atau 1.000. QRIS, transfer, dan kartu tidak
  dibulatkan
- Tukar barang: barang yang kembali menjadi pembayaran nota baru
- Retur menghitung diskon dan PPN, jadi yang kembali tidak pernah melebihi yang
  dibayar
- Laporan harian menampilkan diskon dan PPN. Ekspor mendapat kolom `diskon` dan
  `ppn`
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.7.0 tidak bisa membuka data 0.8.0

## 0.7.0 - 2026-12-29

- Banyak pengguna dengan lima peran: pemilik, admin, supervisor, gudang, dan
  kasir. Pengguna lama menjadi pemilik
- Tindakan yang tidak boleh dilakukan kasir bisa disetujui di tempat dengan PIN
  supervisor, admin, atau pemilik. Modal dan laba tidak tampil untuk kasir
- Tahan nota dengan nama lalu panggil lagi (Ctrl+H)
- Nota yang sedang dibuat kembali setelah aplikasi berhenti mendadak
- Ketik `12*` lalu scan untuk 12 barang sekaligus
- Tombol cepat (Ctrl+1 sampai Ctrl+0) dan nama lain per barang. Pencarian tetap
  menemukan barang meski ada huruf yang salah ketik
- Bunyi berbeda untuk scan yang berhasil, barcode yang belum terdaftar, dan
  yang ditolak
- Retur tanpa nota (Ctrl+J), dengan izin dan alasan
- Buka laci uang lewat printer struk (Ctrl+D), tercatat dengan alasannya. Bisa
  juga terbuka sendiri saat menerima tunai
- Serah terima kas antar kasir, dan jumlah selisih per kasir
- Penjualan lewat tengah malam ikut tanggal kas dibuka, sampai 20 jam
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.6.0 tidak bisa membuka data 0.7.0

## 0.6.0 - 2026-12-29

- Cara bayar baru: QRIS statis, transfer, dan kartu lewat mesin EDC, dengan
  nomor referensi. Satu nota bisa dibayar dengan beberapa cara
- Transfer bisa dicatat menunggu, lalu ditandai masuk dari laporan
- Pelanggan (Ctrl+B) dan kasbon: batas per pelanggan, jatuh tempo, umur utang,
  cicilan, dan riwayat. Data pelanggan bisa dihapus setelah kasbonnya lunas
- Retur mengurangi kasbon nota itu dulu. Sisanya kembali tunai atau lewat cara
  bayar asalnya
- Kas: setoran, laporan X tanpa menutup kas, dan rincian per cara bayar. Uang di
  laci hanya menghitung tunai
- Laporan harian menampilkan omzet per cara bayar dan cicilan yang masuk
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.5.0 tidak bisa membuka data 0.6.0

## 0.5.0 - 2026-12-29

- Batalkan seluruh nota di hari yang sama, atau retur sebagian barang kapan
  saja. Keduanya butuh PIN dan alasan, dan nota aslinya tetap tersimpan
- Barang retur masuk stok lagi, atau dicatat rusak dan mengurangi laba
- Cari nota lewat nomornya (F10), termasuk dari hari lain
- Kas (Ctrl+K): modal awal, uang masuk dan keluar, lalu tutup kas dengan
  menghitung uang sebelum melihat jumlah yang seharusnya
- Pengaturan untuk mewajibkan buka kas sebelum berjualan
- Omzet, laba, barang terjual, dan ekspor CSV dikurangi pembatalan dan retur.
  Ekspor mendapat kolom `jenis` dan `alasan`
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.4.1 tidak bisa membuka data 0.5.0

## 0.4.1 - 2026-12-29

- Jenis printer baru: Printer biasa (A4). Struk dicetak dengan ukuran asli di
  pojok kiri atas kertas
- Tokari memeriksa apakah Windows benar-benar mencetak struk, dan memberi
  peringatan bila gagal, kertas habis, atau printer mati. Dulu cukup sampai di
  antrean Windows lalu dianggap berhasil. Printer LAN tidak bisa diperiksa
- Versi 0.4.0 tidak bisa membaca pengaturan Printer biasa (A4)

## 0.4.0 - 2026-12-28

- Satuan besar per barang, misalnya dus isi 40, dengan harga dan barcode sendiri
- Stok: barang masuk, hitung stok, kartu stok, stok minimum, dan daftar stok
  menipis. Barang yang belum pernah dihitung tidak dipantau
- Barang tetap bisa dijual saat stok tercatat habis; barisnya ditandai dan stok
  menjadi minus
- Modal rata-rata dari harga beli, dan laba kotor di laporan harian. Penjualan
  yang modalnya belum diisi disebutkan terpisah
- Ekspor laporan memuat satuan, modal, dan laba
- Impor menerima kolom `stok` dan `modal` untuk barang baru
- Barang yang dulu disimpan tanpa barcode tidak lagi menjadi ganda saat berkas
  impor memuat barcodenya
- Data toko diubah ke bentuk baru saat pertama dibuka, setelah disalin dulu.
  Versi 0.3.0 tidak bisa membuka data 0.4.0

## 0.3.0 - 2026-12-28

- Laporan harian (Ctrl+R): omzet, jumlah nota, barang terlaris, dan daftar nota
  yang bisa dibuka, dicetak ulang, atau disimpan sebagai PDF
- Ekspor laporan sebagai CSV yang langsung terbuka di Excel
- Impor barang dari Excel atau CSV (Ctrl+I di layar Produk), dengan pratinjau,
  daftar baris gagal, dan backup otomatis sebelum menyimpan
- Templat Excel untuk daftar barang

## 0.2.1 - 2026-12-27

Perbaikan backup dari peninjauan 0.2.0.

- Jam PC yang mundur tidak lagi menghapus backup baru
- Salinan ke folder yang gagal tetap diperingatkan setelah aplikasi dibuka ulang,
  dan saat ditutup; memilih folder langsung membuat salinan
- Jendela tetap terbuka selama backup penutupan
- Backup berkala tetap jalan di toko yang ramai
- Berkas milik PC lain di flashdisk yang sama tidak dihapus; flashdisk lain
  dengan huruf sama tidak ditulisi
- Disimpan satu backup per hari, bukan hanya 14 berkas terakhir
- Restore tetap bisa saat data sekarang rusak, termasuk dari layar galat
- Konfirmasi restore menyebut jumlah nota yang akan hilang
- Peringatan bila folder ada di disk yang sama, walau beda partisi
- Tombol buka folder backup
- "Backup selesai" tidak lagi muncul bila salinan gagal di disk penuh
- Klik dua kali pada tombol tutup tidak menyembunyikan peringatan backup

## 0.2.0 - 2026-12-27

- Backup otomatis di PC saat aplikasi ditutup dan tiap 4 jam, 14 terbaru
- Folder backup tambahan pilihan pengguna, misalnya di flashdisk atau disk lain
- Pulihkan dari backup, di Pengaturan atau saat pengaturan awal di PC baru
- Tiap backup diperiksa setelah ditulis; data sekarang dicadangkan sebelum pulih
- Produk baru tidak tersimpan dua kali karena Enter ganda
- Printer Windows tersimpan yang sudah dilepas diberi peringatan, tidak diganti diam-diam
- Panah yang ditekan cepat dihitung semua
- Sisa ketikan di kotak scan dibuang saat keluar
- Pintasan Ctrl bekerja saat Caps Lock menyala
- Menutup aplikasi menunggu struk yang sedang dikirim
- Penomoran nota tidak lagi melambat seiring jumlah nota
- Bila proses latar crash, kasir melihat pesan dan lokasi catatannya

## 0.1.1 - 2026-12-27

- Tambah cepat: harga yang ditolak diblok, sehingga scan berikutnya menggantinya
- Layar bayar tidak lagi menampilkan kembalian untuk angka yang ditolak
- Ikon aplikasi dan installer

## 0.1.0 - 2026-12-27

Versi pertama, pre-release.

- Pengaturan awal toko dan login PIN, dengan kode pemulihan
- Produk sederhana: nama, harga, barcode
- Penjualan tunai dengan scan atau pencarian, seluruhnya bisa lewat keyboard
- Struk ke printer ESC/POS (printer Windows atau LAN) dan ke file PDF
- Cetak ulang dengan tanda SALINAN
- Log audit berantai
- Installer per pengguna, tanpa hak administrator
