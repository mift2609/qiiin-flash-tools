# QiiiN Flash Tools

Toolbox flashing desktop ringan untuk Linux (Rust + egui, binary ±7 MB),
tema gelap bergaya UnlockTool: sidebar kiri (kategori + ikon chipset), panel
fungsi, dan panel log besar di bawah. Semua perintah tampil streaming di log;
aksi berbahaya (flash/erase/unlock/wipe) selalu minta konfirmasi keras dulu.

## Fitur (9 tab)

- **Perangkat** — deteksi USB/ADB/Fastboot/Download Mode/EDL 9008, info HP,
  status FRP + OEM unlock, scrcpy (mirror + virtual display/DeX 1280×800),
  ADB cepat (reboot system/recovery/bootloader/EDL/download, sideload ZIP,
  install APK, push/pull /sdcard), trik matikan sentuh layar utama Z Flip
  (ghost touch, node `/sys/class/sec/tsp1/input/enabled`)
- **Samsung / Odin** — mesin flash pilih: **Brokkr CLI** (LZ4, `--use-pit`,
  wireless TCP 13579, `--reboot-download`) atau **odin4** (`--check-only`
  dry-run, `--efs-clear`, `--bl-update`, `--redownload`); slot
  BL/AP/CP/CSC/USERDATA (`.tar`/`.tar.md5`), heimdall print-pit + PIT dump,
  tulis TWRP ke boot dari Download Mode (`heimdall flash --BOOT` + tunggu adb
  recovery), tombol install odin4/Brokkr dari GitHub
- **Qualcomm EDL** — loader `.mbn`, printgpt, gpt, getstorageinfo, secureboot,
  `r`/`w`/`e` partisi, `rl`/`wl` (backup+restore seluruh partisi), `rf`
  (dump full flash), crypto footer, hapus FRP (`e frp` / `e persistent`),
  factory reset, peek/poke/memcpy, PBL, memory dump, EDL server TCP 5555
- **MediaTek BROM** — mtkclient: printgpt, `r`/`w`/`e` partisi, `rl`/`wl`,
  `rf`, footer, mount FUSE (`fs`, ro + rw), hapus FRP, factory reset,
  `da seccfg unlock/lock`, meta mode, peek, payload kamakiri, brute,
  dumpbrom/SRAM/preloader
- **Unlock / Lock** — fastboot: status unlock/slot/anti-rollback, unlock/lock,
  `oem unlock`, `oem edl`, `-w` format data, erase userdata+metadata; hapus
  pola/PIN lewat TWRP (data user selamat); enable ADB; skip Setup Wizard
  (adb atau edit XML di TWRP); **Siapkan ADB dari TWRP** (tanam kunci ADB
  laptop + adb_enabled + persist usb mtp,adb + lewati setup, gagal = exit
  non-zero, tidak mengaku "selesai"); tweak demo mode + matikan OTA Samsung
- **Partition Mgr** — `fastboot getvar all`, daftar partisi via adb root,
  tipe + ukuran + slot, flash/erase partisi, baca/tulis partisi via `dd`,
  ganti slot a/b, TWRP CLI (install ZIP, push, mount info, log recovery,
  reboot), wipe cache/dalvik/data
- **Backup / Restore** — backup/dump/restore seluruh partisi MTK + EDL,
  backup + restore TWRP (SDBM), daftar backup, restore backup terbaru,
  pull `/sdcard`, verifikasi md5, backup EFS/modemst1 (`dd` via root)
- **Diagnosa** — ringkasan HP, suhu thermal zone, ruang storage, proses
  terberat, logcat → file, dmesg, log recovery, getprop → file, pohon USB +
  kecepatan tiap port, deteksi mode Download/EDL/BROM, cek udev, reload udev
- **Lanjutan** — shell bebas (`{text}` dikutip, `{raw}` mentah), versi semua
  tool, proses flashing yang berjalan, cabut paksa proses flash, dan isi
  udev rules siap salin

## Download & jalan

