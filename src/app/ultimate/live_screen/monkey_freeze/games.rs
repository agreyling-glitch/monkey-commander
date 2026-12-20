//! The launch dialog waits for a real debug packet before sending RunCrt.
use super::*;
use monkey_commander_infra::ultimate::live::freeze_probe::History;

#[derive(Default)]
pub(in crate::app::ultimate::live_screen) struct Setup {
    pub(super) from_library: bool,
    pub(super) disk: bool,
    pub(super) cold: Option<transparent::snapshot::capture::SavedGame>,
    pub(super) inferred_sid: bool,
    pub(super) review: review::Review,
    pub(super) path: Option<PathBuf>,
    crunched: Option<PathBuf>,
    pub(super) program: Option<game::Program>,
    pub(super) error: Option<String>,
    pub(super) since: Option<Instant>,
    pub(super) owns_tracking: bool,
    ack: Option<mpsc::Receiver<Result<(), String>>>,
}

impl Setup {
    pub(super) fn name(&self) -> String {
        if let Some(save) = &self.cold {
            return save.game.name.clone();
        }
        if self.disk {
            return "Mounted disk".into();
        }
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub(in crate::app::ultimate::live_screen) fn choose(&mut self, path: PathBuf) {
        use std::io::Read;
        let load = || {
            let mut bytes = Vec::new();
            std::fs::File::open(&path)
                .and_then(|f| f.take(65538).read_to_end(&mut bytes))
                .map_err(|e| e.to_string())?;
            game::Program::parse(&bytes)
        };
        self.program = None;
        self.error = None;
        match load() {
            Ok(program) => self.program = Some(program),
            Err(e) => self.error = Some(e),
        }
        self.crunched = None;
        if self.program.is_none()
            && let (Some(dir), Some(name)) = (path.parent(), path.file_name())
            && dir
                .file_name()
                .is_some_and(|v| v.eq_ignore_ascii_case("Uncrunched"))
            && let Some(parent) = dir.parent()
        {
            let candidate = parent.join("Crunched").join(name);
            if candidate.is_file() {
                self.crunched = Some(candidate);
            }
        }
        self.path = Some(path);
    }

    pub(super) fn valid(&self) -> bool {
        self.cold.is_some() || self.disk || self.program.is_some()
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let prg = ui.selectable_value(&mut self.disk, false, "PRG").clicked();
            if ui
                .selectable_value(&mut self.disk, true, tr!("Диск в приводе", "Mounted disk"))
                .clicked()
                || prg
            {
                self.error = None;
            }
        });
        if self.disk {
            ui.label(tr!("Подключите диск заранее. После запуска введите команды в BASIC.","Mount the disk first. At READY, wait for tracking, then enter these commands in BASIC."));
            ui.monospace("LOAD\"*\",8,1");
            ui.monospace("RUN");
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!("Выбрать PRG…", "Choose PRG…")).clicked()
                    && let Some(path) = monkey_commander_infra::pick::freezer_program()
                {
                    self.choose(path);
                }
                if let Some(path) = &self.path {
                    if let Some(dir) = path.parent().and_then(|d| d.file_name())
                        && (dir.eq_ignore_ascii_case("Crunched")
                            || dir.eq_ignore_ascii_case("Uncrunched"))
                    {
                        ui.weak(dir.to_string_lossy().as_ref());
                    }
                    ui.strong(self.name())
                        .on_hover_text(path.display().to_string());
                }
            });
            if let Some(path) = self.crunched.clone()
                && ui
                    .button(tr!("Выбрать сжатую версию", "Use crunched copy"))
                    .on_hover_text(path.display().to_string())
                    .clicked()
            {
                self.choose(path);
            }
            if let Some(p) = &self.program {
                ui.monospace(p.description());
            } else {
                ui.weak(tr!("Один файл PRG с адреса $0801. Для OneLoad64 выберите сжатый PRG.","Single-load $0801 programs. For OneLoad64 choose AlternativeFormats → PRGs → Crunched."));
            }
        }
        ui.separator();
        ui.label(tr!(
            "Отслеживание 6510 запустится до сброса. Используйте доверенную сеть.",
            "0.9Q.2.1 · Starts 6510 tracking before reset. Debug data may be multicast. Use a trusted network."
        ));
        ui.label(tr!("Загрузка PRG экспериментальная. Сначала проверьте снимок. Не закрывайте окно во время передачи.","Freeze to save. Load restarts the C64. Use the settings cog for live restore with a backup. Keep Live View open during transfers."));
        if let Some(e) = &self.error {
            ui.colored_label(YELLOW, e);
        }
    }

    pub(super) fn waiting(&self) -> bool {
        self.ack.is_some()
    }

    pub(super) fn arm(&mut self, session: &Result<LiveVideo, String>) {
        let Ok(s) = session else { return };
        self.owns_tracking = !s.tracking().enabled();
        self.since = Some(Instant::now());
        self.error = None;
        match s.track_hardware(true) {
            Ok(rx) => self.ack = Some(rx),
            Err(e) => self.error = Some(e),
        }
    }

    pub(super) fn poll(
        &mut self,
        ctx: &egui::Context,
        mut cancel: bool,
        session: &Result<LiveVideo, String>,
    ) -> Option<bool> {
        dialog(
            ctx,
            "monkey-freeze-launch",
            (ctx.content_rect().width() - 72.).clamp(240., 560.),
            |ui| {
                dialog_header(
                    ui,
                    Glyph::Game,
                    ORANGE,
                    &self.name(),
                    Some("Preparing Monkey Freeze"),
                );
                if self.cold.is_some() {
                    ui.colored_label(egui::Color32::LIGHT_GREEN, "Save integrity verified");
                }
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!("Ожидание пакетов 6510…", "Waiting for 6510 packets…"));
                });
                cancel |= ui.button(tr!("Отмена", "Cancel")).clicked();
            },
        );
        ctx.request_repaint_after(Duration::from_millis(60));
        cancel |= self.review.input(ctx).1;
        let result = if cancel {
            Err("Launch cancelled".into())
        } else {
            match self.ack.as_ref()?.try_recv(){
                Ok(r)=>r,
                Err(mpsc::TryRecvError::Empty) if self.since?.elapsed()<Duration::from_secs(6)=>return None,
                Err(_)=>Err("No live 6510 data. Check the debug stream and firewall. The C64 was not reset.".into()),
            }
        };
        self.ack = None;
        if let Err(e) = result {
            self.error = Some(e);
            if self.owns_tracking
                && let Ok(s) = session
            {
                let _ = s.track_hardware(false);
            }
            return Some(false);
        }
        Some(true)
    }
}

