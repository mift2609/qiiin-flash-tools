use eframe::egui;
use std::io::Read;
use std::time::Instant;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(PartialEq, Clone, Copy)]
enum Tab { Perangkat, Samsung, Adb, Fastboot, Mtk, Edl, Twrp }

struct App {
    tab: Tab,
    log: Vec<String>,
    started: Option<Instant>,
    last_output: Option<Instant>,
    last_result: String,
    rx: Receiver<String>,
    tx: Sender<String>,
    running: bool,
    partition: String,
    confirm: Option<(String, Vec<String>)>, // (pesan, perintah)
    status: String,
    samsung: [Option<String>; 5], // BL, AP, CP, CSC, USERDATA
    samsung_reboot: bool,
    twrp_img: Option<String>,
}

/// Nek TWRP b2q wis ana nang ~/zflip3, path diisi otomatis ben tinggal klik.
fn default_twrp() -> Option<String> {
    let p = format!("{}/zflip3/twrp-b2q-recovery.img", std::env::var("HOME").unwrap_or_default());
    if std::path::Path::new(&p).exists() { Some(p) } else { None }
}

impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        Self { tab: Tab::Perangkat, log: vec!["QiiiN Flash Tools siap. Ora ana sing di-flash tanpa konfirmasi.".into()],
            started: None, last_output: None, last_result: String::new(),
            rx, tx, running: false, partition: "boot".into(), confirm: None, status: String::new(),
            samsung: [None, None, None, None, None], samsung_reboot: true, twrp_img: default_twrp() }
    }
    fn run(&mut self, args: Vec<String>) {
        if self.running { self.log.push("Isih ana perintah mlaku, enteni dhisik.".into()); return; }
        self.log.push(format!("$ {}", args.join(" ")));
        self.running = true;
        self.started = Some(Instant::now());
        self.last_output = Some(Instant::now());
        self.last_result.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            match Command::new(&args[0]).args(&args[1..])
                .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
                Ok(mut child) => {
                    let mut handles = vec![];
                    if let Some(out) = child.stdout.take() { handles.push(spawn_reader(out, tx.clone())); }
                    if let Some(err) = child.stderr.take() { handles.push(spawn_reader(err, tx.clone())); }
                    let st = child.wait();
                    for h in handles { let _ = h.join(); }
                    let code = st.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
                    let _ = tx.send(format!("[{}: {}]", if code == 0 { "rampung" } else { "gagal" },
                        st.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string())));
                    let _ = tx.send(format!("\u{1}DONE:{code}"));
                    return;
                }
                Err(e) => {
                    let _ = tx.send(format!("[gagal: {e}]"));
                    let _ = tx.send("\u{1}DONE:-1".into());
                }
            }
        });
    }
    fn run_sh(&mut self, script: &str) {
        // stdbuf: output ora ditahan buffer, log metu baris per baris
        let q = script.replace('\'', "'\\''");
        self.run(vec!["bash".into(), "-lc".into(), format!("stdbuf -oL -eL bash -lc '{q}'")]);
    }
    fn ask(&mut self, msg: &str, args: Vec<String>) {
        self.confirm = Some((format!("{msg}\n\nPerintah: {}", args.join(" ")), args));
    }
    /// Perintah odin4 saka slot Samsung sing keisi; None nek kabeh kosong.
    fn odin4_args(&self, check_only: bool) -> Option<Vec<String>> {
        let flags = ["-b", "-a", "-c", "-s", "-u"];
        let mut args = vec!["odin4".to_string()];
        let mut any = false;
        for (i, f) in self.samsung.iter().enumerate() {
            if let Some(path) = f { args.push(flags[i].into()); args.push(path.clone()); any = true; }
        }
        if !any { return None; }
        args.push("--verbose".into());
        if check_only { args.push("--check-only".into()); }
        else if self.samsung_reboot { args.push("--reboot".into()); }
        Some(args)
    }
    fn pick(&self, title: &str, exts: &[&str]) -> Option<String> {
        rfd::FileDialog::new().set_title(title)
            .add_filter("file", exts).pick_file()
            .map(|p| p.to_string_lossy().into_owned())
    }
}


/// Waca output per chunk, pecah nang \r lan \n ben progress adb push
/// (sing nganggo \r, dudu newline) langsung katon nang log.
fn spawn_reader<R: Read + Send + 'static>(mut r: R, tx: Sender<String>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut cur: Vec<u8> = Vec::new();
        let mut emit = |cur: &mut Vec<u8>, tx: &Sender<String>| {
            if cur.is_empty() { return; }
            let line = String::from_utf8_lossy(cur).trim_end().to_string();
            cur.clear();
            if line.trim().is_empty() { return; }
            // Baris progress (persen) ditandhani ben nimpa baris progress sadurunge
            if line.contains('%') { let _ = tx.send(format!("\u{2}{line}")); }
            else { let _ = tx.send(line); }
        };
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for &b in &buf[..n] {
                        if b == b'\n' || b == b'\r' { emit(&mut cur, &tx); }
                        else { cur.push(b); }
                    }
                }
            }
        }
        emit(&mut cur, &tx);
    })
}

