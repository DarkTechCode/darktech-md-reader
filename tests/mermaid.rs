//! Mermaid-диаграммы: блок ```mermaid измеряется как диаграмма (точный размер
//! по SVG сразу), картинка приезжает из фоновой растеризации и рисуется
//! текстурой внутри блока; кнопка «Исходник» переключает блок на код и обратно;
//! настройка «Выкл» и неразбираемый исходник дают обычный блок кода.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use darktech_md::diagram::Diagrams;
use darktech_md::fonts;
use darktech_md::i18n::Lang;
use darktech_md::layout::measure::Prepared;
use darktech_md::layout::{measure, LayoutState};
use darktech_md::md::blocks::Doc;
use darktech_md::md::parser::parse;
use darktech_md::settings::model::TextAlign;
use darktech_md::view::themes::{self, Typo};
use darktech_md::view::{doc_view, find, selection, Env};
use eframe::egui;

const SRC: &str = "\
Пояснение.

```mermaid
flowchart TD
    A([Старт]) --> B{Готово?}
    B -- Да --> C[Финиш]
    B -- Нет --> A
```

```mermaid
graph TD
    A --> --> --> B это не mermaid
```

```rust
let x = 1;
```
";

/// Индекс блока с исправной диаграммой (0 — абзац, 2 — битая, 3 — rust).
const DIAGRAM: usize = 1;
const TAB_KEY: u64 = 7;

fn env<'a>(typo: &'a Typo, mermaid: bool, source: Option<&'a HashSet<usize>>) -> Env<'a> {
    Env {
        pal: &themes::DARK,
        typo,
        lang: Lang::Ru,
        text_align: TextAlign::Left,
        fit_width: false,
        table_top: true,
        table_scroll: true,
        code_line_numbers: true,
        code_highlight: false,
        mermaid_diagrams: mermaid,
        diagram_source: source,
    }
}

#[test]
fn mermaid_block_measures_as_diagram_or_code() {
    let ctx = egui::Context::default();
    fonts::install(&ctx);
    let doc = parse(Arc::from(SRC));
    assert_eq!(doc.blocks.len(), 4, "абзац, диаграмма, битая диаграмма, rust");
    let typo = Typo::default();

    let none = HashSet::new();
    let mut only_src = HashSet::new();
    only_src.insert(DIAGRAM);
    for (mermaid, source) in [(true, &none), (false, &none), (true, &only_src)] {
        let env = env(&typo, mermaid, Some(source));
        let mut kinds = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    for (i, b) in doc.blocks.iter().enumerate() {
                        kinds.push(kind(
                            &measure::measure_block(ui, &env, typo.width, b, &doc.source, i).0,
                        ));
                    }
                });
        });
        out.textures_delta.clear();
        if mermaid && source.is_empty() {
            assert_eq!(kinds, ["text", "diagram", "code", "code"]);
        } else {
            // Настройка «Выкл» и кнопка «Исходник» — блок кода, как раньше;
            // битый исходник не становится диаграммой в любом режиме.
            assert_eq!(kinds, ["text", "code", "code", "code"], "mermaid={mermaid}");
        }
    }

    // Высота блока = карточка кода (отступы, шапка 32, поля 12) + картинка;
    // картинка — естественный размер SVG, широкий резерв под скроллбар.
    let env = env(&typo, true, None);
    let mut prep = None;
    let mut h = 0.0;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let (p, hh) =
                    measure::measure_block(ui, &env, typo.width, &doc.blocks[DIAGRAM], &doc.source, DIAGRAM);
                prep = Some(p);
                h = hh;
            });
    });
    out.textures_delta.clear();
    let Some(Prepared::Diagram(d)) = prep else {
        panic!("блок диаграммы");
    };
    assert!(d.size.x > 50.0 && d.size.y > 50.0, "{:?}", d.size);
    let em = typo.size;
    let expect = 1.15 * em + 0.85 * em + 32.0 + 24.0 + d.size.y + d.bar_space;
    assert!((h - expect).abs() < 0.01, "высота {h}, ожидалась {expect}");
    assert_eq!(d.bar_space, if d.content_w > typo.width { 22.0 } else { 0.0 });

    // Широкая диаграмма (длинная цепочка LR) не сжимается в колонку, а
    // получает горизонтальный скролл — как код и таблицы.
    let wide = "```mermaid\nflowchart LR\n".to_string()
        + &(0..40).map(|i| format!("  N{i}[Узел {i}] --> N{}\n", i + 1)).collect::<String>()
        + "```";
    let doc = parse(Arc::from(wide.as_str()));
    let mut wide = None;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                wide = Some(measure::measure_block(ui, &env, typo.width, &doc.blocks[0], &doc.source, 0).0);
            });
    });
    out.textures_delta.clear();
    let Some(Prepared::Diagram(d)) = wide else {
        panic!("широкая диаграмма");
    };
    assert!(d.content_w > typo.width && d.bar_space > 0.0, "{:?}", d.size);
}

