# Regulasi Indonesia

[Daftar isi](README.md)

> Informasi umum, bukan nasihat pajak atau hukum. Konfirmasikan ke konsultan sebelum versi 1.0. Semua tarif disimpan sebagai pengaturan dengan tanggal berlaku.

## Status pengecekan

| Topik | Status per 27 Desember 2026 |
|---|---|
| MDR QRIS | Cocok dengan pengumuman BCA yang merujuk siaran pers BI |
| PPh final UMKM | Cocok dengan ringkasan DJP dan DDTC; teks PP belum dibaca langsung |
| PPN, Coretax, Permendag 35/2013 | Dari brief lama, belum dicek ulang |
| Topik di bagian "Perlu dicek" | Belum diverifikasi |

## PPN

- Barang non-mewah memakai DPP 11/12 dari harga jual dengan tarif 12%, sehingga beban efektifnya 11%.
- Faktur jenis ini dibuat di Coretax dengan kode transaksi 04.
- Penjualan eceran dilaporkan sebagai faktur digunggung. XML-nya memisahkan harga jual, DPP nilai lain, dan PPN.
- Toko non-PKP tidak boleh menampilkan pungutan PPN di struk.

**Kebutuhan:** status PKP, harga termasuk atau belum termasuk pajak, dan produk bebas PPN (kerangkanya di M3). Ekspor XML Coretax P1.

## PPh final UMKM

- PP 20/2026 mempertahankan tarif 0,5% dengan batas omzet Rp4,8 miliar setahun.
- Yang berhak: orang pribadi, perseroan perorangan, dan koperasi. Fasilitas koperasi dibatasi sampai tahun pajak 2029.
- Batas Rp4,8 miliar dihitung dari omzet gabungan kelompok usaha.
- Omzet sampai Rp500 juta setahun tidak dikenai pajak ini, khusus untuk orang pribadi.

**Kebutuhan:** penghitung omzet berjalan, peringatan mendekati ambang, dan rekap bulanan (P1). Tokari hanya tahu omzet yang tercatat di aplikasinya, jadi tampilkan sebagai perkiraan.

## QRIS

| Kategori | Nominal | MDR per 1 Oktober 2026 |
|---|---|---|
| Usaha mikro | sampai Rp500.000 | 0% |
| Usaha mikro | di atas Rp500.000 | 0,3% |
| Kecil, menengah, besar | sampai Rp100.000 | 0% |
| Kecil, menengah, besar | di atas Rp100.000 | 0,7% |

Pendidikan, SPBU, bansos, dan layanan pemerintah punya tarif sendiri.

- Bank Indonesia melarang pedagang meneruskan MDR ke konsumen. Tokari **tidak menyediakan** biaya tambahan QRIS.
- Pedagang sebaiknya menunggu notifikasi masuk sebelum menyerahkan barang.

## Harga, pembulatan, dan kembalian

- Permendag 35/2013 mewajibkan harga eceran dicantumkan dengan jelas dalam rupiah. Usaha mikro dikecualikan dari kewajiban pencantuman.
- Bila harga label dan harga kasir berbeda, konsumen berhak atas harga terendah. Antrean label rak (D9) mengurangi risiko ini.
- Pembulatan boleh dilakukan bila harga memuat pecahan yang tidak beredar. Tampilkan sebagai baris tersendiri di struk.
- Donasi kembalian hanya dengan persetujuan pembeli, dan dicatat sebagai titipan.

## Perlu dicek

- UU Pelindungan Data Pribadi (UU 27/2022) untuk data pelanggan dan karyawan
- PBJT makanan-minuman sesuai perda setempat
- Masa simpan dokumen pembukuan
- Aturan penjualan rokok, alkohol, dan obat
- Ketentuan izin edar dan label halal
