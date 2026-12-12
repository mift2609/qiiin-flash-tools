use eframe::egui;
use std::io::Read;
use std::time::{Duration, Instant};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(PartialEq, Clone, Copy)]
enum Tab { Perangkat, Samsung, Edl, Mtk, Unlock, Partisi, Backup, Diagnosa, Lanjutan }

#[derive(PartialEq, Clone, Copy)]
enum Engine { Brokkr, Odin4 }

/// Tingkat bahaya: 0 tanpa konfirmasi, 1 konfirmasi, 2 konfirmasi keras.
const AMAN: u8 = 0;
const KONF: u8 = 1;
const HARD: u8 = 2;

/// Satu tombol = satu perintah shell bertemplate.
/// Placeholder wajib (otomatis diberi tanda kutip): {part} {file} {folder} {twrp} {text}.
/// {loader} opsional -> "--loader 'x'" atau kosong. {raw} = teks mentah tanpa kutip.
struct Act {
    label: &'static str,
    cmd: &'static str,
    danger: u8,
    note: &'static str,
}

fn a(label: &'static str, cmd: &'static str, danger: u8, note: &'static str) -> Act {
    Act { label, cmd, danger, note }
}

/// Pasang kunci adb + aktifkan adb + lewati setup dari TWRP. Kalau kunci gagal
/// tertanam, skrip keluar dengan error (tidak mengaku "selesai" palsu).
const PREP_SCRIPT: &str = concat!(
    "set -eo pipefail; ",
    "PUB=\"$HOME/.android/adbkey.pub\"; ",
    "[ -f \"$PUB\" ] || adb keygen \"$HOME/.android/adbkey\" >/dev/null 2>&1 || true; ",
    "[ -f \"$PUB\" ] || { echo 'GAGAL: ~/.android/adbkey.pub tidak ada'; exit 1; }; ",
    "echo '== kunci adb laptop =='; cut -c1-40 \"$PUB\"; ",
    "echo '== push kunci ke HP =='; ",
    "adb push \"$PUB\" /tmp/laptop_adbkey.pub; ",
    "echo '== mount /data + tanam kunci =='; ",
    "adb shell twrp mount data || true; ",
    "adb shell 'mkdir -p /data/misc/adb; touch /data/misc/adb/adb_keys; ",
    "grep -qF \"$(cat /tmp/laptop_adbkey.pub)\" /data/misc/adb/adb_keys || { printf \"\\n\" >> /data/misc/adb/adb_keys; cat /tmp/laptop_adbkey.pub >> /data/misc/adb/adb_keys; printf \"\\n\" >> /data/misc/adb/adb_keys; }; ",
    "chmod 640 /data/misc/adb/adb_keys; ",
    "chown system:shell /data/misc/adb/adb_keys 2>/dev/null || chown 1000:2000 /data/misc/adb/adb_keys 2>/dev/null || true; ",
    "restorecon /data/misc/adb/adb_keys 2>/dev/null || true; ls -l /data/misc/adb/adb_keys'; ",
    "echo '== verifikasi kunci =='; ",
    "if adb shell 'grep -qF \"$(cat /tmp/laptop_adbkey.pub)\" /data/misc/adb/adb_keys'; then echo 'KUNCI TERTANAM di /data/misc/adb/adb_keys'; ",
    "else echo 'GAGAL: kunci tidak tertanam — /data tidak ter-mount atau twrp mount gagal'; exit 1; fi; ",
    "echo '== adb_enabled + lewati setup (settings xml) =='; ",
    "adb shell 'for f in /data/system/users/0/settings_global.xml /data/system/users/0/settings_secure.xml; do ",
    "if [ -f \"$f\" ]; then ",
    "sed -i \"s/name=\\\"adb_enabled\\\" value=\\\"0\\\"/name=\\\"adb_enabled\\\" value=\\\"1\\\"/; ",
    "s/name=\\\"device_provisioned\\\" value=\\\"0\\\"/name=\\\"device_provisioned\\\" value=\\\"1\\\"/; ",
    "s/name=\\\"user_setup_complete\\\" value=\\\"0\\\"/name=\\\"user_setup_complete\\\" value=\\\"1\\\"/\" \"$f\"; ",
    "echo \"$f diedit\"; grep -o \"name=\\\"[a-z_]*\\\" value=\\\"[01]\\\"\" \"$f\" | grep -E \"adb_enabled|device_provisioned|user_setup_complete\"; ",
    "else echo \"$f tidak ada (belum boot pertama)\"; fi; done'; ",
    "echo '== persist usb config =='; ",
    "adb shell 'mkdir -p /data/property; printf \"mtp,adb\\n\" > /data/property/persist.sys.usb.config; chmod 600 /data/property/persist.sys.usb.config; cat /data/property/persist.sys.usb.config'; ",
    "echo 'SELESAI: reboot system, lalu cek adb devices / buka scrcpy dari tab Perangkat.'"
);

struct App {
    tab: Tab,
    log: Vec<String>,
    /// baris log terakhir adalah baris progress (boleh ditimpa)
    last_progress: bool,
    started: Option<Instant>,
    last_output: Option<Instant>,
    last_result: String,
    rx: Receiver<String>,
    tx: Sender<String>,
    running: bool,
    confirm: Option<(String, String)>, // (pesan, perintah shell)
    // input bersama
    partition: String,
    file: Option<String>,
    folder: Option<String>,
    loader: Option<String>,
    text: String,
    // samsung
    samsung: [Option<String>; 5], // BL, AP, CP, CSC, USERDATA
    samsung_reboot: bool,
    samsung_pit: Option<String>,
    samsung_efs_clear: bool,
    samsung_bl_update: bool,
    samsung_redownload: bool,
    engine: Engine,
    twrp_img: Option<String>,
    // status tool (di-cache: tidak dihitung setiap frame)
    tools: Vec<(&'static str, bool)>,
}

fn shq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn basename(p: &str) -> String {
    std::path::Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string())
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn brokkr_bin() -> Option<String> {
    let appimg = format!("{}/.local/bin/Brokkr.AppImage", home());
    if std::path::Path::new(&appimg).exists() {
        return Some(appimg);
    }
    if tool_ok("brokkr") { Some("brokkr".into()) } else { None }
}

/// Kalau TWRP b2q sudah ada di ~/zflip3, path diisi otomatis supaya tinggal klik.
fn default_twrp() -> Option<String> {
    let p = format!("{}/zflip3/twrp-b2q-recovery.img", home());
    if std::path::Path::new(&p).exists() { Some(p) } else { None }
}

/// Tool eksternal yang sudah terinstall (dipanggil jarang, bukan setiap frame).
fn tool_ok(name: &str) -> bool {
    Command::new("bash")
        .args(["-lc", &format!("command -v {name}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            tab: Tab::Perangkat,
            log: vec!["QiiiN Flash Tools 0.2.3 siap. Tidak ada yang di-flash tanpa konfirmasi.".into()],
            last_progress: false,
            started: None,
            last_output: None,
            last_result: String::new(),
            rx,
            tx,
            running: false,
            confirm: None,
            partition: "boot".into(),
            file: None,
            folder: None,
            loader: None,
            text: String::new(),
            samsung: [None, None, None, None, None],
            samsung_reboot: true,
            samsung_pit: None,
            samsung_efs_clear: false,
            samsung_bl_update: false,
            samsung_redownload: false,
            engine: Engine::Brokkr,
            twrp_img: default_twrp(),
            tools: Vec::new(),
        }
    }

    fn refresh_tools(&mut self) {
        self.tools = vec![
            ("adb", tool_ok("adb")),
            ("fastboot", tool_ok("fastboot")),
            ("odin4", tool_ok("odin4")),
            ("Brokkr", brokkr_bin().is_some()),
            ("mtkclient", tool_ok("mtk")),
            ("edl", tool_ok("edl")),
            ("heimdall", tool_ok("heimdall")),
            ("scrcpy", tool_ok("scrcpy")),
        ];
        if self.engine == Engine::Brokkr && brokkr_bin().is_none() {
            self.engine = Engine::Odin4;
        }
    }

    fn tool(&self, name: &str) -> bool {
        self.tools.iter().any(|(n, ok)| *n == name && *ok)
    }

    /// Perintah shell final dari template; Err kalau input wajib belum diisi.
    fn fill(&self, tpl: &str) -> Result<String, String> {
        if tpl.contains("{raw}") && self.text.trim().is_empty() {
            return Err("masih kosong: text".into());
        }
        let mut out = tpl.to_string();
        // folder belum dipilih: biarkan shell yang bikin folder
        // ~/tarik-twrp/<model>_<serial>_<tanggal jam> (nama HP + tanggal otomatis)
        let mut pre = String::new();
        let auto_folder = out.contains("{folder}") && self.folder.is_none();
        if auto_folder {
            pre.push_str(
                "H=$(adb shell getprop ro.product.model 2>/dev/null | tr -d '\\r'); \
                 S=$(adb shell getprop ro.serialno 2>/dev/null | tr -d '\\r'); \
                 [ -n \"$H\" ] || H=hp; \
                 AUTOFOLDER=\"$HOME/tarik-twrp/${H}_${S}_$(date +%F_%H%M)\"; \
                 mkdir -p \"$AUTOFOLDER\"; echo \"folder: $AUTOFOLDER\"; ",
            );
        }
        if auto_folder {
            // tanpa kutip: harus jadi ekspansi shell, bukan teks literal
            out = out.replace("{folder}", "\"$AUTOFOLDER\"");
        }
        for key in ["part", "file", "folder", "twrp", "text"] {
            let ph = format!("{{{key}}}");
            if out.contains(&ph) {
                let v = match key {
                    "part" => (!self.partition.trim().is_empty()).then(|| self.partition.clone()),
                    "file" => self.file.clone(),
                    "folder" => self.folder.clone(),
                    "twrp" => self.twrp_img.clone(),
                    "text" => (!self.text.trim().is_empty()).then(|| self.text.clone()),
                    _ => None,
                };
                match v {
                    Some(v) => out = out.replace(&ph, &shq(&v)),
                    None => return Err(format!("masih kosong: {key}")),
                }
            }
        }
        let ph = "{loader}";
        if out.contains(ph) {
            let v = self
                .loader
                .as_ref()
                .map(|p| format!("--loader {}", shq(p)))
                .unwrap_or_default();
            out = out.replace(ph, &v);
        }
        out = out.replace("{raw}", self.text.trim());
        if auto_folder {
            out = format!("{pre}{out}");
        }
        Ok(out)
    }

    /// Perintah flash Samsung. "Periksa dulu" SELALU memakai odin4: Brokkr tidak
    /// punya dry-run, jadi tombol periksa tidak boleh malah men-flash.
    fn samsung_cmd(&self, check_only: bool) -> Option<String> {
        let flags = ["-b", "-a", "-c", "-s", "-u"];
        let mut parts: Vec<String> = Vec::new();
        for (i, slot) in self.samsung.iter().enumerate() {
            if let Some(p) = slot {
                parts.push(format!("{} {}", flags[i], shq(p)));
            }
        }
        let engine = if check_only { Engine::Odin4 } else { self.engine };
        if matches!(engine, Engine::Brokkr) {
            if let Some(pit) = &self.samsung_pit {
                parts.push(format!("--use-pit {}", shq(pit)));
            }
        }
        if parts.is_empty() {
            return None;
        }
        let body = parts.join(" ");
        let cmd = match engine {
            // Brokkr (Qt) tanpa display: paksa offscreen supaya jalan headless.
            Engine::Brokkr => {
                let bin = brokkr_bin().unwrap_or_else(|| "brokkr".into());
                let tail = if self.samsung_reboot { "" } else { " --no-reboot" };
                format!("QT_QPA_PLATFORM=offscreen {} {body}{tail}", shq(&bin))
            }
            Engine::Odin4 => {
                // urutan: file slot -> flag khusus -> tail (tes memakai ends_with)
                if self.samsung_bl_update {
                    parts.push("--bl-update".into());
                }
                if self.samsung_efs_clear {
                    parts.push("--efs-clear".into());
                }
                if self.samsung_redownload {
                    parts.push("--redownload".into());
                }
                let body = parts.join(" ");
                let tail = if check_only {
                    " --verbose --check-only"
                } else if self.samsung_reboot {
                    " --verbose --reboot"
                } else {
                    " --verbose"
                };
                format!("odin4 {body}{tail}")
            }
        };
        Some(cmd)
    }

    fn run(&mut self, args: Vec<String>) {
        if self.running {
            self.log.push("Masih ada perintah berjalan, tunggu dulu.".into());
            return;
        }
        self.log.push(format!("$ {}", args.join(" ")));
        self.last_progress = false;
        self.running = true;
        self.started = Some(Instant::now());
        self.last_output = Some(Instant::now());
        self.last_result.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            match Command::new(&args[0])
                .args(&args[1..])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(mut child) => {
                    let mut handles = vec![];
                    if let Some(out) = child.stdout.take() {
                        handles.push(spawn_reader(out, tx.clone()));
                    }
                    if let Some(err) = child.stderr.take() {
                        handles.push(spawn_reader(err, tx.clone()));
                    }
                    let st = child.wait();
                    for h in handles {
                        let _ = h.join();
                    }
                    let code = st.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
                    let _ = tx.send(format!(
                        "[{}: {}]",
                        if code == 0 { "selesai" } else { "gagal" },
                        st.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string())
                    ));
                    let _ = tx.send(format!("\u{1}DONE:{code}"));
                }
                Err(e) => {
                    let _ = tx.send(format!("[gagal: {e}]"));
                    let _ = tx.send("\u{1}DONE:-1".into());
                }
            }
        });
    }

    fn run_sh(&mut self, script: &str) {
        // stdbuf: output tidak ditahan buffer, log keluar baris per baris
        self.run(vec![
            "bash".into(),
            "-lc".into(),
            format!("stdbuf -oL -eL bash -lc {}", shq(script)),
        ]);
    }

    fn ask(&mut self, msg: &str, cmd: String) {
        self.confirm = Some((format!("{msg}\n\nPerintah:\n{cmd}"), cmd));
    }
}