use monkey_commander_infra::ultimate::live::freeze_probe::{Evidence, MappingEvidence};

fn value(e: Evidence, hex: bool) -> String {
    let (marker, n) = match e {
        Evidence::Unknown => return "—".into(),
        Evidence::Inferred(n) => ("~", n),
        Evidence::Confirmed(n) => ("", n),
    };
    if hex {
        format!("{marker}${n:02X}")
    } else {
        format!("{marker}{n}")
    }
}

pub(in crate::app::ultimate::live_screen) fn details(h: &History) -> String {
    let [v, a, b] = h.interrupt_settings();
    let coverage = ["VIC-II", "SID", "CIA1", "CIA2"]
        .into_iter()
        .zip(h.coverage())
        .map(|(name, (c, i))| format!("{name} {c} confirmed, {i} inferred"))
        .collect::<Vec<_>>()
        .join(" · ");
    format!(
        "{coverage}\nRaster {} · IRQ masks VIC {} CIA1 {} CIA2 {} · ~ inferred · — unknown",
        value(h.raster_target(), false),
        value(v, true),
        value(a, true),
        value(b, true)
    )
}

pub(in crate::app::ultimate::live_screen) fn report(
    ui: &mut Ui,
    h: &History,
    since: Option<Instant>,
) {
    use egui::{Color32, Label, RichText};
    let green = Color32::from_rgb(134, 225, 171);
    let accent = Color32::from_rgb(140, 207, 245);
    let muted = ui.visuals().weak_text_color();
    let vector = |v: Option<u16>| v.map_or_else(|| "—".into(), |v| format!("${v:04X}"));
    let item = |ui: &mut Ui, text: String, color: Color32| {
        ui.add(Label::new(RichText::new(text).monospace().color(color)).extend())
    };
    ui.separator();
    ui.horizontal_wrapped(|ui|{
        ui.spacing_mut().item_spacing.x=14.;
        if !since.map_or_else(||h.fresh(),|t|h.recent_since(t)){
            item(ui,"Trace interrupted".into(),YELLOW);
        }else if h.lost>0{
            item(ui,format!("{} packets lost",h.lost),YELLOW).on_hover_text("Coverage starts again after each gap.");
        }else{item(ui,format!("6510 · {} packets",h.packets),green);}
        item(ui,format!("IRQ {} ×{}",vector(h.irq.last),h.irq.hits),accent)
            .on_hover_text(format!("{} changes since launch or last gap",h.irq.changes));
        item(ui,format!("NMI {}",vector(h.nmi.last)),accent);
        let (mapping,color)=match h.mapping_evidence(){
            MappingEvidence::Io=>("I/O visible",green),
            MappingEvidence::Ram=>("RAM under I/O",accent),
            MappingEvidence::Unknown=>("Mapping unknown",YELLOW)
        };
        item(ui,mapping.into(),color).on_hover_text(format!("Bus DDR {} · $01 {}. Internal port writes may appear as zero. Frozen DDR and I/O come from the cartridge.",h.ports[0].last.map_or_else(||"—".into(),|x|format!("${x:02X}")),h.ports[1].last.map_or_else(||"—".into(),|x|format!("${x:02X}"))));
        let raster=h.raster_target();
        item(ui,format!("Raster {}",value(raster,false)),match raster{Evidence::Confirmed(_)=>green,Evidence::Inferred(_)=>YELLOW,_=>muted})
            .on_hover_text("IRQ target from writes to $D011 and $D012. The live beam position is ignored.");
    });
    ui.horizontal_wrapped(|ui|{
        ui.spacing_mut().item_spacing.x=12.;
        for ((name,total),(c,i)) in [("VIC-II",47),("SID",25),("CIA1",16),("CIA2",16)].into_iter().zip(h.coverage()){
            let count=match(c,i){(0,0)=>"—".into(),(_,0)=>format!("{c}"),(0,_)=>format!("~{i}"),_=>format!("{c}+~{i}")};
            item(ui,format!("{name} {count}/{total}"),if i>0{YELLOW}else if c>0{green}else{muted})
                .on_hover_text(format!("{c} confirmed · {i} inferred · {} unknown. Counts are distinct registers, not writes.",total-c-i));
        }
        let [v,a,b]=h.interrupt_settings();
        item(ui,format!("IRQ masks  VIC {}  CIA1 {}  CIA2 {}",value(v,true),value(a,true),value(b,true)),accent)
            .on_hover_text("CIA set and clear writes must account for all five mask bits. Partial masks remain unknown.");
    });
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(green, "Confirmed");
        ui.colored_label(YELLOW, "~ Inferred");
        ui.weak("— Unknown");
        ui.weak("· Experimental restore").on_hover_text(
            "Uncertain writes can target RAM. Inferred values are excluded from restore.",
        );
    });
}

