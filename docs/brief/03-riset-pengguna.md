# Riset pengguna

[Daftar isi](README.md)

## Batas riset

- Sumbernya forum Shopify, Square, dan SQLite, Threads, Media Konsumen, Capterra, toko aplikasi, serta halaman kompetitor.
- Keluhan di forum menunjukkan masalah yang nyata, tetapi tidak mengukur seberapa sering terjadi.
- Sebagian ulasan Moka berasal dari 2022-2023 dan mungkin sudah diperbaiki.
- T14 sampai T16 berasal dari blog penyedia aplikasi, jadi buktinya lebih lemah.
- Klaim "jarang ada" pada fitur pembeda adalah penilaian, bukan hasil survei.

Tautannya ada di [daftar sumber](15-sumber.md).

## Temuan

| # | Temuan | Kebutuhan yang diturunkan |
|---|---|---|
| T1 | Pemilik toko di Threads mencari kasir yang tetap stabil saat internet bermasalah | Offline penuh, sinkron belakangan |
| T2 | Pengguna Moka dengan 3 outlet mengeluhkan transaksi hilang dan laporan telat berhari-hari (2023) | Transaksi ditulis permanen sebelum struk dicetak, ada indikator status sinkron |
| T3 | Printer yang dibeli sesuai rekomendasi pun ditolak sistem, menurut satu ulasan Moka | Dukungan ESC/POS generik, wizard uji printer |
| T4 | Seorang mantan pelanggan harus berlangganan sebulan lagi demi menarik datanya | Ekspor data kapan saja tanpa syarat |
| T5 | Penjual di Square berulang kali menanyakan pelacakan kedaluwarsa selama bertahun-tahun, sampai ada yang membuat aplikasi sendiri | Batch dan kedaluwarsa di inti |
| T6 | Harga variabel saat checkout sudah diminta lebih dari 10 tahun di forum Shopify | Barang timbang dan harga terbuka |
| T7 | Hilangnya jumlah item di layar checkout merepotkan toko yang menjual banyak barang kecil | Total item dan total qty selalu tampil besar |
| T8 | Antarmuka lambat saat memberi diskon membuat pembeli menunggu, dan teksnya dinilai terlalu kecil | Anggaran waktu respons, ukuran teks bisa diatur |
| T9 | Tombol hapus mudah tertekan tanpa sengaja | Undo, konfirmasi, dan izin untuk void |
| T10 | Perubahan fitur yang sering memaksa pelatihan ulang staf dan memicu kesalahan | Kanal update stabil, fitur baru mati secara default |
| T11 | Satu toko harus me-restart komputer tiap 20 menit karena scanner, timbangan, dan printer terputus bergantian | Koneksi ulang perangkat otomatis |
| T12 | Proses bayar hampir 2 menit menjadi keluhan pengguna Epos Now | Batas waktu alur pembayaran |
| T13 | Pembeli RetailEdge memilihnya karena bisa beli putus dan datanya tetap bisa dibuka tanpa koneksi | Gratis, dan data tersimpan di PC toko |
| T14 | Akun kasir yang dipakai bersama membuat selisih kas tidak bisa dilacak ke shift tertentu | PIN per kasir, pergantian pengguna cepat |
| T15 | Toko kelontong menjual barang yang sama per pcs, renteng, dan dus | Konversi multi-satuan |
| T16 | Kasbon dibutuhkan warung, sedangkan grosir lebih memerlukan multi-harga dan purchase order | Mode Warung dan mode Grosir |
| T17 | Pedagang di Kota Batu mengeluhkan screenshot bukti QRIS yang direkayasa saat toko ramai | Verifikasi pembayaran otomatis |
| T18 | Dukungan purnajual lewat grup WhatsApp dan bantuan migrasi data dipuji para pemilik usaha | Dukungan WA dan alat migrasi |
| T19 | Seorang pedagang Shopify menanyakan cara mengetahui pembeli dari batch yang ditarik | Penelusuran recall per batch |
| T20 | Seorang pedagang sudah tiga tahun meminta komisi otomatis dan staf yang hanya bisa melihat penjualannya sendiri | Modul komisi, akses berbasis peran |

## Kompetitor

| Produk | Yang sudah ada | Pelajaran |
|---|---|---|
| iPos (desktop) | Konversi satuan, multi-harga, diskon bertingkat, serial, rakitan, dan poin pelanggan | Ini standar minimum aplikasi desktop lokal |
| iPos 5 Mobile | Pendamping di HP yang tersambung lewat IP lokal atau layanan cloud | Pemilik ingin memantau dari HP |
| HargaPos | Terminal cek harga gratis untuk pengguna iPos 5 | Mode cek harga mandiri layak dibuat |
| majoo | Pemantauan kedaluwarsa dan harga otomatis per satuan | Dua fitur ini sudah dianggap wajar oleh pasar |

## Proyek serupa