fn kind(p: &Prepared) -> &'static str {
    match p {
        Prepared::Text(_) => "text",
        Prepared::Diagram(_) => "diagram",
        Prepared::Code(_) => "code",
        _ => "other",
    }
}

struct FrameOut {
    events: Vec<doc_view::DocEvent>,
    /// Прямоугольники картинки диаграммы (см. frame).
    image_rects: Vec<egui::Rect>,
    /// Прямоугольники строк текста кадра — для поиска кнопок шапки.
    texts: Vec<(String, egui::Rect)>,
}

struct Harness {
    ctx: egui::Context,
    typo: Typo,
    /// Блоки, переключённые на исходник (как Tab::diagram_source в app.rs).
    source: HashSet<usize>,
    layout: LayoutState,
    sel: selection::SelectionState,
    find: find::FindState,
    diagrams: Diagrams,
}

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        Self {
            ctx,
            typo: Typo::default(),
            source: HashSet::new(),
            layout: LayoutState::default(),
            sel: selection::SelectionState::default(),
            find: find::FindState::default(),
            diagrams: Diagrams::new(),
        }
    }

    fn frame(&mut self, doc: &Doc, mermaid: bool, input: egui::RawInput) -> FrameOut {
        let Harness { ctx, typo, source, layout, sel, find, diagrams } = self;
        let env = env(typo, mermaid, Some(&*source));
        let mut events = Vec::new();
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    events =
                        doc_view::show(ui, doc, layout, &env, TAB_KEY, sel, find, diagrams);
                });
        });
        // Картинка диаграммы — меш, чей размер равен зарезервированному под неё
        // (загруженные текстуры в egui 0.37 «managed», как атлас шрифтов, —
        // по типу id их не отличить).
        let size = match layout.prepared(DIAGRAM) {
            Some(Prepared::Diagram(d)) => Some(d.size),
            _ => None,
        };
        let mut f = FrameOut {
            events,
            image_rects: Vec::new(),
            texts: Vec::new(),
        };
        for cs in &out.shapes {
            match &cs.shape {
                egui::Shape::Mesh(m) => {
                    if let Some(size) = size {
                        let r = m.calc_bounds();
                        if (r.width() - size.x).abs() < 0.5 && (r.height() - size.y).abs() < 0.5 {
                            f.image_rects.push(r);
                        }
                    }
                }
                egui::Shape::Text(t) => f.texts.push((
                    t.galley.text().to_string(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => {}
            }
        }
        out.textures_delta.clear();
        f
    }

    fn text_rect<'a>(&'a self, f: &'a FrameOut, text: &str) -> Option<egui::Rect> {
        f.texts.iter().find(|(t, _)| t == text).map(|(_, r)| *r)
    }

    /// Кадры, пока `cond` не станет true (фоновая растеризация успевает).
    fn wait(&mut self, doc: &Doc, mut cond: impl FnMut(&FrameOut) -> bool) -> FrameOut {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let f = self.frame(doc, true, self.input(vec![]));
            if cond(&f) || Instant::now() > deadline {
                return f;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn input(&self, events: Vec<egui::Event>) -> egui::RawInput {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 900.0),
        ));
        input.events = events;
        input
    }

    /// Кадр с нажатием/отпусканием левой кнопки в точке.
    fn click(&self, pos: egui::Pos2, pressed: bool) -> egui::RawInput {
        self.input(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ])
    }

    /// Как app.rs обрабатывает DocEvent::DiagramSource.
    fn apply_source_toggle(&mut self, block: usize) {
        if !self.source.remove(&block) {
            self.source.insert(block);
        }
        self.layout.invalidate(block);
    }
}

