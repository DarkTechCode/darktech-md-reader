//! Отрисовка документа.

pub mod doc_view;
pub mod find;
pub mod find_bar;
pub mod minimap;
pub mod nav;
pub mod outline;
pub mod render;
pub mod selection;
pub mod settings_panel;
pub mod themes;
pub mod widgets;
pub mod welcome;

use std::collections::HashSet;

use crate::i18n::Lang;
use crate::settings::model::TextAlign;
use themes::{Palette, Typo};

/// Контекст отрисовки одного кадра.
pub struct Env<'a> {
    pub pal: &'a Palette,
    pub typo: &'a Typo,
    pub lang: Lang,
    /// Выравнивание текста (текстовые блоки; таблицы/код — свои).
    pub text_align: TextAlign,
    /// Растягивать текст на всю ширину окна (игнорирует typo.width).
    pub fit_width: bool,
    /// Выравнивать ячейки таблиц по верхнему краю (иначе по центру).
    pub table_top: bool,
    /// Горизонтальный скролл в таблицах (выкл — колонки сжимаются до ширины
    /// колонки текста, содержимое ячеек переносится по словам).
    pub table_scroll: bool,
    /// Нумерация строк в блоках кода.
    pub code_line_numbers: bool,
    /// Подсветка синтаксиса в блоках кода.
    pub code_highlight: bool,
    /// Блоки ```mermaid показывать диаграммами (настройка; выкл — кодом).
    pub mermaid_diagrams: bool,
    /// Блоки, переключённые кнопкой «Исходник» на показ кода (текущая вкладка).
    pub diagram_source: Option<&'a HashSet<usize>>,
}

impl Env<'_> {
    /// Блок показан исходником вместо диаграммы (кнопка «Исходник» в шапке).
    pub fn source_mode(&self, idx: usize) -> bool {
        self.diagram_source.is_some_and(|s| s.contains(&idx))
    }
}