pub(super) struct IrqWatch {
    expected: Vec<u16>,
    since: Instant,
    baseline: Option<u64>,
    last_progress: Option<(u64, Instant)>,
    nmi_progress: Option<(u64, Instant)>,
    result: Option<(bool, String)>,
}
impl IrqWatch {
    pub fn new(expected: Vec<u16>) -> Self {
        Self {
            expected,
            since: Instant::now(),
            baseline: None,
            last_progress: None,
            nmi_progress: None,
            result: None,
        }
    }
    fn observe(&mut self, history: Option<&History>) {
        let dual = self.expected == Release::timer_irqs();
        let mut nmi_ready = false;
        if dual {
            if let Some(h) = history.filter(|h| h.fresh()) {
                let now = Instant::now();
                let progress = self.nmi_progress.get_or_insert((h.nmi.hits, now));
                if progress.0 != h.nmi.hits
                    && Release::timer_nmis().contains(&h.nmi.last.unwrap_or_default())
                {
                    *progress = (h.nmi.hits, now);
                    nmi_ready = true;
                } else if progress.1.elapsed() >= Duration::from_secs(3) {
                    self.result = Some((
                        false,
                        "CIA2 Timer B · no new game NMIs for 3 s · check gameplay".into(),
                    ));
                    return;
                }
            } else {
                self.nmi_progress = None;
            }
        }
        if let Some((ok, _)) = &self.result {
            if *ok {
                let Some(h) = history.filter(|h| h.fresh() && h.lost == 0) else {
                    self.last_progress = None;
                    return;
                };
                match self.last_progress {
                    Some((hits, since)) if hits == h.irq.hits => {
                        if since.elapsed() >= Duration::from_secs(3) {
                            self.result = Some((
                                false,
                                "No new IRQs for 3 s after initial activity · check gameplay"
                                    .into(),
                            ));
                        }
                    }
                    _ => self.last_progress = Some((h.irq.hits, Instant::now())),
                }
            }
            return;
        }
        if let Some(h) = history.filter(|h| h.fresh() && h.lost == 0) {
            let first = *self.baseline.get_or_insert(h.irq.hits);
            let delta = h.irq.hits.saturating_sub(first);
            if delta >= 3 && (!dual || nmi_ready) {
                self.last_progress = Some((h.irq.hits, Instant::now()));
                let ok = h.irq.last.is_some_and(|irq| self.expected.contains(&irq));
                self.result = Some((
                    ok,
                    if ok && dual {
                        format!(
                            "IRQ ${:04X} and CIA2 NMI ${:04X} active",
                            h.irq.last.unwrap(),
                            h.nmi.last.unwrap()
                        )
                    } else if ok {
                        format!(
                            "After resume · IRQ ${:04X} active (+{delta}) · check gameplay",
                            h.irq.last.unwrap()
                        )
                    } else {
                        format!(
                            "Unexpected IRQ after resume · expected ${:04X}",
                            self.expected[0]
                        )
                    },
                ));
                return;
            }
        }
        if self.since.elapsed() >= Duration::from_secs(4) {
            self.result = Some((
                false,
                if dual {
                    "IRQ/NMI activity unverified after 4 s · check gameplay"
                } else {
                    "IRQ activity unverified after 4 s · check tracking and gameplay"
                }
                .into(),
            ));
        }
    }
    pub fn warning(&mut self, history: Option<&History>) -> bool {
        self.observe(history);
        self.result.as_ref().is_some_and(|(ok, _)| !*ok)
    }
    pub fn show(&mut self, ui: &mut Ui, history: Option<&History>, diagnostics: bool) {
        self.observe(history);
        if let Some((ok, text)) = &self.result {
            if *ok && !diagnostics && self.since.elapsed() > Duration::from_secs(5) {
                return;
            }
            ui.colored_label(
                if *ok {
                    egui::Color32::LIGHT_GREEN
                } else {
                    YELLOW
                },
                text,
            );
        } else {
            if self.expected == Release::timer_irqs() {
                ui.label("Checking IRQ and CIA2 NMI activity…");
                return;
            }
            ui.label(format!(
                "Checking IRQ ${:04X} after resume…",
                self.expected[0]
            ));
        }
    }
}