/// Baca output per potongan. Segmen yang diakhiri \r = baris progress, ditandai
/// \u{2} supaya hanya menimpa baris progress sebelumnya (log lain tetap utuh).
fn spawn_reader<R: Read + Send + 'static>(mut r: R, tx: Sender<String>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut cur: Vec<u8> = Vec::new();
        let emit = |cur: &mut Vec<u8>, tx: &Sender<String>, progress: bool| {
            if cur.is_empty() {
                return;
            }
            let line = String::from_utf8_lossy(cur).trim_end().to_string();
            cur.clear();
            if line.trim().is_empty() {
                return;
            }
            if progress {
                let _ = tx.send(format!("\u{2}{line}"));
            } else {
                let _ = tx.send(line);
            }
        };
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for &b in &buf[..n] {
                        if b == b'\n' {
                            emit(&mut cur, &tx, false);
                        } else if b == b'\r' {
                            emit(&mut cur, &tx, true);
                        } else {
                            cur.push(b);
                        }
                    }
                }
            }
        }
        emit(&mut cur, &tx, false);
    })
}

// ---- Tema gelap ----
use egui::{Color32, RichText, Stroke};
const BG: Color32 = Color32::from_rgb(16, 18, 24);
const PANEL: Color32 = Color32::from_rgb(24, 27, 36);
const CARD: Color32 = Color32::from_rgb(32, 36, 48);
const ORANGE: Color32 = Color32::from_rgb(245, 124, 0);
const TXT: Color32 = Color32::from_rgb(235, 238, 245);
const MUTED: Color32 = Color32::from_rgb(150, 158, 175);
const OKC: Color32 = Color32::from_rgb(46, 200, 90);
const ERRC: Color32 = Color32::from_rgb(235, 80, 70);
const WARNC: Color32 = Color32::from_rgb(255, 180, 60);
static CUR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xF57C00);

fn set_cur(c: Color32) {
    CUR.store(
        ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
}
fn cur() -> Color32 {
    let v = CUR.load(std::sync::atomic::Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn btn(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let c = cur();
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).size(13.0))
            .fill(Color32::from_rgb(c.r() / 2 + 30, c.g() / 2 + 30, c.b() / 2 + 30))
            .stroke(Stroke::new(1.0_f32, c))
            .rounding(8.0)
            .min_size(egui::vec2(0.0, 30.0)),
    )
}

fn btn_danger(ui: &mut egui::Ui, text: &str, danger: u8) -> egui::Response {
    let col = match danger {
        HARD => ERRC,
        KONF => WARNC,
        _ => cur(),
    };
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).size(13.0))
            .fill(Color32::from_rgb(col.r() / 4 + 26, col.g() / 4 + 26, col.b() / 4 + 26))
            .stroke(Stroke::new(1.0_f32, col))
            .rounding(8.0)
            .min_size(egui::vec2(0.0, 30.0)),
    )
}

fn tab_color(t: Tab) -> Color32 {
    match t {
        Tab::Perangkat => ORANGE,
        Tab::Samsung => Color32::from_rgb(20, 64, 160),
        Tab::Edl => Color32::from_rgb(192, 57, 43),
        Tab::Mtk => Color32::from_rgb(142, 68, 173),
        Tab::Unlock => Color32::from_rgb(46, 160, 67),
        Tab::Partisi => Color32::from_rgb(0, 150, 160),
        Tab::Backup => Color32::from_rgb(211, 84, 0),
        Tab::Diagnosa => Color32::from_rgb(60, 140, 190),
        Tab::Lanjutan => Color32::from_rgb(110, 120, 140),
    }
}

fn tab_name(t: Tab) -> &'static str {
    match t {
        Tab::Perangkat => "Perangkat",
        Tab::Samsung => "Samsung / Odin",
        Tab::Edl => "Qualcomm EDL",
        Tab::Mtk => "MediaTek BROM",
        Tab::Unlock => "Unlock / Lock",
        Tab::Partisi => "Manajer Partisi",
        Tab::Backup => "Backup / Restore",
        Tab::Diagnosa => "Diagnosa",
        Tab::Lanjutan => "Lanjutan",
    }
}

fn tab_sub(t: Tab) -> &'static str {
    match t {
        Tab::Perangkat => "deteksi USB/ADB",
        Tab::Samsung => "flash mode Odin",
        Tab::Edl => "mode 9008",
        Tab::Mtk => "preloader / BROM",
        Tab::Unlock => "FRP + bootloader",
        Tab::Partisi => "baca / tulis / hapus",
        Tab::Backup => "dump + restore",
        Tab::Diagnosa => "log + sensor + USB",
        Tab::Lanjutan => "shell + peek / poke",
    }
}

const ALL_TABS: [Tab; 9] = [
    Tab::Perangkat, Tab::Samsung, Tab::Edl, Tab::Mtk, Tab::Unlock, Tab::Partisi, Tab::Backup,
    Tab::Diagnosa, Tab::Lanjutan,
];

