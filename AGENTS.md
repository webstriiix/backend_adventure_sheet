# Panduan agent: Adventure Sheets (backend)

Server REST (Rust, Axum, SQLx, PostgreSQL) untuk character sheet D&D 5e. Klien utamanya
[cli_adventure_sheet](https://github.com/webstriiix/cli_adventure_sheet), yang juga dipakai
sebagai dasar aplikasi Android.

File ini berisi aturan yang tetap. Status terakhir, keputusan, dan pekerjaan berikutnya ada
di [HANDOFF.md](HANDOFF.md). Kontrak API ada di [API_DOCUMENTATION.md](API_DOCUMENTATION.md).
Kalau dokumen dan kode berbeda, kode yang benar; perbaiki dokumennya di PR yang sama.

## Perintah

```bash
cp .env.example .env      # sekali saja, lalu isi nilainya
docker compose up -d      # PostgreSQL di localhost:5432
sqlx migrate run          # wajib sebelum compile pertama dan setelah menambah migrasi
cargo run                 # http://localhost:8080/api/v1
cargo test --locked --no-fail-fast
cargo test --locked --test level_up_test     # satu file tes
```

- SQLx memeriksa query ke database asli **saat compile**. Tanpa `DATABASE_URL` ke database
  yang sudah dimigrasi, build gagal.
- Tes membuat database sementara sendiri, jadi user PostgreSQL-nya harus boleh membuat
  database.
- Lima tes butuh folder `adventure_sheet_json/`, yang tidak ada di git. Di checkout bersih
  hanya lima ini yang boleh gagal:
  - `test_admin_import_with_valid_token_passes_layer`
  - `seed_scratch_db_for_inspection`
  - `test_importer_stores_tool_and_language_proficiencies_idempotent`
  - `test_contract_success_and_error_responses_match_spec`
  - `test_importer_race_lineages`
- CI menjalankan `cargo test` di setiap PR (`test.yml`), selain `test_importer_race_lineages`
  dan `seed_scratch_db_for_inspection`. Tiga tes lain di daftar itu bisa jalan di sana karena
  CI membuat `fluff-backgrounds.json` kosong. `image.yml` hanya meng-compile dan memeriksa
  bahwa image bisa menyala.
- Tes baru jangan bergantung pada `adventure_sheet_json/`, supaya ikut jalan di CI.
- `main` belum rapi menurut `cargo fmt`. Rapikan hanya baris yang kamu ubah, jangan seluruh
  repo di PR fitur.

## Peta kode

| Tempat | Isi |
|---|---|
| `src/routes/mod.rs` | Semua route dan spesifikasi OpenAPI |
| `src/handlers/` | Isi endpoint; urusan karakter di `handlers/characters/` |
| `src/rules.rs` | Rumus D&D: AC, spell slot, modifier |
| `src/models/` | Bentuk tabel dan JSON |
| `src/importers/` | Memasukkan JSON compendium ke database |
| `src/services/auth.rs` | Password dan JWT |
| `migrations/` | Skema, dijalankan otomatis saat server menyala |
| `data/feature_grants.json` | Pilihan yang diberikan oleh fitur class |
| `deploy/`, `Dockerfile`, `render.yaml` | Hosting di Render dan Neon |

## Aturan kode

1. Endpoint atau JSON yang berubah harus ikut diubah di `API_DOCUMENTATION.md`, di PR yang
   sama. Sebagian route dijaga oleh `routes_documented_test` dan `contract_test`.
2. Jangan merusak klien lama. CLI yang sudah terpasang memakai server ini, jadi tambahkan
   field baru, dan jangan menghapus atau mengganti arti field yang ada.
3. API berlaku sama untuk semua klien. Jangan membuat endpoint khusus satu platform.
4. Skema berubah lewat file baru di `migrations/`. Jangan mengubah migrasi yang sudah ada:
   checksum-nya berubah dan server gagal menyala. Jangan menjalankan migrasi manual lewat
   `psql` di database yang dipakai server, karena akibatnya sama.
5. Tabel berisi data per level (`class_features`, `subclass_features`) wajib menyertakan
   `level` di constraint UNIQUE dan di `ON CONFLICT`. Nama seperti "Ability Score
   Improvement" berulang di banyak level dan pernah saling menimpa.
6. Importer harus menyaring `source` dan `edition` dengan jelas. Data sumber berisi entri
   peralihan (`reprintedAs`, `_copy`) yang bisa salah, jadi jangan mengambil baris pertama
   yang namanya cocok.
7. Edisi PHB dan XPHB bernama sama. Cari dengan id, atau nama dan source.
8. Tetap memakai SQLx dan library async. Jangan menambah ORM atau HTTP client yang memblokir.
9. Skrip yang memanggil `docker exec` memakai `-T` untuk `docker compose exec` (tanpa `-t`
   untuk `docker exec`), `psql -P pager=off`, dan batas waktu. Tanpa itu skrip pernah macet
   lebih dari 30 menit.

## Larangan

Repo ini publik, dan image Docker-nya juga.

- Jangan memasukkan `adventure_sheet_json`, data compendium, kalimat dari buku D&D, atau teks
  class homebrew ke kode, tes, migrasi, atau pesan commit. Tulis aturan dengan kalimat
  sendiri.
- Jangan memasukkan `.env`, alamat database, password, atau token. Jangan memintanya lewat
  chat; pemilik mengisinya sendiri.
- Jangan push langsung ke `main`, dan jangan force push. Semua perubahan lewat PR.
- Jangan mengubah atau menghapus data di database online, dan jangan deploy tanpa izin
  pemilik.
- Jangan me-merge branch atau commit dari sebelum 22 Des 2026. Riwayat `main` sudah ditulis
  ulang untuk membuang teks buku, dan merge akan mengembalikannya.

## Merge dan deploy

Merge ke `main` menerbitkan image baru ke GHCR, kecuali kalau yang berubah hanya dokumen.
Server di Render **tidak** mengambilnya sendiri; pemilik harus menekan Manual Deploy. Migrasi
berjalan saat server baru menyala, jadi pastikan aman untuk data yang sudah ada.

Aturan versi pemilik: `A.B.C`, A untuk rilis stabil, B untuk fitur, C untuk perbaikan bug.

## Tugas untuk worker

Setiap tugas menyebut tujuan, file yang boleh disentuh, konteks yang terkait, dan tes yang
harus lolos. Satu worker memakai satu worktree dan satu branch. Dua worker jangan menambah
migrasi bersamaan tanpa menyepakati urutannya.

Selesai berarti tes di atas lolos, selain lima yang disebut kalau datanya tidak ada. Laporkan
file yang berubah, perintah yang dijalankan beserta hasilnya, perubahan kontrak API, dan yang
belum beres. Pemberi tugas tetap membaca diff dan menjalankan tesnya sendiri.

Kalau sebuah keputusan atau status berubah, perbarui `HANDOFF.md` di PR yang sama.
