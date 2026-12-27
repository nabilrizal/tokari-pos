# Katalog produk

[Daftar isi](README.md)

Katalog barcode adalah pembeda utama Tokari. Datanya punya repositori dan lisensi sendiri, dan salinan awalnya ikut di dalam installer.

## Tiga lapis data

| Lapis | Isi | Yang boleh mengubah |
|---|---|---|
| **L0 Katalog pusat** | Barcode, nama baku, merek, isi, satuan, kategori, gambar | Hanya paket update resmi |
| **L1 Penyesuaian toko** | Nama tampilan, kategori lokal, alias | Toko |
| **L2 Data toko** | Harga jual, modal, stok, supplier, rak, produk lokal | Toko |

Layar menampilkan L2, lalu L1, lalu L0. **Update katalog hanya menulis ke L0.**

## Alur saat barcode discan

1. Cari di produk toko (L2). Jika ada, langsung masuk nota.
2. Jika tidak ada, cari di katalog (L0). Jika ada, tampilkan nama dan minta harga jual saja.
3. Jika tidak ada dan online, cari ke server dengan batas waktu sekitar 1,5 detik.
4. Jika tetap tidak ada, buka form cepat: nama + harga. Produk ditandai "perlu dilengkapi".

Langkah 3 baru tersedia setelah ada server katalog (KAT-11, P1).

## Mekanisme update

| ID | Kebutuhan | P |
|---|---|---|
| KAT-01 | Katalog awal ikut di installer sehingga bisa dipakai tanpa internet | P0 |
| KAT-02 | Update bertahap (delta), hanya mengunduh yang berubah | P0 |
| KAT-03 | Update offline lewat file di flashdisk | P0 |
| KAT-04 | Tanda tangan digital dan hash diperiksa sebelum dipasang | P0 |
| KAT-05 | Pemasangan atomik: berhasil semua atau tidak sama sekali | P0 |
| KAT-06 | Rollback ke versi sebelumnya | P0 |
| KAT-07 | Pratinjau: produk baru, berubah, dan berhenti | P1 |
| KAT-08 | Berjalan di latar dan tidak mengganggu transaksi | P0 |
| KAT-09 | Paket per kategori: sembako, kosmetik, ATK, obat bebas | P1 |
| KAT-10 | Paket gambar terpisah dan opsional | P1 |
| KAT-11 | Barcode tidak dikenal bisa dicari online saat ada internet | P1 |
| KAT-12 | Kontribusi produk baru dengan persetujuan toko | P1 |
| KAT-13 | Tombol "data ini salah" | P1 |

**Contoh manifest**

```json
{
  "catalog": "id-retail",
  "from_version": "2026.12.01",
  "to_version": "2026.12.15",
  "schema_version": 3,
  "min_app_version": "1.4.0",
  "added": 1240,
  "changed": 312,
  "discontinued": 45,
  "file": "id-retail_2026.12.01_2026.12.15.delta",
  "sha256": "<hash-file>",
  "signature": "<tanda-tangan-ed25519>"
}
```

Paket diperiksa dengan SHA-256 dan tanda tangan Ed25519. Kunci penanda tangan tidak pernah disimpan di repositori.

## Isi data per produk

`gtin`, `nama_baku`, `nama_pendek_struk` (maks. 32 karakter), `merek`, `varian`, `isi_bersih`, `satuan_isi`, `kategori`, `satuan_jual`, `gtin_induk`, `isi_per_induk`, `status_pajak_saran`, `alias[]`, `gambar_hash`, `nomor_izin_edar`, `status_halal`, `status` (aktif/berhenti), `sumber`, `skor_kepercayaan`, `diperbarui_pada`

Harga tidak ikut sebagai harga jual. Bila disediakan, tampilkan sebagai "harga referensi" beserta wilayah dan tanggalnya.

## Contoh acuan: api-product-indonesia