Ambil dari [Releases](https://github.com/mift2609/qiiin-flash-tools/releases):

- **AppImage** (paling gampang, semua distro x86_64):
  ```sh
  chmod +x QiiiN-Flash-Tools-*.AppImage
  ./QiiiN-Flash-Tools-*.AppImage
  ```
- **Binary** `qiiin-flash-tools-linux-x86_64`:
  ```sh
  chmod +x qiiin-flash-tools-linux-x86_64
  ./qiiin-flash-tools-linux-x86_64
  ```
  Butuh library GUI umum: `libxkbcommon`, `libwayland-client`, `libGL`
  (hampir semua desktop Linux sudah punya).

## Dependensi eksternal (sesuai tab yang dipakai)

| Tab | Tool | Catatan |
|---|---|---|
| Perangkat / ADB / TWRP | `adb` | android-tools / platform-tools |
| Perangkat / Unlock | `fastboot` | |
| Perangkat | `scrcpy` | mirror + virtual display |
| Samsung | `odin4` | tombol install ambil rilis `Llucs/odin4` |
| Samsung | `Brokkr.AppImage` | opsional, mesin utama; tombol install ambil rilis `Gabriel2392/brokkr-flash` |
| Samsung | `heimdall` | `flash --BOOT`, `print-pit` |
| Samsung / Lanjutan | `gh` (GitHub CLI) | unduh rilis + auth |
| MediaTek | `mtk` | `pipx install git+https://github.com/bkerler/mtkclient.git` |
| Qualcomm EDL | `edl` | `pipx install git+https://github.com/bkerler/edl.git` |
| EDL / Samsung | `libusb-1.0`, `libudev` | `sudo apt install libusb-1.0-0 libudev1` |
| pipx | `pipx` | `sudo apt install pipx` |

Akses USB tanpa root butuh udev rules, contoh `/etc/udev/rules.d/52-qiiin-flash-tools.rules`:

```
SUBSYSTEM=="usb", ATTR{idVendor}=="04e8", MODE="0666" # Samsung
SUBSYSTEM=="usb", ATTR{idVendor}=="0e8d", MODE="0666" # MediaTek
SUBSYSTEM=="usb", ATTR{idVendor}=="05c6", MODE="0666" # Qualcomm
SUBSYSTEM=="usb", ATTR{idVendor}=="2717", MODE="0666" # Xiaomi
SUBSYSTEM=="usb", ATTR{idVendor}=="18d1", MODE="0666" # Google
```

lalu `sudo udevadm control --reload-rules && sudo udevadm trigger`.

## Build dari source

```sh
cargo test --release   # 5 tes: quoting shell, template perintah, parsing log, skrip TWRP
cargo build --release
```

Binary hasil: `target/release/qiiin-flash-tools`.

## Kredit

- [mtkclient](https://github.com/bkerler/mtkclient) — MediaTek BROM/preloader (B. Kerler)
- [edl](https://github.com/bkerler/edl) — Qualcomm EDL firehose (B. Kerler)
- [odin4](https://github.com/Llucs/odin4) — protokol Odin untuk Samsung
- [brokkr-flash](https://github.com/Gabriel2392/brokkr-flash) — mesin flash Samsung
  modern (GPL-3.0). Tool ini **memanggil CLI-nya lewat proses terpisah**
  (tidak ada kode Brokkr di dalam binary ini, jadi lisensi proyek ini tetap
  MIT); kalau kamu memakai mesin Brokkr, hormati lisensi GPL-3.0 proyek itu.
- [heimdall](https://gitlab.com/BenjaminDobell/Heimdall) — protokol Download Mode

## Peringatan

⚠️ Flashing itu berisiko: salah file/partisi bisa brick dan menghapus data.
Pastikan firmware sesuai model persis, baterai cukup, kabel bagus, dan backup
dulu. Tool ini hanya menjalankan perintah tool eksternal di atas dan
menampilkan log-nya — tanggung jawab ada di pengguna.

**Sengaja tidak dibuat**: IMEI/network repair dan tulis QCN. Di Indonesia itu
melanggar hukum (pemalsuan identitas perangkat). Backup/restore EFS +
modemst1 tetap ada karena itu sah untuk HP sendiri.

Versi **beta**: fitur masih berkembang, laporkan bug lewat Issues.
