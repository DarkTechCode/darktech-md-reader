//! Mermaid-диаграммы: исходник → SVG (крейт mermaid-svg, синхронно — доли
//! миллисекунды) → текстура egui (resvg, в фоновой ните). Блок получает точный
//! размер сразу по SVG, и приход картинки высоту не меняет; пока текстуры нет
//! (обычно 1–2 кадра), карточка пустая.

pub mod raster;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, TextureHandle, TextureId};

/// Потолки одной текстуры (пиксели): сторона и площадь. Гигантские диаграммы
/// растеризуются мельче — четче всё равно не влезет.
const MAX_SIDE: f32 = 8192.0;
const MAX_PIXELS: f32 = 16.0 * 1024.0 * 1024.0;
/// Бюджет кэша текстур, байт (видеопамять): лишнее вытесняется по давности
/// показа.
pub const MAX_BYTES: usize = 128 * 1024 * 1024;
/// Заказ, на который нить не ответила за это время, считается проваленным —
/// иначе пустой блок держал бы перерисовку вечно.
const JOB_TIMEOUT: Duration = Duration::from_secs(5);

/// Диаграмма как SVG и её естественный размер (точки).
pub struct Layouted {
    pub svg: String,
    pub width: f32,
    pub height: f32,
}

/// Строит SVG диаграммы (тёмной теме приложения — тема «dark»). `None` —
/// исходник не разбирается или пуст: блок показывается кодом.
pub fn layout(source: &str, dark: bool) -> Option<Layouted> {
    let theme = if dark {
        mermaid_svg::Theme::dark()
    } else {
        mermaid_svg::Theme::default_theme()
    };
    let svg = match mermaid_svg::render_with(source, &theme) {
        Ok(svg) => svg,
        Err(e) => {
            log::debug!("mermaid: диаграмма не построена: {e}");
            return None;
        }
    };
    let (width, height) = svg_viewbox(&svg)?;
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }
    Some(Layouted {
        svg,
        width,
        height,
    })
}

/// Размеры из корневого `viewBox="minx miny w h"` (диаграмма шире даёт
/// `width="100%"`, поэтому реальный размер — только здесь).
fn svg_viewbox(svg: &str) -> Option<(f32, f32)> {
    let rest = svg.split_once("viewBox=\"")?.1;
    let mut nums = rest.split('"').next()?.split_whitespace();
    let parse = |n: Option<&str>| n?.parse::<f32>().ok().map(f32::ceil);
    Some((parse(nums.nth(2))?, parse(nums.next())?))
}

/// Ключ SVG (основа ключа текстуры; считается один раз при измерении блока).
pub fn key(svg: &str) -> u64 {
    let mut h = DefaultHasher::new();
    svg.hash(&mut h);
    h.finish()
}

// ---------------------------------------------------------------------------
// Кэш текстур + фоновая растеризация
// ---------------------------------------------------------------------------

struct Job {
    key: u64,
    svg: String,
    scale: f32,
}

enum Entry {
    Ready {
        texture: TextureHandle,
        bytes: usize,
        used: f64,
    },
    Failed {
        used: f64,
    },
}

impl Entry {
    fn used(&self) -> f64 {
        match self {
            Entry::Ready { used, .. } | Entry::Failed { used } => *used,
        }
    }
}

/// Состояние текстуры диаграммы для кадра.
pub enum Texture {
    Ready(TextureId),
    /// Растеризация идёт в фоне; кадр перерисуется сам.
    Pending,
    /// Не получилось — исходник доступен кнопкой шапки.
    Failed,
}

/// Текстуры диаграмм (один на приложение): кэш с бюджетом + очередь фоновой
/// растеризации. Нить стартует лениво — при первой диаграмме; завершается,
/// когда `Diagrams` удалён (канал заказов закрывается).
#[derive(Default)]
pub struct Diagrams {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<(u64, Result<raster::Raster, String>)>>,
    cache: HashMap<u64, Entry>,
    /// Заказы в работе: момент отправки (от повторной отправки каждый кадр
    /// и от зависшей нити).
    pending: HashMap<u64, Instant>,
    bytes: usize,
    budget: usize,
}

