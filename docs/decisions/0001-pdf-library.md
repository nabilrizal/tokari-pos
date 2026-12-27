# 0001: Pustaka PDF

Status: diterima, 2026-12-27.

## Keputusan

PDF struk dibuat dengan `krilla` 0.8 (fitur `simple-text` saja), memakai font
JetBrains Mono NL (lisensi OFL, ikut di `crates/tokari-print/fonts/`).

## Alasan

- `krilla` menanam subset font secara otomatis dan menulis teks yang bisa
  disalin serta dicari. Uji `contains_every_line_text` mengekstrak teks dari
  PDF jadi dan mencocokkannya baris per baris.
- API-nya kecil: satu halaman, satu panggilan `draw_text` per baris.
- Varian NL tanpa ligatur, jadi garis `----` tidak berubah bentuk.

## Pilihan lain

`printpdf` tidak dicoba, karena `krilla` sudah lolos semua uji pada percobaan
pertama.

## Akibat

Dua file font menambah sekitar 420 KB pada binari.
