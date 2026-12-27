# Aturan bisnis

[Daftar isi](README.md)

Setiap aturan di sini harus punya uji otomatis.

## Uang dan jumlah

1. **Uang** disimpan sebagai bilangan bulat dalam satuan terkecil mata uang. Untuk Rupiah, Tokari memakai 1 = Rp1. Jumlah desimal menjadi pengaturan per mata uang.
2. **Qty** disimpan dalam satuan terkecil dengan 3 desimal, sebagai bilangan bulat per seribu (`qty_milli`).
3. **Modal rata-rata** disimpan sebagai bilangan bulat berskala 1/10.000 (`unit_cost_e4`).
4. **Floating point** tidak dipakai untuk uang, qty, atau modal, termasuk di kolom database.
5. **Urutan hitung:** harga → promo item → diskon item → promo nota → diskon nota → pajak → pembulatan.
6. **Diskon nota** dibagi proporsional ke baris. Sisa pembagian diberikan dengan aturan tetap supaya jumlahnya selalu cocok.

## Stok multi-satuan

Setiap produk punya satu saldo dalam satuan terkecil. Dus dan renteng adalah kelipatan dari satuan itu.

| Kejadian (1 dus = 40 pcs) | Mutasi | Saldo | Tampilan |
|---|---|---|---|
| Barang masuk 3 dus | +120 | 120 | 3 dus |
| Jual 1 pcs | -1 | 119 | 2 dus 39 pcs |
| Jual 1 dus | -40 | 79 | 1 dus 39 pcs |

Sistem tidak tahu berapa dus yang masih tersegel di rak. Bila toko pilot membutuhkannya, skema perlu diubah, jadi tanyakan hal ini di M0.

## Modal

7. **Metode default** adalah rata-rata bergerak. FIFO opsional, dan metode tidak bisa diganti di tengah periode tanpa proses khusus.
8. **Modal dibekukan** di baris nota saat dijual, sehingga laba lama tidak berubah.
9. **Stok minus** tetap dicatat, lalu modalnya dikoreksi saat barang masuk diinput.

## Nota

10. **Nomor nota** unik per terminal, contoh `K01-261227-0042`.
11. **Nota selesai tidak bisa diedit.** Koreksi lewat void atau retur yang merujuk nota asal.
12. **Retur bonus atau paket** menghitung ulang kelayakan promo.
13. **Tanggal usaha** mengikuti shift, bukan jam 00.00.
14. **Jam mundur** dideteksi, diperingatkan, dan dicatat.
15. **Kegagalan cetak tidak membatalkan penjualan.** Struk masuk antrean cetak ulang.
16. **Pembayaran QRIS idempoten.** Satu nota tidak bisa lunas dua kali.

## Contoh PPN

Harga sudah termasuk pajak Rp11.100:

| Komponen | Nilai |
|---|---|
| Harga jual tanpa PPN | Rp10.000 |
| DPP nilai lain (11/12) | Rp9.166,67 |
| PPN 12% × DPP nilai lain | Rp1.100 |

Tarif disimpan sebagai pengaturan dengan tanggal berlaku. Lihat [regulasi](11-regulasi-indonesia.md).