[ariph007/api-product-indonesia](https://github.com/ariph007/api-product-indonesia) menunjukkan bentuk data paling sederhana yang sudah berguna: barcode, nama, dan satuan. Tokari memakai **bentuknya** sebagai titik awal, dengan penyesuaian ini:

| Kolom di sana | Contoh | Di katalog Tokari |
|---|---|---|
| `barcode` | `089686386219` | `gtin`, dinormalkan menjadi `0089686386219` |
| `name` | BUMBU RACIK TUMIS | `nama_baku`; merek dan isi dipisah ke kolom sendiri |
| `uom` | PCS | `satuan_jual` |
| `price` | 3500 | Tidak dipakai; README-nya menyebut harga itu angka acak |
| - | - | `sumber` dan `diperbarui_pada`, wajib diisi |

Kolom wajib untuk katalog awal: `gtin`, `nama_baku`, `satuan_jual`, `sumber`, `diperbarui_pada`. Kolom lain boleh kosong.

**Datanya belum bisa dipakai.** Hasil pengecekan 27 Desember 2026:

- Repositori hanya berisi kode API (Java). Data 50.600 produknya tidak ikut.
- Alamat API di README tidak bisa dihubungi, dan commit terakhirnya April 2024.
- Tidak ada lisensi, dan asal datanya tidak dijelaskan.
- Jumlahnya mirip paket 50.600+ barcode yang dijual bebas. Kesamaan sumbernya hanya dugaan.

Bila tertarik pada datanya, tanyakan asal dan izinnya ke pemilik repositori lewat issue.

## Sumber data

| Sumber | Fakta | Rekomendasi |
|---|---|---|
| Open Food Facts (OFF) | Dump datanya dibuat setiap malam; ada proyek saudara untuk kosmetik, makanan hewan, dan barang umum | Pakai sebagai sumber terpisah |
| Verified by GS1 | Situs publiknya membatasi 30 kueri GTIN per 24 jam; kueri massal dan API diurus lewat kantor GS1 lokal | Untuk validasi, atau ajukan kerja sama |
| Paket Excel yang dijual bebas | Satu penjual menawarkan 50.600+ barcode; penjual lain mencatat 61.166 entri per Agustus 2021 | Hindari sampai asal-usul dan izinnya jelas; datanya juga sudah tua |
| api-product-indonesia | 50.600 produk menurut README; data tidak disertakan, tanpa lisensi | Pakai bentuk datanya saja sampai ada izin tertulis |
| Data supplier/distributor | Paling akurat untuk kemasan dan isi dus | Prioritas kerja sama |
| Kontribusi toko | Mencakup produk lokal yang tidak ada di sumber global | Mesin pertumbuhan jangka panjang |
| Input tim sendiri | Hak penuh | Mulai dari produk paling laku |

**Urutan pengisian**

1. Daftar barang toko pilot, atas izin pemiliknya
2. Sembako, minuman, mi, rokok, sabun, dan camilan terlaris
3. Data distributor yang bersedia bekerja sama
4. Sumber terbuka, disimpan di file terpisah

Catat asal dan izin setiap sumber. Data yang asalnya tidak bisa ditunjukkan tidak masuk paket.

## Lisensi Open Food Facts

- Lisensi ODbL membawa dua syarat: atribusi dan berbagi serupa (share-alike).
- Panduan cache lokalnya meminta data OFF tidak dicampur dengan data produk dari luar.
- Setiap panggilan API harus membawa User-Agent khusus yang mengenalkan aplikasi.
- Batas baca yang dilaporkan pihak ketiga adalah 15 permintaan produk dan 10 pencarian per menit per IP.

Akibatnya untuk Tokari:

1. Simpan data OFF di file terpisah, `catalog_off.db`.
2. Tampilkan atribusi di halaman Tentang dan detail produk.
3. Ambil dari ekspor massal, bukan memanggil API berulang.
4. Minta tinjauan ahli hukum sebelum data OFF dibagikan bersama aplikasi.

## Kendali mutu

- Validasi digit cek EAN-8, EAN-13, UPC-A, dan GTIN-14.
- Normalisasi UPC-A ke 13 digit dengan awalan nol.
- Tolak kode internal toko (rentang awalan 2) dari kontribusi publik.
- Terbitkan otomatis hanya jika beberapa toko independen mengirim data yang serasi. Selebihnya masuk moderasi.
- Tangani satu barcode untuk beberapa rasa dengan pilihan di layar.
- Kontribusi tidak pernah memuat harga modal, omzet, stok, atau identitas toko.

## Ukuran keberhasilan

| Metrik | Target usulan |
|---|---|
| Barcode dikenal pada hari pertama toko | ≥ 70%, naik ke ≥ 85% |
| Nama produk salah | < 1% dari sampel acak |
| Waktu tambah produk tak dikenal | < 10 detik |
| Update yang mengubah harga atau stok toko | 0 kejadian |
