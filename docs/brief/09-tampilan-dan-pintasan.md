# Tampilan dan pintasan

[Daftar isi](README.md)

## Prinsip

- Maksimal 3 langkah dari scan terakhir sampai struk keluar.
- Satu layar utama tanpa jendela bertumpuk.
- Semua alur jual bisa selesai tanpa mouse.
- Pesan galat menyebut masalah dan tindakan, contoh: "Kertas printer habis. Isi kertas, lalu tekan F9."
- Tombol berbahaya jauh dari tombol yang sering dipakai.
- Tata letak tidak berubah tanpa persetujuan pengguna.

## Sketsa layar kasir

```text
┌─ Tokari POS ──────────────────── Kasir: Admin ─┐
│ Scan / cari: [_______________________________] │
│                                                │
│ Barang               Qty   Harga     Subtotal  │
│ Indomie Goreng        5    3.500       17.500  │
│ Aqua 600ml            2    4.000        8.000  │
│                                                │
│ 2 baris, 7 item              TOTAL  Rp 25.500  │
│ [F2 Cari]  [F3 Qty]  [F12 Bayar]               │
└────────────────────────────────────────────────┘
```

Sketsa ini untuk `0.1.0` dan belum menentukan warna atau gaya visual.

## Pintasan keyboard

| Tombol | Fungsi | Tombol | Fungsi |
|---|---|---|---|
| F1 | Bantuan | F7 | Pelanggan |
| F2 | Cari produk | F8 | Panggil transaksi tertahan |
| F3 | Ubah qty | F9 | Cetak ulang |
| F4 | Ganti satuan | F10 | Retur |
| F5 | Diskon | F12 | Bayar |
| F6 | Tahan transaksi | Ctrl+Z | Batalkan item terakhir |

Tabel ini rancangan awal. Tombol yang berlaku ada di [daftar tombol](../panduan/tombol.md).

## Mode tampilan

| Mode | Untuk | Yang tampil |
|---|---|---|
| Warung | Satu orang, usaha kecil | Jual, stok, kasbon, laba harian |
| Minimarket | Beberapa kasir | Tambah shift, promo, label, peran |
| Grosir | Volume besar | Tambah PO, multi-harga, faktur A4, piutang |

Mode ini mengatur menu yang terlihat. Data dan aturannya sama di semua mode.

## Isi struk

Nama dan alamat toko, nomor nota, waktu, kasir, item, satuan, diskon, pajak (jika PKP), pembulatan, metode bayar, kembalian, dan kebijakan retur. QR struk digital menyusul bersama INT-01.

## Aksesibilitas

- Skala teks 100-200% dan pilihan kontras tinggi
- Informasi tidak bergantung pada warna saja
- Fokus keyboard selalu terlihat
