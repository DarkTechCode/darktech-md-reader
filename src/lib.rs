//! DarkTechMD — быстрая читалка Markdown. Автор: Dark Wizard, https://darktech.ru

pub mod app;
pub mod associate;
pub mod clipboard;
pub mod diagram;
pub mod fonts;
pub mod highlight;
pub mod i18n;
pub mod layout;
pub mod md;
pub mod monitor;
pub mod settings;
#[cfg(windows)]
pub mod titlebar;
pub mod view;
pub mod watcher;