#[test]
fn diagram_texture_is_drawn_inside_the_block() {
    let doc = parse(Arc::from(SRC));
    let mut h = Harness::new();

    // Первый кадр: блок измерен (точный размер уже известен), текстуры ещё нет.
    let f = h.frame(&doc, true, h.input(vec![]));
    let Some(Prepared::Diagram(d)) = h.layout.prepared(DIAGRAM) else {
        panic!("блок измерен как диаграмма");
    };
    let (size, diagram_h, diagram_top) = (d.size, h.layout.height(DIAGRAM), h.layout.offset(DIAGRAM));
    assert!(f.image_rects.is_empty(), "текстура приезжает из фона");
    assert!(h.text_rect(&f, "Исходник").is_some(), "кнопка «Исходник» в шапке");

    // Фоновая растеризация: картинка появляется ровно в отведённом месте,
    // высота блока при этом не меняется.
    let f = h.wait(&doc, |f| !f.image_rects.is_empty());
    assert_eq!(f.image_rects.len(), 1, "одна картинка: {:?}", f.image_rects);
    let r = f.image_rects[0];
    assert!((r.width() - size.x).abs() < 1.0 && (r.height() - size.y).abs() < 1.0, "{r:?} vs {size:?}");
    assert!((r.min.y - (doc_view::TOP_PAD + diagram_top + 1.15 * h.typo.size + 32.0 + 12.0)).abs() < 1.0);
    assert_eq!(h.layout.height(DIAGRAM), diagram_h, "высота блока стабильна");
    assert_eq!(h.diagrams.len(), 1);
}

#[test]
fn source_button_switches_block_to_code_and_back() {
    let doc = parse(Arc::from(SRC));
    let mut h = Harness::new();
    let f = h.frame(&doc, true, h.input(vec![]));
    let btn = h.text_rect(&f, "Исходник").expect("кнопка «Исходник»").center();

    // Клик: нажатие и отпускание на кнопке.
    h.frame(&doc, true, h.click(btn, true));
    let f = h.frame(&doc, true, h.click(btn, false));
    assert!(
        f.events.iter().any(|e| matches!(e, doc_view::DocEvent::DiagramSource(b) if *b == DIAGRAM)),
        "клик по «Исходник» просит переключить блок: {:?}",
        f.events.len()
    );

    // Блок переразмечен как код, высота другая; в шапке — «Диаграмма».
    h.apply_source_toggle(DIAGRAM);
    let f = h.frame(&doc, true, h.input(vec![]));
    assert!(matches!(h.layout.prepared(DIAGRAM), Some(Prepared::Code(_))));
    assert!(h.text_rect(&f, "Исходник").is_none());
    let back = h.text_rect(&f, "Диаграмма").expect("кнопка «Диаграмма»").center();
    assert!(f.image_rects.is_empty(), "картинки больше нет");

    h.frame(&doc, true, h.click(back, true));
    let f = h.frame(&doc, true, h.click(back, false));
    assert!(f.events.iter().any(|e| matches!(e, doc_view::DocEvent::DiagramSource(b) if *b == DIAGRAM)));
    h.apply_source_toggle(DIAGRAM);
    let f = h.wait(&doc, |f| !f.image_rects.is_empty());
    assert!(matches!(h.layout.prepared(DIAGRAM), Some(Prepared::Diagram(_))));
    assert_eq!(f.image_rects.len(), 1, "диаграмма вернулась (текстура была в кэше)");
}