// ---- Tema gelap profesional ----
use egui::{Color32, RichText, Stroke};
const BG: Color32 = Color32::from_rgb(16, 18, 24);
const PANEL: Color32 = Color32::from_rgb(24, 27, 36);
const CARD: Color32 = Color32::from_rgb(32, 36, 48);
const ORANGE: Color32 = Color32::from_rgb(245, 124, 0);
const TXT: Color32 = Color32::from_rgb(235, 238, 245);
const MUTED: Color32 = Color32::from_rgb(150, 158, 175);
static CUR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xF57C00);
fn set_cur(c: Color32) { CUR.store(((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32, std::sync::atomic::Ordering::Relaxed); }
fn cur() -> Color32 { let v = CUR.load(std::sync::atomic::Ordering::Relaxed); Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }
fn btn(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let c = cur();
    ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE).size(14.0))
        .fill(Color32::from_rgb(c.r()/2+30, c.g()/2+30, c.b()/2+30))
        .stroke(Stroke::new(1.0, c)).rounding(8.0)
        .min_size(egui::vec2(0.0, 32.0)))
}
fn tab_color(t: Tab) -> Color32 { match t {
    Tab::Perangkat => ORANGE,
    Tab::Samsung => Color32::from_rgb(20, 64, 160),
    Tab::Adb => Color32::from_rgb(46, 160, 67),
    Tab::Fastboot => Color32::from_rgb(230, 126, 34),
    Tab::Mtk => Color32::from_rgb(142, 68, 173),
    Tab::Edl => Color32::from_rgb(192, 57, 43),
    Tab::Twrp => Color32::from_rgb(0, 150, 160),
}}
fn tab_name(t: Tab) -> &'static str { match t {
    Tab::Perangkat => "Perangkat", Tab::Samsung => "Samsung", Tab::Adb => "ADB",
    Tab::Fastboot => "Fastboot", Tab::Mtk => "MediaTek", Tab::Edl => "Qualcomm EDL", Tab::Twrp => "Recovery/TWRP",
}}
fn tab_sub(t: Tab) -> &'static str { match t {
    Tab::Perangkat => "deteksi USB", Tab::Samsung => "flash Odin native", Tab::Adb => "sideload + APK",
    Tab::Fastboot => "flash partisi", Tab::Mtk => "mtkclient BROM", Tab::Edl => "mode 9008", Tab::Twrp => "flash via recovery",
}}
/// Ikon generik digambar painter: HP + petir / chip, warna kategori.
fn draw_icon(p: &egui::Painter, rect: egui::Rect, t: Tab, c: Color32) {
    let ctr = rect.center();
    match t {
        Tab::Mtk | Tab::Edl => { // chip
            let r = egui::Rect::from_center_size(ctr, egui::vec2(22.0, 22.0));
            p.rect_filled(r, 4.0, c);
            p.rect_filled(egui::Rect::from_center_size(ctr, egui::vec2(10.0, 10.0)), 2.0, PANEL);
            for i in -1..=1 {
                let o = i as f32 * 8.0;
                p.line_segment([egui::pos2(ctr.x+o, r.top()-6.0), egui::pos2(ctr.x+o, r.top())], Stroke::new(2.5, c));
                p.line_segment([egui::pos2(ctr.x+o, r.bottom()), egui::pos2(ctr.x+o, r.bottom()+6.0)], Stroke::new(2.5, c));
                p.line_segment([egui::pos2(r.left()-6.0, ctr.y+o), egui::pos2(r.left(), ctr.y+o)], Stroke::new(2.5, c));
                p.line_segment([egui::pos2(r.right(), ctr.y+o), egui::pos2(r.right()+6.0, ctr.y+o)], Stroke::new(2.5, c));
            }
        }
        Tab::Fastboot => { // petir
            let pts = vec![egui::pos2(ctr.x+4.0, ctr.y-16.0), egui::pos2(ctr.x-9.0, ctr.y+3.0),
                egui::pos2(ctr.x-1.0, ctr.y+3.0), egui::pos2(ctr.x-4.0, ctr.y+16.0),
                egui::pos2(ctr.x+9.0, ctr.y-3.0), egui::pos2(ctr.x+1.0, ctr.y-3.0)];
            p.add(egui::Shape::convex_polygon(pts, c, Stroke::NONE));
        }
        _ => { // HP
            let r = egui::Rect::from_center_size(ctr, egui::vec2(20.0, 34.0));
            p.rect_filled(r, 5.0, c);
            p.rect_filled(egui::Rect::from_min_max(egui::pos2(r.left()+3.0, r.top()+5.0), egui::pos2(r.right()-3.0, r.bottom()-6.0)), 2.0, PANEL);
            p.circle_filled(egui::pos2(ctr.x, r.bottom()-3.0), 1.8, Color32::WHITE);
        }
    }
}
fn brand_card(ui: &mut egui::Ui, t: Tab, selected: bool) -> bool {
    let c = tab_color(t);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(84.0, 82.0), egui::Sense::click());
    let p = ui.painter();
    let fill = if selected { Color32::from_rgb(c.r()/3+24, c.g()/3+24, c.b()/3+24) } else if resp.hovered() { CARD } else { PANEL };
    p.rect_filled(rect, 12.0, fill);
    p.rect_stroke(rect, 12.0, Stroke::new(if selected {2.5} else {1.0}, if selected {c} else {Color32::from_rgb(52,58,72)}));
    draw_icon(p, egui::Rect::from_min_size(egui::pos2(rect.center().x-20.0, rect.top()+4.0), egui::vec2(40.0, 40.0)), t, c);
    p.text(egui::pos2(rect.center().x, rect.bottom()-26.0), egui::Align2::CENTER_CENTER,
        tab_name(t), egui::FontId::proportional(12.5), TXT);
    p.text(egui::pos2(rect.center().x, rect.bottom()-11.0), egui::Align2::CENTER_CENTER,
        tab_sub(t), egui::FontId::proportional(10.5), MUTED);
    resp.clicked()
}
fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG; v.window_fill = PANEL; v.extreme_bg_color = Color32::from_rgb(10,12,16);
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.hovered.bg_fill = Color32::from_rgb(44,50,66);
    v.widgets.active.bg_fill = Color32::from_rgb(54,60,78);
    v.selection.bg_fill = ORANGE;
    v.override_text_color = Some(TXT);
    ctx.set_visuals(v);
    let mut st = (*ctx.style()).clone();
    st.spacing.item_spacing = egui::vec2(8.0, 8.0);
    st.spacing.button_padding = egui::vec2(12.0, 6.0);
    ctx.set_style(st);
}

