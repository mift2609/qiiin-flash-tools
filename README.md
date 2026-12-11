# QiiiN Flash Tools

Toolbox flashing desktop ringan untuk Linux (Rust + egui, binary ±7 MB),
tampilan tema gelap dengan kartu merek dan panel log lengkap di samping.
Semua perintah tampil streaming di log; aksi berbahaya (flash/erase/unlock/
wipe) selalu minta konfirmasi dulu.

## Fitur

- **Perangkat** — deteksi USB/ADB/Fastboot, info perangkat, auto scrcpy
  (mirror + virtual display/DeX 1280×800)
- **Samsung** — flash native gaya Odin/Brokkr: slot BL/AP/CP/CSC/USERDATA
  (`.tar`/`.tar.md5`), deteksi Download Mode, priksa file+PIT tanpa flash,
  flash dengan konfirmasi keras (mesin: `odin4` open source eksternal;
  tombol buka Brokkr Flash tetap ada sebagai cadangan)
- **ADB** — reboot (system/recovery/bootloader/EDL), sideload ZIP,
  install APK, info perangkat
- **Fastboot** — flash/erase partisi, format data, cek unlock Xiaomi,
  reboot EDL, unlock/lock bootloader
- **MediaTek** — mtkclient: install, printgpt, format data, backup partisi, GUI
- **Qualcomm EDL** — cek 9008, install edl, printgpt, reset, format data
- **Recovery/TWRP** — deteksi TWRP, sideload, push + install ZIP via
  `twrp install`, backup/restore, wipe cache/dalvik/data, install Magisk,
  skip Setup Wizard, **Siapke ADB saka TWRP** (tanam kunci ADB laptop +
  adb debugging on + skip setup, supaya setelah reboot langsung terdeteksi
  adb/scrcpy tanpa sentuh layar HP — berguna bila layar utama rusak)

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

| Tab | Tool |
|---|---|
| ADB / TWRP | `adb` (android-tools / platform-tools) |
| Fastboot | `fastboot` |
| Samsung | `odin4` (opsional: Brokkr Flash AppImage) |
| MediaTek | `mtk` — tombol install di app memakai `pipx install git+https://github.com/bkerler/mtkclient.git` |
| Qualcomm EDL | `edl` — tombol install memakai `pipx install git+https://github.com/bkerler/edl.git` |
| scrcpy | `scrcpy` |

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
cargo build --release
```

## Peringatan

⚠️ Flashing itu berisiko: salah file/partisi bisa brick dan menghapus data.
Pastikan firmware sesuai model persis, baterai cukup, kabel bagus, dan backup
dulu. Tool ini hanya menjalankan perintah tool eksternal di atas dan
menampilkan log-nya — tanggung jawab ada di pengguna.

Versi **beta**: fitur masih berkembang, laporkan bug lewat Issues.