#[test]
fn irq_watch_requires_new_hits_at_the_expected_vector() {
    let mut watch = IrqWatch::new(vec![0x95e0]);
    let mut h = History::default();
    h.packets = 100;
    h.irq.last = Some(0x95e0);
    h.irq.hits = 100;
    watch.observe(Some(&h));
    assert!(watch.result.is_none());
    let mut other = IrqWatch::new(vec![0x1234]);
    other.observe(Some(&h));
    h.irq.hits += 3;
    watch.observe(Some(&h));
    other.observe(Some(&h));
    assert!(watch.result.as_ref().unwrap().0);
    watch.last_progress = Some((103, Instant::now() - Duration::from_secs(4)));
    h.irq.hits += 1;
    assert!(!watch.warning(Some(&h)));
    watch.last_progress = Some((104, Instant::now() - Duration::from_secs(4)));
    assert!(watch.warning(Some(&h)));
    assert!(!other.result.unwrap().0);
}

#[test]
fn timer_watch_requires_new_irq_and_nmi_activity() {
    let mut watch = IrqWatch::new(Release::timer_irqs().to_vec());
    let mut h = History::default();
    h.packets = 10;
    h.irq.last = Some(0xf761);
    h.nmi.last = Some(0xe100);
    watch.observe(Some(&h));
    h.irq.hits = 5;
    watch.observe(Some(&h));
    assert!(watch.result.is_none());
    h.nmi.hits = 4;
    h.nmi.last = Some(0xf87c);
    watch.observe(Some(&h));
    assert!(watch.result.as_ref().unwrap().0);
    watch.nmi_progress = Some((4, Instant::now() - Duration::from_secs(4)));
    h.irq.hits += 20;
    assert!(watch.warning(Some(&h)));
}