impl Diagrams {
    pub fn new() -> Self {
        Self {
            budget: MAX_BYTES,
            ..Default::default()
        }
    }

    /// Число записей в кэше (готовые и неудачные).
    pub fn len(&self) -> usize {
        self.cache.len()
    }

    /// Приём готовых растеров из нити → текстуры egui. Раз в кадр, до отрисовки.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let now = ctx.time();
        let mut got = false;
        if let Some(rx) = &self.rx {
            while let Ok((key, res)) = rx.try_recv() {
                got = true;
                self.pending.remove(&key);
                match res {
                    Ok(r) => {
                        let image = egui::ColorImage::new(
                            [r.width as usize, r.height as usize],
                            r.pixels,
                        );
                        let texture = ctx.load_texture(
                            "diagram",
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        let bytes = texture.byte_size();
                        self.bytes += bytes;
                        self.cache.insert(
                            key,
                            Entry::Ready {
                                texture,
                                bytes,
                                used: now,
                            },
                        );
                    }
                    Err(e) => {
                        log::debug!("mermaid: растеризация не удалась: {e}");
                        self.cache.insert(key, Entry::Failed { used: now });
                    }
                }
            }
        }
        // Зависшие заказы закрываем неудачей — блок перестанет ждать.
        let stale: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, sent)| sent.elapsed() > JOB_TIMEOUT)
            .map(|(key, _)| *key)
            .collect();
        for key in stale {
            self.pending.remove(&key);
            self.cache.insert(key, Entry::Failed { used: now });
        }
        self.evict();
        if got {
            // Пришла картинка — показать её сразу.
            ctx.request_repaint();
        }
    }

    /// Текстура диаграммы `svg` (ключ `key`) показанного размера `size` точек.
    /// Готовой нет — заказывает растеризацию и просит перерисовку.
    pub fn get(&mut self, ctx: &egui::Context, key: u64, svg: &str, size: egui::Vec2) -> Texture {
        let scale = raster_scale(ctx, size);
        let key = texture_key(key, scale);
        let now = ctx.time();
        if let Some(Entry::Ready { texture, used, .. }) = self.cache.get_mut(&key) {
            *used = now;
            return Texture::Ready(texture.id());
        }
        if self.cache.contains_key(&key) {
            return Texture::Failed; // запись есть, но не Ready → неудачная
        }
        self.submit(key, svg, scale, now);
        ctx.request_repaint();
        Texture::Pending
    }

    fn submit(&mut self, key: u64, svg: &str, scale: f32, now: f64) {
        if self.tx.is_none() {
            self.spawn();
        }
        if self.pending.contains_key(&key) {
            return;
        }
        self.pending.insert(key, Instant::now());
        let sent = self
            .tx
            .as_ref()
            .is_some_and(|tx| tx.send(Job { key, svg: svg.to_string(), scale }).is_ok());
        if !sent {
            // Нить умерла или не завелась — не ждать.
            self.pending.remove(&key);
            self.cache.insert(key, Entry::Failed { used: now });
        }
    }

    fn spawn(&mut self) {
        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let (done_tx, done_rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("diagram-raster".into())
            .spawn(move || {
                for job in job_rx {
                    // Паника внутри растеризатора не должна убивать нить:
                    // все ждущие блоки иначе остались бы пустыми.
                    let res = std::panic::catch_unwind(|| raster::rasterize(&job.svg, job.scale))
                        .unwrap_or_else(|_| Err("паника растеризатора".into()));
                    if done_tx.send((job.key, res)).is_err() {
                        break; // приложение закрыто
                    }
                }
            });
        self.tx = spawned.as_ref().ok().map(|_| job_tx);
        self.rx = spawned.as_ref().ok().map(|_| done_rx);
    }

    /// Вытесняет давно не показанные текстуры, пока кэш над бюджетом.
    fn evict(&mut self) {
        while self.bytes > self.budget {
            let oldest = self
                .cache
                .iter()
                .filter(|(_, e)| matches!(e, Entry::Ready { .. }))
                .min_by(|a, b| a.1.used().total_cmp(&b.1.used()))
                .map(|(k, _)| *k);
            match oldest.and_then(|k| self.cache.remove(&k)) {
                Some(Entry::Ready { bytes, .. }) => self.bytes = self.bytes.saturating_sub(bytes),
                _ => break,
            }
        }
    }
}

