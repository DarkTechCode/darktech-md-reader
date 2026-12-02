//! Растеризация SVG диаграмм в пиксели: usvg разбирает SVG, tiny-skia рисует
//! (крейт resvg). Шрифты — только встроенные в приложение (Inter для текста,
//! JetBrains Mono для кода), системные не грузятся.

use std::sync::{Arc, OnceLock};

use eframe::egui::Color32;
use resvg::tiny_skia;

/// Пиксели диаграммы: premultiplied RGBA — родной формат `Color32` egui.
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<Color32>,
}

/// База шрифтов: два встроенных файла, один раз на процесс.
fn fontdb() -> Arc<fontdb::Database> {
    static DB: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    Arc::clone(DB.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_font_data(crate::fonts::SANS_BYTES.to_vec());
        db.load_font_data(crate::fonts::MONO_BYTES.to_vec());
        // Семейства называем как в самих файлах шрифтов (у Inter Variable это
        // «Inter Variable», а не «Inter» — иначе шрифт не найдётся).
        db.set_sans_serif_family("Inter Variable");
        db.set_serif_family("Inter Variable");
        db.set_monospace_family("JetBrains Mono");
        Arc::new(db)
    }))
}

/// Растеризует SVG при масштабе `scale` (пикселей на точку SVG).
pub fn rasterize(svg: &str, scale: f32) -> Result<Raster, String> {
    let mut opts = usvg::Options::default();
    opts.font_family = "Inter Variable".into();
    opts.fontdb = fontdb();
    let tree = usvg::Tree::from_str(svg, &opts).map_err(|e| e.to_string())?;
    let size = tree.size();
    let w = (size.width() * scale).ceil().max(1.0) as u32;
    let h = (size.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("pixmap {w}x{h}"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let rgba = pixmap.take();
    let pixels = rgba
        .chunks_exact(4)
        .map(|c| Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]))
        .collect();
    Ok(Raster {
        width: w,
        height: h,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(r: &Raster) -> usize {
        r.pixels.iter().filter(|p| p.a() > 0).count()
    }

    #[test]
    fn diagram_raster_matches_natural_size() {
        let l = super::super::layout("flowchart LR\n  A[Привет] --> B[Мир]", false).expect("svg");
        let r = rasterize(&l.svg, 2.0).expect("raster");
        assert_eq!(r.width, (l.width * 2.0) as u32);
        assert_eq!(r.height, (l.height * 2.0) as u32);
        assert_eq!(r.pixels.len(), (r.width * r.height) as usize);
        assert!(ink(&r) > 50, "в картинке есть непрозрачные пиксели");
    }

    #[test]
    fn text_is_drawn_and_bold_is_heavier() {
        let text = |weight: &str| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="60"><text x="4" y="40" font-size="24" {weight}>Жирный текст Bold</text></svg>"##
            )
        };
        let normal = rasterize(&text(""), 1.0).expect("raster");
        let bold = rasterize(&text(r#"font-weight="bold""#), 1.0).expect("raster");
        assert!(ink(&normal) > 200, "обычный текст нарисован");
        assert!(ink(&bold) > ink(&normal), "жирный текст тяжелее обычного");
    }

    #[test]
    fn broken_svg_is_an_error() {
        assert!(rasterize("<svg><broken", 1.0).is_err());
    }
}
