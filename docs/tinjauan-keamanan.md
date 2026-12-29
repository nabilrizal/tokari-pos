# Tinjauan keamanan 0.11.0

Ditinjau 30 Desember 2026 oleh pengembang dengan bantuan Claude. Ini bukan audit
pihak ketiga.

## Yang dilindungi, dan dari siapa

Tokari melindungi catatan toko dari kesalahan, kecurangan kasir lewat aplikasi,
dan berkas dari internet. Orang yang menguasai akun Windows bisa mengganti
berkas database, dan itu di luar perlindungan ini.

## Yang diperiksa

| Bagian | Hasil |
|---|---|
| PIN dan kode pemulihan | Argon2id. Terkunci 30 detik setelah lima kali salah, termasuk yang dicoba saat latihan |
| Izin | Diperiksa di `tokari-core`, bukan hanya disembunyikan di layar |
| SQL | Nilai dari pengguna selalu lewat parameter. Teks SQL yang dirangkai hanya dari tetapan di kode |
| Pembaruan | Keterangan rilis bertanda tangan Ed25519, installer dicocokkan ukuran dan SHA-256 sebelum dan sesudah aplikasi ditutup |
| Unduhan | Ukuran dan waktunya dibatasi, nama berkas tidak bisa menunjuk ke folder lain |
| Katalog | Bertanda tangan, dan berada di database yang terpisah dari data toko |
| Ekspor | Teks yang diawali `=`, `+`, `-`, atau `@` di CSV dijinakkan, dan di Excel ditulis sebagai teks |
| Berkas diagnosa | Disusun dari daftar yang diizinkan. Folder pengguna dan teks dalam tanda kutip dihapus |
| Kode `unsafe` | Hanya panggilan ke Windows di `platform.rs` dan `tokari-devices` |
| Hak akses | Dipasang dan berjalan tanpa hak administrator |
| Pustaka | `cargo deny` di CI untuk celah, lisensi, dan asal |

## Catatan dari `cargo deny`

- **RUSTSEC-2026-0187** (`lopdf`): hanya dipakai tes untuk membaca PDF buatan
  Tokari sendiri, tidak ada di aplikasi.
- **RUSTSEC-2026-0543** (`chrono` tidak dirawat lagi): tidak ada celah yang
  diketahui. Slint juga memakainya, jadi diganti setelah Slint berpindah.

## Yang belum

- Database dan backup belum dienkripsi (KMN-03).
- Installer belum ditandatangani. Lihat [kebijakan tanda tangan](tanda-tangan.md).
- Log audit tidak mengetahui kalau baris paling akhirnya dihapus.
- Berkas Excel yang sengaja dibuat sangat besar bisa menghabiskan memori saat
  diimpor. Impor hanya dari berkas yang dipilih orang yang berhak.
