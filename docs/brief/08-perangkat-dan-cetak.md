# Perangkat dan cetak

[Daftar isi](README.md)

## Alur cetak

```text
Nota tersimpan
   └─► Isi struk (satu sumber)
          ├─► Pratinjau di layar
          ├─► ESC/POS ─► printer termal 58/80 mm
          └─► PDF ─────► simpan, kirim, atau cetak di printer biasa
```

Isi struk disusun sekali, lalu diubah ke tiap bentuk. Angka di layar, kertas, dan PDF selalu sama.

## Printer termal

| Koneksi | Cara | Tahap |
|---|---|---|
| USB lewat driver Windows | Kirim data mentah (RAW) ke spooler | M2 |
| LAN | TCP, umumnya port 9100 | M2 |
| Bluetooth atau serial | Port COM | M4 |

- Memakai perintah ESC/POS umum, bukan perintah khusus satu merek.
- Profil printer mengatur lebar kertas, jumlah karakter, pemotong kertas, dan laci.
- Mode teks sederhana tersedia untuk printer murah yang tidak mendukung semua perintah.
- Laci kasir dibuka lewat printer.

**Driver tidak ikut di installer.** Printer USB biasanya butuh driver dari pabriknya, dan lisensi driver itu bukan milik Tokari. Wizard akan membantu memilih printer yang sudah terpasang di Windows.

## Uji tanpa printer fisik

Anda belum memilih printer, jadi dukungan dibuktikan bertahap:

| Tahap | Cara uji | Yang boleh diklaim |
|---|---|---|
| M2 | Bandingkan byte ESC/POS dengan contoh yang benar, kirim ke printer LAN tiruan, periksa PDF | "Mendukung ESC/POS, belum diuji di printer fisik" |
| M4 | Satu printer 58 mm dan satu 80 mm | Nama tipe yang sudah diuji |
| Sebelum 1.0 | Minimal 5 printer dan 3 scanner | Daftar perangkat resmi |

Tulis status ini apa adanya di README GitHub.

## PDF

| Dokumen | Ukuran | P |
|---|---|---|
| Struk | 58 mm atau 80 mm, panjang mengikuti isi | P0 |
| Laporan dan tutup kas | A4 | P0 |
| Label rak dan barcode | A4 berisi banyak label | P0 |
| Faktur dan surat jalan | A4 | P1 |

- PDF dibuat di dalam aplikasi, tanpa Microsoft Print to PDF atau internet.
- Font ikut di dalam paket supaya hasilnya sama di semua PC. Lisensi font harus mengizinkan distribusi ulang.
- Untuk mencetak di kertas A4, PDF dibuka di aplikasi PDF milik pengguna. Cetak A4 langsung dari Tokari menyusul bila dibutuhkan.

## Perangkat lain

| Perangkat | Kebutuhan | P |
|---|---|---|
| Scanner barcode | Mode keyboard (HID) dan serial/COM | P0 |
| Laci kasir | Dipicu lewat printer | P0 |
| Printer label | ZPL, TSPL, EPL, dan driver Windows | P1 |
| Scanner 2D | QR dan GS1 DataMatrix | P1 |
| Timbangan | Serial/USB dan barcode timbangan | P1 |
| Layar kedua | Monitor HDMI atau VFD | P1 |
| Printer dot matrix | Faktur dan surat jalan | P1 |
| EDC | Integrasi langsung | P2 |

Perangkat yang terputus disambungkan ulang otomatis tanpa me-restart aplikasi.

**Barcode 2D:** GS1 Sunrise 2027 menargetkan semua kasir mampu membaca GTIN dari barcode 1D dan 2D pada akhir 2027. Ini bukan kewajiban hukum. Parser GS1 dikerjakan di M11 karena juga membuka peringatan kedaluwarsa otomatis.

## Spesifikasi PC

| | Minimum | Disarankan |
|---|---|---|
| OS | Windows 10 22H2 64-bit | Windows 11 64-bit |
| RAM | 4 GB | 8 GB |
| Penyimpanan | SSD, sisa 10 GB | SSD 256 GB + drive backup |
| Layar | 1366×768 | 1920×1080 atau layar sentuh |
| Listrik | UPS kecil | UPS untuk PC, printer, dan router |

**Windows 10:** dukungan resminya selesai pada 14 Oktober 2025. ESU konsumen diperpanjang sampai 12 Oktober 2027, dengan pengecualian untuk sebagian perangkat dan akun. Tokari tetap mendukungnya dan menampilkan peringatan.
