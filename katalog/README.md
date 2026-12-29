# Katalog barcode

`daftar.csv` adalah sumbernya. `terbit/` berisi paket bertanda tangan yang diunduh
Tokari, dan dibuat dari daftar itu dengan alat kurator.

## Aturan isi

- Setiap barang wajib punya `sumber`. Data yang asalnya tidak bisa ditunjukkan tidak
  masuk.
- Barcode harus terlihat di kemasan, atau di halaman yang menampilkannya untuk barang
  dan ukuran yang sama. Bila ada halaman lain yang membantah, barangnya tidak masuk.
- Data Open Food Facts tidak dicampur ke sini karena lisensinya berbeda.
- Daftar ini tidak memuat harga.

Kolom wajib: `gtin`, `nama_baku`, `satuan_jual`, `sumber`, `diperbarui_pada`. Kolom
lain boleh kosong: `nama_pendek_struk`, `merek`, `varian`, `isi_bersih`, `kategori`,
`gtin_induk`, `isi_per_induk`, `status` (`aktif` atau `berhenti`).

Isinya sekarang masih sangat sedikit, sebab belum ada sumber data yang berizin.

## Menerbitkan versi baru

```
cargo run -p tokari-catalog --bin tokari-katalog -- periksa katalog/daftar.csv
cargo run -p tokari-catalog --bin tokari-katalog -- terbit katalog/daftar.csv --versi 2027.1.15 --kunci <berkas kunci> --ke katalog/terbit
```

Perintah kedua membuat paket penuh, paket bertahap dari paling banyak lima versi
sebelumnya, dan `indeks.json`. Unggah semuanya bersamaan, lalu salin paket penuhnya ke
`crates/tokari-catalog/bawaan.katalog` supaya ikut di installer berikutnya.

Kunci penanda tangan **tidak ada di repositori ini** dan tidak boleh masuk ke sini.
Tanpa kunci itu, Tokari yang sudah terpasang menolak paketnya. Kunci dibuat satu kali
dengan `tokari-katalog kunci <berkas>`, dan kunci publiknya ada di
`crates/tokari-catalog/kunci-publik.txt`.
