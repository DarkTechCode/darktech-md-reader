//! Блок mermaid-диаграммы: карточка кода (шапка «mermaid · диаграмма»,
//! «Исходник» и «Копировать») с картинкой вместо строк. Пиксели растеризует
//! фоновая нить (crate::diagram); пока текстуры нет (обычно 1–2 кадра), тело
//! карточки пустое — размер блока известен заранее и не меняется.

use eframe::egui::{pos2, vec2, Color32, CornerRadius, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder};

use crate::diagram::{Diagrams, Texture};
use crate::i18n::t;
use crate::layout::measure::{gap_code_bottom, gap_code_top, plain_job_mono, DiagramPrep};

use super::super::doc_view::DocEvent;
use super::super::Env;
use super::code::{button_size, draw_copy_button, draw_text_button};

/// UV всего изображения.
const UV_FULL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

pub fn render_diagram(
    ui: &mut Ui,
    rect: Rect,
    idx: usize,
    code: &str,
    prep: &DiagramPrep,
    env: &Env,
    diagrams: &mut Diagrams,
) -> (Vec<DocEvent>, Option<f32>) {
    let em = prep.em;
    let pad = prep.pad;

    // Цельный фон карточки — как у блока кода.
    let card = Rect::from_min_max(
        pos2(rect.min.x, rect.min.y + gap_code_top(em)),
        pos2(rect.max.x, rect.max.y - gap_code_bottom(em)),
    );
    let painter = ui.painter().clone();
    painter.rect(card, CornerRadius::same(0), env.pal.code_bg, Stroke::NONE, StrokeKind::Middle);

    // Шапка: подпись слева; справа «Копировать» (исходник), левее — «Исходник».
    let hrect = Rect::from_min_size(card.min, vec2(card.width(), prep.header_h));
    if let Some(label) = &prep.label {
        let g = painter.layout_job(plain_job_mono(label, em * 0.78, env.pal.muted));
        painter.galley(
            pos2(hrect.min.x + pad, hrect.center().y - g.size().y * 0.5),
            g,
            env.pal.muted,
        );
    }
    let copy_rect = draw_copy_button(ui, hrect, ("diagram_copy", idx), code, em, pad, env);
    let text = t(env.lang, "diagram_source");
    let size = button_size(&painter, text, em);
    let src_rect = Rect::from_min_size(
        pos2(copy_rect.min.x - 8.0 - size.x, hrect.center().y - size.y * 0.5),
        size,
    );
    let mut evs = Vec::new();
    if draw_text_button(ui, src_rect, ("diagram_src", idx), text, em, env, true).clicked() {
        evs.push(DocEvent::DiagramSource(idx));
    }

    // Тело: картинка; шире колонки — горизонтальный скролл (как у кода).
    let body = Rect::from_min_max(
        pos2(card.min.x, card.min.y + prep.header_h),
        pos2(card.max.x, card.max.y - prep.bar_space),
    );
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ScrollArea::horizontal()
            .id_salt(("diagram_h", idx))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (crect, _) =
                    ui.allocate_exact_size(vec2(prep.content_w, body.height()), Sense::hover());
                let painter = ui.painter();
                let img = Rect::from_min_size(crect.min + vec2(pad, pad), prep.size);
                match diagrams.get(ui.ctx(), prep.key, &prep.svg, prep.size) {
                    Texture::Ready(id) => {
                        painter.image(id, img, UV_FULL, Color32::WHITE);
                    }
                    Texture::Failed => {
                        let g = painter.layout_job(plain_job_mono(
                            t(env.lang, "diagram_fail"),
                            em * 0.8,
                            env.pal.muted,
                        ));
                        painter.galley(img.min + vec2(pad, pad), g, env.pal.muted);
                    }
                    Texture::Pending => {}
                }
            });
    });

    (evs, None)
}