/// Ikon digambar dengan painter: HP / chip / gembok, warna sesuai kategori.
fn draw_icon(p: &egui::Painter, rect: egui::Rect, t: Tab, c: Color32) {
    let ctr = rect.center();
    match t {
        Tab::Edl | Tab::Mtk => {
            let r = egui::Rect::from_center_size(ctr, egui::vec2(18.0, 18.0));
            p.rect_filled(r, 3.0, c);
            p.rect_filled(egui::Rect::from_center_size(ctr, egui::vec2(8.0, 8.0)), 2.0, PANEL);
            for i in -1..=1 {
                let o = i as f32 * 7.0;
                p.line_segment([egui::pos2(ctr.x + o, r.top() - 5.0), egui::pos2(ctr.x + o, r.top())], Stroke::new(2.0_f32, c));
                p.line_segment([egui::pos2(ctr.x + o, r.bottom()), egui::pos2(ctr.x + o, r.bottom() + 5.0)], Stroke::new(2.0_f32, c));
                p.line_segment([egui::pos2(r.left() - 5.0, ctr.y + o), egui::pos2(r.left(), ctr.y + o)], Stroke::new(2.0_f32, c));
                p.line_segment([egui::pos2(r.right(), ctr.y + o), egui::pos2(r.right() + 5.0, ctr.y + o)], Stroke::new(2.0_f32, c));
            }
        }
        Tab::Unlock => {
            let r = egui::Rect::from_center_size(ctr, egui::vec2(15.0, 13.0));
            p.rect_filled(r, 3.0, c);
            p.circle_stroke(egui::pos2(ctr.x, r.top() - 1.0), 6.0, Stroke::new(2.5_f32, c));
        }
        Tab::Partisi | Tab::Backup => {
            for i in -1..=1 {
                let y = ctr.y + i as f32 * 7.0;
                p.rect_filled(egui::Rect::from_center_size(egui::pos2(ctr.x, y), egui::vec2(18.0, 5.0)), 2.0, c);
            }
        }
        Tab::Diagnosa => {
            let r = egui::Rect::from_center_size(ctr, egui::vec2(21.0, 15.0));
            p.rect_stroke(r, 3.0, Stroke::new(1.6_f32, c));
            let y = ctr.y;
            p.add(egui::Shape::line(
                vec![
                    egui::pos2(r.left() + 2.0, y),
                    egui::pos2(ctr.x - 5.0, y),
                    egui::pos2(ctr.x - 2.0, y - 6.0),
                    egui::pos2(ctr.x + 1.0, y + 6.0),
                    egui::pos2(ctr.x + 4.0, y),
                    egui::pos2(r.right() - 2.0, y),
                ],
                Stroke::new(2.0_f32, c),
            ));
        }
        Tab::Lanjutan => {
            p.circle_stroke(ctr, 8.0, Stroke::new(2.0_f32, c));
            p.line_segment([egui::pos2(ctr.x, ctr.y - 12.0), egui::pos2(ctr.x, ctr.y)], Stroke::new(2.0_f32, c));
            p.line_segment([egui::pos2(ctr.x, ctr.y), egui::pos2(ctr.x + 8.0, ctr.y + 6.0)], Stroke::new(2.0_f32, c));
        }
        _ => {
            let r = egui::Rect::from_center_size(ctr, egui::vec2(16.0, 28.0));
            p.rect_filled(r, 4.0, c);
            p.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(r.left() + 2.5, r.top() + 4.0),
                    egui::pos2(r.right() - 2.5, r.bottom() - 5.0),
                ),
                2.0,
                PANEL,
            );
            p.circle_filled(egui::pos2(ctr.x, r.bottom() - 3.0), 1.6, Color32::WHITE);
        }
    }
}

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(10, 12, 16);
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.hovered.bg_fill = Color32::from_rgb(44, 50, 66);
    v.widgets.active.bg_fill = Color32::from_rgb(54, 60, 78);
    v.selection.bg_fill = ORANGE;
    v.override_text_color = Some(TXT);
    ctx.set_visuals(v);
    let mut st = (*ctx.style()).clone();
    st.spacing.item_spacing = egui::vec2(8.0, 8.0);
    st.spacing.button_padding = egui::vec2(12.0, 6.0);
    ctx.set_style(st);
}

// ---- widget input bersama ----
fn file_row(ui: &mut egui::Ui, title: &str, slot: &mut Option<String>, exts: &[&str]) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).color(MUTED).size(12.0));
        let name = slot
            .as_ref()
            .map(|p| basename(p))
            .unwrap_or_else(|| "(belum dipilih)".into());
        ui.label(RichText::new(name).color(if slot.is_some() { TXT } else { MUTED }).size(12.0));
        if btn(ui, "Pilih").clicked() {
            if let Some(f) = rfd::FileDialog::new().set_title(title).add_filter("file", exts).pick_file() {
                *slot = Some(f.to_string_lossy().into_owned());
            }
        }
        if slot.is_some() && btn(ui, "Hapus pilihan").clicked() {
            *slot = None;
        }
    });
}

fn folder_row(ui: &mut egui::Ui, title: &str, slot: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).color(MUTED).size(12.0));
        let name = slot.clone().unwrap_or_else(|| "(belum dipilih)".into());
        ui.label(RichText::new(name).color(if slot.is_some() { TXT } else { MUTED }).size(12.0));
        if btn(ui, "Pilih folder").clicked() {
            if let Some(d) = rfd::FileDialog::new().set_title(title).pick_folder() {
                *slot = Some(d.to_string_lossy().into_owned());
            }
        }
        if slot.is_some() && btn(ui, "Hapus pilihan").clicked() {
            *slot = None;
        }
    });
}

fn text_row(ui: &mut egui::Ui, title: &str, val: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).color(MUTED).size(12.0));
        ui.add(egui::TextEdit::singleline(val).desired_width(240.0).hint_text(hint));
    });
}

fn group(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().size(15.0).color(TXT));
        ui.label(RichText::new(sub).size(11.5).color(MUTED));
    });
}

fn hint(ui: &mut egui::Ui, txt: &str) {
    ui.label(RichText::new(txt).size(11.5).color(MUTED));
}

fn daftar_slot(app: &App) -> String {
    ["BL", "AP", "CP", "CSC", "USERDATA"]
        .iter()
        .enumerate()
        .filter_map(|(i, s)| app.samsung[i].as_ref().map(|p| format!("{s}: {p}")))
        .collect::<Vec<_>>()
        .join("\n")
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        while let Ok(line) = self.rx.try_recv() {
            if let Some(code) = line.strip_prefix("\u{1}DONE:") {
                self.last_progress = false;
                self.running = false;
                let dur = self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                self.last_result = if code == "0" {
                    format!("SELESAI ({}:{:02})", dur / 60, dur % 60)
                } else {
                    format!("GAGAL, exit {code} ({}:{:02})", dur / 60, dur % 60)
                };
            } else if let Some(prog) = line.strip_prefix('\u{2}') {
                self.last_output = Some(Instant::now());
                if self.last_progress && !self.log.is_empty() {
                    *self.log.last_mut().unwrap() = prog.to_string();
                } else {
                    self.log.push(prog.to_string());
                    self.last_progress = true;
                }
            } else {
                self.last_output = Some(Instant::now());
                self.log.push(line);
                self.last_progress = false;
            }
            if self.log.len() > 5000 {
                self.log.drain(..1000);
            }
        }
        if self.running {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        apply_theme(ctx);
        set_cur(tab_color(self.tab));

        // ---- dialog konfirmasi ----
        if let Some((msg, cmd)) = self.confirm.clone() {
            let mut open = true;
            egui::Window::new("Konfirmasi dulu")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(&msg);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if btn_danger(ui, "Ya, jalankan", HARD).clicked() {
                            self.confirm = None;
                            self.run_sh(&cmd);
                        }
                        if btn(ui, "Batal").clicked() {
                            self.confirm = None;
                        }
                    });
                });
            if !open {
                self.confirm = None;
            }
        }

        // ---- baris atas ----
        egui::TopBottomPanel::top("head")
            .frame(egui::Frame::none().fill(PANEL).inner_margin(10.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, 11.0, ORANGE);
                    let ctr = rect.center();
                    let pts = vec![
                        egui::pos2(ctr.x + 5.0, ctr.y - 13.0),
                        egui::pos2(ctr.x - 8.0, ctr.y + 2.0),
                        egui::pos2(ctr.x - 1.0, ctr.y + 2.0),
                        egui::pos2(ctr.x - 4.0, ctr.y + 13.0),
                        egui::pos2(ctr.x + 8.0, ctr.y - 3.0),
                        egui::pos2(ctr.x + 1.0, ctr.y - 3.0),
                    ];
                    p.add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::NONE));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("QiiiN Flash Tools").size(20.0).strong().color(TXT));
                        ui.label(
                            RichText::new("Samsung - Qualcomm EDL - MediaTek - Unlock - Partisi - Backup")
                                .size(11.0)
                                .color(MUTED),
                        );
                    });
                    ui.add_space(12.0);
                    if self.running {
                        ui.spinner();
                        let d = self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                        ui.label(RichText::new(format!("sedang jalan {}:{:02}", d / 60, d % 60)).color(ORANGE).strong());
                    } else if !self.last_result.is_empty() {
                        let ok = self.last_result.starts_with("SELESAI");
                        ui.label(RichText::new(&self.last_result).color(if ok { OKC } else { ERRC }).strong());
                    }
                });
            });

        // ---- sidebar kiri (gaya UnlockTool) ----
        egui::SidePanel::left("nav")
            .exact_width(198.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(PANEL).inner_margin(8.0))
            .show(ctx, |ui| {
                for t in ALL_TABS {
                    let c = tab_color(t);
                    let sel = self.tab == t;
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.0), egui::Sense::click());
                    let p = ui.painter();
                    let fill = if sel {
                        Color32::from_rgb(c.r() / 3 + 24, c.g() / 3 + 24, c.b() / 3 + 24)
                    } else if resp.hovered() {
                        CARD
                    } else {
                        PANEL
                    };
                    p.rect_filled(rect, 8.0, fill);
                    if sel {
                        p.rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())), 2.0, c);
                    }
                    draw_icon(
                        p,
                        egui::Rect::from_min_size(egui::pos2(rect.left() + 10.0, rect.top() + 7.0), egui::vec2(28.0, 28.0)),
                        t,
                        c,
                    );
                    p.text(
                        egui::pos2(rect.left() + 46.0, rect.top() + 11.0),
                        egui::Align2::LEFT_TOP,
                        tab_name(t),
                        egui::FontId::proportional(12.5),
                        if sel { TXT } else { Color32::from_rgb(210, 216, 228) },
                    );
                    p.text(
                        egui::pos2(rect.left() + 46.0, rect.top() + 25.0),
                        egui::Align2::LEFT_TOP,
                        tab_sub(t),
                        egui::FontId::proportional(10.0),
                        MUTED,
                    );
                    if resp.clicked() {
                        self.tab = t;
                    }
                }
                ui.add_space(6.0);
                ui.separator();
                ui.label(RichText::new("Status tool").strong().size(12.5).color(TXT));
                for (n, ok) in &self.tools {
                    let c = if *ok { OKC } else { ERRC };
                    ui.label(
                        RichText::new(format!("{} {n}", if *ok { "OK " } else { "-- " }))
                            .color(c)
                            .size(11.5)
                            .monospace(),
                    );
                }
                if btn(ui, "Periksa ulang tool").clicked() {
                    self.refresh_tools();
                }
                hint(ui, "Yang kurang: install dari tab MediaTek / EDL (pipx), atau tab Samsung (odin4 / Brokkr).");
            });

        // ---- panel log bawah ----
        egui::TopBottomPanel::bottom("log")
            .resizable(true)
            .default_height(215.0)
            .min_height(90.0)
            .frame(egui::Frame::none().fill(Color32::from_rgb(10, 12, 16)).inner_margin(8.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Log").size(14.0).strong().color(TXT));
                    ui.label(RichText::new(format!("{} baris", self.log.len())).size(11.0).color(MUTED));
                    if btn(ui, "Bersihkan log").clicked() {
                        self.log.clear();
                        self.last_progress = false;
                    }
                    if btn(ui, "Salin log").clicked() {
                        ui.ctx().copy_text(self.log.join("\n"));
                    }
                    if btn(ui, "Simpan log").clicked() {
                        let ts = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let p = format!("{}/qiiin-flash-tools-{ts}.log", home());
                        match std::fs::write(&p, self.log.join("\n")) {
                            Ok(_) => self.log.push(format!("Log disimpan: {p}")),
                            Err(e) => self.log.push(format!("Gagal menyimpan log: {e}")),
                        }
                    }
                    if self.running {
                        let d = self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                        let idle = self.last_output.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                        ui.spinner();
                        ui.label(
                            RichText::new(format!("{}:{:02} - output terakhir {} detik lalu", d / 60, d % 60, idle))
                                .color(ORANGE)
                                .strong(),
                        );
                        if idle >= 60 {
                            ui.label(
                                RichText::new("PERINGATAN: tidak ada output 60+ detik. Bisa macet, bisa juga sedang proses berat. Jangan cabut kabel dulu.")
                                    .color(WARNC)
                                    .strong(),
                            );
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for line in &self.log {
                            let c = if line.starts_with("[selesai") {
                                OKC
                            } else if line.starts_with("[gagal") {
                                ERRC
                            } else if line.starts_with('$') {
                                ORANGE
                            } else {
                                Color32::from_rgb(200, 208, 220)
                            };
                            ui.add(egui::Label::new(RichText::new(line).monospace().size(11.5).color(c)).selectable(true));
                        }
                    });
            });

        // ---- isi tab ----
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(14.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                    Tab::Perangkat => self.ui_perangkat(ui),
                    Tab::Samsung => self.ui_samsung(ui),
                    Tab::Edl => self.ui_edl(ui),
                    Tab::Mtk => self.ui_mtk(ui),
                    Tab::Unlock => self.ui_unlock(ui),
                    Tab::Partisi => self.ui_partisi(ui),
                    Tab::Backup => self.ui_backup(ui),
                    Tab::Diagnosa => self.ui_diagnosa(ui),
                    Tab::Lanjutan => self.ui_lanjutan(ui),
                });
            });
    }
}

