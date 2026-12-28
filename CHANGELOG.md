# Catatan perubahan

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