Coba proyek ini sebelum M2 selesai, lalu catat alasan Anda tetap membuat Tokari.

| Proyek | Yang diketahui | Yang belum dicek |
|---|---|---|
| Due Kasir | Offline-first, Flutter, berjalan di Windows | Fitur dan aktivitas proyek |
| KasirCepat | Gratis, untuk warung dan usaha kecil | Apakah kodenya terbuka |
| OpenRetail | Ritel, grosir, toko bangunan, konter HP | Apakah masih aktif |
| Chromis POS | Desktop, GPLv3, stok dan loyalitas | Kecocokan untuk Indonesia |
| Posnic | Offline-first, ritel dan restoran, AGPL-3.0 | Fitur dan kecocokan untuk Indonesia |

Alasan terkuat membuat Tokari adalah katalog produk Indonesia yang terbuka dan bisa diperbarui. Deskripsi proyek di atas tidak menyebut fitur seperti itu.

## Fitur pembeda

**Dasar:** F = didukung temuan forum atau berita. U = usulan yang perlu divalidasi ke toko.

| # | Fitur | Manfaat | Dasar | P |
|---|---|---|---|---|
| D1 | **Katalog produk bawaan** dengan update bertahap dan rollback | Toko baru langsung bisa scan | F | P0 |
| D2 | **Tambah cepat barcode asing** di layar kasir: nama + harga, lengkapi nanti | Antrean tidak berhenti | U | P0 |
| D3 | **Ekspor total kapan saja,** tanpa akun atau syarat | Tidak ada penyanderaan data | F | P0 |
| D4 | **Backup yang diuji otomatis:** dipulihkan ke tempat sementara lalu diperiksa | Backup terbukti bisa dipakai | U | P0 |
| D5 | **Verifikasi QRIS otomatis,** konfirmasi manual tercatat sebagai pengecualian | Menahan bukti palsu | F | P1 |
| D6 | **Jual pcs dari stok dus** tanpa langkah buka kemasan; stok tampil sebagai "2 dus 5 pcs" | Stok eceran tidak minus | F | P0 |
| D7 | **Rem kedaluwarsa:** peringatan atau blokir saat barang lewat tanggal discan | Mencegah komplain | F | P1 |
| D8 | **Pengawal margin:** modal naik saat barang masuk, sistem menyarankan harga baru | Laba tidak tergerus diam-diam | U | P1 |
| D9 | **Antrean label rak:** hanya mencetak label yang harganya berubah | Harga rak dan kasir selalu sama | F | P1 |
| D10 | **Titipan harian:** kue, es, gorengan; titip pagi, hitung sore, bayar penitip | Cocok untuk warung | U | P1 |
| D11 | **Opname cicil:** 20 barang per hari tanpa tutup toko | Selisih cepat ketahuan | U | P1 |
| D12 | **Tutup kas buta:** kasir menghitung uang sebelum melihat angka sistem | Selisih tidak bisa disesuaikan | U | P0 |
| D13 | **Skor anomali kasir:** void, laci dibuka tanpa jual, diskon di luar pola | Deteksi kebocoran | F | P2 |
| D14 | **Belanja sesuai uang:** "ada Rp5 juta, beli apa dulu?" | Modal terbatas diputar maksimal | U | P2 |
| D15 | **Catatan barang dicari tapi kosong** | Data penjualan yang hilang | U | P2 |
| D16 | **Grosir campur:** 12 pcs dari rasa berbeda tetap dapat harga grosir | Sesuai praktik toko | U | P1 |
| D17 | **Ambil sendiri:** barang yang dipakai pemilik dicatat sebagai prive | Selisih stok berkurang | U | P1 |
| D18 | **HP sebagai kasir darurat** lewat Wi-Fi lokal | Tetap jualan saat PC rusak | U | P2 |
| D19 | **Mode latihan** dengan data palsu dan struk bertanda LATIHAN | Kasir baru belajar aman | U | P1 |
| D20 | **Alias nama:** "indomi", "mi goreng", nama daerah | Pencarian cepat | U | P0 |
| D21 | **Buku saldo PPOB/pulsa** terpisah dari kas toko | Laba layanan digital jelas | U | P2 |
| D22 | **Bonus supplier** (beli 10 gratis 1) masuk ke perhitungan modal | HPP akurat | U | P0 |
| D23 | **Recall batch:** daftar transaksi dan pelanggan penerima batch | Penarikan barang terarah | F | P2 |
| D24 | **Penanda waktu CCTV** di tiap void, retur, dan buka laci | Pemeriksaan video cepat | U | P3 |
| D25 | **Dokter perangkat:** satu tombol tes printer, laci, scanner, timbangan | Mengurangi panggilan bantuan | F | P1 |
| D26 | **Pilihan uang kembalian:** tunai, saldo pelanggan, atau donasi atas persetujuan | Mengatasi receh kosong secara jujur | F | P2 |
