# Arsitektur dan data

[Daftar isi](README.md)

## Susunan

```text
┌─────────────── tokari.exe ───────────────┐
│  Layar (Slint)                           │
│        │                                 │
│  Logika kasir ── aturan harga dan stok   │
│        │                                 │
│  ├─ Data ──────► SQLite (file lokal)     │
│  ├─ Cetak ─────► ESC/POS, PDF            │
│  ├─ Perangkat ─► printer, laci, scanner  │
│  └─ Katalog ───► update bertanda tangan  │
└──────────────────────────────────────────┘
```

Semua berjalan dalam satu aplikasi. Pengguna tidak memasang database, runtime, atau Windows Service.

Logika kasir tidak bergantung pada Slint. Dengan begitu logikanya bisa diuji tanpa layar, dan mode server di M10 memakai kode yang sama.

## Teknologi

Versi di bawah adalah versi stabil terbaru pada 27 Desember 2026.

| Bagian | Pilihan | Versi | Lisensi |
|---|---|---|---|
| Bahasa | Rust stable, target `x86_64-pc-windows-msvc` | 1.95 atau lebih baru | - |
| Tampilan | Slint | 1.19.1 | GPL-3.0-only (jalur yang dipakai) |
| Database | SQLite lewat `rusqlite`, ikut dikompilasi | 0.44.0 | MIT |
| PDF | `krilla` atau `printpdf`, dipilih lewat uji kecil di M2 | 0.8.2 / 0.14.0 | MIT/Apache-2.0 / MIT dan BSD-3 |
| Akses Windows | `windows` | 0.101.0 | MIT/Apache-2.0 |
| Hash PIN | `argon2` | 0.6.0 | MIT/Apache-2.0 |
| Tanda tangan katalog | `ed25519-dalek` | 3.0.0 | BSD-3 |
| ID | `uuid` (UUIDv7) | 1.30.0 | MIT/Apache-2.0 |
| Excel | `calamine` untuk baca, `rust_xlsxwriter` untuk tulis | 0.41.0 / 0.107.0 | MIT / MIT/Apache-2.0 |
| Installer | Inno Setup | - | Cek saat M2 |
| Cloud (M12) | Rust + PostgreSQL | - | - |

Rust 1.95 adalah syarat minimum Slint 1.19.1.

## Struktur kode

```text
tokari-pos/
|- Cargo.toml                 workspace
|- crates/
|  |- tokari-domain/          uang, qty, harga, stok; tanpa database dan UI
|  |- tokari-data/            SQLite dan migrasi
|  |- tokari-core/            alur kerja: jual, bayar, shift, retur
|  |- tokari-print/           isi struk, ESC/POS, PDF, label
|  |- tokari-devices/         koneksi printer, laci, scanner serial
|  |- tokari-catalog/         verifikasi dan pasang update katalog
|  |- tokari-desktop/         layar Slint, menghasilkan tokari.exe
|- tools/
|  |- catalog-builder/        membuat paket katalog
|- installer/
|- docs/brief/
```

Buat crate saat dibutuhkan. `tokari-catalog` dan `catalog-builder` baru ada di M6.

## Aturan database

- Mode WAL dengan `synchronous=FULL`, sehingga setiap transaksi selesai langsung ditulis ke disk.
- Transaksi disimpan sebelum struk dicetak.
- Hanya satu proses Tokari yang boleh membuka database di satu PC.
- File database tidak pernah dibuka lewat folder jaringan. Dokumentasi SQLite menyarankan database client/server untuk kebutuhan itu.
- Setiap perubahan skema punya migrasi berversi, dan backup dibuat sebelum migrasi berjalan.
- Database berjalan di thread terpisah supaya layar tidak macet.

**Pencarian:** SQLite FTS5 menangani awalan dan potongan kata. Toleransi salah ketik (KSR-02) butuh langkah tambahan, yaitu mengurutkan kandidat berdasarkan jarak ejaan.

## Kelompok tabel

