# Ruztpi Clock

Jam, kalender, dan alarm ringan untuk Raspberry Pi 1 (ARMv6, Alpine Linux, X11). Perintahnya `rclock`.

| Jam | Kalender | Alarm |
|---|---|---|
| ![Jam](docs/jam.png) | ![Kalender](docs/kalender.png) | ![Alarm](docs/alarm.png) |

## Memasang

Dari [apkrepo](https://github.com/dev-sutriadi/apkrepo), setelah paketnya terbit:

```sh
sudo apk update
sudo apk add rclock
```

## Fitur

- Jam analog dan digital, tanggal, dan zona waktu.
- Kalender bulanan dari 1970 sampai 2037, minggu dimulai hari Senin. Titik merah menandai tanggal yang punya alarm.
- Alarm sekali, pada hari tertentu setiap minggu, atau pada satu tanggal (klik ganda tanggal di kalender).
- Saat berbunyi: jendela alarm di depan, bunyi bip, tombol **Tunda 5 menit** dan **Matikan**.

## Dari jam di taskbar

`rclock --calendar` membuka halaman kalender, dan menutupnya bila dipanggil lagi. Alarm yang aktif tetap
berjalan. Tombol **Atur waktu** membuka halaman Tanggal dan Waktu di Ruztpi Control Panel
(`rcontrol datetime`, mulai rcontrol 0.3.0).

## Agar alarm berbunyi

- Program harus berjalan. Menutup jendela selagi ada alarm aktif hanya menyembunyikannya;
  jalankan `rclock` lagi untuk memunculkannya. `Ctrl+Q` menghentikannya.
- Centang **Jalankan saat login** agar ikut menyala bersama desktop. Ini menambah satu baris di
  `~/.icewm/startup`, jadi berlaku pada IceWM (termasuk IceWM dengan taskbar `rdesk`). Bila `rdesk --setup-wm`
  menggantikan IceWM, tambahkan `rclock --background &` di `~/.xinitrc` sebelum baris `exec`.
- Bunyi memakai `aplay` (paket `alsa-utils`). Volume diatur di Ruztpi Control Panel.
- Pi 1 tidak punya baterai jam (RTC). Jam baru benar setelah tersambung ke jaringan (NTP).
  Alarm yang terlewat lebih dari 10 menit, misalnya karena Pi mati, tidak dibunyikan.
- Zona waktu mengikuti sistem, misalnya untuk WITA:
  `sudo apk add tzdata && sudo setup-timezone -z Asia/Makassar`.

## Tombol

| Tombol | Kegunaan |
|---|---|
| `1` `2` `3`, `Tab` | pindah tab |
| panah, `PgUp`/`PgDn`, `Home` | menjelajah kalender |
| `Insert`/`N`, `Enter`, `Spasi`, `Delete` | tambah, ubah, hidup/matikan, hapus alarm |
| `Esc`, `T` | matikan atau tunda alarm yang berbunyi |

Alarm disimpan di `~/.config/rclock/alarms`.

## Membangun

```sh
cargo test --locked
cargo build --locked --release
```

Metadata paket: biner `rclock`, berkas `packaging/rclock.desktop`, ikon `assets/ruztpi-clock-{16,32,48}.png`
(dipasang sebagai `ruztpi-clock`), dependensi saat jalan `font-dejavu alsa-utils`.

Status pengujian: tes otomatis dan layar virtual (Xvfb). Belum diuji di Pi 1 asli.