fn tool_ok(name: &str) -> bool {
    Command::new("bash").args(["-lc", &format!("command -v {name}")])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        while let Ok(line) = self.rx.try_recv() {
            if let Some(code) = line.strip_prefix("\u{1}DONE:") {
                self.running = false;
                let dur = self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                self.last_result = if code == "0" {
                    format!("RAMPUNG ({}:{:02})", dur / 60, dur % 60)
                } else {
                    format!("GAGAL, exit {code} ({}:{:02})", dur / 60, dur % 60)
                };
            } else if let Some(prog) = line.strip_prefix('\u{2}') {
                self.last_output = Some(Instant::now());
                if self.log.last().map(|l| l.contains('%')).unwrap_or(false) {
                    *self.log.last_mut().unwrap() = prog.to_string();
                } else { self.log.push(prog.to_string()); }
            } else {
                self.last_output = Some(Instant::now());
                self.log.push(line);
            }
            if self.log.len() > 5000 { self.log.drain(..1000); }
        }
        if self.running { ctx.request_repaint_after(std::time::Duration::from_millis(250)); }
        apply_theme(ctx);
        set_cur(tab_color(self.tab));

        // Dialog konfirmasi keras
        if let Some((msg, args)) = self.confirm.clone() {
            let mut open = true;
            egui::Window::new("Konfirmasi dhisik").collapsible(false).resizable(false)
                .open(&mut open).show(ctx, |ui| {
                    ui.label(&msg);
                    ui.horizontal(|ui| {
                        if btn(ui, "Iya, jalanake").clicked() {
                            self.confirm = None;
                            self.run(args.clone());
                        }
                        if btn(ui, "Batal").clicked() { self.confirm = None; }
                    });
                });
            if !open { self.confirm = None; }
        }

        egui::TopBottomPanel::top("tabs").frame(egui::Frame::none().fill(PANEL).inner_margin(12.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Logo: kotak oren + petir + Q
                let (rect, _) = ui.allocate_exact_size(egui::vec2(52.0, 52.0), egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, 14.0, ORANGE);
                let ctr = rect.center();
                let pts = vec![egui::pos2(ctr.x+7.0, ctr.y-17.0), egui::pos2(ctr.x-10.0, ctr.y+3.0),
                    egui::pos2(ctr.x-1.0, ctr.y+3.0), egui::pos2(ctr.x-5.0, ctr.y+17.0),
                    egui::pos2(ctr.x+11.0, ctr.y-4.0), egui::pos2(ctr.x+2.0, ctr.y-4.0)];
                p.add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::NONE));
                ui.vertical(|ui| {
                    ui.label(RichText::new("QiiiN Flash Tools").size(24.0).strong().color(TXT));
                    ui.label(RichText::new("Samsung  -  MediaTek  -  Qualcomm EDL  -  Xiaomi  -  ADB/Fastboot").size(12.0).color(MUTED));
                });
                if self.running {
                    ui.spinner();
                    let d = self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                    ui.label(RichText::new(format!("lagi mlaku {}:{:02}", d / 60, d % 60)).color(ORANGE).strong());
                } else if !self.last_result.is_empty() {
                    let ok = self.last_result.starts_with("RAMPUNG");
                    ui.label(RichText::new(&self.last_result)
                        .color(if ok { Color32::from_rgb(46,200,90) } else { Color32::from_rgb(235,80,70) }).strong());
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for t in [Tab::Perangkat, Tab::Samsung, Tab::Adb, Tab::Fastboot, Tab::Mtk, Tab::Edl, Tab::Twrp] {
                    if brand_card(ui, t, self.tab == t) { self.tab = t; }
                }
            });
        });

        // Panel log gedhe nang kanan, full-height
        egui::SidePanel::right("log").resizable(true).default_width(560.0).min_width(320.0)
            .frame(egui::Frame::none().fill(Color32::from_rgb(10,12,16)).inner_margin(10.0))
            .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Log lengkap").size(16.0).strong().color(TXT));
                if btn(ui, "Resiki log").clicked() { self.log.clear(); }
                if btn(ui, "Salin log").clicked() {
                    ui.ctx().copy_text(self.log.join("\n"));
                }
            });
            if self.running {
                let d = self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                let idle = self.last_output.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(format!("Lagi mlaku {}:{:02} - output pungkasan {} dtk kepungkur",
                        d / 60, d % 60, idle)).color(ORANGE).strong());
                });
                if idle >= 60 {
                    ui.label(RichText::new("PERINGATAN: ora ana output anyar 60+ dtk. Isa macet, isa uga lagi proses abot (install/backup). Aja cabut kabel dhisik.")
                        .color(Color32::from_rgb(255,180,60)).strong());
                }
            } else if !self.last_result.is_empty() {
                let ok = self.last_result.starts_with("RAMPUNG");
                ui.label(RichText::new(&self.last_result)
                    .color(if ok { Color32::from_rgb(46,200,90) } else { Color32::from_rgb(235,80,70) })
                    .size(15.0).strong());
            }
            ui.separator();
            egui::ScrollArea::both().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for line in &self.log {
                    let c = if line.starts_with("[rampung") { Color32::from_rgb(46,200,90) }
                        else if line.starts_with("[gagal") { Color32::from_rgb(235,80,70) }
                        else if line.starts_with('$') { ORANGE }
                        else { Color32::from_rgb(200,208,220) };
                    ui.add(egui::Label::new(RichText::new(line).monospace().size(12.0).color(c)).selectable(true));
                }
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG).inner_margin(14.0)).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                Tab::Perangkat => {
                    ui.label("Cek perangkat sing nyambung:");
                    if btn(ui, "Deteksi kabeh (adb + fastboot + USB)").clicked() {
                        self.run_sh("echo '== ADB =='; adb devices; echo '== Fastboot =='; fastboot devices; echo '== USB (Samsung/MediaTek/Qualcomm) =='; lsusb | grep -iE '04e8|0e8d|05c6|9008|samsung|mediatek|qualcomm' || lsusb");
                    }
                    if btn(ui, "adb devices").clicked() { self.run(vec!["adb".into(),"devices".into()]); }
                    if btn(ui, "fastboot devices").clicked() { self.run(vec!["fastboot".into(),"devices".into()]); }
                    if btn(ui, "lsusb").clicked() { self.run(vec!["lsusb".into()]); }
                    ui.separator();
                    ui.label(RichText::new("Layar HP nang laptop (scrcpy)").strong().color(TXT));
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Bukak scrcpy").clicked() {
                            self.run_sh("command -v scrcpy >/dev/null && adb get-state && nohup scrcpy >/dev/null 2>&1 & echo 'scrcpy dibukak'");
                        }
                        if btn(ui, "scrcpy virtual display / DeX").clicked() {
                            self.run_sh("command -v scrcpy >/dev/null && adb get-state && nohup scrcpy --new-display=1280x800 >/dev/null 2>&1 & echo 'scrcpy virtual display 1280x800 dibukak'");
                        }
                        if btn(ui, "Cek scrcpy + perangkat").clicked() {
                            self.run_sh("which scrcpy; scrcpy --version | head -1; adb devices");
                        }
                    });
                    ui.label("Virtual display kanggo mode desktop/DeX; HP kudu kedeteksi adb (USB debugging urip).");
                    ui.separator();
                    ui.label(RichText::new("Status tool").strong().color(TXT));
                    ui.horizontal_wrapped(|ui| {
                        for (n, ok) in [("adb", tool_ok("adb")), ("fastboot", tool_ok("fastboot")),
                            ("odin4", tool_ok("odin4")),
                            ("mtkclient", tool_ok("mtk")), ("edl", tool_ok("edl")),
                            ("Brokkr", std::path::Path::new(&format!("{}/.local/bin/Brokkr.AppImage", std::env::var("HOME").unwrap_or_default())).exists())] {
                            let c = if ok { Color32::from_rgb(46,160,67) } else { Color32::from_rgb(192,57,43) };
                            egui::Frame::none().fill(CARD).rounding(8.0).inner_margin(egui::Margin::symmetric(10.0,6.0))
                                .stroke(Stroke::new(1.0, c)).show(ui, |ui| {
                                    ui.label(RichText::new(format!("{n}: {}", if ok {"OK"} else {"durung"})).color(c).strong());
                                });
                        }
                    });
                }
                Tab::Samsung => {
                    ui.label(RichText::new("Flash Samsung native (kaya Odin/Brokkr, tanpa mbukak app liya)").strong().color(TXT));
                    ui.label(format!("Mesin flash: odin4 (open source) — {}",
                        if tool_ok("odin4") { "wis keinstall" } else { "DURUNG keinstall" }));
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Deteksi Download Mode").clicked() {
                            self.run_sh("echo '== odin4 =='; odin4 -l; echo '== USB Samsung =='; lsusb | grep -i 04e8 || echo 'ora ana Samsung nang USB'; echo '== heimdall =='; heimdall detect 2>&1 || true");
                        }
                        if !tool_ok("odin4") && btn(ui, "Install odin4 (GitHub)").clicked() {
                            self.run_sh("mkdir -p ~/.local/bin /tmp/odin4-dl && cd /tmp/odin4-dl && gh release download -R Llucs/odin4 -p 'odin4_x86_64_*' --clobber && install -m755 odin4_x86_64_* ~/.local/bin/odin4 && odin4 -v");
                        }
                    });
                    ui.label("HP mlebu Download Mode dhisik: mateni, pencet Vol+ + Vol- banjur colok USB, pencet Vol+ kanggo neruske.");
                    ui.separator();
                    ui.label(RichText::new("TWRP saka Download Mode (heimdall)").strong().color(TXT));
                    ui.label("HP kudu wis nang Download Mode (layar 'Downloading... Do not turn off target'). Nek isih nang layar warning: pencet Vol Up nang HP.");
                    ui.horizontal(|ui| {
                        let name = self.twrp_img.as_ref()
                            .map(|p| std::path::Path::new(p).file_name()
                                .map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone()))
                            .unwrap_or_else(|| "(durung dipilih)".into());
                        ui.label(RichText::new(name).color(if self.twrp_img.is_some() { TXT } else { MUTED }));
                        if btn(ui, "Pilih image recovery/TWRP").clicked() {
                            if let Some(f) = self.pick("Pilih image TWRP/recovery", &["img", "bin"]) {
                                self.twrp_img = Some(f);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Tulis TWRP + boot recovery").clicked() {
                            match self.twrp_img.clone() {
                                Some(p) => self.ask(&format!(
                                    "TULIS image iki menyang partisi boot banjur reboot HP?\n{p}\n\nHP kudu nang Download Mode. Nek handshake heimdall gagal: pencet Vol Up nang HP banjur klik maneh."),
                                    vec!["bash".into(), "-lc".into(), format!(
                                        "set -o pipefail; IMG=\"{p}\"; \
[ -f \"$IMG\" ] || {{ echo \"file ora ana: $IMG\"; exit 1; }}; \
lsusb | grep -qi 04e8:685d || echo 'PERINGATAN: 04e8:685d ora ketemu — priksa Download Mode dhisik.'; \
heimdall detect 2>&1 || true; \
heimdall flash --BOOT \"$IMG\"; \
echo '== nunggu TWRP (adb recovery) =='; sleep 8; \
for i in $(seq 1 30); do \
  if adb devices | grep -q recovery; then echo 'TWRP URIP'; adb shell getprop ro.twrp.version; adb shell getprop ro.product.model; break; fi; \
  sleep 5; \
done; \
adb devices")]),
                                None => self.log.push("Durung ana image sing dipilih.".into()),
                            }
                        }
                        if btn(ui, "Deteksi Download Mode (04e8:685d)").clicked() {
                            self.run_sh("lsusb | grep -i 04e8:685d && echo 'Download Mode kedeteksi' || echo 'Ora ana 04e8:685d — HP durung nang Download Mode'; heimdall detect 2>&1 || true");
                        }
                    });
                    ui.label("Sakwise TWRP urip: tab Recovery/TWRP → 'Siapke ADB saka TWRP', banjur tab Perangkat → scrcpy.");
                    ui.separator();
                    ui.label(RichText::new("Slot firmware (.tar / .tar.md5)").strong().color(TXT));
                    for (i, (slot, ket)) in [("BL", "bootloader"), ("AP", "system utama, paling gedhe"),
                        ("CP", "modem"), ("CSC", "CSC = wipe data, HOME_CSC = data tetep"),
                        ("USERDATA", "opsional")].iter().enumerate() {
                        ui.horizontal(|ui| {
                            egui::Frame::none().fill(CARD).rounding(8.0)
                                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                                .stroke(Stroke::new(1.0, tab_color(Tab::Samsung))).show(ui, |ui| {
                                    ui.label(RichText::new(*slot).strong().color(TXT));
                                });
                            let name = self.samsung[i].as_ref()
                                .map(|p| std::path::Path::new(p).file_name()
                                    .map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone()))
                                .unwrap_or_else(|| format!("(kosong — {ket})"));
                            ui.label(RichText::new(name).color(
                                if self.samsung[i].is_some() { TXT } else { MUTED }));
                            if btn(ui, "Pilih file").clicked() {
                                if let Some(f) = self.pick(&format!("Pilih file {slot}"), &["md5", "tar"]) {
                                    self.samsung[i] = Some(f);
                                }
                            }
                            if self.samsung[i].is_some() && btn(ui, "Resiki").clicked() {
                                self.samsung[i] = None;
                            }
                        });
                    }
                    ui.checkbox(&mut self.samsung_reboot, "Reboot HP sakwise flash rampung");
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Priksa dhisik (tanpa flash)").clicked() {
                            match self.odin4_args(true) {
                                Some(args) => self.run(args),
                                None => self.log.push("Slot isih kosong kabeh, pilih file dhisik.".into()),
                            }
                        }
                        if btn(ui, "FLASH SAIKI").clicked() {
                            match self.odin4_args(false) {
                                Some(args) => {
                                    let daftar: Vec<String> = ["BL","AP","CP","CSC","USERDATA"].iter().enumerate()
                                        .filter_map(|(i, s)| self.samsung[i].as_ref().map(|p| format!("{s}: {p}")))
                                        .collect();
                                    self.ask(&format!("FLASH SAMSUNG?\n{}\n\nHP kudu nang Download Mode, kabel aja dicabut nganti rampung. CSC (dudu HOME_CSC) bakal wipe data!",
                                        daftar.join("\n")), args);
                                }
                                None => self.log.push("Slot isih kosong kabeh, pilih file dhisik.".into()),
                            }
                        }
                    });
                    ui.label("Priksa dhisik = validasi PIT + file tanpa flash. Log flash metu lengkap nang panel kanan.");
                    ui.separator();
                    ui.label(RichText::new("Cadangan").strong().color(TXT));
                    if btn(ui, "Bukak Brokkr Flash").clicked() {
                        // Brokkr (Qt) ora nduwe plugin wayland: paksa xcb/XWayland.
                        // Error aja dibuwang /dev/null — simpen log lan verifikasi proses
                        // beneran mlaku ben status nang log ora ngapusi.
                        self.run_sh("mkdir -p ~/.cache/qiiin-flash-tools; export QT_QPA_PLATFORM=xcb; export DISPLAY=${DISPLAY:-:0}; if pgrep -x Brokkr.AppImage >/dev/null; then echo \"Brokkr wis mlaku\"; else setsid ~/.local/bin/Brokkr.AppImage >~/.cache/qiiin-flash-tools/brokkr.log 2>&1 </dev/null & sleep 3; if pgrep -x Brokkr.AppImage >/dev/null; then echo \"Brokkr kebuka (proses mlaku)\"; else echo \"Brokkr GAGAL kebuka, isi log:\"; cat ~/.cache/qiiin-flash-tools/brokkr.log; exit 1; fi; fi");
                    }
                    ui.label("HP mlebu Download Mode dhisik: mateni, pencet Vol+ + Vol- banjur colok USB.");
                }
                Tab::Adb => {
                    ui.label("Reboot:");
                    ui.horizontal(|ui| {
                        if btn(ui, "Reboot system").clicked() { self.run(vec!["adb".into(),"reboot".into()]); }
                        if btn(ui, "Reboot recovery").clicked() { self.run(vec!["adb".into(),"reboot".into(),"recovery".into()]); }
                        if btn(ui, "Reboot bootloader").clicked() { self.run(vec!["adb".into(),"reboot".into(),"bootloader".into()]); }
                    });
                    ui.separator();
                    if btn(ui, "Sideload ZIP (recovery)").clicked() {
                        if let Some(f) = self.pick("Pilih ZIP sideload", &["zip"]) {
                            self.ask("Sideload ZIP iki menyang HP?", vec!["adb".into(),"sideload".into(),f]);
                        }
                    }
                    if btn(ui, "Install APK").clicked() {
                        if let Some(f) = self.pick("Pilih APK", &["apk"]) {
                            self.run(vec!["adb".into(),"install".into(),"-r".into(),f]);
                        }
                    }
                    if btn(ui, "Info HP (model + Android)").clicked() {
                        self.run_sh("adb shell getprop ro.product.model; adb shell getprop ro.build.version.release");
                    }
                }
                Tab::Fastboot => {
                    if btn(ui, "getvar product").clicked() {
                        self.run(vec!["fastboot".into(),"getvar".into(),"product".into()]);
                    }
                    ui.horizontal(|ui| {
                        ui.label("Partisi:");
                        egui::ComboBox::from_id_salt("part").selected_text(&self.partition).show_ui(ui, |ui| {
                            for p in ["boot","init_boot","recovery","vbmeta","dtbo","super","system","vendor","modem","abl","xbl","tz"] {
                                ui.selectable_value(&mut self.partition, p.to_string(), p);
                            }
                        });
                        ui.text_edit_singleline(&mut self.partition);
                    });
                    if btn(ui, "Flash image menyang partisi iki").clicked() {
                        if let Some(f) = self.pick("Pilih image", &["img","bin"]) {
                            let part = self.partition.clone();
                            self.ask(&format!("FLASH partisi '{part}'? Salah partisi isa brick!"),
                                vec!["fastboot".into(),"flash".into(),part,f]);
                        }
                    }
                    if btn(ui, "Erase partisi iki").clicked() {
                        let part = self.partition.clone();
                        self.ask(&format!("ERASE partisi '{part}'? Data partisi ilang!"),
                            vec!["fastboot".into(),"erase".into(),part]);
                    }
                    ui.horizontal(|ui| {
                        if btn(ui, "Reboot").clicked() { self.run(vec!["fastboot".into(),"reboot".into()]); }
                        if btn(ui, "Reboot recovery").clicked() { self.run(vec!["fastboot".into(),"reboot".into(),"recovery".into()]); }
                        if btn(ui, "Reboot fastbootd").clicked() { self.run(vec!["fastboot".into(),"reboot".into(),"fastboot".into()]); }
                    });
                    ui.separator();
                    ui.label("Format data (kabeh data user ilang!):");
                    ui.horizontal(|ui| {
                        if btn(ui, "Format data (fastboot -w)").clicked() {
                            self.ask("FORMAT DATA? Kabeh data user HP ilang!",
                                vec!["fastboot".into(),"-w".into()]);
                        }
                        if btn(ui, "Erase userdata + metadata").clicked() {
                            self.ask("ERASE userdata + metadata? Kabeh data user ilang!",
                                vec!["bash".into(),"-lc".into(),"fastboot erase userdata; fastboot erase metadata".into()]);
                        }
                    });
                    ui.separator();
                    ui.label("Xiaomi (fastboot):");
                    ui.horizontal(|ui| {
                        if btn(ui, "Cek status unlock").clicked() {
                            self.run_sh("fastboot getvar unlocked; fastboot getvar product; fastboot getvar anti");
                        }
                        if btn(ui, "Reboot EDL (oem edl)").clicked() {
                            self.ask("Reboot menyang mode EDL 9008?",
                                vec!["fastboot".into(),"oem".into(),"edl".into()]);
                        }
                    });
                    ui.label("Unlock Xiaomi resmi tetep liwat Mi Unlock + akun Mi; tool iki kanggo flash fastboot sakwise unlock.");
                    ui.separator();
                    ui.label("Bootloader (data ilang kabeh!):");
                    ui.horizontal(|ui| {
                        if btn(ui, "Unlock (flashing unlock)").clicked() {
                            self.ask("UNLOCK bootloader? Kabeh data HP ilang!",
                                vec!["fastboot".into(),"flashing".into(),"unlock".into()]);
                        }
                        if btn(ui, "Lock (flashing lock)").clicked() {
                            self.ask("LOCK bootloader? Nek ROM ora resmi isa brick!",
                                vec!["fastboot".into(),"flashing".into(),"lock".into()]);
                        }
                    });
                }
                Tab::Mtk => {
                    ui.label(format!("mtkclient: {}", if tool_ok("mtk") {"wis keinstall"} else {"durung keinstall"}));
                    if btn(ui, "Install mtkclient (pipx, entheng)").clicked() {
                        self.run_sh("pipx install git+https://github.com/bkerler/mtkclient.git");
                    }
                    if btn(ui, "mtk --help").clicked() { self.run(vec!["mtk".into(),"--help".into()]); }
                    if btn(ui, "Bukak mtk gui").clicked() {
                        self.run_sh("nohup mtk gui >/dev/null 2>&1 & echo 'mtk gui dibukak'");
                    }
                    if btn(ui, "Print GPT (HP BROM/preloader)").clicked() {
                        self.ask("Maca GPT saka HP MediaTek?", vec!["mtk".into(),"printgpt".into()]);
                    }
                    if btn(ui, "Format data MTK (erase userdata+metadata)").clicked() {
                        self.ask("FORMAT DATA MediaTek? Kabeh data user ilang!",
                            vec!["bash".into(),"-lc".into(),"mtk e userdata,metadata".into()]);
                    }
                    if btn(ui, "Backup partisi (pilih folder)").clicked() {
                        if let Some(d) = rfd::FileDialog::new().set_title("Folder backup").pick_folder() {
                            self.ask("Backup kabeh partisi MTK menyang folder iki?",
                                vec!["mtk".into(),"rl".into(),d.to_string_lossy().into_owned()]);
                        }
                    }
                    ui.label("HP MediaTek: mateni, colok USB karo pencet Vol+ / Vol- nganti kedeteksi.");
                }
                Tab::Edl => {
                    ui.label(format!("tool edl: {}", if tool_ok("edl") {"wis keinstall"} else {"durung keinstall"}));
                    if btn(ui, "Cek mode 9008").clicked() {
                        self.run_sh("lsusb | grep -iE '05c6:9008|9008' && echo 'EDL 9008 kedeteksi' || echo 'Ora ana 9008'");
                    }
                    if btn(ui, "Install edl (pipx, entheng)").clicked() {
                        self.run_sh("pipx install git+https://github.com/bkerler/edl.git");
                    }
                    if btn(ui, "edl --help").clicked() { self.run(vec!["edl".into(),"--help".into()]); }
                    if btn(ui, "Info chip EDL (printgpt)").clicked() {
                        self.ask("Maca info saka HP mode EDL 9008?", vec!["edl".into(),"printgpt".into()]);
                    }
                    if btn(ui, "Reset saka EDL").clicked() {
                        self.ask("Reset HP saka mode EDL?", vec!["edl".into(),"reset".into()]);
                    }
                    if btn(ui, "Format data EDL (erase userdata)").clicked() {
                        self.ask("FORMAT DATA liwat EDL? Kabeh data user ilang!",
                            vec!["bash".into(),"-lc".into(),"edl e userdata; edl e metadata".into()]);
                    }
                    ui.label("Butuh firehose loader sing cocog karo HP kanggo flash EDL.");
                }

                Tab::Twrp => {
                    ui.label("Flash liwat recovery/TWRP saka laptop, tanpa ndemek layar HP.");
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Deteksi recovery (adb)").clicked() {
                            self.run_sh("echo -n 'state: '; adb get-state; echo -n 'twrp: '; adb shell getprop ro.twrp.version; adb shell getprop ro.product.model");
                        }
                        if btn(ui, "Reboot recovery").clicked() {
                            self.run(vec!["adb".into(),"reboot".into(),"recovery".into()]);
                        }
                        if btn(ui, "Reboot system").clicked() {
                            self.run(vec!["adb".into(),"reboot".into()]);
                        }
                        if btn(ui, "Reboot Download Mode").clicked() {
                            self.ask("Reboot HP menyang Download Mode (nembe butuh adb urip)?",
                                vec!["adb".into(),"reboot".into(),"download".into()]);
                        }
                    });
                    ui.separator();
                    ui.label("Flash ZIP:");
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Sideload ZIP (adb sideload)").clicked() {
                            if let Some(f) = self.pick("Pilih ZIP", &["zip"]) {
                                self.ask("Sideload ZIP iki menyang recovery?", vec!["adb".into(),"sideload".into(),f]);
                            }
                        }
                        if btn(ui, "Push ZIP + install (twrp CLI)").clicked() {
                            if let Some(f) = self.pick("Pilih ZIP", &["zip"]) {
                                let name = std::path::Path::new(&f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file.zip".into());
                                self.ask(&format!("Push {name} menyang /sdcard banjur twrp install?"),
                                    vec!["bash".into(),"-lc".into(),format!("adb push '{f}' /sdcard/ && adb shell twrp install /sdcard/{name}")]);
                            }
                        }
                        if btn(ui, "Push file menyang /sdcard").clicked() {
                            if let Some(f) = self.pick("Pilih file", &["zip","img","apk","bin"]) {
                                self.run(vec!["adb".into(),"push".into(),f,"/sdcard/".into()]);
                            }
                        }
                    });
                    ui.separator();
                    ui.label("Backup / Restore (twrp CLI):");
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Backup SDBM (system+data+boot+modem)").clicked() {
                            self.ask("BACKUP SDBM liwat TWRP? Butuh ruang kosong akeh nang /sdcard!",
                                vec!["adb".into(),"shell".into(),"twrp".into(),"backup".into(),"SDBM".into()]);
                        }
                        if btn(ui, "Daftar backup nang HP").clicked() {
                            self.run_sh("adb shell ls -R /sdcard/TWRP/BACKUPS 2>/dev/null || echo 'ora ana folder backup'");
                        }
                        if btn(ui, "Restore backup pungkasan").clicked() {
                            self.ask("RESTORE backup pungkasan? Data saiki ketimpa!",
                                vec!["bash".into(),"-lc".into(),"adb shell twrp restore $(adb shell ls -t /sdcard/TWRP/BACKUPS/* | head -1)".into()]);
                        }
                    });
                    ui.separator();
                    ui.label("Wipe (twrp CLI):");
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Wipe cache").clicked() {
                            self.ask("Wipe cache?", vec!["adb".into(),"shell".into(),"twrp".into(),"wipe".into(),"cache".into()]);
                        }
                        if btn(ui, "Wipe dalvik").clicked() {
                            self.ask("Wipe dalvik/art cache?", vec!["adb".into(),"shell".into(),"twrp".into(),"wipe".into(),"dalvik".into()]);
                        }
                        if btn(ui, "Wipe data (factory reset)").clicked() {
                            self.ask("WIPE DATA? Kabeh data user lan aplikasi ilang!",
                                vec!["adb".into(),"shell".into(),"twrp".into(),"wipe".into(),"data".into()]);
                        }
                    });
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Info mount + storage").clicked() {
                            self.run_sh("adb shell mount | grep -E ' /data | /system | /sdcard '; adb shell df -h /data /sdcard");
                        }
                        if btn(ui, "Log recovery").clicked() {
                            self.run_sh("adb shell tail -50 /tmp/recovery.log 2>/dev/null || adb shell ls /tmp/*.log");
                        }
                    });
                    ui.separator();
                    ui.label(RichText::new("Install Magisk (root)").strong().color(TXT));
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Install Magisk (push + twrp install)").clicked() {
                            if let Some(f) = self.pick("Pilih Magisk APK/ZIP", &["apk","zip"]) {
                                self.ask("INSTALL MAGISK? HP bakal root. File di-push dadi Magisk.zip banjur twrp install.",
                                    vec!["bash".into(),"-lc".into(),format!("adb push '{f}' /sdcard/Magisk.zip && adb shell twrp install /sdcard/Magisk.zip")]);
                            }
                        }
                        if btn(ui, "Install Magisk (sideload)").clicked() {
                            if let Some(f) = self.pick("Pilih Magisk APK/ZIP", &["apk","zip"]) {
                                self.ask("SIDELOAD MAGISK? HP kudu mode sideload nang TWRP (Advanced > ADB Sideload).",
                                    vec!["adb".into(),"sideload".into(),f]);
                            }
                        }
                    });
                    ui.label("Sakwise install, reboot system; bukak aplikasi Magisk kanggo ngrampungke setup root.");
                    ui.separator();
                    ui.label(RichText::new("Skip Setup Wizard").strong().color(TXT));
                    ui.horizontal_wrapped(|ui| {
                        if btn(ui, "Skip setup (adb, HP urip)").clicked() {
                            self.ask("SKIP SETUP WIZARD liwat adb? device_provisioned + user_setup_complete diset 1.",
                                vec!["bash".into(),"-lc".into(),
                                "adb shell settings put global device_provisioned 1; adb shell settings put secure user_setup_complete 1; adb shell settings get global device_provisioned; adb shell settings get secure user_setup_complete".into()]);
                        }
                        if btn(ui, "Skip setup (TWRP, edit flag data)").clicked() {
                            self.ask("SKIP SETUP WIZARD liwat TWRP? Mount /data banjur edit flag provisioned nang settings xml.",
                                vec!["bash".into(),"-lc".into(),
                                "adb shell twrp mount data; adb shell 'for f in /data/system/users/0/settings_global.xml /data/system/users/0/settings_secure.xml; do if [ -f $f ]; then sed -i \"s/name=\\\"device_provisioned\\\" value=\\\"0\\\"/name=\\\"device_provisioned\\\" value=\\\"1\\\"/; s/name=\\\"user_setup_complete\\\" value=\\\"0\\\"/name=\\\"user_setup_complete\\\" value=\\\"1\\\"/\" $f; echo \"$f diedit\"; else echo \"$f ora ana\"; fi; done'".into()]);
                        }
                    });
                    ui.label("Cara adb kanggo HP sing wis urip; cara TWRP kanggo sakdurunge boot pertama. Nek flag durung ana nang xml, boot sepisan dhisik banjur nganggo cara adb.");
                    ui.separator();
                    ui.label(RichText::new("Siapke ADB saka TWRP (sadurunge boot)").strong().color(TXT));
                    ui.label("Nanam kunci adb laptop menyang HP + adb debugging on + skip setup, ben sakwise reboot langsung kedeteksi scrcpy/adb tanpa pencet layar.");
                    if btn(ui, "Siapke ADB saka TWRP (kabeh sepisan)").clicked() {
                        self.ask("SIAPKE ADB SAKA TWRP? Mount /data, tanam kunci publik laptop menyang /data/misc/adb/adb_keys, adb_enabled=1, persist usb mtp,adb, skip setup wizard.",
                            vec!["bash".into(),"-lc".into(), concat!(
                                "set -e; ",
                                "echo '== kunci adb laptop =='; ",
                                "[ -f ~/.android/adbkey.pub ] || adb keygen ~/.android/adbkey; ",
                                "cat ~/.android/adbkey.pub; ",
                                "echo '== push kunci menyang HP =='; ",
                                "adb push ~/.android/adbkey.pub /tmp/laptop_adbkey.pub; ",
                                "echo '== mount /data + tanam kunci =='; ",
                                "adb shell twrp mount data; ",
                                "adb shell 'mkdir -p /data/misc/adb; touch /data/misc/adb/adb_keys; ",
                                "grep -qxF \"$(cat /tmp/laptop_adbkey.pub)\" /data/misc/adb/adb_keys || cat /tmp/laptop_adbkey.pub >> /data/misc/adb/adb_keys; ",
                                "chmod 640 /data/misc/adb/adb_keys; ",
                                "chown system:shell /data/misc/adb/adb_keys 2>/dev/null || chown 1000:2000 /data/misc/adb/adb_keys 2>/dev/null || true; ",
                                "restorecon /data/misc/adb/adb_keys 2>/dev/null || true; ",
                                "ls -l /data/misc/adb/adb_keys'; ",
                                "echo '== adb_enabled + skip setup (settings xml) =='; ",
                                "adb shell 'for f in /data/system/users/0/settings_global.xml /data/system/users/0/settings_secure.xml; do ",
                                "if [ -f $f ]; then ",
                                "sed -i \"s/name=\\\"adb_enabled\\\" value=\\\"0\\\"/name=\\\"adb_enabled\\\" value=\\\"1\\\"/; ",
                                "s/name=\\\"device_provisioned\\\" value=\\\"0\\\"/name=\\\"device_provisioned\\\" value=\\\"1\\\"/; ",
                                "s/name=\\\"user_setup_complete\\\" value=\\\"0\\\"/name=\\\"user_setup_complete\\\" value=\\\"1\\\"/\" $f; ",
                                "echo \"$f diedit\"; grep -o \"name=\\\"[a-z_]*\\\" value=\\\"[01]\\\"\" $f | grep -E \"adb_enabled|device_provisioned|user_setup_complete\" || true; ",
                                "else echo \"$f ora ana (durung boot pertama)\"; fi; done'; ",
                                "echo '== persist usb config =='; ",
                                "adb shell 'mkdir -p /data/property; printf mtp,adb > /data/property/persist.sys.usb.config; chmod 600 /data/property/persist.sys.usb.config; cat /data/property/persist.sys.usb.config; echo'; ",
                                "echo 'RAMPUNG: reboot system, banjur cek adb devices / bukak scrcpy saka tab Perangkat.'"
                            ).into()]);
                    }
                    ui.label("Nek settings xml durung ana (ROM anyar durung boot), kunci adb + usb config tetep ketanam; skip setup isa dibaleni nganggo cara adb sakwise boot.");
                    ui.separator();
                    ui.label("Catetan: twrp CLI mung jalan nek HP wis nang TWRP lan adb kedeteksi (state: recovery).");
                }
            });
            let _ = &self.status;
        });
    }
}

fn yn(b: bool) -> &'static str { if b { "OK" } else { "--" } }

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 800.0])
            .with_min_inner_size([1020.0, 600.0])
            .with_app_id("qiiin-flash-tools"),
        ..Default::default()
    };
    eframe::run_native("QiiiN Flash Tools", opts, Box::new(|_| Ok(Box::new(App::new()))))
}
