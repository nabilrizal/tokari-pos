# Kebutuhan fitur

[Daftar isi](README.md)

Kode ID di file ini dipakai di issue, commit, dan uji. Arti P0 sampai P3 ada di [README](README.md#kode-prioritas).

**Lompat ke:** [Hak akses](#hak-akses) | [Kasir](#layar-kasir-ksr) | [Pembayaran](#pembayaran-byr) | [Shift](#shift-dan-kas-kas) | [Produk](#produk-dan-harga-prd) | [Stok](#stok-stk) | [Pembelian](#pembelian-dan-supplier-pbl) | [Pelanggan](#pelanggan-dan-kasbon-plg) | [Promo](#promo-prm) | [Laporan](#laporan-lap) | [Cetak dan PDF](#cetak-dan-pdf-ctk) | [Lainnya](#keuangan-keu)

## Hak akses

| Fungsi | Kasir | Supervisor | Gudang | Admin | Pemilik |
|---|:-:|:-:|:-:|:-:|:-:|
| Jual, tahan transaksi, cetak | ✔ | ✔ | – | ✔ | ✔ |
| Diskon sampai batas | ✔ | ✔ | – | ✔ | ✔ |
| Diskon di atas batas | PIN | ✔ | – | ✔ | ✔ |
| Hapus item sebelum bayar | Tercatat | ✔ | – | ✔ | ✔ |
| Void setelah bayar, retur | PIN | ✔ | – | ✔ | ✔ |
| Buka laci tanpa jual | PIN | ✔ | – | ✔ | ✔ |
| Lihat harga modal dan laba | – | Opsional | – | Opsional | ✔ |
| Ubah harga jual | – | Opsional | – | ✔ | ✔ |
| Barang masuk | – | ✔ | ✔ | ✔ | ✔ |
| Penyesuaian stok | – | Setujui | Ajukan | ✔ | ✔ |
| Laporan keuangan | – | – | – | Opsional | ✔ |
| Pengguna, pengaturan, restore | – | – | – | ✔ | ✔ |
| Hapus log audit | – | – | – | – | – |

- Login memakai PIN, kartu RFID, atau barcode ID. Pindah pengguna tidak menutup transaksi yang tertahan.
- Persetujuan supervisor lewat PIN di tempat. Persetujuan dari HP menunggu mode server (M10).
- Izin bisa diatur per fungsi.

## Layar kasir (KSR)

| ID | Kebutuhan | P |
|---|---|---|
| KSR-01 | Scan barcode dari mana pun fokus kursor berada | P0 |
| KSR-02 | Cari berdasarkan nama, alias, SKU, atau sebagian kata, dan toleran salah ketik | P0 |
| KSR-03 | Input qty cepat, misalnya `12*` lalu scan | P0 |
| KSR-04 | Ganti satuan di baris (pcs, renteng, dus) dan harga mengikuti | P0 |
| KSR-05 | Total bayar, jumlah baris, dan jumlah qty selalu terlihat | P0 |
| KSR-06 | Tahan dan panggil transaksi, minimal 20 antrean dengan nama atau catatan | P0 |
| KSR-07 | Diskon per item dan per nota, dalam persen atau rupiah | P0 |
| KSR-08 | Harga otomatis berdasarkan qty dan grup pelanggan (jadwal promo: PRM-02) | P0 |
| KSR-09 | Barang harga terbuka dan barang timbang (qty desimal) | P0 |
| KSR-10 | Tombol cepat untuk barang tanpa barcode, bisa dikelompokkan dan diberi gambar | P0 |
| KSR-11 | Undo item terakhir | P0 |
| KSR-12 | Bunyi berbeda untuk berhasil, tidak dikenal, dan diblokir | P0 |
| KSR-13 | Transaksi pulih persis setelah listrik padam atau aplikasi mati | P0 |
| KSR-14 | Cetak ulang struk dengan tanda SALINAN | P0 |
| KSR-15 | Layar pelanggan: item, total, dan QRIS | P1 |
| KSR-16 | Retur dengan atau tanpa struk, dan tukar barang dalam satu nota | P0 |
| KSR-17 | Catatan per item dan per nota | P1 |
| KSR-18 | Pesanan sementara yang bisa dicetak dan diedit sebelum bayar | P1 |
| KSR-19 | Pre-order, uang muka, dan pelunasan | P1 |
| KSR-20 | Mode sentuh dan mode keyboard | P1 |
| KSR-21 | Info stok, lokasi rak, dan barang pengganti dari layar kasir | P1 |
| KSR-22 | Peringatan verifikasi umur untuk barang tertentu | P1 |
| KSR-23 | Terminal cek harga mandiri | P2 |
| KSR-24 | Self-checkout | P3 |

## Pembayaran (BYR)

| ID | Kebutuhan | P |
|---|---|---|
| BYR-01 | Tunai dengan tombol pecahan, uang pas, dan hitung kembalian | P0 |
| BYR-02 | Bayar campuran, misalnya tunai + QRIS + kasbon | P0 |
| BYR-03 | QRIS statis dengan pencatatan referensi | P0 |
| BYR-04 | QRIS dinamis per nota dengan status otomatis dari penyedia | P1 |
| BYR-05 | Kartu debit/kredit: catat EDC (P0), integrasi EDC (P2) | P0/P2 |
| BYR-06 | Transfer bank dengan status menunggu dan terverifikasi | P1 |
| BYR-07 | Kasbon dengan limit dan jatuh tempo | P0 |
| BYR-08 | Saldo pelanggan, voucher, dan kartu hadiah | P2 |
| BYR-09 | Pembulatan tunai terpisah dan tampil di struk | P0 |
| BYR-10 | Penanganan status menggantung: cek ulang, batal, atau bayar ulang tanpa dobel | P1 |
| BYR-11 | Rekonsiliasi QRIS: nilai kotor, MDR, dan nilai cair | P1 |
| BYR-12 | Refund mengikuti metode asal atau tunai dengan izin | P1 |

## Shift dan kas (KAS)

| ID | Kebutuhan | P |
|---|---|---|
| KAS-01 | Buka shift dengan modal awal | P0 |
| KAS-02 | Kas masuk dan keluar dengan kategori dan alasan | P0 |
| KAS-03 | Setor sebagian uang di tengah shift | P1 |
| KAS-04 | Tutup kas buta dengan hitungan per pecahan | P0 |
| KAS-05 | Laporan X (sementara) dan Z (final, tidak bisa diubah) | P0 |
| KAS-06 | Serah terima antar kasir | P1 |
| KAS-07 | Batas toleransi selisih, wajib isi alasan jika terlampaui | P1 |
| KAS-08 | Riwayat selisih per kasir | P1 |
| KAS-09 | Peringatan bila uang di laci terlalu banyak | P2 |

## Produk dan harga (PRD)

| ID | Kebutuhan | P |
|---|---|---|
| PRD-01 | Banyak barcode untuk satu produk | P0 |
| PRD-02 | Banyak satuan dengan konversi, barcode, dan harga sendiri | P0 |
| PRD-03 | Harga eceran, grosir, member, dan khusus pelanggan | P0 |
| PRD-04 | Harga bertingkat berdasarkan qty (campur varian: D16, P1) | P0 |
| PRD-05 | Varian ukuran, warna, dan rasa | P1 |
| PRD-06 | Paket atau bundling yang mengurangi stok komponen | P1 |
| PRD-07 | Rakitan, repacking, dan resep (contoh: gula 50 kg menjadi 1 kg) | P1 |
| PRD-08 | Barang jasa dan non-stok | P0 |
| PRD-09 | Nomor seri, IMEI, dan garansi | P2 |
| PRD-10 | Kategori bertingkat, merek, supplier, rak, dan gambar | P0 |
| PRD-11 | Ubah massal harga dan kategori dengan pratinjau dan pembatalan | P0 |
| PRD-12 | Jadwal perubahan harga | P1 |
| PRD-13 | Riwayat harga beli dan harga jual | P0 |
| PRD-14 | Cetak label rak dan barcode dengan template siap pakai (P0), editor template (P1) | P0/P1 |
| PRD-15 | Aturan pembulatan harga jual (misalnya ke Rp500) | P1 |
| PRD-16 | Arsipkan, bukan hapus, produk yang pernah terjual | P0 |
| PRD-17 | Deteksi dan penggabungan produk ganda | P1 |
| PRD-18 | Impor dan ekspor Excel/CSV dengan pemetaan kolom | P0 |
| PRD-19 | Status pajak per produk | P0 |

## Stok (STK)

| ID | Kebutuhan | P |
|---|---|---|
| STK-01 | Kartu stok: setiap mutasi punya sumber, waktu, dan pelaku | P0 |
| STK-02 | Stok minimum dan peringatan | P0 |
| STK-03 | Kebijakan stok minus per produk: izinkan, peringatkan, atau blokir | P0 |
| STK-04 | Batch dan kedaluwarsa dengan prinsip FEFO | P1 |
| STK-05 | Peringatan kedaluwarsa 90/60/30/7 hari dan saran diskon | P1 |
| STK-06 | Opname penuh dan per rak (P0), cicilan harian (P1) | P0/P1 |
| STK-07 | Opname tetap benar walau penjualan berjalan | P1 |
| STK-08 | Penyesuaian dengan alasan: rusak, hilang, sampel, dipakai sendiri | P0 |
| STK-09 | Banyak gudang dan transfer dengan status dalam perjalanan | P1 |
| STK-10 | Opname lewat HP sebagai scanner | P1 |
| STK-11 | Saran pembelian dari laju jual dan waktu kirim supplier | P1 |
| STK-12 | Laporan barang mati dan barang lambat | P1 |
| STK-13 | Stok dipesan untuk pre-order dan toko online | P2 |

## Pembelian dan supplier (PBL)

| ID | Kebutuhan | P |
|---|---|---|
| PBL-01 | Barang masuk langsung tanpa PO | P0 |
| PBL-02 | PO, terima sebagian, sisa, dan retur | P1 |
| PBL-03 | Diskon bertingkat (10%+5%), bonus, ongkir, dan PPN masukan | P0 |
| PBL-04 | Utang, jatuh tempo, dan pembayaran sebagian | P0 |
| PBL-05 | Perbandingan harga antar supplier | P1 |
| PBL-06 | Peringatan modal naik dan saran harga jual | P1 |
| PBL-07 | Konsinyasi dan bagi hasil | P1 |
| PBL-08 | Baca faktur dari foto dengan konfirmasi manusia | P3 |
| PBL-09 | Kirim PO lewat WhatsApp atau PDF | P1 |

## Pelanggan dan kasbon (PLG)

| ID | Kebutuhan | P |
|---|---|---|
| PLG-01 | Data pelanggan minimal: nama; nomor HP opsional | P0 |
| PLG-02 | Kartu piutang, cicilan, dan limit | P0 |
| PLG-03 | Pengingat WhatsApp yang sopan dan bisa disunting | P1 |
| PLG-04 | Umur piutang 0–30, 31–60, 61–90, dan >90 hari | P1 |
| PLG-05 | Poin, tingkat member, dan masa berlaku | P1 |
| PLG-06 | Riwayat belanja dan "beli lagi" | P2 |
| PLG-07 | Catatan persetujuan dan penghapusan data pribadi | P1 |

## Promo (PRM)

| ID | Kebutuhan | P |
|---|---|---|
| PRM-01 | Beli X gratis Y, diskon kedua, dan harga paket | P1 |
| PRM-02 | Jadwal tanggal, hari, dan jam | P1 |
| PRM-03 | Syarat minimum belanja, kategori, atau grup pelanggan | P1 |
| PRM-04 | Aturan prioritas dan boleh-tidaknya promo digabung | P1 |
| PRM-05 | Batas kuota dan anggaran | P2 |
| PRM-06 | Simulasi laba sebelum promo aktif | P2 |
| PRM-07 | Promo tanggungan supplier dan klaimnya | P2 |

## Laporan (LAP)

| ID | Laporan | P |
|---|---|---|
| LAP-01 | Penjualan per jam, hari, bulan, kasir, dan metode bayar | P0 |
| LAP-02 | Laba kotor per produk, kategori, dan nota | P0 |
| LAP-03 | Produk terlaris menurut qty, omzet, dan laba | P0 |
| LAP-04 | Nilai persediaan pada tanggal tertentu | P0 |
| LAP-05 | Void, diskon, retur, dan buka laci | P0 |
| LAP-06 | Utang dan piutang | P0 |
| LAP-07 | Laba rugi sederhana termasuk biaya operasional | P1 |
| LAP-08 | Rekap pajak | P1 |
| LAP-09 | Analisis ABC, perputaran stok, dan barang yang sering dibeli bersamaan | P2 |
| LAP-10 | Kirim ringkasan harian ke WhatsApp atau email | P1 |
| LAP-11 | Ekspor Excel, CSV, dan PDF; setiap angka bisa diklik sampai ke nota | P0 |

## Cetak dan PDF (CTK)

Bagian baru. Rinciannya ada di [perangkat dan cetak](08-perangkat-dan-cetak.md).

| ID | Kebutuhan | P |
|---|---|---|
| CTK-01 | Struk termal 58 mm dan 80 mm lewat ESC/POS | P0 |
| CTK-02 | Struk sebagai PDF, walau tidak ada printer | P0 |
| CTK-03 | Pratinjau struk di layar | P0 |
| CTK-04 | Laporan dan tutup kas sebagai PDF A4 | P0 |
| CTK-05 | Label rak dan barcode sebagai PDF A4 | P0 |
| CTK-06 | Antrean cetak: struk yang gagal bisa diulang | P0 |
| CTK-07 | Faktur A4 dan surat jalan sebagai PDF | P1 |
| CTK-08 | Cetak label langsung ke printer label | P1 |

## Keuangan (KEU)

| ID | Kebutuhan | P |
|---|---|---|
| KEU-01 | Biaya operasional dan kategori | P0 |
| KEU-02 | Pemisahan uang toko dan uang pribadi (prive) | P1 |
| KEU-03 | Saldo per rekening, e-wallet, dan laci | P1 |
| KEU-04 | Jurnal otomatis, neraca, dan buku besar | P2 |
| KEU-05 | Ekspor ke perangkat lunak akuntansi | P2 |

## Karyawan (KRY)

| ID | Kebutuhan | P |
|---|---|---|
| KRY-01 | Absensi sederhana dan jadwal shift | P2 |
| KRY-02 | Komisi per produk, kategori, atau target | P2 |
| KRY-03 | Kasbon karyawan | P2 |

## Multi-kasir dan multi-cabang (CAB)

| ID | Kebutuhan | P |
|---|---|---|
| CAB-01 | Banyak kasir dalam satu LAN tanpa internet | P1 |
| CAB-02 | Kasir tetap jualan saat PC server mati, lalu sinkron | P1 |
| CAB-03 | Katalog pusat dengan harga per cabang | P2 |
| CAB-04 | Transfer dan stok antar cabang | P2 |
| CAB-05 | Dashboard pemilik di HP | P1 |

## Integrasi (INT)

| ID | Kebutuhan | P |
|---|---|---|
| INT-01 | Struk lewat WhatsApp, email, atau QR | P1 |
| INT-02 | Payment gateway atau penyedia QRIS yang bisa diganti | P1 |
| INT-03 | Marketplace dan sinkron stok | P2 |
| INT-04 | PPOB dan pulsa | P2 |
| INT-05 | API lokal dan webhook terdokumentasi | P2 |

## Modul per jenis usaha

Dikerjakan di M13 bila ada permintaan nyata.

| Usaha | Kebutuhan khusus |
|---|---|
| Kafe/resto | Meja, layar dapur, modifier, gabung/pisah nota, resep, service charge, PBJT |
| Apotek | Batch wajib, golongan obat, resep, racikan, satuan strip/tablet |
| Fashion | Matriks ukuran-warna, label gantung, tukar ukuran |
| Bangunan | Satuan meter/m²/batang, surat jalan, pengiriman bertahap |
| Elektronik/HP | IMEI, garansi, servis, tukar tambah |
| Bengkel | Nomor polisi, riwayat servis, jasa mekanik |
| Laundry | Kiloan, status proses, pengambilan |
| Frozen/fresh | Timbang, susut, kedaluwarsa pendek |
| Koperasi | Anggota, simpanan, potong gaji |
