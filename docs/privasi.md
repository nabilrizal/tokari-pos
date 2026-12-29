# Kebijakan privasi

Berlaku untuk aplikasi Tokari POS yang diunduh dari repositori ini.

## Data toko tetap di komputer Anda

Barang, penjualan, pelanggan, dan pengguna disimpan di
`%LOCALAPPDATA%\TokariPOS` di komputer Anda, dan di folder backup yang Anda
pilih. Pembuat Tokari tidak menerima salinannya. Tokari tidak memakai akun,
iklan, atau pelacak, dan tidak mengirim statistik pemakaian.

Database dan backup tidak dienkripsi. Siapa pun yang memegang berkasnya bisa
membacanya, jadi simpan flashdisk backup di tempat aman.

## Kapan Tokari memakai internet

Pemeriksaan otomatis mati sejak awal. Tokari baru menghubungi internet kalau
Anda menekan Cek pembaruan atau mengizinkan pemeriksaan sekali sehari:

- keterangan dan installer versi baru dari `raw.githubusercontent.com` dan
  `github.com`;
- katalog barcode dari `raw.githubusercontent.com`.

Yang diminta hanya berkasnya. Data toko tidak ikut dikirim. Seperti saat
membuka situs web, GitHub bisa melihat alamat IP Anda; lihat
[pernyataan privasi GitHub](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).

Printer struk jaringan menerima isi struk lewat jaringan lokal, ke alamat yang
Anda isi sendiri.

## Berkas diagnosa

Berkas diagnosa hanya dibuat saat Anda menekan tombolnya, dan tidak dikirim ke
mana pun. Isinya versi, keterangan komputer, jumlah catatan, dan catatan galat,
tanpa nama toko, orang, atau barang.

## Menghapus data

Mencopot Tokari tidak menghapus data toko. Untuk menghapusnya, hapus folder
`%LOCALAPPDATA%\TokariPOS`, `Dokumen\Tokari`, dan salinan di folder backup.

Pertanyaan bisa diajukan lewat
[Issues](https://github.com/nabilrizal/tokari-pos/issues), tanpa menyertakan data
toko.