| Kelompok | Tabel |
|---|---|
| Katalog L0 | `catalog_product`, `catalog_barcode`, `catalog_version` |
| Produk | `product`, `product_unit`, `product_barcode`, `product_alias`, `category`, `brand` |
| Harga | `price_list`, `price_rule`, `price_history`, `promo`, `promo_rule` |
| Stok | `stock_movement`, `stock_balance`, `batch`, `warehouse`, `stock_opname`, `transfer` |
| Jual | `sale`, `sale_item`, `payment`, `sale_return`, `held_cart` |
| Beli | `supplier`, `purchase_order`, `goods_receipt`, `supplier_invoice`, `consignment` |
| Pelanggan | `customer`, `receivable`, `receivable_payment`, `loyalty_ledger` |
| Kas | `shift`, `cash_movement`, `cash_count`, `account`, `expense` |
| Sistem | `user`, `role`, `permission`, `audit_log`, `device`, `sync_outbox`, `setting`, `print_queue` |

`0.1.0` hanya membuat tabel yang dipakai: produk, satuan, barcode, nota, pembayaran, pengguna, log audit, pengaturan, dan antrean cetak.

## Inti skema

```sql
CREATE TABLE product_unit (
  id            TEXT PRIMARY KEY,
  product_id    TEXT NOT NULL REFERENCES product(id),
  name          TEXT NOT NULL,              -- pcs, renteng, dus
  factor_milli  INTEGER NOT NULL CHECK (factor_milli > 0),
  is_base       INTEGER NOT NULL DEFAULT 0,
  sell_price    INTEGER                     -- satuan terkecil mata uang toko
);

CREATE TABLE product_barcode (
  barcode         TEXT NOT NULL,
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  PRIMARY KEY (barcode, product_unit_id)    -- satu barcode boleh >1 varian
);

CREATE TABLE stock_movement (               -- hanya tambah
  id            TEXT PRIMARY KEY,           -- UUIDv7
  product_id    TEXT NOT NULL REFERENCES product(id),
  warehouse_id  TEXT NOT NULL,
  batch_id      TEXT,
  qty_milli     INTEGER NOT NULL,           -- + masuk, - keluar; satuan terkecil
  unit_cost_e4  INTEGER NOT NULL,           -- modal per satuan terkecil x 10.000
  reason        TEXT NOT NULL,              -- SALE, RECEIPT, RETURN, OPNAME, ...
  ref_type      TEXT,
  ref_id        TEXT,
  user_id       TEXT NOT NULL,
  created_at    TEXT NOT NULL
);

CREATE TABLE audit_log (
  seq        INTEGER PRIMARY KEY AUTOINCREMENT,
  at         TEXT NOT NULL,
  user_id    TEXT,
  action     TEXT NOT NULL,
  detail     TEXT,                          -- JSON sebelum/sesudah
  prev_hash  TEXT,
  hash       TEXT NOT NULL                  -- rantai hash
);
```

Kode mata uang toko disimpan di `setting`. Satu toko memakai satu mata uang.

## Backup

- Otomatis saat tutup shift dan setiap beberapa jam, memakai API backup SQLite.
- Tujuan 1.0: folder lokal dan flashdisk atau drive kedua. Cloud terenkripsi menyusul di M12.
- Uji pulih otomatis setiap minggu, hasilnya tampil di dashboard.
- Restore selalu mencadangkan kondisi saat ini lebih dulu.

## Multi-kasir nanti (M10)

`tokari.exe` yang sama bisa dijalankan sebagai server untuk kasir lain di LAN. Setiap kasir tetap punya database sendiri supaya bisa jualan saat server mati.

Yang disiapkan sejak M2:

- ID memakai UUIDv7, dibuat di perangkat
- Nomor nota mengandung kode terminal
- Stok digabung dari mutasi, bukan dari angka akhir

Yang baru dikerjakan di M10:

- Outbox: transaksi dan pesan sinkron ditulis dalam satu commit
- Kunci idempoten di server untuk menolak duplikat
- Konflik data master: perubahan terakhir per kolom menang, konflik harga masuk daftar tinjauan
- Layar status sinkron