// ---- tabel aksi ----
impl App {
    fn ctl(&mut self, ui: &mut egui::Ui, acts: &[Act]) {
        ui.horizontal_wrapped(|ui| {
            for act in acts {
                if btn_danger(ui, act.label, act.danger).clicked() {
                    match self.fill(act.cmd) {
                        Ok(cmd) => {
                            if act.danger > 0 {
                                self.ask(act.note, cmd);
                            } else {
                                self.run_sh(&cmd);
                            }
                        }
                        Err(e) => self.log.push(format!("{}: {e}", act.label)),
                    }
                }
            }
        });
    }

    fn ui_perangkat(&mut self, ui: &mut egui::Ui) {
        group(ui, "Deteksi", "USB / ADB / Fastboot");
        self.ctl(ui, &[
            a("Deteksi semua", "echo '== ADB =='; adb devices; echo '== Fastboot =='; fastboot devices; echo '== USB =='; lsusb | grep -iE '04e8|0e8d|05c6|2717|18d1' || lsusb", AMAN, ""),
            a("adb devices", "adb devices", AMAN, ""),
            a("fastboot devices", "fastboot devices", AMAN, ""),
            a("lsusb", "lsusb", AMAN, ""),
            a("Mode 9008?", "lsusb | grep -iE '05c6:9008|9008' && echo 'EDL 9008 terdeteksi' || echo 'tidak ada 9008'", AMAN, ""),
            a("Download Mode Samsung?", "lsusb | grep -qi 04e8:685d && echo 'Download Mode terdeteksi' || echo 'tidak ada 04e8:685d'; heimdall detect 2>&1 || true", AMAN, ""),
        ]);
        group(ui, "Info HP", "lewat adb");
        self.ctl(ui, &[
            a("Info lengkap", "adb shell getprop ro.product.model; adb shell getprop ro.build.version.release; adb shell getprop ro.build.fingerprint; adb shell getprop ro.boot.verifiedbootstate; adb shell getprop ro.boot.flash.locked; adb shell getprop ro.serialno", AMAN, ""),
            a("Status FRP / unlock / Knox", "adb shell settings get global device_provisioned; adb shell getprop ro.frp.pst; adb shell getprop | grep -iE 'oem_unlock|kg_state|knox|verity' || true", AMAN, ""),
            a("Daftar aplikasi pihak ketiga", "adb shell pm list packages -3", AMAN, ""),
        ]);
        group(ui, "Layar HP di laptop (scrcpy)", "");
        self.ctl(ui, &[
            a("Buka scrcpy", "command -v scrcpy >/dev/null && adb get-state && nohup scrcpy >/dev/null 2>&1 & echo 'scrcpy dibuka'", AMAN, ""),
            a("scrcpy virtual display / DeX", "command -v scrcpy >/dev/null && adb get-state && nohup scrcpy --new-display=1280x800 >/dev/null 2>&1 & echo 'virtual display 1280x800 dibuka'", AMAN, ""),
            a("Cek scrcpy", "which scrcpy; scrcpy --version | head -1; adb devices", AMAN, ""),
        ]);
        group(ui, "Z Flip (layar utama rusak)", "trik khusus");
        self.ctl(ui, &[
            a("Matikan sentuh layar utama (tsp1)", "adb shell su -c 'echo 1 > /sys/class/sec/tsp1/input/enabled' && echo 'tsp1 dimatikan'", KONF,
              "MATIKAN SENTUH LAYAR UTAMA (ghost touch)? Framework Samsung menulis ulang node ini setiap HP dibuka/ditutup, jadi harus diulang."),
            a("Hidupkan lagi sentuh layar utama", "adb shell su -c 'echo 0 > /sys/class/sec/tsp1/input/enabled' && echo 'tsp1 dihidupkan'", KONF, "HIDUPKAN lagi sentuh layar utama (tsp1)?"),
        ]);
        group(ui, "ADB cepat", "reboot / sideload / install");
        self.ctl(ui, &[
            a("Reboot system", "adb reboot", KONF, "REBOOT HP?"),
            a("Reboot recovery", "adb reboot recovery", KONF, "REBOOT ke recovery?"),
            a("Reboot bootloader", "adb reboot bootloader", KONF, "REBOOT ke bootloader/fastboot?"),
            a("Reboot EDL 9008", "adb reboot edl", KONF, "REBOOT ke EDL 9008?"),
            a("Reboot Download Mode", "adb reboot download", KONF, "REBOOT ke Download Mode Samsung?"),
            a("Sideload ZIP (butuh recovery)", "adb sideload {file}", KONF, "SIDELOAD ZIP ini? HP harus di mode sideload recovery."),
            a("Install APK", "adb install -r {file}", KONF, "INSTALL APK ini?"),
            a("Push file → /sdcard", "adb push {file} /sdcard/", AMAN, ""),
            a("Tarik /sdcard → folder", "adb pull /sdcard {folder}", KONF, "TARIK seluruh /sdcard ke folder laptop?"),
            a("Bangunkan layar + buka kunci", "adb shell input keyevent KEYCODE_WAKEUP; adb shell wm dismiss-keyguard; adb shell dumpsys deviceidle get deep", AMAN, ""),
        ]);
        ui.add_space(6.0);
        hint(ui, "Status tool ada di sidebar; tombol 'Periksa ulang tool' untuk refresh (tidak dihitung tiap frame).");
    }

