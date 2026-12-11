use eframe::egui;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(PartialEq, Clone, Copy)]
enum Tab { Perangkat, Samsung, Adb, Fastboot, Mtk, Edl }

struct App {
    tab: Tab,
    log: String,
    rx: Receiver<String>,
    tx: Sender<String>,
    running: bool,
    partition: String,
    confirm: Option<(String, Vec<String>)>, // (pesan, perintah)
    status: String,
}

impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        Self { tab: Tab::Perangkat, log: "QiiiN Flash Tools siap. Ora ana sing di-flash tanpa konfirmasi.\n".into(),
            rx, tx, running: false, partition: "boot".into(), confirm: None, status: String::new() }
    }
    fn run(&mut self, args: Vec<String>) {
        if self.running { self.log.push_str("Isih ana perintah mlaku, enteni dhisik.\n"); return; }
        self.log.push_str(&format!("$ {}\n", args.join(" ")));
        self.running = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            match Command::new(&args[0]).args(&args[1..])
                .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
                Ok(mut child) => {
                    let mut handles = vec![];
                    if let Some(out) = child.stdout.take() {
                        let t = tx.clone();
                        handles.push(std::thread::spawn(move || {
                            for l in BufReader::new(out).lines().map_while(Result::ok) { let _ = t.send(l); }
                        }));
                    }
                    if let Some(err) = child.stderr.take() {
                        let t = tx.clone();
                        handles.push(std::thread::spawn(move || {
                            for l in BufReader::new(err).lines().map_while(Result::ok) { let _ = t.send(l); }
                        }));
                    }
                    let st = child.wait();
                    for h in handles { let _ = h.join(); }
                    let _ = tx.send(format!("[rampung: {}]", st.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string())));
                }
                Err(e) => { let _ = tx.send(format!("[gagal: {e}]")); }
            }
            let _ = tx.send("\u{1}DONE".into());
        });
    }
    fn run_sh(&mut self, script: &str) {
        self.run(vec!["bash".into(), "-lc".into(), script.into()]);
    }
    fn ask(&mut self, msg: &str, args: Vec<String>) {
        self.confirm = Some((format!("{msg}\n\nPerintah: {}", args.join(" ")), args));
    }
    fn pick(&self, title: &str, exts: &[&str]) -> Option<String> {
        rfd::FileDialog::new().set_title(title)
            .add_filter("file", exts).pick_file()
            .map(|p| p.to_string_lossy().into_owned())
    }
}

