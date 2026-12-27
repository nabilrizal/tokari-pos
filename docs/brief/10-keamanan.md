# Keamanan

[Daftar isi](README.md)

## Kebutuhan

| ID | Kebutuhan | P |
|---|---|---|
| KMN-01 | PIN di-hash (Argon2id), dengan jeda setelah beberapa kali gagal | P0 |
| KMN-02 | Log audit hanya-tambah dengan rantai hash, sehingga perubahan terdeteksi | P0 |
| KMN-03 | Database dan backup terenkripsi | P1 |
| KMN-04 | Rahasia (token, kunci API) disimpan lewat Windows DPAPI | P0 |
| KMN-05 | Mode server (M10) memakai TLS dan pemasangan perangkat dengan kode | P1 |
| KMN-06 | Tidak pernah menyimpan nomor kartu, CVV, atau PIN | P0 |
| KMN-07 | 2FA untuk akses cloud pemilik | P1 |
| KMN-08 | Aplikasi berjalan tanpa hak administrator | P0 |
| KMN-09 | Notifikasi ke pemilik untuk void besar atau selisih besar | P1 |

Rantai hash membuat perubahan log **terdeteksi**. Orang yang menguasai PC tetap bisa mengganti seluruh file database, jadi jangan menyebutnya "tidak bisa diubah".

## Modus kecurangan dan penangkalnya

| Modus | Penangkal |
|---|---|
| Item dihapus setelah pembeli membayar | Semua penghapusan dicatat, laporan per kasir |
| Nota ditahan lalu dibatalkan | Transaksi tertahan wajib nol saat tutup shift |
| Retur fiktif | Wajib nota asal atau PIN supervisor |
| Barang mahal discan sebagai barang murah | Konfirmasi harga terbuka, tampilan di layar pelanggan |
| Diskon untuk teman | Batas per peran, laporan pola |
| Laci dibuka tanpa penjualan | Dicatat dengan alasan |
| Jam PC diubah | Deteksi jam mundur |
| Bukti QRIS palsu | Status hanya dari penyedia pembayaran |
| Stiker QRIS ditimpa | QRIS dinamis di layar; stiker yang ditimpa membuat uang pembeli masuk ke rekening penipu |

QRIS dinamis baru ada di M11. Sebelum itu kasir mencocokkan notifikasi dari aplikasi penyedia, dan konfirmasi manualnya tercatat.

## Yang tidak boleh masuk repositori

- Kunci API pembayaran
- Kunci penanda tangan katalog
- Database, harga modal, atau data pelanggan toko pilot

Git tetap menyimpan file yang sudah dihapus. Bila kunci terlanjur masuk, ganti kuncinya.
