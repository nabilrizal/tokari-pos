# Identitas dan tujuan

[Daftar isi](README.md)

## Identitas

| Unsur | Isi |
|---|---|
| **Nama** | Tokari POS, disingkat Tokari |
| **Asal nama** | "Toko" + *ṭokarī*, kata Hindi/Urdu untuk keranjang |
| **Slogan** | *Open-source checkout for every shop.* |
| **Jenis** | Aplikasi kasir desktop, offline-first |
| **Platform** | Windows 10 22H2 dan Windows 11, 64-bit |
| **Bahasa tampilan** | Indonesia (default) dan Inggris |
| **Logo (konsep)** | Keranjang anyaman dengan garis barcode |
| **Repositori aplikasi** | `tokari-pos` |
| **Repositori katalog** | `tokari-product-catalog`, dibuat di M6 |
| **Awalan kode** | `tokari-` (contoh: `tokari-domain`) |

## Deskripsi singkat

> **ID:** Tokari POS adalah aplikasi kasir gratis dan open source untuk toko kecil. Tetap bisa jualan tanpa internet, mendukung penjualan per pcs, renteng, dan dus, serta dilengkapi katalog barcode yang bisa diperbarui.
>
> **EN:** Tokari POS is a free, open-source point of sale for small shops. It works fully offline, handles multi-unit products, and comes with an updatable barcode catalog.

Deskripsi ini menggambarkan versi 1.0. README di GitHub harus menyebut fitur yang sudah jadi saja.

## Tujuan

1. **Berguna untuk toko.** Kasir bisa jualan, mencatat stok, dan mencetak struk tanpa internet.
2. **Mudah dipasang.** Satu installer, tanpa memasang database, runtime, atau layanan lain.
3. **Menjadi portofolio.** Kode publik, rapi, teruji, dan punya rilis yang bisa diunduh.
4. **Data milik toko.** Ekspor penuh bisa dilakukan kapan saja.

## Prinsip

- Kecepatan kasir lebih penting daripada jumlah fitur.
- Stok berasal dari catatan mutasi, sehingga setiap selisih bisa ditelusuri.
- Update katalog tidak menyentuh harga jual, modal, atau stok toko.
- Pembayaran QRIS otomatis diverifikasi lewat penyedia, bukan dari layar HP pembeli.
- Aplikasi tidak mengirim data toko tanpa persetujuan.

## Di luar cakupan sebelum 1.0

- Akuntansi lengkap, marketplace, AI, self-checkout, dan modul restoran
- Multi-kasir, cloud, dan aplikasi HP
- Linux dan macOS

## Arah setelahnya

Internasional lewat modul per negara. Karena itu mata uang, pajak, dan bahasa dibuat sebagai pengaturan sejak awal.
