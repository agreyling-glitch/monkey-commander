//! Passive observations only. This report never grants permission to save or restore.
use super::*;
use monkey_commander_infra::ultimate::live::freeze_probe::{
    Finding, Hardware, History, Report, Status, Tracking, Vector, WINDOW,
};

fn vector(v: Vector) -> String {
    match v.last {
        Some(addr) => trf!(
            "${addr:04X}  ·  {} раз  ·  {} смен",
            "${addr:04X}  ·  {} hits  ·  {} changes",
            v.hits,
            v.changes
        ),
        None => tr!("Не наблюдалось", "Not observed").into(),
    }
}
fn summary(r: &Report) -> &'static str {
    match r.finding() {
        Finding::Incomplete => tr!(
            "Неполная трасса. Повторите анализ.",
            "Incomplete trace. Run the scan again."
        ),
        Finding::Uncertain => tr!(
            "Недостаточно повторяющихся прерываний.",
            "Inconclusive. Too few recognisable interrupt sequences."
        ),
        Finding::Kernal => tr!(
            "Стандартный IRQ KERNAL. Кандидат для проверки.",
            "Standard KERNAL IRQ pattern · candidate for testing"
        ),
        Finding::Custom => tr!(
            "Собственный обработчик IRQ. Нужна проверка.",
            "Custom IRQ pattern · needs separate validation"
        ),
        Finding::Mixed => tr!(
            "Вектор менялся. Нужна проверка.",
            "Interrupt targets changed · needs separate validation"
        ),
    }
}
fn rows(r: &Report, standard: &str) -> Vec<(&'static str, String)> {
    let signals = match r.cart_signals {
        0 => tr!("Не наблюдалось", "Not observed"),
        1 => "EXROM",
        2 => "GAME",
        _ => "GAME + EXROM",
    };
    let voices = (0..3)
        .filter(|i| r.voices & (1 << i) != 0)
        .map(|i| format!("V{}", i + 1))
        .collect::<Vec<_>>()
        .join(" ");
    vec![
        (tr!("Видео", "Live video"), standard.to_owned()),
        (
            tr!("Трасса 6510", "6510 trace"),
            trf!(
                "{:.2} с · {} циклов",
                "{:.2} s · {} cycles",
                r.elapsed.as_secs_f32(),
                r.cycles
            ),
        ),
        (
            tr!("Пакеты", "Packets"),
            trf!(
                "{} получено · {} потерь",
                "{} received · {} missing",
                r.packets,
                r.lost
            ),
        ),
        ("IRQ  $FFFE", vector(r.irq)),
        ("KERNAL  $0314", vector(r.dispatch)),
        ("NMI  $FFFA", vector(r.nmi)),
        ("BRK", r.brk.to_string()),
        (
            tr!("Запись $01", "Bus write $0001"),
            r.port.map_or_else(
                || tr!("Не наблюдалось", "Not observed").into(),
                |value| {
                    trf!(
                        "${value:02X} · {} смен",
                        "${value:02X} · {} changes",
                        r.port_changes
                    )
                },
            ),
        ),
        (
            tr!("Записи $D019.0", "Raster ACK writes"),
            r.raster_ack.to_string(),
        ),
        (
            tr!("Чтения CIA ICR", "CIA ICR reads"),
            format!("CIA1  {}   /   CIA2  {}", r.cia_reads[0], r.cia_reads[1]),
        ),
        (
            tr!("Записи SID", "SID writes"),
            format!("{}   {}", r.sid_writes, voices),
        ),
        (tr!("Линии картриджа", "Cartridge lines"), signals.into()),
        (
            "$DE00–$DFFF",
            trf!("{} обращений", "{} accesses", r.cart_io),
        ),
    ]
}

use monkey_commander_infra::ultimate::live::freeze_probe::Range;