fn tool_ok(name: &str) -> bool {
    Command::new("bash").args(["-lc", &format!("command -v {name}")])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        while let Ok(line) = self.rx.try_recv() {
            if line == "\u{1}DONE" { self.running = false; }
            else { self.log.push_str(&line); self.log.push('\n'); }
        }
        if self.running { ctx.request_repaint(); }

        // Dialog konfirmasi keras
        if let Some((msg, args)) = self.confirm.clone() {
            let mut open = true;
            egui::Window::new("⚠ Konfirmasi dhisik").collapsible(false).resizable(false)
                .open(&mut open).show(ctx, |ui| {
                    ui.label(&msg);
                    ui.horizontal(|ui| {
                        if ui.button("Iya, jalanake").clicked() {
                            self.confirm = None;
                            self.run(args.clone());
                        }
                        if ui.button("Batal").clicked() { self.confirm = None; }
                    });
                });
            if !open { self.confirm = None; }
        }

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("QiiiN Flash Tools");
                if self.running { ui.spinner(); ui.label("mlaku…"); }
            });
            ui.horizontal(|ui| {
                for (t, label) in [(Tab::Perangkat,"Perangkat"),(Tab::Samsung,"Samsung"),
                    (Tab::Adb,"ADB"),(Tab::Fastboot,"Fastboot"),(Tab::Mtk,"MediaTek"),(Tab::Edl,"Qualcomm EDL")] {
                    ui.selectable_value(&mut self.tab, t, label);
                }
            });
        });

        egui::TopBottomPanel::bottom("log").resizable(true).default_height(220.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Log:");
                if ui.button("Resiki log").clicked() { self.log.clear(); }
            });
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.log).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                Tab::Perangkat => {
                    ui.label("Cek perangkat sing nyambung:");
                    if ui.button("🔍 Deteksi kabeh (adb + fastboot + USB)").clicked() {
                        self.run_sh("echo '== ADB =='; adb devices; echo '== Fastboot =='; fastboot devices; echo '== USB (Samsung/MediaTek/Qualcomm) =='; lsusb | grep -iE '04e8|0e8d|05c6|9008|samsung|mediatek|qualcomm' || lsusb");
                    }
                    if ui.button("adb devices").clicked() { self.run(vec!["adb".into(),"devices".into()]); }
                    if ui.button("fastboot devices").clicked() { self.run(vec!["fastboot".into(),"devices".into()]); }
                    if ui.button("lsusb").clicked() { self.run(vec!["lsusb".into()]); }
                    ui.separator();
                    ui.label(format!("Status tool: adb {} • fastboot {} • mtk {} • edl {} • Brokkr {}",
                        yn(tool_ok("adb")), yn(tool_ok("fastboot")), yn(tool_ok("mtk")), yn(tool_ok("edl")),
                        yn(std::path::Path::new(&format!("{}/.local/bin/Brokkr.AppImage", std::env::var("HOME").unwrap_or_default())).exists())));
                }
                Tab::Samsung => {
                    ui.label("Flash Samsung full paket BL/AP/CP/CSC nganggo Brokkr Flash (pengganti Odin).");
                    if ui.button("📱 Bukak Brokkr Flash").clicked() {
                        self.run_sh("nohup ~/.local/bin/Brokkr.AppImage >/dev/null 2>&1 & echo 'Brokkr dibukak'");
                    }
                    ui.label("HP mlebu Download Mode dhisik: mateni, pencet Vol+ + Vol- banjur colok USB.");
                }
                Tab::Adb => {
                    ui.label("Reboot:");
                    ui.horizontal(|ui| {
                        if ui.button("Reboot system").clicked() { self.run(vec!["adb".into(),"reboot".into()]); }
                        if ui.button("Reboot recovery").clicked() { self.run(vec!["adb".into(),"reboot".into(),"recovery".into()]); }
                        if ui.button("Reboot bootloader").clicked() { self.run(vec!["adb".into(),"reboot".into(),"bootloader".into()]); }
                    });
                    ui.separator();
                    if ui.button("📦 Sideload ZIP (recovery)").clicked() {
                        if let Some(f) = self.pick("Pilih ZIP sideload", &["zip"]) {
                            self.ask("Sideload ZIP iki menyang HP?", vec!["adb".into(),"sideload".into(),f]);
                        }
                    }
                    if ui.button("📲 Install APK").clicked() {
                        if let Some(f) = self.pick("Pilih APK", &["apk"]) {
                            self.run(vec!["adb".into(),"install".into(),"-r".into(),f]);
                        }
                    }
                    if ui.button("Info HP (model + Android)").clicked() {
                        self.run_sh("adb shell getprop ro.product.model; adb shell getprop ro.build.version.release");
                    }
                }
                Tab::Fastboot => {
                    if ui.button("getvar product").clicked() {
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
                    if ui.button("⚡ Flash image menyang partisi iki").clicked() {
                        if let Some(f) = self.pick("Pilih image", &["img","bin"]) {
                            let part = self.partition.clone();
                            self.ask(&format!("FLASH partisi '{part}'? Salah partisi isa brick!"),
                                vec!["fastboot".into(),"flash".into(),part,f]);
                        }
                    }
                    if ui.button("🧹 Erase partisi iki").clicked() {
                        let part = self.partition.clone();
                        self.ask(&format!("ERASE partisi '{part}'? Data partisi ilang!"),
                            vec!["fastboot".into(),"erase".into(),part]);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Reboot").clicked() { self.run(vec!["fastboot".into(),"reboot".into()]); }
                        if ui.button("Reboot recovery").clicked() { self.run(vec!["fastboot".into(),"reboot".into(),"recovery".into()]); }
                        if ui.button("Reboot fastbootd").clicked() { self.run(vec!["fastboot".into(),"reboot".into(),"fastboot".into()]); }
                    });
                    ui.separator();
                    ui.label("Format data (kabeh data user ilang!):");
                    ui.horizontal(|ui| {
                        if ui.button("🧹 Format data (fastboot -w)").clicked() {
                            self.ask("FORMAT DATA? Kabeh data user HP ilang!",
                                vec!["fastboot".into(),"-w".into()]);
                        }
                        if ui.button("Erase userdata + metadata").clicked() {
                            self.ask("ERASE userdata + metadata? Kabeh data user ilang!",
                                vec!["bash".into(),"-lc".into(),"fastboot erase userdata; fastboot erase metadata".into()]);
                        }
                    });
                    ui.separator();
                    ui.label("Xiaomi (fastboot):");
                    ui.horizontal(|ui| {
                        if ui.button("Cek status unlock").clicked() {
                            self.run_sh("fastboot getvar unlocked; fastboot getvar product; fastboot getvar anti");
                        }
                        if ui.button("Reboot EDL (oem edl)").clicked() {
                            self.ask("Reboot menyang mode EDL 9008?",
                                vec!["fastboot".into(),"oem".into(),"edl".into()]);
                        }
                    });
                    ui.label("Unlock Xiaomi resmi tetep liwat Mi Unlock + akun Mi; tool iki kanggo flash fastboot sakwise unlock.");
                    ui.separator();
                    ui.label("Bootloader (data ilang kabeh!):");
                    ui.horizontal(|ui| {
                        if ui.button("🔓 Unlock (flashing unlock)").clicked() {
                            self.ask("UNLOCK bootloader? Kabeh data HP ilang!",
                                vec!["fastboot".into(),"flashing".into(),"unlock".into()]);
                        }
                        if ui.button("🔒 Lock (flashing lock)").clicked() {
                            self.ask("LOCK bootloader? Nek ROM ora resmi isa brick!",
                                vec!["fastboot".into(),"flashing".into(),"lock".into()]);
                        }
                    });
                }
                Tab::Mtk => {
                    ui.label(format!("mtkclient: {}", if tool_ok("mtk") {"wis keinstall ✓"} else {"durung keinstall"}));
                    if ui.button("⬇ Install mtkclient (pipx, entheng)").clicked() {
                        self.run_sh("pipx install git+https://github.com/bkerler/mtkclient.git");
                    }
                    if ui.button("mtk --help").clicked() { self.run(vec!["mtk".into(),"--help".into()]); }
                    if ui.button("🖥 Bukak mtk gui").clicked() {
                        self.run_sh("nohup mtk gui >/dev/null 2>&1 & echo 'mtk gui dibukak'");
                    }
                    if ui.button("Print GPT (HP BROM/preloader)").clicked() {
                        self.ask("Maca GPT saka HP MediaTek?", vec!["mtk".into(),"printgpt".into()]);
                    }
                    if ui.button("🧹 Format data MTK (erase userdata+metadata)").clicked() {
                        self.ask("FORMAT DATA MediaTek? Kabeh data user ilang!",
                            vec!["bash".into(),"-lc".into(),"mtk e userdata,metadata".into()]);
                    }
                    if ui.button("Backup partisi (pilih folder)").clicked() {
                        if let Some(d) = rfd::FileDialog::new().set_title("Folder backup").pick_folder() {
                            self.ask("Backup kabeh partisi MTK menyang folder iki?",
                                vec!["mtk".into(),"rl".into(),d.to_string_lossy().into_owned()]);
                        }
                    }
                    ui.label("HP MediaTek: mateni, colok USB karo pencet Vol+ / Vol- nganti kedeteksi.");
                }
                Tab::Edl => {
                    ui.label(format!("tool edl: {}", if tool_ok("edl") {"wis keinstall ✓"} else {"durung keinstall"}));
                    if ui.button("🔍 Cek mode 9008").clicked() {
                        self.run_sh("lsusb | grep -iE '05c6:9008|9008' && echo 'EDL 9008 kedeteksi' || echo 'Ora ana 9008'");
                    }
                    if ui.button("⬇ Install edl (pipx, entheng)").clicked() {
                        self.run_sh("pipx install git+https://github.com/bkerler/edl.git");
                    }
                    if ui.button("edl --help").clicked() { self.run(vec!["edl".into(),"--help".into()]); }
                    if ui.button("Info chip EDL (printgpt)").clicked() {
                        self.ask("Maca info saka HP mode EDL 9008?", vec!["edl".into(),"printgpt".into()]);
                    }
                    if ui.button("Reset saka EDL").clicked() {
                        self.ask("Reset HP saka mode EDL?", vec!["edl".into(),"reset".into()]);
                    }
                    if ui.button("🧹 Format data EDL (erase userdata)").clicked() {
                        self.ask("FORMAT DATA liwat EDL? Kabeh data user ilang!",
                            vec!["bash".into(),"-lc".into(),"edl e userdata; edl e metadata".into()]);
                    }
                    ui.label("Butuh firehose loader sing cocog karo HP kanggo flash EDL.");
                }
            });
            let _ = &self.status;
        });
    }
}

fn yn(b: bool) -> &'static str { if b { "✓" } else { "✗" } }

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([760.0, 560.0])
            .with_app_id("qiiin-flash-tools"),
        ..Default::default()
    };
    eframe::run_native("QiiiN Flash Tools", opts, Box::new(|_| Ok(Box::new(App::new()))))
}
