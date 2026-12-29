# Tokari POS

*Open-source checkout for every shop.*

[![CI](https://github.com/nabilrizal/tokari-pos/actions/workflows/ci.yml/badge.svg)](https://github.com/nabilrizal/tokari-pos/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/nabilrizal/tokari-pos?include_prereleases)](https://github.com/nabilrizal/tokari-pos/releases)
[![License: AGPL v3](https://img.shields.io/badge/license-AGPL--3.0--only-blue)](LICENSE)

Aplikasi kasir native untuk Windows yang tetap bisa jualan tanpa internet.
Satu installer berisi semuanya: aplikasi, database, dan pembuat struk. Tidak
perlu server, browser, atau runtime tambahan.

> **Status: pre-release.** Belum pernah dipakai di toko sungguhan dan belum
> diuji dengan printer struk atau scanner fisik. Jangan dipakai untuk uang asli
> tanpa mencobanya dulu.

![Layar jual](docs/screenshots/jual.png)

| Bayar | Selesai |
|---|---|
| ![Layar bayar](docs/screenshots/bayar.png) | ![Kembalian dan pratinjau struk](docs/screenshots/selesai.png) |

| Laporan harian | Impor barang |
|---|---|
| ![Laporan harian](docs/screenshots/laporan.png) | ![Pratinjau impor](docs/screenshots/impor.png) |

| Retur | Tutup kas |
|---|---|
| ![Retur barang](docs/screenshots/retur.png) | ![Hitung uang di laci](docs/screenshots/kas.png) |

| Faktur supplier | Laba rugi |
|---|---|
| ![Faktur supplier](docs/screenshots/pembelian.png) | ![Laba rugi](docs/screenshots/laba-rugi.png) |

| Label rak | Ubah harga massal |
|---|---|
| ![Daftar label](docs/screenshots/label.png) | ![Pratinjau ubah harga](docs/screenshots/ubah-massal.png) |

| Latihan jualan | Panduan (F1) |
|---|---|
| ![Latihan jualan](docs/screenshots/latihan.png) | ![Panduan di aplikasi](docs/screenshots/panduan.png) |

![Kelola produk](docs/screenshots/produk.png)

## Unduh dan pasang

1. Buka [halaman rilis](https://github.com/nabilrizal/tokari-pos/releases) dan
   unduh `tokari-pos-0.11.0-setup.exe`.
2. Jalankan. Pemasangan hanya untuk pengguna Windows Anda, tanpa hak
   administrator.
3. Installer belum ditandatangani secara digital, jadi Windows SmartScreen akan
   memberi peringatan. Cocokkan dulu SHA-256 dengan berkas `SHA256SUMS.txt`:

   ```powershell
   Get-FileHash .\tokari-pos-0.11.0-setup.exe
   ```

4. Saat pertama dibuka, jawab lima pertanyaan singkat, lalu **catat kode
   pemulihan**. Kode itu hanya tampil sekali.
5. Buka **Ctrl+O**, **Langkah awal**, untuk mengisi barang, saldo awal, dan
   mencoba **latihan jualan** yang tidak masuk laporan.

Butuh Windows 10 atau 11 64-bit.

Setelah itu versi baru bisa dipasang dari dalam aplikasi, di **Ctrl+O**,
**Pembaruan**. Tokari membuat backup dulu, dan mengembalikan versi lama kalau
yang baru tidak mau terbuka. Tekan **F1** untuk [panduan](docs/panduan/README.md)
tanpa internet.

## Fitur

- Panduan awal menurut jenis usaha, latihan jualan di salinan toko, dan saldo awal kasbon, utang, serta stok
- Pembaruan dari dalam aplikasi, bertanda tangan, dengan backup dan jalan kembali
- Panduan lengkap di aplikasi (F1)
- Tampilan 100% sampai 200%, layar penuh, dan kontras tinggi
- Ekspor semua data toko ke satu berkas Excel
- Pengaturan awal toko, login PIN, dan kode pemulihan
- Pemilik, admin, supervisor, gudang, dan kasir, dengan izin lewat PIN di tempat
- Tahan nota, dan nota berjalan yang tidak hilang saat aplikasi mati mendadak
- Produk dengan nama, harga, barcode, dan satuan besar (misalnya dus isi 40)
- Stok: barang masuk, hitung stok, kartu stok, dan daftar stok menipis
- Modal rata-rata dan laba kotor harian
- Faktur supplier dengan diskon bertingkat, bonus, PPN, dan ongkir, serta utang dan pembayarannya
- Opname satu rak atau seluruh toko, dan catatan barang rusak atau hilang
- Kategori, merek, rak, dan riwayat harga
- Biaya toko dan laba rugi
- Jual lewat scan atau pencarian, seluruhnya bisa lewat keyboard
- Diskon per barang dan per nota, harga grosir, member, jumlah tertentu, dan per pelanggan
- Banyak satuan dan barcode per barang, barang timbang, dan harga yang diketik kasir
- PPN menurut tanggal berlakunya, dan pembulatan uang tunai
- Tukar barang
- Bayar tunai, QRIS statis, transfer, kartu (mesin EDC), atau campuran
- Pelanggan dan kasbon: batas, jatuh tempo, cicilan, dan riwayat
- Batalkan nota dan retur sebagian barang, dengan PIN dan alasan
- Buka laci uang lewat printer struk, tercatat dengan alasan
- Buka, serah terima, dan tutup kas, uang masuk dan keluar laci, setoran, laporan X, dan selisih saat ditutup
- Struk ke printer ESC/POS (printer Windows atau LAN), 58 mm dan 80 mm
- Struk ke printer biasa, di pojok kertas A4
- Peringatan bila Windows gagal mencetak struk
- Struk PDF, pratinjau, dan cetak ulang bertanda SALINAN
- Log audit berantai (SHA-256)
- Laporan harian dan 15 laporan lain, bisa dibuka sampai ke notanya, dengan ekspor Excel, PDF, dan CSV
- Pemeriksaan harian stok, utang, dan kas terhadap catatannya
- Impor barang dari Excel atau CSV dengan pilihan kolom, dan ekspor semua barang ke Excel
- Label rak, stiker barcode, dan label promo sebagai PDF A4, serta barcode toko untuk barang tanpa barcode
- Ubah harga, kategori, merek, atau rak banyak barang sekaligus, dengan pratinjau dan pembatalan
- Katalog barcode: nama barang baru terisi sendiri saat discan. Isinya baru empat barang
- Backup otomatis, folder tambahan di flashdisk atau disk lain, dan pemulihan
- Penyimpanan nota dalam satu transaksi: tersimpan utuh atau tidak sama sekali

Belum ada: pesanan ke supplier (PO), konsinyasi, kedaluwarsa, promo berjadwal, barcode timbangan, dan gambar produk. Lihat [rencana sampai 1.0](docs/rencana-1.0.md).

## Tombol

| Tombol | Fungsi |
|---|---|
| Enter | Tambah barang, bayar, atau nota baru |
| F2 | Cari barang |
| F3 | Ubah jumlah |
| F5 | Diskon barang terpilih (Ctrl+T: seluruh nota) |
| F9 | Cetak ulang (yang gagal tercetak didahulukan) |
| F10 | Cari nota untuk dibatalkan atau diretur |
| F12 | Bayar |
| F4 sampai F8 | Di layar bayar: tunai sebagian, QRIS, transfer, kartu, kasbon |
| Ctrl+B | Pelanggan dan kasbon (di layar jual) |
| Ctrl+M | Pembeli nota ini (di layar jual) |
| Ctrl+U | Ganti satuan barang terpilih (di layar jual) |
| Ctrl+Z | Batalkan penambahan terakhir |
| `12*` lalu scan | Tambah 12 sekaligus |
| Ctrl+1 sampai Ctrl+0 | Tombol cepat |
| Ctrl+H | Tahan nota, atau panggil yang ditahan bila layar kosong (di layar jual) |
| Ctrl+J | Retur tanpa nota, untuk barang di layar jual |
| Ctrl+D | Buka laci uang |
| Del | Hapus baris terpilih |
| Esc | Tutup dialog, atau kosongkan nota |
| Ctrl+S | Simpan struk sebagai PDF |
| Ctrl+K | Kas (di layar jual) |
| Ctrl+O | Toko: pembelian, supplier, biaya, opname, label, ubah massal, katalog, dan laporan (di layar jual) |
| Ctrl+P | Produk (Ctrl+N: produk baru) |
| Ctrl+D | Rincian barang: kategori, penyesuaian, modal, dan riwayat harga, untuk produk yang sedang dibuka |
| Ctrl+M | Barang masuk, untuk produk yang sedang dibuka |
| Ctrl+H | Hitung stok, untuk produk yang sedang dibuka |
| Ctrl+K | Kartu stok, untuk produk yang sedang dibuka |
| Ctrl+U | Satuan, barcode, dan cara jual, untuk produk yang sedang dibuka |
| Ctrl+G | Harga khusus, untuk produk yang sedang dibuka |
| Ctrl+T | Daftar stok menipis (di layar Produk) |
| Ctrl+I | Impor barang (di layar Produk) |
| Ctrl+E | Ekspor semua barang ke Excel (di layar Produk) |
| Ctrl+R | Laporan harian (panah kiri dan kanan: ganti hari, Ctrl+F: cari nota, Ctrl+E: ekspor) |
| Ctrl+, | Pengaturan |
| F1 | Panduan tentang layar yang sedang dibuka (Ctrl+L di sana: latihan jualan) |
| F11 | Layar penuh |
| Ctrl dan + atau - | Memperbesar atau mengecilkan tampilan |
| Ctrl+L | Keluar ke layar login |

Di kolom uang dan harga, angka yang tampak seperti barcode ditolak. Bila
angkanya memang sebesar itu, pakai titik, contoh `10.000.000`.

## Data Anda

| Isi | Lokasi |
|---|---|
| Database toko | `%LOCALAPPDATA%\TokariPOS\tokari.db` |
| Katalog barcode | `%LOCALAPPDATA%\TokariPOS\katalog.db` |
| Backup otomatis | `%LOCALAPPDATA%\TokariPOS\backup\` |
| Catatan galat | `%LOCALAPPDATA%\TokariPOS\log\` |
| Struk PDF | `Documents\Tokari\struk\` |
| Laporan (Excel, PDF, CSV) | `Documents\Tokari\laporan\` |
| Label (PDF) | `Documents\Tokari\label\` |
| Ekspor barang, templat, dan daftar gagal impor | `Documents\Tokari\` |

Aplikasi tidak mengirim data toko ke mana pun. Satu-satunya sambungan internet
adalah mengunduh versi baru dan pembaruan katalog dari GitHub, dan itu hanya
bila Anda menekan tombolnya atau mengizinkannya. Lihat
[kebijakan privasi](docs/privasi.md). Bila folder `Documents` Anda
disinkronkan (misalnya OneDrive), struk PDF ikut terunggah oleh layanan itu.
Uninstall tidak menghapus database.

## Impor barang

Di layar Produk, pilih **Templat Excel**, isi, lalu tekan **Ctrl+I**. Berkas dari
program lain juga bisa: bila judul kolomnya tidak dikenal, Tokari menanyakan
kolom mana yang berisi nama, harga, dan seterusnya.

![Pilihan kolom](docs/screenshots/impor-kolom.png)

| Kolom | Isi |
|---|---|
| `nama` | Wajib, paling banyak 100 huruf |
| `harga` | Wajib, contoh `3500` atau `Rp 3.500`, paling rendah Rp 100 |
| `barcode` | Boleh kosong. Format kolomnya sebagai teks supaya Excel tidak memotong angkanya |
| `stok` | Boleh kosong. Jumlah pcs yang ada sekarang, hanya untuk barang baru |
| `modal` | Boleh kosong. Harga beli per pcs, hanya untuk barang baru |
| `satuan besar`, `isi`, `harga satuan besar`, `barcode satuan besar` | Boleh kosong, contoh `dus`, `40`, `130000` |
| `kategori`, `merek`, `rak`, `stok minimum`, `alias` | Boleh kosong |

Sebelum disimpan, layar menampilkan berapa barang yang baru, dilewati, dan
gagal, beserta harga yang berubah. Barang yang sudah ada dilewati, kecuali Anda
menekan Ctrl+U untuk memperbaruinya. Stok dan modal barang lama tidak pernah
diubah oleh impor.

**Ctrl+E** menulis semua barang ke Excel dengan kolom yang sama, jadi berkasnya
bisa diubah lalu diimpor lagi.

## Label dan barcode

Tekan **Ctrl+O**, pilih **Label dan barcode**. Scan barangnya satu per satu, atau
tekan **Ctrl+T** untuk mengambil semua barang, satu kategori, merek, atau rak, atau
yang baru dan harganya berubah. Enter mengubah jumlah labelnya.

**Ctrl+S** menyimpan PDF A4 dalam salah satu ukuran:

| Ukuran | Per lembar | Isi |
|---|---|---|
| Rak, 70 x 37 mm | 24 | Nama, harga, barcode, dan rak |
| Barcode, 38 x 21 mm | 65 | Nama, barcode, dan harga kecil |
| Promo, 105 x 74 mm | 8 | Nama dan harga besar, barcode, dan rak |

Lembar stiker yang sudah terpakai sebagian bisa dilanjutkan dengan **Mulai dari
label ke-**. Saat mencetak, pilih ukuran asli atau 100%.

Barang tanpa barcode bisa diberi barcode toko dengan **Ctrl+K**. Nomornya berawalan
29 dan hanya berlaku di toko Anda.

## Ubah massal

Di menu Toko, pilih **Ubah massal**, lalu **Ctrl+N**. Tentukan barangnya, lalu
perubahannya: naik atau turun `5%` atau `500`, atau pindah kategori, merek, atau
rak. Harga baru bisa dibulatkan ke kelipatan 100, 500, atau 1.000. Saat naik
dibulatkan ke atas, saat turun ke bawah.

Tidak ada yang tersimpan sebelum Anda melihat pratinjaunya. Persen berlaku untuk
semua satuan, rupiah hanya untuk satuan dasar. Harga grosir dan harga khusus tidak
ikut berubah. **Ctrl+B** membatalkan perubahan; barang yang sudah diubah lagi
sesudahnya dibiarkan.

## Katalog barcode

Saat barcode yang belum terdaftar discan, namanya terisi dari katalog bila ada, dan
Anda tinggal mengetik harga. Cocokkan namanya dengan barangnya.

**Katalog bawaannya baru berisi empat barang.** Barcode hanya dimasukkan bila
sumbernya bisa ditunjukkan, dan daftar berizin untuk barang Indonesia belum ada.
Cara menambah isinya ada di [panduan kurator](katalog/README.md).

Halaman **Katalog barcode** di menu Toko memeriksa pembaruan (**Ctrl+U**), memasang
paket dari flashdisk (**Ctrl+N**), atau kembali ke versi sebelumnya (**Ctrl+B**).
Pemeriksaan otomatis sekali sehari mati sampai Anda menyalakannya dengan **Ctrl+I**.
Paket yang tanda tangannya tidak cocok ditolak, dan pembaruan tidak pernah mengubah
harga atau stok toko.

## Pengguna dan izin

Tambah pengguna di **Pengaturan**, **Ctrl+U**. Tiap orang masuk dengan PIN
sendiri.

| Peran | Bisa |
|---|---|
| Pemilik | Semuanya |
| Admin | Semuanya, kecuali mengatur pemilik dan admin lain. Modal, laba, pembelian, biaya, dan laporan bila diizinkan pemilik |
| Supervisor | Berjualan, membatalkan, meretur, dan memberi izin kepada kasir. Modal, pembelian, dan biaya bila diizinkan pemilik |
| Gudang | Barang masuk. Hasil hitung stok perlu izin |
| Kasir | Berjualan dan memegang kas |

Saat kasir melakukan yang di luar perannya, misalnya membatalkan nota, layar
meminta PIN orang yang berhak. Ctrl+U memilih orang lain. Log audit mencatat
siapa yang meminta dan siapa yang menyetujui.

## Nota ditahan

**Ctrl+H** menyimpan nota yang sedang dibuat dengan nama, lalu mengosongkan
layar. Tekan lagi di layar kosong untuk memanggilnya. Kas tidak bisa ditutup
selama masih ada nota yang ditahan.

## Stok dan modal

Pilih barang di layar Produk, lalu tekan **Ctrl+M** untuk barang masuk atau
**Ctrl+H** untuk mengisi jumlah yang ada di rak. Sejak itu stoknya berkurang
tiap kali terjual. Barang yang belum pernah diisi tidak dipantau.

Stok yang habis tidak menghalangi penjualan. Barisnya ditandai di layar jual
dan stoknya menjadi minus sampai Anda menghitung ulang. Di **Rincian**
(Ctrl+D, lalu Ctrl+K) aturan ini bisa diubah per barang: biarkan, beri
peringatan, atau tolak.

Harga beli yang tampak keliru, misalnya harga dus untuk satu pcs, harus
dikonfirmasi dengan Ctrl+B. Bila terlanjur salah, ubah modalnya di Rincian
dengan **Ctrl+M**. Barang rusak, hilang, atau dipakai sendiri dicatat di sana
dengan **Ctrl+R**.

Modal dihitung rata-rata tiap kali barang masuk dengan harga beli. Laba kotor
adalah harga jual dikurangi modal saat barang itu terjual, jadi mengisi harga
beli belakangan tidak mengubah laporan yang lama.

## Pembelian dan supplier

Tekan **Ctrl+O**, pilih **Pembelian**, lalu **Ctrl+N**. Isi nama supplier dan
data fakturnya, lalu scan barangnya satu per satu. Diskon bertingkat ditulis
seperti `10%+5%`. Bonus ikut masuk stok. Diskon faktur, ongkir, dan PPN dibagi
ke modal tiap barang. **Ctrl+S** menyimpan faktur; yang belum dibayar menjadi
utang.

Harga yang salah dikoreksi dari fakturnya dengan **Ctrl+K**, dan faktur
dibatalkan dengan **Ctrl+B**. Laba nota yang sudah terjual tidak berubah;
selisihnya tampil sebagai baris tersendiri di laba rugi. Utang dibayar dari
halaman supplier dengan **Ctrl+T**.

Faktur yang belum disimpan hilang bila aplikasi berhenti.

## Opname

Di **Opname stok**, **Ctrl+N** mulai menghitung satu rak atau seluruh toko. Scan
barang, isi jumlahnya, lalu **Ctrl+S** bila selesai. Toko boleh tetap berjualan:
yang terjual setelah barang dihitung ikut diperhitungkan. Barang yang belum
dihitung dibiarkan, atau dijadikan 0 bila Anda memilihnya.

## Biaya dan laporan

Biaya yang dibayar dari laci dicatat di Kas (Ctrl+K). Yang lain, misalnya
transfer sewa, dicatat di **Biaya**. Keduanya masuk ke laba rugi.

Semua laporan ada di bawah menu Toko. **Ctrl+P** mengganti periode, **Enter**
membuka rincian, dan **Ctrl+E** mengekspor ke Excel, PDF, atau CSV. Laba tidak
menghitung barang yang modalnya belum diisi; jumlahnya ditulis di bawah tabel.
Laba rugi ini ringkasan untuk pemilik toko, bukan laporan pajak.

## Harga, diskon, dan PPN

Di layar Produk, **Ctrl+U** mengatur satuan (misalnya pcs, renteng, dan dus)
dengan harga dan barcode masing-masing, dan menandai barang timbang atau barang
yang harganya diketik kasir. **Ctrl+G** mengatur harga khusus: mulai jumlah
tertentu, untuk member atau grosir, atau untuk satu pelanggan. Tingkat harga
pelanggan dipilih di layar Pelanggan.

Saat berjualan, **F5** memberi diskon seperti `10%` atau `5000`. Batas diskon
kasir ada di Pengaturan. Jumlah desimal diketik dengan koma, contoh `0,75*` lalu
scan.

PPN hanya dihitung bila Anda mencentang **Toko sudah PKP** di Pengaturan. Tokari
membawa tarif yang berlaku sejak 2022 dan 2025; cocokkan dengan aturan terbaru
atau tanya konsultan pajak Anda sebelum memakainya. Tokari belum membuat berkas
untuk Coretax.

## Batal dan retur

Tekan **F10**, ketik nomor nota atau angka belakangnya, lalu Enter. Dari nota
yang terbuka:

- **Ctrl+B** membatalkan seluruh nota. Hanya untuk nota hari ini yang belum
  diretur. Semua barang masuk stok lagi.
- **Ctrl+T** meretur sebagian barang, kapan saja. Barang masuk stok lagi, atau
  tandai rusak supaya tidak dijual lagi.

Bila nota itu kasbon, utangnya dikurangi dulu. Sisanya dikembalikan tunai, atau
lewat cara bayar nota itu dengan **Ctrl+G**. Tokari hanya mencatat; uang QRIS,
transfer, dan kartu Anda kembalikan sendiri.

Untuk menukar barang, pilih yang kembali lewat Ctrl+T, isi alasan dan PIN, lalu
tekan **Ctrl+X**. Scan penggantinya dan bayar selisihnya. Bila gantinya lebih
murah, sisanya dikembalikan tunai.

Bila struknya hilang, scan barangnya di layar jual lalu tekan **Ctrl+J**. Barang
dihitung dengan harga sekarang, jadi cari notanya dulu bila bisa.

Nota aslinya tetap tersimpan. Retur mengurangi laporan
di hari retur itu dibuat, bukan di hari barangnya terjual.

## Bayar dan kasbon

Tekan **F12**. Ketik uang tunai lalu Enter, atau kosongkan bila uangnya pas.
Untuk cara lain, kosongkan nominalnya lalu tekan **F5** (QRIS), **F6**
(transfer), **F7** (kartu), atau **F8** (kasbon). Untuk campuran, ketik nominal
tiap bagian dulu; bagian tunai dengan **F4**. Esc menghapus bagian terakhir.

Tokari tidak tersambung ke bank atau penyedia QRIS. Kasir yang memastikan
uangnya sudah masuk. Transfer yang belum masuk bisa dicatat menunggu (Ctrl+B),
lalu ditandai masuk dari notanya di Laporan (Ctrl+Y).

Di layar Pelanggan (**Ctrl+B**), **Ctrl+T** menerima cicilan dan **Ctrl+O**
membuka riwayat. Cicilan melunasi utang tertua dulu. Jatuh tempo diatur di
Pengaturan, bawaannya 30 hari.

## Kas

Tekan **Ctrl+K**, isi modal awal di laci, lalu mulai berjualan. Uang yang masuk
atau keluar selain dari penjualan dicatat dengan Ctrl+M dan Ctrl+K di layar itu,
dan setoran ke pemilik dengan Ctrl+S. **Ctrl+X** menampilkan laporan sementara.
Hanya tunai yang dihitung sebagai isi laci.

Saat tutup kas (Ctrl+T), isi dulu jumlah tiap pecahan. Uang yang seharusnya ada
baru tampil setelah itu, dan selisihnya harus diberi alasan. Laporannya bisa
dicetak. Kas yang sudah ditutup tidak bisa diubah.

**Ctrl+G** menyerahkan kas ke kasir berikutnya: uang dihitung, kas ditutup, lalu
dibuka lagi atas namanya setelah ia mengetik PIN. **Ctrl+E** menampilkan jumlah
selisih per kasir.

Laci yang tersambung ke printer struk dibuka dengan **Ctrl+D** dan selalu butuh
alasan. Di Pengaturan ada pilihan supaya laci terbuka sendiri saat menerima tunai.

Memakai kas tidak wajib. Untuk mewajibkannya, centang **Wajib buka kas sebelum
berjualan** di Pengaturan.

## Pindah dari versi lama

Pasang di atas versi lama. Data toko disalin dulu, lalu diubah ke bentuk baru
saat aplikasi dibuka. Setelah itu versi yang lebih lama tidak bisa membukanya lagi.

## Backup

Salinan di PC dibuat saat aplikasi ditutup dan tiap 4 jam. Disimpan 10 yang
terbaru dan satu per hari untuk 14 hari terakhir yang ada backupnya. Salinan
itu ikut hilang bila disknya rusak, jadi buka **Pengaturan**, **Pilih folder**,
lalu pilih folder di flashdisk atau disk lain. Tokari menaruh berkas penanda di
folder itu dan tidak menulis ke flashdisk lain yang kebetulan memakai huruf
yang sama. Bila salinan gagal, peringatannya tetap tampil sampai berhasil.

Untuk memulihkan, pakai **Pulihkan dari backup** di Pengaturan, di layar
pengaturan awal (pindah PC), atau di layar galat bila data tidak bisa dibuka.

Berkas backup tidak terenkripsi.

## Bug dan keterbatasan

Daftar masalah yang sudah diketahui ada di
[Issues](https://github.com/nabilrizal/tokari-pos/issues). Yang **belum diuji**:

- Printer struk fisik lewat USB atau LAN (jalur LAN baru diuji dengan printer
  tiruan). Printer biasa sudah diuji dengan Epson L3210
- Laci uang fisik. Perintah bukanya mengikuti ESC/POS, tetapi belum pernah
  dikirim ke laci sungguhan
- Scanner barcode fisik dan layar sentuh. Label Tokari terbaca oleh pembaca
  barcode perangkat lunak, belum dicoba dicetak lalu discan
- Pemasangan di Windows bersih (di PC pengembang: pasang, jual, dan copot sudah lulus)
- PC dengan RAM 4 GB
- Cabut listrik saat menyimpan (yang sudah diuji: proses dimatikan paksa)

## Teknologi

Rust, [Slint](https://slint.dev) untuk tampilan native, SQLite (mode WAL),
Argon2id untuk PIN, Ed25519 untuk paket katalog, `krilla` untuk PDF, dan Inno Setup untuk installer.

| Crate | Tugas |
|---|---|
| `tokari-domain` | Uang, barcode, keranjang, diskon, dan pajak |
| `tokari-data` | SQLite, migrasi, dan audit |
| `tokari-print` | Susun struk, ESC/POS, PDF |
| `tokari-devices` | Printer Windows dan LAN |
| `tokari-sheet` | Baca dan tulis Excel dan CSV |
| `tokari-catalog` | Katalog barcode, paket bertanda tangan, dan alat kuratornya |
| `tokari-signed` | Tanda tangan dan unduhan, dipakai katalog dan pembaruan |
| `tokari-update` | Mengganti versi aplikasi, dan alat rilisnya |
| `tokari-core` | Alur: login, produk, jual, cetak |
| `tokari-desktop` | Layar dan aplikasi |

## Menjalankan dari kode sumber

Butuh Windows 10/11, Rust stable, dan Visual Studio Build Tools (C++).

```powershell
cargo test --workspace
cargo run -p tokari-desktop
```

Untuk mencoba tanpa menyentuh data asli, arahkan `TOKARI_DATA_DIR` ke folder
lain. Uji beban 100.000 barang dijalankan terpisah:

```powershell
cargo test --release -p tokari-data --test load -- --ignored
```

Membuat installer (butuh Inno Setup 6):

```powershell
cargo build --release -p tokari-desktop
python tools\lisensi.py installer\output\LICENSE-pustaka.txt
ISCC.exe installer\tokari.iss
```

## Dokumen

- [Brief produk](docs/brief/README.md)
- [Rancangan 0.1.0](docs/superpowers/specs/2026-12-27-tokari-0.1.0-design.md)
- [Rancangan 0.3.0](docs/superpowers/specs/2026-12-28-tokari-0.3.0-design.md)
- [Rancangan 0.4.0](docs/superpowers/specs/2026-12-28-tokari-0.4.0-design.md)
- [Rancangan 0.4.1](docs/superpowers/specs/2026-12-29-tokari-0.4.1-design.md)
- [Rancangan 0.5.0](docs/superpowers/specs/2026-12-29-tokari-0.5.0-design.md)
- [Rancangan 0.6.0](docs/superpowers/specs/2026-12-29-tokari-0.6.0-design.md)
- [Rancangan 0.7.0](docs/superpowers/specs/2026-12-29-tokari-0.7.0-design.md)
- [Rancangan 0.8.0](docs/superpowers/specs/2026-12-29-tokari-0.8.0-design.md)
- [Rancangan 0.9.0](docs/superpowers/specs/2026-12-29-tokari-0.9.0-design.md)
- [Rancangan 0.10.0](docs/superpowers/specs/2026-12-29-tokari-0.10.0-design.md)
- [Rancangan 0.11.0](docs/superpowers/specs/2026-12-30-tokari-0.11.0-design.md)
- [Panduan pemakaian](docs/panduan/README.md)
- [Kebijakan privasi](docs/privasi.md)
- [Code signing policy](docs/tanda-tangan.md)
- [Tinjauan keamanan](docs/tinjauan-keamanan.md)
- [Panduan kurator katalog](katalog/README.md)
- [Rencana sampai 1.0](docs/rencana-1.0.md)
- [Rencana pengerjaan](docs/superpowers/plans/2026-12-27-tokari-0.1.0.md)
- [Keputusan teknis](docs/decisions/)
- [Catatan perubahan](CHANGELOG.md)
- [Cara berkontribusi](CONTRIBUTING.md) dan [keamanan](SECURITY.md)

Dikembangkan dengan bantuan Claude Code; rancangan dan rencananya ikut disimpan
di repositori.

## Lisensi

[AGPL-3.0-only](LICENSE). Tampilan dibuat dengan Slint lewat jalur GPL-3.0.
Huruf pada struk PDF: JetBrains Mono
([SIL Open Font License 1.1](crates/tokari-print/fonts/OFL.txt)).