    fn ui_samsung(&mut self, ui: &mut egui::Ui) {
        let bk = brokkr_bin();
        group(ui, "Mesin flash", "Brokkr CLI atau odin4");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.engine, Engine::Brokkr, "Brokkr CLI (LZ4, PIT, wireless, reboot-download)");
            ui.radio_value(&mut self.engine, Engine::Odin4, "odin4 (punya dry-run --check-only)");
        });
        match &bk {
            Some(p) => hint(ui, &format!("Brokkr: {p} — dijalankan dengan QT_QPA_PLATFORM=offscreen (tanpa X).")),
            None => hint(ui, "Brokkr.AppImage tidak ditemukan di ~/.local/bin; tombol install ada di bawah."),
        }
        self.ctl(ui, &[
            a("Install Brokkr Flash (GitHub)", "mkdir -p ~/.local/bin && T=$(gh api repos/Gabriel2392/brokkr-flash/releases/latest -q '.assets[] | select(.name|test(\"x86_64.*AppImage$\")) | .browser_download_url' | head -1) && echo \"$T\" && curl -fL -o ~/.local/bin/Brokkr.AppImage \"$T\" && chmod +x ~/.local/bin/Brokkr.AppImage && QT_QPA_PLATFORM=offscreen ~/.local/bin/Brokkr.AppImage --help | head -3", KONF,
              "UNDUH Brokkr AppImage ke ~/.local/bin dari release GitHub?"),
            a("Install odin4 (GitHub)", "mkdir -p ~/.local/bin /tmp/odin4-dl && cd /tmp/odin4-dl && gh release download -R Llucs/odin4 -p 'odin4_x86_64_*' --clobber && install -m755 odin4_x86_64_* ~/.local/bin/odin4 && odin4 -v", KONF,
              "UNDUH odin4 ke ~/.local/bin dari release Llucs/odin4?"),
        ]);

        group(ui, "Slot firmware", ".tar / .tar.md5");
        for (i, (slot, ket)) in [
            ("BL", "bootloader"),
            ("AP", "system utama, paling besar"),
            ("CP", "modem"),
            ("CSC", "CSC = wipe data, HOME_CSC = data tetap"),
            ("USERDATA", "opsional"),
        ]
        .iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                egui::Frame::none()
                    .fill(CARD)
                    .rounding(8.0)
                    .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                    .stroke(Stroke::new(1.0_f32, tab_color(Tab::Samsung)))
                    .show(ui, |ui| {
                        ui.label(RichText::new(*slot).strong().color(TXT));
                    });
                let name = self.samsung[i]
                    .as_ref()
                    .map(|p| basename(p))
                    .unwrap_or_else(|| format!("(kosong — {ket})"));
                ui.label(RichText::new(name).color(if self.samsung[i].is_some() { TXT } else { MUTED }).size(12.0));
                if btn(ui, "Pilih file").clicked() {
                    if let Some(f) = rfd::FileDialog::new()
                        .set_title(format!("Pilih file {slot}"))
                        .add_filter("firmware", &["md5", "tar"])
                        .pick_file()
                    {
                        self.samsung[i] = Some(f.to_string_lossy().into_owned());
                    }
                }
                if self.samsung[i].is_some() && btn(ui, "Hapus pilihan").clicked() {
                    self.samsung[i] = None;
                }
            });
        }
        file_row(ui, "PIT (hanya Brokkr)", &mut self.samsung_pit, &["pit"]);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.samsung_reboot, "Reboot setelah flash");
            ui.checkbox(&mut self.samsung_bl_update, "odin4 --bl-update (update bootloader)");
            ui.checkbox(&mut self.samsung_redownload, "odin4 --redownload (tulis ulang semua)");
            ui.checkbox(&mut self.samsung_efs_clear, "odin4 --efs-clear (HAPUS EFS — data radio hilang)");
        });

        group(ui, "Flash", "deteksi → periksa → flash");
        self.ctl(ui, &[
            a("Deteksi Download Mode", "echo '== Brokkr =='; QT_QPA_PLATFORM=offscreen \"$HOME/.local/bin/Brokkr.AppImage\" --list 2>&1 || true; echo '== odin4 =='; odin4 -l || true; echo '== USB =='; lsusb | grep -i 04e8 || echo 'tidak ada Samsung di USB'", AMAN, ""),
            a("Reboot → Download Mode (Brokkr)", "QT_QPA_PLATFORM=offscreen \"$HOME/.local/bin/Brokkr.AppImage\" --reboot-download", KONF,
              "REBOOT HP ke Download Mode (HP harus hidup dan terdeteksi)?"),
            a("Wireless flash (listener TCP 13579)", "QT_QPA_PLATFORM=offscreen \"$HOME/.local/bin/Brokkr.AppImage\" --wireless", KONF,
              "WIRELESS FLASH? Brokkr membuka listener TCP 13579; buka port di firewall, HP tersambung ke jaringan yang sama. Slot yang dipilih akan di-flash."),
        ]);
        let check_cmd = self.samsung_cmd(true);
        let flash_cmd = self.samsung_cmd(false);
        let has_odin4 = self.tool("odin4");
        let flash_msg = format!(
            "FLASH SAMSUNG?\n{}\n\nHP harus di Download Mode, kabel jangan dicabut. CSC (bukan HOME_CSC) akan wipe data!",
            daftar_slot(self)
        );
        ui.horizontal_wrapped(|ui| {
            match (&check_cmd, has_odin4) {
                (Some(c), true) => {
                    let cmd = c.clone();
                    if btn(ui, "Periksa dulu (odin4 --check-only)").clicked() {
                        self.ask("Periksa file + PIT tanpa flash (odin4 dry-run)?", cmd);
                    }
                }
                (Some(_), false) => {
                    ui.label(RichText::new("Periksa dulu: odin4 belum terinstall (Brokkr tidak punya dry-run)").color(WARNC).size(12.0));
                }
                (None, _) => {
                    ui.label(RichText::new("Periksa dulu: slot masih kosong").color(MUTED).size(12.0));
                }
            }
            match &flash_cmd {
                Some(c) => {
                    let cmd = c.clone();
                    if btn_danger(ui, "FLASH SEKARANG", HARD).clicked() {
                        self.ask(&flash_msg, cmd);
                    }
                }
                None => {
                    ui.label(RichText::new("FLASH: pilih file dulu").color(MUTED).size(12.0));
                }
            }
        });
        hint(ui, "Brokkr: LZ4 langsung, validasi tar detail, wireless, reboot-download. odin4: --check-only untuk memeriksa PIT + file tanpa flash.");

        group(ui, "TWRP dari Download Mode (heimdall)", "layar rusak / tidak bisa disentuh");
        file_row(ui, "Image recovery/TWRP", &mut self.twrp_img, &["img", "bin"]);
        self.ctl(ui, &[
            a("Tulis TWRP + boot recovery", "set -o pipefail; IMG={twrp}; [ -f \"$IMG\" ] || { echo \"file tidak ada: $IMG\"; exit 1; }; lsusb | grep -qi 04e8:685d || echo 'PERINGATAN: 04e8:685d tidak ditemukan — periksa Download Mode'; heimdall detect 2>&1 || true; heimdall flash --BOOT \"$IMG\"; echo '== tunggu TWRP (adb recovery) =='; sleep 8; for i in $(seq 1 30); do if adb devices | grep -q recovery; then echo 'TWRP HIDUP'; adb shell getprop ro.twrp.version; break; fi; sleep 5; done; adb devices", HARD,
              "TULIS image ini ke partisi boot lalu reboot? HP harus di Download Mode. Kalau handshake gagal: tekan Vol Up di HP lalu klik lagi."),
            a("Print PIT (heimdall)", "heimdall detect 2>&1 || true; heimdall print-pit --no-reboot", AMAN, ""),
            a("Tarik PIT ke file", "set -o pipefail; heimdall print-pit --no-reboot > {folder}/pit-dump.txt && echo 'PIT disimpan di pit-dump.txt' && grep -c 'Partition Name' {folder}/pit-dump.txt", KONF, "SIMPAN dump PIT ke folder yang dipilih?"),
            a("Deteksi Download Mode (heimdall)", "heimdall detect", AMAN, ""),
        ]);
    }

    fn ui_edl(&mut self, ui: &mut egui::Ui) {
        group(ui, "Qualcomm EDL 9008", "edl (bkerler)");
        file_row(ui, "Firehose loader", &mut self.loader, &["mbn", "elf", "bin"]);
        hint(ui, "Loader harus cocok model + BIT HP. Kosong = edl memilih sendiri (sering gagal di Samsung baru).");
        self.ctl(ui, &[
            a("Print GPT", "edl {loader} printgpt", AMAN, ""),
            a("Simpan GPT ke folder", "edl {loader} gpt {folder}", KONF, "SIMPAN tabel GPT ke folder?"),
            a("Info storage", "edl {loader} getstorageinfo", AMAN, ""),
            a("Cek secureboot", "edl {loader} secureboot", AMAN, ""),
            a("Install/update edl (pipx)", "pipx install --force git+https://github.com/bkerler/edl.git", KONF, "INSTALL/UPDATE edl lewat pipx?"),
        ]);
        group(ui, "Partisi", "baca / tulis / hapus");
        text_row(ui, "Partisi", &mut self.partition, "frp / boot / userdata");
        file_row(ui, "File", &mut self.file, &["img", "bin", "mbn"]);
        folder_row(ui, "Folder", &mut self.folder);
        self.ctl(ui, &[
            a("Baca partisi → file", "edl {loader} r {part} {file}", KONF, "BACA partisi ini ke file?"),
            a("Tulis file → partisi", "edl {loader} w {part} {file}", HARD, "TULIS file ke partisi ini? Salah partisi bisa brick."),
            a("Hapus partisi", "edl {loader} e {part}", HARD, "HAPUS partisi ini?"),
            a("Backup semua partisi (rl)", "edl {loader} rl {folder}", KONF, "BACKUP semua partisi ke folder? Butuh ruang besar."),
            a("Restore semua partisi (wl)", "edl {loader} wl {folder}", HARD, "RESTORE semua partisi dari folder? Data sekarang tertimpa."),
            a("Dump full flash (rf)", "edl {loader} rf {folder}/fullflash.bin", KONF, "DUMP seluruh flash ke file? Ukurannya = kapasitas storage."),
            a("Crypto footer", "edl {loader} footer {folder}/footer.bin", KONF, "SIMPAN crypto footer (kunci enkripsi) ke folder?"),
        ]);
        group(ui, "FRP / format", "butuh loader yang cocok");
        self.ctl(ui, &[
            a("Hapus FRP (erase frp)", "edl {loader} e frp", HARD, "HAPUS FRP (hapus partisi frp)? Hanya untuk HP sendiri."),
            a("Hapus FRP (erase persistent)", "edl {loader} e persistent", HARD, "HAPUS partisi persistent (FRP model lama)? Hanya untuk HP sendiri."),
            a("Factory reset (hapus userdata,metadata)", "edl {loader} e userdata,metadata", HARD, "FACTORY RESET lewat EDL? Semua data user hilang."),
            a("Reset dari EDL", "edl {loader} reset", KONF, "RESET HP dari mode EDL?"),
            a("Set bootable storage LUN 0", "edl {loader} setbootablestoragedrive 0", KONF, "Set LUN 0 jadi bootable?"),
        ]);
        group(ui, "Lanjutan EDL", "peek / poke / fuse");
        text_row(ui, "Teks (offset size)", &mut self.text, "0x1000 64");
        self.ctl(ui, &[
            a("peek memori (pakai kolom teks)", "edl {loader} peekhex {text}", KONF, "PEEK memori (offset + jumlah byte)?"),
            a("poke dari file", "edl {loader} poke {text} {file}", HARD, "POKE file ke alamat ini? Salah alamat bisa brick."),
            a("memcpy (kolom teks)", "edl {loader} memcpy {text}", HARD, "MEMCPY? Salah parameter bisa brick."),
            a("Flash PBL", "edl {loader} pbl {file}", HARD, "FLASH PBL? Risiko brick tinggi."),
            a("Memory dump → folder", "cd {folder} && edl {loader} memorydump", KONF, "DUMP memori ke folder yang dipilih?"),
            a("EDL server (TCP 5555)", "edl {loader} server --tcpport=5555", KONF, "BUKA edl server (flashing jarak jauh)? Harus buka port di firewall."),
        ]);
    }

    fn ui_mtk(&mut self, ui: &mut egui::Ui) {
        group(ui, "MediaTek BROM / preloader", "mtkclient");
        file_row(ui, "Custom DA / loader", &mut self.loader, &["bin", "elf"]);
        self.ctl(ui, &[
            a("Print GPT", "mtk {loader} printgpt", AMAN, ""),
            a("Simpan GPT ke folder", "mtk {loader} gpt {folder}", KONF, "SIMPAN tabel GPT ke folder?"),
            a("Daftar device didukung", "mtk devices", AMAN, ""),
            a("Log target", "mtk {loader} logs", AMAN, ""),
            a("Install/update mtkclient (pipx)", "pipx install --force git+https://github.com/bkerler/mtkclient.git", KONF, "INSTALL/UPDATE mtkclient lewat pipx?"),
        ]);
        group(ui, "Partisi", "baca / tulis / hapus");
        text_row(ui, "Partisi", &mut self.partition, "frp / boot / userdata");
        file_row(ui, "File", &mut self.file, &["img", "bin"]);
        folder_row(ui, "Folder", &mut self.folder);
        self.ctl(ui, &[
            a("Baca partisi → file", "mtk {loader} r {part} {file}", KONF, "BACA partisi ini ke file?"),
            a("Tulis file → partisi", "mtk {loader} w {part} {file}", HARD, "TULIS file ke partisi ini? Salah partisi bisa brick."),
            a("Hapus partisi", "mtk {loader} e {part}", HARD, "HAPUS partisi ini?"),
            a("Backup semua partisi (rl)", "mtk {loader} rl {folder}", KONF, "BACKUP semua partisi ke folder? Butuh ruang besar."),
            a("Restore semua partisi (wl)", "mtk {loader} wl {folder}", HARD, "RESTORE semua partisi dari folder? Data sekarang tertimpa."),
            a("Dump full flash (rf)", "mtk {loader} rf {folder}/fullflash.bin", KONF, "DUMP seluruh flash ke file? Ukurannya = kapasitas storage."),
            a("Crypto footer", "mtk {loader} footer {file}", KONF, "SIMPAN crypto footer ke file?"),
            a("Mount flash (FUSE, read-only)", "mtk {loader} fs {folder}", KONF, "MOUNT flash sebagai filesystem read-only di folder ini?"),
            a("Mount flash (FUSE, read-write)", "mtk {loader} fs --rw {folder}", HARD, "MOUNT flash READ-WRITE? Salah tulis = brick."),
        ]);
        group(ui, "FRP / format / unlock", "hanya untuk HP sendiri");
        self.ctl(ui, &[
            a("Hapus FRP (erase frp)", "mtk {loader} e frp", HARD, "HAPUS FRP (hapus partisi frp)?"),
            a("Factory reset (multi userdata+metadata)", "mtk {loader} multi 'e userdata; e metadata'", HARD, "FACTORY RESET? Semua data user hilang."),
            a("Unlock bootloader (da seccfg unlock)", "mtk {loader} da seccfg unlock", HARD, "UNLOCK BOOTLOADER lewat seccfg? Data bisa hilang; butuh DA yang cocok."),
            a("Lock bootloader (da seccfg lock)", "mtk {loader} da seccfg lock", HARD, "LOCK bootloader lagi?"),
            a("Reset", "mtk {loader} reset", KONF, "RESET HP?"),
            a("Meta mode (kolom teks = metamode)", "mtk {loader} meta {text}", KONF, "MASUK meta mode? Contoh: FACTFACT, FACTORYM, METAMETA, FASTBOOT."),
        ]);
        group(ui, "Exploit / dump", "kamakiri + memori");
        text_row(ui, "Teks (alamat len / payload)", &mut self.text, "0x1000 64");
        self.ctl(ui, &[
            a("peek memori (kolom teks)", "mtk {loader} peek {text}", KONF, "PEEK memori?"),
            a("Kamakiri payload (kolom teks)", "mtk {loader} payload {text}", KONF, "JALANKAN payload kamakiri?"),
            a("Bruteforce kamakiri", "mtk {loader} brute", KONF, "BRUTEFORCE kamakiri var1? Bisa lama."),
            a("Dump BROM → folder", "cd {folder} && mtk {loader} dumpbrom", KONF, "DUMP bootrom ke folder?"),
            a("Dump SRAM → folder", "cd {folder} && mtk {loader} dumpsram", KONF, "DUMP SRAM ke folder?"),
            a("Dump preloader → folder", "cd {folder} && mtk {loader} dumppreloader", KONF, "DUMP preloader ke folder?"),
        ]);
        hint(ui, "Partisi sensitif (nvram/nvdata/nvcfg/efs) sengaja tidak punya tombol hapus: isinya IMEI + kalibrasi radio.");
    }

    fn ui_unlock(&mut self, ui: &mut egui::Ui) {
        group(ui, "Bootloader (fastboot)", "");
        self.ctl(ui, &[
            a("Status unlock", "fastboot getvar unlocked; fastboot getvar product; fastboot getvar anti", AMAN, ""),
            a("Status slot", "fastboot getvar current-slot; fastboot getvar slot-count; fastboot getvar max-download-size", AMAN, ""),
            a("Reboot fastbootd", "fastboot reboot fastboot", AMAN, ""),
            a("Unlock (flashing unlock)", "fastboot flashing unlock", HARD, "UNLOCK BOOTLOADER? Semua data HP hilang."),
            a("Lock (flashing lock)", "fastboot flashing lock", HARD, "LOCK bootloader lagi? ROM tidak resmi bisa brick."),
            a("OEM unlock (legacy/Xiaomi)", "fastboot oem unlock", HARD, "OEM UNLOCK? Umumnya butuh akun Mi/unlock resmi."),
            a("Reboot EDL (oem edl)", "fastboot oem edl", KONF, "REBOOT ke mode EDL 9008?"),
            a("Format data (fastboot -w)", "fastboot -w", HARD, "FORMAT DATA? Semua data user HP hilang."),
            a("Hapus userdata + metadata", "fastboot erase userdata; fastboot erase metadata", HARD, "HAPUS userdata + metadata? Semua data user hilang."),
        ]);
        group(ui, "FRP + kunci layar (adb/TWRP)", "");
        self.ctl(ui, &[
            a("Status FRP (adb)", "adb shell settings get global device_provisioned; adb shell getprop ro.frp.pst; adb shell getprop | grep -iE 'oem_unlock|kg_state|knox' || true", AMAN, ""),
            a("Hapus pola/PIN (TWRP)", "set -o pipefail; adb shell twrp mount data || true; adb shell 'rm -f /data/system/locksettings.db /data/system/locksettings.db-shm /data/system/locksettings.db-wal /data/system/gatekeeper.password.key /data/system/gatekeeper.pattern.key /data/system/gatekeeper.gesture.key; echo \"sisa locksettings:\"; ls -l /data/system/locksettings.db 2>&1 | head -2; echo \"sisa gatekeeper:\"; ls /data/system/gatekeeper.*.key 2>&1 | head -3'", HARD,
              "HAPUS POLA/PIN di device ini? HP harus di TWRP (adb state recovery). Data user tetap; kunci layar hilang. Hanya untuk HP sendiri."),
            a("Aktifkan ADB + lewati setup (adb)", "adb shell settings put global device_provisioned 1; adb shell settings put secure user_setup_complete 1; adb shell settings put global adb_enabled 1; adb shell settings get global device_provisioned; adb shell settings get secure user_setup_complete; adb shell settings get global adb_enabled", KONF,
              "AKTIFKAN ADB + LEWATI SETUP WIZARD lewat adb?"),
            a("Lewati setup (TWRP, edit xml)", "set -o pipefail; adb shell twrp mount data || true; adb shell 'for f in /data/system/users/0/settings_global.xml /data/system/users/0/settings_secure.xml; do if [ -f \"$f\" ]; then sed -i \"s/name=\\\"device_provisioned\\\" value=\\\"0\\\"/name=\\\"device_provisioned\\\" value=\\\"1\\\"/; s/name=\\\"user_setup_complete\\\" value=\\\"0\\\"/name=\\\"user_setup_complete\\\" value=\\\"1\\\"/\" \"$f\"; echo \"$f diedit\"; grep -o \"name=\\\"[a-z_]*\\\" value=\\\"[01]\\\"\" \"$f\" | grep -E \"device_provisioned|user_setup_complete\"; else echo \"$f tidak ada\"; fi; done'", KONF,
              "LEWATI SETUP WIZARD lewat TWRP (edit flag di settings xml)?"),
            a("Siapkan ADB dari TWRP (sekali)", PREP_SCRIPT, KONF,
              "SIAPKAN ADB DARI TWRP? Mount /data, tanam kunci adb laptop, adb_enabled=1, persist usb mtp,adb, lewati setup. Kalau kunci gagal tertanam, skrip keluar GAGAL (tidak mengaku selesai)."),
        ]);
        group(ui, "Tweak (adb, bisa dibalik)", "");
        self.ctl(ui, &[
            a("Matikan demo mode (Samsung)", "adb shell settings put global sysui_demo_allowed 0; adb shell am broadcast -a com.android.systemui.demo -e command exit; adb shell settings get global sysui_demo_allowed", KONF, "MATIKAN demo mode Samsung?"),
            a("Matikan OTA Samsung", "adb shell pm disable-user --user 0 com.wssyncmldm; adb shell pm disable-user --user 0 com.sec.android.soagent; adb shell pm list packages -d | grep -E 'wssyncmldm|soagent'", KONF, "MATIKAN update OTA Samsung? (balik lagi: pm enable com.wssyncmldm)"),
            a("Cek OEM unlock allowed", "adb shell settings get global oem_unlock_allowed", AMAN, ""),
        ]);
    }

    fn ui_partisi(&mut self, ui: &mut egui::Ui) {
        group(ui, "Manajer Partisi", "fastboot + adb root + TWRP");
        text_row(ui, "Partisi", &mut self.partition, "boot / vbmeta / system");
        file_row(ui, "File image", &mut self.file, &["img", "bin", "zip"]);
        folder_row(ui, "Folder", &mut self.folder);
        self.ctl(ui, &[
            a("Daftar partisi (fastboot getvar all)", "fastboot getvar all", AMAN, ""),
            a("Daftar partisi (adb root)", "adb root; sleep 1; adb shell 'ls -l /dev/block/by-name/ 2>/dev/null || ls -l /dev/block/platform/*/by-name/ 2>/dev/null'", AMAN, ""),
            a("Tipe + ukuran + slot partisi", "fastboot getvar partition-type:{part}; fastboot getvar partition-size:{part}; fastboot getvar current-slot; fastboot getvar slot-count", AMAN, ""),
            a("fastboot flash partisi", "fastboot flash {part} {file}", HARD, "FLASH image ke partisi ini? Salah partisi bisa brick."),
            a("fastboot erase partisi", "fastboot erase {part}", HARD, "HAPUS partisi ini?"),
            a("Baca partisi via dd (root)", "adb root; sleep 1; adb shell su -c \"dd if=/dev/block/by-name/{part}\" > {file}", KONF, "BACA partisi ke file lewat dd (butuh root)?"),
            a("Tulis partisi via dd (root)", "adb root; sleep 1; adb shell su -c \"dd of=/dev/block/by-name/{part}\" < {file}", HARD, "TULIS file ke partisi lewat dd (butuh root)? Salah partisi bisa brick."),
            a("Ganti slot aktif → a", "fastboot set_active a", KONF, "GANTI slot aktif jadi a?"),
            a("Ganti slot aktif → b", "fastboot set_active b", KONF, "GANTI slot aktif jadi b?"),
        ]);
        group(ui, "TWRP CLI", "HP harus di TWRP (adb recovery)");
        self.ctl(ui, &[
            a("Deteksi recovery", "echo -n 'state: '; adb get-state; echo -n 'twrp: '; adb shell getprop ro.twrp.version; adb shell getprop ro.product.model", AMAN, ""),
            a("Install ZIP (twrp CLI)", "adb push {file} /sdcard/_install.zip && adb shell twrp install /sdcard/_install.zip", KONF, "PUSH + INSTALL ZIP ini lewat twrp CLI?"),
            a("Push file ke /sdcard", "adb push {file} /sdcard/", AMAN, ""),
            a("Info mount + storage", "adb shell mount | grep -E ' /data | /system | /sdcard '; adb shell df -h /data /sdcard", AMAN, ""),
            a("Log recovery (50 baris)", "adb shell tail -50 /tmp/recovery.log 2>/dev/null || adb shell ls /tmp/*.log", AMAN, ""),
            a("Reboot recovery", "adb reboot recovery", KONF, "REBOOT ke recovery?"),
            a("Reboot Download Mode", "adb reboot download", KONF, "REBOOT ke Download Mode?"),
            a("Reboot system", "adb reboot", KONF, "REBOOT HP?"),
        ]);
        group(ui, "Wipe (TWRP)", "");
        self.ctl(ui, &[
            a("Wipe cache", "adb shell twrp wipe cache", KONF, "WIPE cache?"),
            a("Wipe dalvik", "adb shell twrp wipe dalvik", KONF, "WIPE dalvik/art cache?"),
            a("Wipe data (factory reset)", "adb shell twrp wipe data", HARD, "WIPE DATA? Semua data user dan aplikasi hilang."),
        ]);
    }

    fn ui_backup(&mut self, ui: &mut egui::Ui) {
        group(ui, "Backup / Restore", "dump partisi lalu flash lagi");
        file_row(ui, "File image", &mut self.file, &["img", "bin", "zip", "tar"]);
        folder_row(ui, "Folder", &mut self.folder);
        text_row(ui, "Partisi (restore tunggal)", &mut self.partition, "boot / super");
        hint(ui, "Folder kosong = otomatis: ~/tarik-twrp/<nama HP>_<serial>_<tanggal_jam>.");
        self.ctl(ui, &[
            a("Backup semua partisi MTK", "mtk {loader} rl {folder}", KONF, "BACKUP semua partisi MTK ke folder?"),
            a("Backup semua partisi EDL", "edl {loader} rl {folder}", KONF, "BACKUP semua partisi Qualcomm ke folder?"),
            a("Dump full flash MTK", "mtk {loader} rf {folder}/fullflash.bin", KONF, "DUMP seluruh flash MTK?"),
            a("Dump full flash EDL", "edl {loader} rf {folder}/fullflash.bin", KONF, "DUMP seluruh flash Qualcomm?"),
            a("Restore semua partisi MTK (wl)", "mtk {loader} wl {folder}", HARD, "RESTORE MTK dari folder? Data sekarang tertimpa."),
            a("Restore semua partisi EDL (wl)", "edl {loader} wl {folder}", HARD, "RESTORE Qualcomm dari folder? Data sekarang tertimpa."),
            a("Tulis 1 partisi MTK (w)", "mtk {loader} w {part} {file}", HARD, "TULIS partisi MTK ini? Salah partisi bisa brick."),
            a("Tulis 1 partisi EDL (w)", "edl {loader} w {part} {file}", HARD, "TULIS partisi Qualcomm ini? Salah partisi bisa brick."),
        ]);
        group(ui, "TWRP + adb", "");
        self.ctl(ui, &[
            a("Backup TWRP (SDBM)", "adb shell twrp backup SDBM", KONF, "BACKUP SDBM (system+data+boot+modem) lewat TWRP? Butuh ruang banyak."),
            a("Daftar backup di HP", "adb shell 'ls -R /sdcard/TWRP/BACKUPS 2>/dev/null || echo \"tidak ada folder backup\"'", AMAN, ""),
            a("Restore backup terbaru", "set -o pipefail; B=$(adb shell ls -t /sdcard/TWRP/BACKUPS/*/* 2>/dev/null | head -1 | tr -d '\\r'); echo \"restore: $B\"; [ -n \"$B\" ] || { echo 'tidak ada backup'; exit 1; }; adb shell twrp restore \"$B\"", HARD, "RESTORE backup terbaru? Data sekarang tertimpa."),
            a("Tarik backup TWRP terbaru → laptop", "set -o pipefail; B=$(adb shell 'ls -td /sdcard/TWRP/BACKUPS/*/* 2>/dev/null | head -1' | tr -d '\\r'); [ -n \"$B\" ] || { echo 'tidak ada backup di /sdcard/TWRP/BACKUPS'; exit 1; }; echo \"backup: $B\"; du -sh \"$B\"; adb pull -a \"$B\" {folder}", KONF, "TARIK backup TWRP terbaru ke folder laptop? (folder kosong = otomatis ~/tarik-twrp; -a simpan timestamp)"),
            a("Tarik /sdcard → folder", "adb pull /sdcard {folder}", KONF, "TARIK seluruh /sdcard ke folder laptop?"),
        ]);
        group(ui, "Verifikasi", "md5");
        self.ctl(ui, &[
            a("MD5 isi folder", "cd {folder} && md5sum * | sort -k2", AMAN, ""),
            a("MD5 + ukuran file", "md5sum {file}; ls -lh {file}", AMAN, ""),
        ]);
        group(ui, "EFS / NV (butuh root, hanya HP sendiri)", "dd lewat /dev/block/by-name");
        self.ctl(ui, &[
            a("Backup EFS → folder", "set -o pipefail; adb root; sleep 1; adb shell su -c 'dd if=/dev/block/by-name/efs' > {folder}/efs.img && ls -lh {folder}/efs.img && md5sum {folder}/efs.img", KONF,
              "BACKUP partisi EFS (IMEI + kalibrasi radio) ke folder? Simpan file ini di tempat aman."),
            a("Backup modemst1 → folder", "set -o pipefail; adb root; sleep 1; adb shell su -c 'dd if=/dev/block/by-name/modemst1' > {folder}/modemst1.img && ls -lh {folder}/modemst1.img", KONF,
              "BACKUP modemst1 ke folder?"),
            a("Restore EFS dari file", "set -o pipefail; adb root; sleep 1; adb shell su -c 'dd of=/dev/block/by-name/efs' < {file} && echo 'EFS dikembalikan — reboot dulu'", HARD,
              "RESTORE EFS dari file ini? Isi EFS sekarang tertimpa. Kalau filenya salah, IMEI/radio bisa rusak."),
            a("Lihat isi EFS (read-only)", "adb root; sleep 1; adb shell 'ls -l /dev/block/by-name/ | grep -E \"efs|persist|nvdata|nvcfg|modemst\"'", AMAN, ""),
        ]);
        ui.add_space(6.0);
        hint(ui, "Dump full flash = sebesar kapasitas storage (bisa 128 GB). Periksa ruang kosong dulu.");
    }

    fn ui_diagnosa(&mut self, ui: &mut egui::Ui) {
        group(ui, "Ringkasan HP", "lewat adb");
        self.ctl(ui, &[
            a("Ringkasan cepat", "echo '== model =='; adb shell getprop ro.product.model; echo '== firmware =='; adb shell getprop ro.build.fingerprint; echo '== slot =='; adb shell getprop ro.boot.slot_suffix; echo '== uptime =='; adb shell uptime; echo '== baterai =='; adb shell dumpsys battery | grep -E 'level|status|temperature|Health|AC powered|USB powered'; echo '== kernel =='; adb shell uname -a", AMAN, ""),
            a("Suhu (thermal zones)", "adb shell 'for z in /sys/class/thermal/thermal_zone*; do printf \"%s %s \" \"$(cat $z/type)\" \"$(cat $z/temp)\"; echo; done' | sort", AMAN, ""),
            a("Kapasitas + ruang storage", "adb shell df -h; adb shell 'ls -l /dev/block/by-name/ 2>/dev/null | head -40'", AMAN, ""),
            a("Proses paling berat (top)", "adb shell top -n 1 -b -o %CPU,RES,CMDLINE 2>/dev/null | head -15", AMAN, ""),
        ]);
        group(ui, "Log HP", "logcat / dmesg / recovery");
        folder_row(ui, "Folder simpan log", &mut self.folder);
        self.ctl(ui, &[
            a("Logcat → folder (4000 baris)", "set -o pipefail; adb logcat -d -v time > {folder}/logcat.txt && wc -l {folder}/logcat.txt && echo '== baris error =='; grep -cE ' E | F ' {folder}/logcat.txt || true", AMAN, ""),
            a("Dmesg HP (butuh root)", "adb root; sleep 1; adb shell 'dmesg | tail -150'", AMAN, ""),
            a("Log recovery (120 baris)", "adb shell tail -120 /tmp/recovery.log 2>/dev/null || adb shell 'ls -l /tmp/*.log /cache/recovery/*.log 2>/dev/null' || echo 'tidak ada log recovery'", AMAN, ""),
            a("Getprop lengkap → folder", "set -o pipefail; adb shell getprop > {folder}/getprop.txt && wc -l {folder}/getprop.txt", AMAN, ""),
            a("Cek kabel/data (dmesg host)", "dmesg 2>/dev/null | grep -iE 'usb|adb|mtp' | tail -30 || journalctl -n 60 -k | grep -iE 'usb|adb' || echo 'butuh sudo untuk dmesg'", AMAN, ""),
        ]);
        group(ui, "USB host", "periksa port + kabel");
        self.ctl(ui, &[
            a("Pohon USB + kecepatan", "lsusb; echo '== topologi =='; lsusb -t 2>/dev/null; echo '== speed =='; for d in /sys/bus/usb/devices/*/speed; do printf '%s: %s Mb/s\\n' \"$(dirname $d | xargs basename)\" \"$(cat $d)\"; done", AMAN, ""),
            a("Piranti Android/DL/EDL/BROM di USB", "for id in 04e8:685d 05c6:9008 0e8d:0003 0e8d:2000 2717:ff40 18d1:d00d; do printf '%-10s ' $id; lsusb | grep -q \"$id\" && echo TERDETEKSI || echo '-'; done", AMAN, ""),
            a("Izin USB (udev aktif?)", "ls -l /etc/udev/rules.d/ | grep -iE 'qiiin|odin|android|51-|52-' || echo 'belum ada rule khusus'; echo '== grup =='; id; groups", AMAN, ""),
            a("Proses yang memakai USB", "pgrep -a -f 'adb|fastboot|odin4|Brokkr|mtk|edl|heimdall|scrcpy' || echo 'tidak ada'", AMAN, ""),
            a("Muat ulang driver USB (butuh sudo)", "sudo udevadm control --reload-rules && sudo udevadm trigger && echo 'udev dimuat ulang' && lsusb", KONF, "MUAT ULANG udev + trigger? Butuh sudo (akan minta sandi di terminal)."),
        ]);
        ui.add_space(6.0);
        hint(ui, "Diagnosa ini untuk mencari sebab flash gagal: kabel (speed 480 Mb/s = USB2), HP tidak terdeteksi, atau log HP yang menunjukkan error.");
    }

    fn ui_lanjutan(&mut self, ui: &mut egui::Ui) {
        group(ui, "Shell bebas", "{text} diberi kutip, {raw} mentah");
        text_row(ui, "Teks", &mut self.text, "contoh: adb shell id");
        self.ctl(ui, &[
            a("Jalankan (1 argumen)", "echo {text}", AMAN, ""),
            a("Jalankan sebagai shell", "{raw}", KONF, "JALANKAN teks ini sebagai perintah shell?"),
        ]);
        group(ui, "Info + izin USB", "");
        self.ctl(ui, &[
            a("Tampilkan udev rules", "cat /etc/udev/rules.d/52-qiiin-flash-tools.rules 2>/dev/null || echo 'belum ada — isinya ada di bawah ini'", AMAN, ""),
            a("Versi tool", "for t in adb fastboot odin4 mtk edl heimdall scrcpy; do printf '%-9s ' $t; command -v $t >/dev/null && $t --version 2>&1 | head -1 || echo '(belum terinstall)'; done", AMAN, ""),
            a("Proses flashing yang jalan", "pgrep -a -f 'odin4|Brokkr.AppImage|mtk |edl |adb |fastboot|scrcpy|heimdall' || echo 'tidak ada'", AMAN, ""),
            a("Matikan paksa proses flash", "pkill -f 'odin4|Brokkr.AppImage' && echo 'dimatikan' || echo 'tidak ada yang jalan'", HARD, "MATIKAN paksa proses flash? Kalau sedang menulis partisi, HP bisa brick."),
        ]);
        ui.add_space(6.0);
        hint(ui, "Isi udev rules (butuh sudo, salin sendiri):");
        ui.add(
            egui::Label::new(
                RichText::new(
                    "SUBSYSTEM==\"usb\", ATTR{idVendor}==\"04e8\", MODE=\"0666\"  # Samsung\n\
                     SUBSYSTEM==\"usb\", ATTR{idVendor}==\"0e8d\", MODE=\"0666\"  # MediaTek\n\
                     SUBSYSTEM==\"usb\", ATTR{idVendor}==\"05c6\", MODE=\"0666\"  # Qualcomm\n\
                     SUBSYSTEM==\"usb\", ATTR{idVendor}==\"2717\", MODE=\"0666\"  # Xiaomi\n\
                     SUBSYSTEM==\"usb\", ATTR{idVendor}==\"18d1\", MODE=\"0666\"  # Google",
                )
                .monospace()
                .size(11.5),
            )
            .selectable(true),
        );
        ui.add_space(6.0);
        hint(ui, "IMEI/network repair sengaja tidak ada: menulis IMEI itu ilegal dan merusak radio. Partisi nvram/nvdata/nvcfg/efs tidak punya tombol hapus.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shq_escape() {
        assert_eq!(shq("boot"), "'boot'");
        assert_eq!(shq("a'b"), "'a'\\''b'");
    }

    #[test]
    fn fill_wajib_dan_opsional() {
        let mut app = App::new();
        app.partition = "boot".into();
        app.file = Some("/tmp/a b.img".into());
        let out = app.fill("mtk {loader} r {part} {file}").unwrap();
        assert!(out.contains("r 'boot' '/tmp/a b.img'"), "{out}");
        assert!(!out.contains("--loader"), "{out}");
        app.loader = Some("/x/fh.mbn".into());
        assert!(app.fill("edl {loader} printgpt").unwrap().contains("--loader '/x/fh.mbn'"));
        // folder kosong = folder otomatis nama HP + tanggal, bukan error
        let f = app.fill("edl e {folder}").unwrap();
        assert!(f.contains("/tarik-twrp/"), "{f}");
        assert!(f.contains("ro.product.model") && f.contains("date +%F_%H%M"), "{f}");
        assert!(f.contains("\"$AUTOFOLDER\"") && !f.contains("'{folder}'"), "{f}");
        app.folder = Some("/tmp/milikku".into());
        let g = app.fill("edl e {folder}").unwrap();
        assert_eq!(g, "edl e '/tmp/milikku'", "{g}");
        app.file = None;
        assert!(app.fill("edl w {part} {file}").is_err());
        assert!(app.fill("{raw}").is_err()); // text kosong
        app.text = "0x1000 64".into();
        assert_eq!(app.fill("edl peekhex {text}").unwrap(), "edl peekhex '0x1000 64'");
        assert_eq!(app.fill("{raw}").unwrap(), "0x1000 64");
    }

    #[test]
    fn samsung_cmd_dua_mesin() {
        let mut app = App::new();
        app.samsung[1] = Some("/fw/AP.tar.md5".into());
        app.samsung_reboot = true;
        app.engine = Engine::Odin4;
        let o = app.samsung_cmd(false).unwrap();
        assert!(o.starts_with("odin4 -a '/fw/AP.tar.md5'"), "{o}");
        assert!(o.ends_with("--verbose --reboot"), "{o}");
        assert!(app.samsung_cmd(true).unwrap().ends_with("--verbose --check-only"));
        app.engine = Engine::Brokkr;
        app.samsung_pit = Some("/fw/b2q.pit".into());
        let b = app.samsung_cmd(false).unwrap();
        assert!(b.contains("QT_QPA_PLATFORM=offscreen"), "{b}");
        assert!(b.contains("--use-pit '/fw/b2q.pit'"), "{b}");
        assert!(!b.contains("--no-reboot"), "{b}");
        app.samsung_reboot = false;
        assert!(app.samsung_cmd(false).unwrap().contains("--no-reboot"));
        // flag khusus odin4
        app.engine = Engine::Odin4;
        app.samsung_efs_clear = true;
        app.samsung_redownload = true;
        let f = app.samsung_cmd(false).unwrap();
        assert!(f.contains("--efs-clear") && f.contains("--redownload"), "{f}");
        assert!(f.ends_with("--verbose"), "{f}");
        assert!(app.samsung_cmd(true).unwrap().contains("--check-only"));
        app.samsung_efs_clear = false;
        app.samsung_redownload = false;
        // "periksa dulu" tidak boleh pakai Brokkr (tidak ada dry-run) — harus odin4
        assert!(app.samsung_cmd(true).unwrap().starts_with("odin4 "));
        // PIT hanya untuk Brokkr
        app.engine = Engine::Odin4;
        assert!(!app.samsung_cmd(false).unwrap().contains("--use-pit"));
    }

    #[test]
    fn reader_menandai_progress_dari_cr() {
        let (tx, rx) = channel();
        let mut child = Command::new("bash")
            .args(["-c", "printf 'a\\n50%%\\r75%%\\rdone\\n'"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let h = spawn_reader(child.stdout.take().unwrap(), tx);
        h.join().unwrap();
        let _ = child.wait();
        let mut lines = vec![];
        while let Ok(l) = rx.try_recv() {
            lines.push(l);
        }
        assert_eq!(
            lines,
            vec!["a".to_string(), "\u{2}50%".to_string(), "\u{2}75%".to_string(), "done".to_string()]
        );
    }

    #[test]
    fn prep_script_memuat_verifikasi_kunci() {
        assert!(PREP_SCRIPT.starts_with("set -eo pipefail;"));
        assert!(PREP_SCRIPT.contains("KUNCI TERTANAM"));
        assert!(PREP_SCRIPT.contains("GAGAL: kunci tidak tertanam"));
        assert!(PREP_SCRIPT.contains("printf \"\\n\" >> /data/misc/adb/adb_keys"));
    }
}

fn main() -> eframe::Result {
    let mut app = App::new();
    app.refresh_tools();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([1080.0, 640.0])
            .with_app_id("qiiin-flash-tools"),
        ..Default::default()
    };
    eframe::run_native("QiiiN Flash Tools", opts, Box::new(|_| Ok(Box::new(app))))
}