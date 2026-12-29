# Kebijakan tanda tangan kode (Code signing policy)

**Keadaan sekarang: installer belum ditandatangani.** Pendaftaran ke SignPath
Foundation belum dilakukan. Sampai disetujui, cocokkan SHA-256 installer dengan
`SHA256SUMS.txt` di halaman rilis.

Setelah disetujui, bagian ini berlaku:

> Free code signing provided by [SignPath.io](https://about.signpath.io),
> certificate by [SignPath Foundation](https://signpath.org)

## Peran

- Penulis dan peninjau: [nabilrizal](https://github.com/nabilrizal). Perubahan
  dari orang lain ditinjau dulu sebelum digabung.
- Penyetuju tanda tangan: [nabilrizal](https://github.com/nabilrizal). Setiap
  rilis disetujui satu per satu.

Semua yang punya akses memakai verifikasi dua langkah di GitHub dan SignPath.

## Yang ditandatangani

Hanya `tokari.exe` dan installernya, hasil build GitHub Actions dari repositori
ini. Nama produknya selalu "Tokari POS".

## Privasi

Lihat [kebijakan privasi](privasi.md).

## Tanda tangan pembaruan

Terpisah dari itu, keterangan rilis dan katalog barcode ditandatangani dengan
kunci Ed25519 milik proyek. Kunci publiknya tertanam di aplikasi, dan Tokari
menolak pembaruan yang tanda tangan atau SHA-256-nya tidak cocok. Kunci
rahasianya tidak disimpan di repositori.

## Langkah pendaftaran, untuk pemilik proyek

1. Nyalakan verifikasi dua langkah di GitHub.
2. Baca [syarat SignPath Foundation](https://signpath.org/terms.html), lalu isi
   formulir di [signpath.org/apply](https://signpath.org/apply.html).
3. Setelah disetujui, pasang aplikasi SignPath di repositori dan simpan token
   API sebagai rahasia GitHub Actions.
4. Tambahkan langkah tanda tangan di CI, lalu ubah paragraf pertama halaman ini.
