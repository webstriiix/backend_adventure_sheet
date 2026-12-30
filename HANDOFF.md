# Handoff: Adventure Sheets (backend)

Keadaan per 30 Des 2026. Aturan yang tetap ada di [AGENTS.md](AGENTS.md).

## Status

- Server online menjalankan `589510e` (deploy 30 Des 2026): sisa pemakaian fitur di server dan HP
  dari kenaikan CON sudah aktif. HP dari Tough, Boon of Fortitude, Dwarf, dan Draconic Sorcerer
  masuk `main` sesudahnya dan butuh deploy. CLI 0.12.0 bisa menimpa HP baru saat level diubah di
  form edit atau feat dihapus, jadi rilis CLI yang memuat ulang karakter lebih dulu.
- Lima tes gagal di checkout bersih karena butuh data yang tidak ada di git; lihat AGENTS.md.
  Job `test` di CI wajib lolos sebelum merge ke `main`.
- Sudah ada: akun, karakter, level up dan down, multiclass, spell, inventory, rest, feat,
  weapon mastery, pilihan class (`optional-features`), impor compendium, mode server privat.

## Pekerjaan berikutnya

Belum ada yang diminta secara khusus. Tanyakan prioritas ke pemilik sebelum memulai.
Kekurangan yang diketahui:

- AC di `/characters/{id}/sheet` masih rumus dasar tanpa fitur class. CLI menghitung AC
  sendiri dan tidak memakai angka ini.
- Sisa pemakaian fitur apa pun bisa dibaca lewat `GET /characters/{id}/resources`, dan rest
  mengisinya ulang. CLI 0.12.0 ke bawah belum memakainya. Server tidak mengenal fitur yang
  hanya kembali satu pemakaian saat short rest; klien harus mengirim angkanya sendiri.
- Fighting style, invocation, dan metamagic tidak ada di manifest progression; CLI menghitung
  slotnya sendiri.
- HP tambahan dari Tough dan Draconic Resilience belum dihitung.
- Kenaikan CON lewat ASI menambah HP maksimum. Pilihan yang dibuat sebelum itu
  (`character_asi_choices.max_hp_gain` kosong) tidak dikoreksi, karena pemain mungkin sudah
  membetulkan HP-nya sendiri.
- `RENDER_DEPLOY_HOOK` belum dipasang (dicek di log 27 Des), jadi deploy masih manual.

## Keputusan pemilik

Jangan diubah atau ditawarkan ulang tanpa diminta.

| Keputusan | Alasan atau catatan |
|---|---|
| Hosting di Render gratis dan Neon | Tunnel ditolak. Panduan di `deploy/README.md` |
| Server boleh tidur | Ping otomatis dan paket berbayar sudah ditolak |
| Image di-compile di GitHub, bukan di server | Paket gratis terlalu kecil untuk compile |
| Server online tertutup: tanpa signup, compendium wajib login, impor mati | Data compendium tidak boleh terbuka untuk umum |
| Pengguna lain menjalankan server sendiri dengan datanya sendiri | Hak cipta |
| Lisensi MIT OR Apache-2.0 | Tag sampai v0.2.1 tetap BSL, kode antara itu AGPL |

## Jebakan

- Neon harus memakai alamat tanpa pooling (host tanpa `-pooler`), karena migrasi.
- Render gratis berhenti setelah 15 menit tanpa permintaan. Saat itu klien bisa menerima 429
  atau 502 berisi HTML.
- Deploy pernah tercatat gagal karena timeout padahal servernya menyala. Cek
  `/api/v1/check_health` sebelum mengulang.
- Database lokal dan online terpisah. Perubahan data di satu sisi tidak ikut ke sisi lain.
- `/progression/preview` selalu mengirim semua level; hanya status yang bergantung pada level.
  CLI bergantung pada ini.
- Setelah data class, lineage, atau `feature_grants` berubah, pengguna CLI perlu menekan `R`
  di daftar karakter.
- Build mengunduh Swagger UI dari GitHub. Di jaringan tertutup, arahkan
  `SWAGGER_UI_DOWNLOAD_URL` ke salinan sendiri.