fn limits(range: Range) -> String {
    if range.count == 0 {
        return "—".into();
    }
    format!("${:02X}–${:02X}", range.min, range.max)
}
fn timing(range: Range) -> String {
    if range.count == 0 {
        return "—".into();
    }
    format!(
        "{}–{}   ·   {:.1} avg",
        range.min,
        range.max,
        range.total as f64 / range.count as f64
    )
}
fn byte(b: Option<u8>) -> String {
    b.map_or_else(|| "—".into(), |v| format!("${v:02X}"))
}
fn interrupts(r: &Report) -> Vec<(&'static str, String)> {
    let m = &r.map;
    let hz = |n: u64| format!("{:.2} Hz", n as f64 / r.elapsed.as_secs_f64().max(0.001));
    vec![
        ("IRQ / NMI", format!("{} / {}", r.irq.hits, r.nmi.hits)),
        ("IRQ rate", hz(r.irq.hits)),
        ("IRQ targets", vector(r.irq)),
        (
            "Matched IRQ / NMI returns",
            format!("{} / {}", m.irq_duration.count, m.nmi_duration.count),
        ),
        ("RTI matches incl. BRK", m.returns.to_string()),
        ("IRQ spacing", timing(m.irq_spacing)),
        ("IRQ vector → RTI", timing(m.irq_duration)),
        ("NMI vector → RTI", timing(m.nmi_duration)),
        (
            "IRQs with $D019 ACK",
            format!("{}   ·   {}", m.irq_with_ack, hz(m.irq_with_ack)),
        ),
        ("ACK spacing", timing(m.raster_spacing)),
        ("Entry SP before pushes", limits(m.entry_sp)),
        ("Stack page offsets", limits(m.stack)),
        (
            "Stack reads / writes",
            format!("{} / {}", m.pages[1].reads, m.pages[1].writes),
        ),
        ("Peak observed nesting", m.depth.to_string()),
    ]
}
fn banking(r: &Report) -> Vec<(&'static str, String)> {
    let m = &r.map;
    let area = |a: usize, b: usize| {
        let (reads, writes) = m.pages[a..b]
            .iter()
            .fold((0, 0), |(rr, ww), p| (rr + p.reads, ww + p.writes));
        format!("{reads} / {writes}")
    };
    vec![
        ("Last bus write $0000", byte(m.ddr)),
        ("Last bus write $0001", byte(r.port)),
        (
            "$01 writes / changes",
            format!("{} / {}", m.port_writes, r.port_changes),
        ),
        ("ROM# low cycles", m.rom_low.to_string()),
        ("GAME / EXROM changes", m.cart_changes.to_string()),
        ("$A000–$BFFF  R/W", area(0xa0, 0xc0)),
        ("$D000–$DFFF  R/W", area(0xd0, 0xe0)),
        ("$E000–$FFFF  R/W", area(0xe0, 0x100)),
        (
            "$D011 / $D012 writes",
            format!("{} / {}", byte(m.d011), byte(m.d012)),
        ),
        ("$D01A interrupt mask", byte(m.d01a)),
    ]
}
fn quiet(r: &Report) -> String {
    if r.lost > 0 {
        return "Unavailable after packet loss".into();
    }
    let ranges = r.workspace();
    if ranges.is_empty() {
        return "No qualifying ranges".into();
    }
    ranges
        .iter()
        .map(|(a, b)| format!("${a:04X}–${b:04X}"))
        .collect::<Vec<_>>()
        .join("   ")
}
fn readiness(r: &Report) -> Vec<(&'static str, String)> {
    let m = &r.map;
    let pattern = r.hardware.pattern();
    let compare = match &r.comparison {
        None if r.can_validate() => "Run Validate during gameplay".into(),
        None => "Clean scan required".into(),
        Some(c) if !c.matching => "No matching strategy and IRQ sequence".into(),
        Some(c) => format!(
            "IRQ match · timing bounds {}",
            if c.timing { "match" } else { "vary or unknown" }
        ),
    };
    let banks = (0..4)
        .filter(|b| r.banks() & (1 << b) != 0)
        .map(|b| format!("${:04X}", b * 0x4000))
        .collect::<Vec<_>>();
    let mut rows = vec![
        ("Proposed strategy", r.strategy().to_owned()),
        (
            "Trace integrity",
            format!("{} packets · {} lost", r.packets, r.lost),
        ),
        (
            "IRQ pattern",
            if pattern.is_empty() {
                "No repeated sequence".into()
            } else {
                pattern
                    .iter()
                    .map(|v| format!("${v:04X}"))
                    .collect::<Vec<_>>()
                    .join(" → ")
            },
        ),
        (
            "Matched IRQ returns",
            format!("{} / {}", m.irq_duration.count, r.irq.hits),
        ),
        ("IRQ duration · cycles", timing(m.irq_duration)),
        (
            "Raster ACKs in IRQs",
            format!("{} / {}", m.irq_with_ack, r.irq.hits),
        ),
        (
            "NMI / BRK / peak depth",
            format!("{} / {} / {}", r.nmi.hits, r.brk, m.depth),
        ),
        (
            "CPU banking",
            format!("Unverified · {} port changes", r.port_changes),
        ),
        (
            "Excluded VIC banks",
            if banks.is_empty() {
                "Unknown · no $DD00 write".into()
            } else {
                banks.join("  ")
            },
        ),
        ("Scan comparison", compare),
    ];
    if let Some(c) = &r.comparison {
        rows.push(("First scan ranges", c.previous_ranges.to_string()));
    }
    if let Some(h) = &r.history {
        rows.push((
            "Tracked pages",
            format!("{} / 256", h.touched.iter().filter(|v| **v).count()),
        ));
        rows.push((
            "Tracking integrity",
            if h.lost > 0 {
                "Gap · workspace blocked".into()
            } else {
                "No packet loss observed".into()
            },
        ));
        rows.push(("Tracked ports", ports(h)));
    }
    rows.push(("Candidate ranges", r.candidates().len().to_string()));
    rows.push((
        "Restore compatibility",
        "Untested · capture disabled".into(),
    ));
    rows
}
fn ranges(r: &Report) -> String {
    r.candidates()
        .iter()
        .map(|(a, b)| format!("${a:04X}–${b:04X}"))
        .collect::<Vec<_>>()
        .join("   ")
}
fn observed(r: &Report) -> &Hardware {
    r.history.as_ref().map_or(&r.hardware, |h| &h.hardware)
}
pub(super) fn coverage(hw: &Hardware) -> String {
    hw.groups()
        .map(|(name, _, g)| {
            format!(
                "{name} {}/{}",
                g.iter().filter(|v| v.last.is_some()).count(),
                g.len()
            )
        })
        .collect::<Vec<_>>()
        .join("   ")
}
fn tracking_summary(h: &History) -> String {
    format!(
        "{:.1} s · {} packets · {} lost · pages touched {}",
        h.elapsed.as_secs_f64(),
        h.packets,
        h.lost,
        h.touched.iter().filter(|v| **v).count()
    )
}
fn ports(h: &History) -> String {
    format!(
        "Bus $00 {} · $01 {} · {} port changes",
        byte(h.ports[0].last),
        byte(h.ports[1].last),
        h.ports[1].changes
    )
}
fn hardware(ui: &mut Ui, hw: &Hardware, lost: u64) {
    ui.label("Register writes");
    ui.weak("Canonical bus addresses only. Values may refer to RAM. Unseen registers and internal state are unknown.");
    if lost != 0 {
        ui.colored_label(YELLOW, "Packet loss · showing writes since the last gap.");
    }
    ui.monospace(coverage(hw));
    for (name, base, group) in hw.groups() {
        ui.add_space(6.);
        ui.colored_label(BLUE(), format!("{name}    ${base:04X}"));
        if group.iter().all(|v| v.last.is_none()) {
            ui.weak("No writes observed");
            continue;
        }
        egui::Grid::new(("freeze-registers", base))
            .striped(true)
            .show(ui, |ui| {
                for title in ["Address", "Last", "Writes", "Changes"] {
                    ui.weak(title);
                }
                ui.end_row();
                for (i, v) in group.iter().enumerate().filter(|(_, v)| v.last.is_some()) {
                    for cell in [
                        format!("${:04X}", base + i as u16),
                        byte(v.last),
                        v.writes.to_string(),
                        v.changes.to_string(),
                    ] {
                        ui.monospace(cell);
                    }
                    ui.end_row();
                }
            });
    }
}
fn report_text(r: &Report, standard: &str) -> String {
    let mut lines = vec![
        summary(r).to_owned(),
        "Passive observations only. Restore compatibility unverified.".into(),
        r.strategy().into(),
    ];
    for (name, values) in [
        ("Overview", rows(r, standard)),
        ("Readiness", readiness(r)),
        ("Interrupts · timing in observed CPU cycles", interrupts(r)),
        ("Banking · bus observations only", banking(r)),
    ] {
        lines.push(name.into());
        lines.extend(values.into_iter().map(|(k, v)| format!("{k}    {v}")));
    }
    lines.push(format!("Provisional workspace · {}", ranges(r)));
    lines.push("Unseen VIC banks and future memory use remain unknown.".into());
    if let Some(h) = &r.history {
        lines.push(format!("Continuous tracking · {}", tracking_summary(h)));
        lines.push(ports(h));
        lines.push(super::monkey_freeze::games::details(h));
        lines.push(format!(
            "Touched pages · {}",
            h.touched
                .iter()
                .enumerate()
                .filter(|(_, v)| **v)
                .map(|(i, _)| format!("${i:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    lines.push(coverage(observed(r)));
    lines.push("Bus writes since last gap · address / last / writes / changes".into());
    for (name, base, group) in observed(r).groups() {
        for (i, v) in group.iter().enumerate().filter(|(_, v)| v.last.is_some()) {
            lines.push(format!(
                "{name}  ${:04X}  {}  {}  {}",
                base + i as u16,
                byte(v.last),
                v.writes,
                v.changes
            ));
        }
    }
    lines.push(format!("Quiet CPU pages (unverified)    {}", quiet(r)));
    lines.push("Page    Reads    Writes".into());
    for (i, page) in r.map.pages.iter().enumerate() {
        lines.push(format!("${i:02X}xx    {}    {}", page.reads, page.writes));
    }
    lines.join("\n")
}

fn memory(ui: &mut Ui, r: &Report, complete: bool) {
    let read = Color32::from_rgb(33, 176, 167);
    let write = Color32::from_rgb(242, 147, 54);
    let both = Color32::from_rgb(158, 118, 234);
    let idle = Color32::from_rgb(54, 65, 82);
    ui.horizontal_wrapped(|ui| {
        for (c, s) in [
            (read, tr!("Чтение", "Reads")),
            (write, tr!("Запись", "Writes")),
            (both, tr!("Оба", "Both")),
            (idle, tr!("Тихо", "Quiet")),
        ] {
            ui.colored_label(c, "■");
            ui.label(s);
        }
    });
    let width = ui.available_width();
    let cell = vec2(
        ((width - 30.) / 16.).floor().max(10.),
        if width < 380. { 12. } else { 15. },
    );
    let (area, resp) = ui.allocate_exact_size(vec2(width, 18. + 16. * cell.y), Sense::click());
    let origin = area.min + vec2(26., 17.);
    let p = ui.painter();
    for i in 0..16 {
        p.text(
            pos2(origin.x + (i as f32 + 0.5) * cell.x, area.top() + 8.),
            Align2::CENTER_CENTER,
            format!("{i:X}"),
            mono(10.),
            MUTED(),
        );
        p.text(
            pos2(origin.x - 5., origin.y + (i as f32 + 0.5) * cell.y),
            Align2::RIGHT_CENTER,
            format!("${i:X}_"),
            mono(10.),
            MUTED(),
        );
    }
    let key = resp.id.with("selected-page");
    let mut selected = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(1);
    let mut hover = None;
    for (i, page) in r.map.pages.iter().enumerate() {
        let rect = Rect::from_min_size(
            origin + vec2((i % 16) as f32 * cell.x, (i / 16) as f32 * cell.y),
            cell,
        )
        .shrink(0.8);
        let base = match (page.reads > 0, page.writes > 0) {
            (true, true) => both,
            (false, true) => write,
            (true, false) => read,
            _ => idle,
        };
        let intensity = (((page.reads + page.writes + 1) as f32).log10() / 5.).min(1.);
        let color = if page.reads + page.writes == 0 {
            idle
        } else {
            idle.lerp_to_gamma(base, 0.43 + 0.57 * intensity)
        };
        p.rect_filled(rect, 2, color);
        if resp
            .hover_pos()
            .is_some_and(|pos| rect.expand(0.8).contains(pos))
        {
            hover = Some(i);
            if resp.clicked() {
                selected = i;
                ui.data_mut(|d| d.insert_temp(key, i));
            }
        }
        if selected == i || hover == Some(i) {
            p.rect_stroke(
                rect,
                2,
                Stroke::new(1.5, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
    }
    let page = hover.unwrap_or(selected);
    let a = &r.map.pages[page];
    ui.monospace(format!(
        "${page:02X}00–${page:02X}FF   R {}   W {}",
        a.reads, a.writes
    ));
    ui.weak(tr!(
        "Наведите указатель или выберите страницу. Яркость показывает активность.",
        "Hover or click a 256-byte page. Brighter cells mean more accesses."
    ));
    if complete {
        ui.separator();
        ui.label(tr!("Возможные рабочие области", "Workspace candidates"));
        ui.monospace(quiet(r));
        ui.weak(tr!("Три или более страниц без обращений CPU. Не проверено для записи.","Three or more adjacent pages without CPU activity. VIC reads and future use are unknown. Never assume these pages are free."));
    }
}

fn summary_table(ui: &mut Ui, width: f32, entries: &[(&str, String)]) {
    // The grid's auto-sized last column can collapse to a few glyphs when
    // a wrapping label supplies its own minimum width. Allocate both cells.
    for (index, (label, value)) in entries.iter().enumerate() {
        let shade = if index % 2 == 0 {
            ui.visuals().faint_bg_color
        } else {
            egui::Color32::TRANSPARENT
        };
        egui::Frame::NONE
            .fill(shade)
            .inner_margin(4.)
            .show(ui, |ui| {
                let available = ui.available_width();
                let value = egui::Label::new(egui::RichText::new(value).monospace()).wrap();
                if available < 445. || width < 445. {
                    ui.weak(*label);
                    ui.add(value);
                } else {
                    ui.horizontal_top(|ui| {
                        let column = (available * 0.36).min(205.);
                        ui.allocate_ui_with_layout(
                            vec2(column, 0.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(column);
                                ui.weak(*label);
                            },
                        );
                        ui.add(value);
                    });
                }
            });
    }
}

#[cfg(test)]
#[test]
fn readiness_table_uses_available_width() {
    let ctx = egui::Context::default();
    let value = "IRQ match · timing bounds match";
    for w in [606., 350.] {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(w);
            summary_table(
                ui,
                w,
                &[
                    ("Scan comparison", value.into()),
                    (
                        "Restore compatibility",
                        "Untested · capture disabled".into(),
                    ),
                ],
            );
        });
        output.textures_delta.clear();
        let mut seen = 0;
        for shape in output.shapes {
            if let egui::Shape::Text(text) = shape.shape
                && matches!(
                    text.galley.job.text.as_str(),
                    "IRQ match · timing bounds match" | "Untested · capture disabled"
                )
            {
                assert_eq!(text.galley.rows.len(), 1, "width {w}");
                assert!(text.pos.x + text.galley.size().x <= w + 10.);
                seen += 1;
            }
        }
        assert_eq!(seen, 2);
    }
}

fn details(ui: &mut Ui, r: &Report, standard: &str, complete: bool, width: f32) {
    if complete {
        ui.label(
            egui::RichText::new(summary(r))
                .font(semibold(14.))
                .color(if r.lost > 0 { YELLOW } else { BLUE() }),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("Копировать отчёт", "Copy report")).clicked() {
                ui.ctx().copy_text(report_text(r, standard));
            }
            ui.weak(r.strategy());
        });
    } else {
        ui.add(
            egui::ProgressBar::new((r.elapsed.as_secs_f32() / WINDOW.as_secs_f32()).min(1.))
                .show_percentage()
                .animate(true),
        );
    }
    let key = ui.ctx().viewport_id();
    let id = egui::Id::unique(("freeze-view", key));
    let mut tab = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    ui.horizontal_wrapped(|ui| {
        for (i, name) in [
            tr!("Обзор", "Overview"),
            tr!("Память", "Memory"),
            tr!("Прерывания", "Interrupts"),
            tr!("Банки", "Banking"),
            tr!("Готовность", "Readiness"),
            tr!("Регистры", "Registers"),
        ]
        .iter()
        .enumerate()
        {
            if ui.selectable_label(tab == i, *name).clicked() {
                tab = i;
                ui.data_mut(|d| d.insert_temp(id, i));
            }
        }
    });
    ui.separator();
    if tab == 1 {
        memory(ui, r, complete);
        return;
    }
    if tab == 5 {
        if let Some(h) = &r.history {
            ui.weak(tracking_summary(h));
            ui.monospace(ports(h));
        }
        hardware(
            ui,
            observed(r),
            r.history.as_ref().map_or(r.lost, |h| h.lost),
        );
        return;
    }
    if tab == 4 {
        if !complete {
            ui.weak("Collecting evidence…");
            return;
        }
        if r.can_validate() {
            ui.weak("Keep the same game running. Move to another room or scene, then choose Validate to compare two scans.");
        }
        ui.colored_label(YELLOW, "Experimental · passive analysis only");
    }
    let entries = match tab {
        4 => readiness(r),
        2 => interrupts(r),
        3 => banking(r),
        _ => rows(r, standard),
    };
    summary_table(ui, width, &entries);
    ui.add_space(7.);
    if tab == 4 {
        ui.label("Register coverage");
        ui.monospace(coverage(observed(r)));
        ui.label("Provisional workspace · 3+ contiguous pages");
        let list = ranges(r);
        if list.is_empty() {
            ui.weak("No candidates available");
        } else {
            ui.monospace(list);
        }
        ui.weak("Excludes CPU activity and inferred VIC banks across scans and any continuous tracking period. Initial graphics configuration and future use remain unknown. No range is proven safe.");
    } else if tab == 2 {
        ui.weak(tr!("Интервалы указаны в циклах CPU. RTI определяется по стеку.","Timing is in observed CPU cycles. RTI matches use the entry stack slots. ACK intervals are estimates, not exact raster lines."));
    } else {
        ui.weak(tr!("Состояние банков не подтверждено. Проверки сохранения не изменены.","Bus values cannot confirm internal banking. I/O addresses may map to RAM. Freeze support is unchanged."));
    }
}

impl LiveScreen {
    pub(in crate::app::ultimate) fn open_freeze_diagnostics(&mut self) {
        self.release_keyboard();
        self.freeze_diagnostics = true;
    }
    pub(in crate::app::ultimate) fn show_freeze_diagnostics(
        &mut self,
        ctx: &egui::Context,
        mut close: bool,
    ) {
        self.receive_picture();
        let standard = match self.indices.as_ref().map(|f| f.size()[1]) {
            Some(272) => "PAL",
            Some(240) => "NTSC",
            _ => tr!("Нет кадра", "No frame"),
        };
        let session = self.session.as_ref().ok();
        let ready = session.is_some_and(|s| s.status() == VideoStatus::Waiting);
        let status = session.map(LiveVideo::freeze_report).unwrap_or_default();
        let tracking = session.map(LiveVideo::tracking).unwrap_or_default();
        let busy = status.busy();
        if tracking.enabled()
            || busy
            || session.is_some_and(|s| s.status() == VideoStatus::Starting)
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let width = (ctx.content_rect().width() - 64.).clamp(260., 606.);
        let address = target_label(&self.target);
        dialog(ctx, "freeze-diagnostics", width, |ui| {
            dialog_header(
                ui,
                Glyph::Performance,
                BLUE(),
                tr!("Диагностика заморозки", "Freeze diagnostics"),
                Some(&address),
            );
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height()-206.).max(70.)).show(ui,|ui|{
            ui.horizontal_wrapped(|ui|{
                let label=if tracking.enabled(){tr!("Остановить отслеживание","Stop tracking")}else{tr!("Отслеживать","Start tracking")};
                if ui.add_enabled(ready && !busy,egui::Button::new(label))
                    .on_hover_text("Start a fresh history. The Ultimate may multicast CPU activity. Use a trusted network.")
                    .clicked() && let Some(s)=session {
                    let _=s.track_hardware(!tracking.enabled());
                    ctx.request_repaint();
                }
                match &tracking{
                    Tracking::Off=>{ui.weak("Continuous tracking off");}
                    Tracking::Starting=>{ui.spinner();ui.weak("Waiting for 6510 activity…");}
                    Tracking::Active(h)=>{ui.colored_label(BLUE(),tracking_summary(h));}
                    Tracking::Failed(e)=>{ui.colored_label(RED,e);}
                }
            });
            if let Tracking::Active(h)=&tracking {
                ui.weak("Tracking continues when this dialog closes. Stop here or close Live View.");
                if h.lost>0 {ui.colored_label(YELLOW,"Tracking gap · restart tracking before evaluating workspace.");}
                if !matches!(status,Status::Complete(_)) {
                    super::monkey_freeze::games::report(ui,h,None);
                    ui.collapsing("Live register history",|ui|{ui.monospace(ports(h));hardware(ui,&h.hardware,h.lost);});
                }
            } else if matches!(tracking,Tracking::Off) {
                ui.weak("Start tracking before loading a game on a trusted network. Debug data may be multicast. Starting clears the last scan.");
            }
            ui.separator();
            if !matches!(status,Status::Complete(_)|Status::Running(_)) { ui.label(tr!("Только наблюдение в течение 5 секунд. Игра продолжает работать. Состояние не сохраняется.",
                "Observe CPU activity for five seconds while the game runs. This scan does not pause, patch or save the game.")); }
            ui.add_space(6.);
            if !ready {
                ui.colored_label(YELLOW,tr!("Сначала запустите трансляцию.","Start Live View before scanning."));
            }
            match &status {
             Status::Idle|Status::Failed(_)=>{
                if let Status::Failed(e)=&status {ui.colored_label(RED,e);}
                ui.label(tr!("Нужен режим Data Streams → Debug Stream Mode → 6510 Only. Используйте доверенную сеть: поток может передавать данные шины всем участникам группы.",
                 "Requires Data Streams → Debug Stream Mode → 6510 Only. Use a trusted network because the Ultimate may multicast CPU bus data."));
                ui.weak(tr!("Сохраняется только сводка. Поддержка сохранения не изменится.",
                  "The summary includes observed register writes. Existing Freeze compatibility checks still apply."));
             }
             Status::Starting=>{ui.spinner();ui.label(tr!("Ожидание данных 6510…","Waiting for 6510 activity…"));}
             Status::Running(r)|Status::Complete(r)=>details(ui,r,standard,!busy,width),
            }
        });
            buttons_row(ui, |ui| {
                close |= ui.button(tr!("Закрыть", "Close")).clicked();
                if let Status::Complete(r) = &status
                    && r.can_validate()
                    && ui
                        .add_enabled(ready, egui::Button::new(tr!("Проверить", "Validate")))
                        .on_hover_text("Compare with another five seconds of the same game")
                        .clicked()
                    && let Some(s) = session
                {
                    s.validate_freeze();
                    ctx.request_repaint();
                }
                let label = if busy {
                    tr!("Отменить", "Cancel scan")
                } else {
                    tr!("Анализ 5 с", "Scan 5 seconds")
                };
                if ui.add_enabled(ready, egui::Button::new(label)).clicked()
                    && let Some(s) = session
                {
                    s.analyse_freeze(!busy);
                    ctx.request_repaint();
                }
            });
        });
        if close {
            if let Some(s) = session {
                s.analyse_freeze(false);
            }
            self.freeze_diagnostics = false;
        }
    }
}