/// Масштаб растера: пиксели экрана на точку, в пределах потолков текстуры.
/// Квантован шагом 1/64 — ключ кэша не плывёт от дробей.
fn raster_scale(ctx: &egui::Context, size: egui::Vec2) -> f32 {
    let (w, h) = (size.x.max(1.0), size.y.max(1.0));
    let by_side = MAX_SIDE / w.max(h);
    let by_area = (MAX_PIXELS / (w * h)).sqrt();
    ((ctx.pixels_per_point().min(by_side).min(by_area).max(0.01) * 64.0).round() / 64.0).max(0.01)
}

fn texture_key(base: u64, scale: f32) -> u64 {
    let mut h = DefaultHasher::new();
    base.hash(&mut h);
    scale.to_bits().hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "flowchart LR\n  A[Привет] --> B[Мир]";

    fn frame(ctx: &egui::Context, d: &mut Diagrams, mut f: impl FnMut(&mut Diagrams)) {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            d.poll(ui.ctx());
            f(d);
        });
        out.textures_delta.clear();
    }

    /// Ждёт результата фоновой нити (кадры с poll), пока `ready` не станет true.
    fn wait_ready(ctx: &egui::Context, d: &mut Diagrams, mut ready: impl FnMut(&mut Diagrams) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let mut ok = false;
            frame(ctx, d, |d| ok = ready(d));
            if ok {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn layout_sizes_and_errors() {
        let l = layout(SRC, false).expect("svg");
        assert!(l.svg.starts_with("<svg") && l.width > 50.0 && l.height > 20.0);
        let dark = layout(SRC, true).expect("тёмная тема");
        assert_ne!(dark.svg, l.svg, "тема меняет цвета");

        // Блок-схема из 100 узлов — раскладка за разумное время (синхронный путь).
        let mut big = String::from("flowchart LR\n");
        for i in 0..100 {
            big.push_str(&format!("  N{i}[Узел {i}] --> N{}\n", i + 1));
        }
        let t = Instant::now();
        let l = layout(&big, false).expect("большая схема");
        assert!(l.width > 1000.0, "схема широкая: {}", l.width);
        assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());

        assert!(layout("это не mermaid\n((( ", false).is_none(), "мусор → код");
        assert!(layout("", false).is_none(), "пусто → код");
    }

    #[test]
    fn texture_arrives_from_background_thread() {
        let ctx = egui::Context::default();
        let l = layout(SRC, false).expect("svg");
        let key = key(&l.svg);
        let size = egui::vec2(l.width, l.height);
        let mut d = Diagrams::new();

        frame(&ctx, &mut d, |d| {
            assert!(matches!(d.get(&ctx, key, &l.svg, size), Texture::Pending));
            assert!(matches!(d.get(&ctx, key, &l.svg, size), Texture::Pending));
        });
        assert!(wait_ready(&ctx, &mut d, |d| {
            matches!(d.get(&ctx, key, &l.svg, size), Texture::Ready(_))
        }));
        assert_eq!(d.len(), 1);
    }

    #[test]
    fn cache_respects_budget() {
        let ctx = egui::Context::default();
        let l = layout(SRC, false).expect("svg");
        let key = key(&l.svg);
        let size = egui::vec2(l.width, l.height);
        let mut d = Diagrams::new();
        assert!(wait_ready(&ctx, &mut d, |d| {
            matches!(d.get(&ctx, key, &l.svg, size), Texture::Ready(_))
        }));
        assert!(d.bytes > 0);

        // Бюджет меньше одной текстуры: следующий poll её вытесняет,
        // блок заново заказывает растеризацию.
        d.budget = 1;
        frame(&ctx, &mut d, |d| {
            d.poll(&ctx);
            assert_eq!(d.len(), 0);
            assert!(matches!(d.get(&ctx, key, &l.svg, size), Texture::Pending));
        });
    }
}
