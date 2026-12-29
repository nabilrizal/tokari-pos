# Keamanan

Laporkan celah keamanan secara tertutup lewat
[Report a vulnerability](https://github.com/nabilrizal/tokari-pos/security/advisories/new),
jangan lewat Issues.

Hanya versi rilis terbaru yang diperbaiki. Catatan penting:

- Database dan berkas backup tidak dienkripsi. Siapa pun yang bisa masuk ke akun Windows Anda bisa
  membaca isinya.
- PIN dan kode pemulihan disimpan sebagai hash Argon2id.
- Log audit berantai mendeteksi perubahan baris, tetapi tidak mendeteksi
  penghapusan baris paling akhir.
- Installer belum ditandatangani. Pembaruan dari dalam aplikasi diperiksa dengan
  tanda tangan Ed25519.

Lihat [tinjauan keamanan](docs/tinjauan-keamanan.md) dan
[kebijakan privasi](docs/privasi.md).
