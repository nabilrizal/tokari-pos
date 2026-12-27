# Berkontribusi

Laporan bug dan saran dibuka di [Issues](https://github.com/nabilrizal/tokari-pos/issues).
Sertakan versi aplikasi, versi Windows, langkah mengulanginya, dan merek printer
atau scanner bila terkait. Jangan lampirkan `tokari.db`: isinya data toko Anda.

## Mengubah kode

1. Fork, lalu buat cabang dari `main`.
2. Tulis uji yang gagal dulu, baru perbaikannya.
3. Sebelum membuka Pull Request, ketiga perintah ini harus bersih:

   ```powershell
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

Teks layar berbahasa Indonesia; kode dan komentar berbahasa Inggris. Semua
alur jual harus bisa dipakai tanpa mouse.

Kontribusi dilisensikan AGPL-3.0-only, sama dengan proyek ini.
