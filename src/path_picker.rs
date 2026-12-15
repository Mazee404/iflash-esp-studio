//! Built-in path picker for folders or `.bin` files (no GTK/portal dependency, cross-platform).

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Layout, Margin, RichText};

use crate::theme;
use crate::util;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Folder,
    BinFile,
}

struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    is_project: bool,
}

pub struct PathPicker {
    kind: PickKind,
    open: bool,
    current: PathBuf,
    selected: Option<PathBuf>,
    path_edit: String,
    entries: Vec<Entry>,
    error: Option<String>,
    show_hidden: bool,
}

impl PathPicker {
    /// Picker that returns a folder (a valid project folder is highlighted).
    pub fn folder(start: &Path) -> Self {
        Self::new(PickKind::Folder, start)
    }

    /// Picker that returns a single `.bin` file.
    pub fn bin_file(start: &Path) -> Self {
        Self::new(PickKind::BinFile, start)
    }

    fn new(kind: PickKind, start: &Path) -> Self {
        let start = if start.is_dir() {
            start.to_path_buf()
        } else {
            util::home_dir().unwrap_or_else(|| PathBuf::from("."))
        };
        let selected = match kind {
            PickKind::Folder => Some(start.clone()),
            PickKind::BinFile => None,
        };
        let mut p = Self {
            kind,
            open: true,
            current: start,
            selected,
            path_edit: String::new(),
            entries: Vec::new(),
            error: None,
            show_hidden: false,
        };
        p.path_edit = p.current.display().to_string();
        p.refresh();
        p
    }

    pub fn kind(&self) -> PickKind {
        self.kind
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn refresh(&mut self) {
        self.entries.clear();
        self.error = None;
        let rd = match fs::read_dir(&self.current) {
            Ok(rd) => rd,
            Err(e) => {
                self.error = Some(format!(
                    "Could not read {}: {e}",
                    self.current.display()
                ));
                return;
            }
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            if !self.selected_visible(&name) {
                continue;
            }
            let is_dir = path.is_dir();
            let is_bin = !is_dir
                && path
                    .extension()
                    .map(|e| e.eq_ignore_ascii_case("bin"))
                    .unwrap_or(false);
            if !is_dir && !(self.kind == PickKind::BinFile && is_bin) {
                continue;
            }
            let is_project = is_dir && path.join("CMakeLists.txt").is_file();
            self.entries.push(Entry {
                name,
                path,
                is_dir,
                is_project,
            });
        }
        // Folder mode: folders first. File mode: `.bin` files first so the
        // firmware is immediately visible, then folders for navigation.
        let files_first = self.kind == PickKind::BinFile;
        self.entries.sort_by(|a, b| {
            let dir_cmp = if files_first {
                a.is_dir.cmp(&b.is_dir)
            } else {
                b.is_dir.cmp(&a.is_dir)
            };
            dir_cmp.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }

    fn selected_visible(&self, name: &str) -> bool {
        self.show_hidden || !name.starts_with('.')
    }

    fn navigate(&mut self, dir: PathBuf) {
        if !dir.is_dir() {
            self.error = Some(format!("Folder not found: {}", dir.display()));
            return;
        }
        self.current = dir;
        self.selected = match self.kind {
            PickKind::Folder => Some(self.current.clone()),
            PickKind::BinFile => None,
        };
        self.path_edit = self.current.display().to_string();
        self.refresh();
    }

    fn can_confirm(&self) -> bool {
        match (&self.selected, self.kind) {
            (Some(p), PickKind::Folder) => p.is_dir(),
            (Some(p), PickKind::BinFile) => p.is_file(),
            _ => false,
        }
    }

    /// Shows the modal window. Returns `Some(path)` when the user confirms.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        if !self.open {
            return None;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
            return None;
        }

        let mut chosen: Option<PathBuf> = None;
        let mut open = self.open;
        let title = match self.kind {
            PickKind::Folder => "Choose the project folder",
            PickKind::BinFile => "Choose the firmware file (.bin)",
        };
        let confirm_label = match self.kind {
            PickKind::Folder => "Select this folder",
            PickKind::BinFile => "Select this file",
        };

        egui::Window::new(RichText::new(title).strong().size(16.0))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([680.0, 500.0])
            .min_size([520.0, 380.0])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(theme::CARD)
                    .stroke(egui::Stroke::new(1.0, theme::CARD_BORDER))
                    .corner_radius(14)
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                // Path bar
                ui.horizontal(|ui| {
                    let go_w = 54.0;
                    let up_w = 54.0;
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.path_edit)
                            .desired_width((ui.available_width() - go_w - up_w - 16.0).max(120.0))
                            .margin(Margin::symmetric(10, 7)),
                    );
                    let enter = resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if theme::secondary_button(ui, "Go").clicked() || enter {
                        let target = util::expand_tilde(&self.path_edit);
                        self.navigate(target);
                    }
                    let can_up = self.current.parent().is_some();
                    if ui
                        .add_enabled(can_up, egui::Button::new(RichText::new("Up").size(13.0)))
                        .clicked()
                    {
                        if let Some(parent) = self.current.parent() {
                            let parent = parent.to_path_buf();
                            self.navigate(parent);
                        }
                    }
                });

                // Quick shortcuts + hidden folders option
                ui.horizontal(|ui| {
                    if theme::secondary_button(ui, "Home").clicked() {
                        if let Some(home) = util::home_dir() {
                            self.navigate(home);
                        }
                    }
                    if theme::secondary_button(ui, "Parent folder").clicked() {
                        if let Some(parent) = self.current.parent() {
                            let parent = parent.to_path_buf();
                            self.navigate(parent);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let before = self.show_hidden;
                        ui.checkbox(&mut self.show_hidden, "Show hidden folders");
                        if before != self.show_hidden {
                            self.refresh();
                        }
                    });
                });

                if let Some(err) = &self.error {
                    ui.label(RichText::new(err).size(12.5).color(theme::ERROR));
                }

                ui.add_space(2.0);
                let list_height = (ui.available_height() - 58.0).max(140.0);
                egui::Frame::new()
                    .fill(theme::TERM_BG)
                    .stroke(egui::Stroke::new(1.0, theme::CARD_BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("path_picker_list")
                            .auto_shrink([false, false])
                            .max_height(list_height)
                            .min_scrolled_height(list_height)
                            .show(ui, |ui| {
                                ui.set_min_height(list_height - 16.0);
                                if self.entries.is_empty() && self.error.is_none() {
                                    ui.add_space(8.0);
                                    let msg = match self.kind {
                                        PickKind::Folder => "No subfolders.",
                                        PickKind::BinFile => "No subfolders or .bin files here.",
                                    };
                                    ui.label(RichText::new(msg).size(12.5).color(theme::MUTED));
                                }
                                let mut go_to: Option<PathBuf> = None;
                                let mut select: Option<PathBuf> = None;
                                let mut confirm: Option<PathBuf> = None;
                                for entry in &self.entries {
                                    let is_sel =
                                        self.selected.as_deref() == Some(entry.path.as_path());
                                    let (resp, _) = theme::row_frame(ui, is_sel, |ui| {
                                        ui.horizontal(|ui| {
                                            let shown = if entry.is_dir {
                                                format!("{}/", entry.name)
                                            } else {
                                                entry.name.clone()
                                            };
                                            let color = if is_sel {
                                                theme::TEXT
                                            } else if entry.is_dir {
                                                theme::OUT_TEXT
                                            } else {
                                                theme::INFO
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(shown).size(13.0).color(color),
                                                )
                                                .selectable(false)
                                                .extend(),
                                            );
                                            if entry.is_project {
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        theme::pill(
                                                            ui,
                                                            "ESP-IDF project",
                                                            theme::ACCENT,
                                                        );
                                                    },
                                                );
                                            } else if !entry.is_dir {
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        theme::pill(ui, "firmware .bin", theme::INFO);
                                                    },
                                                );
                                            }
                                        });
                                    });
                                    if resp.double_clicked() {
                                        if entry.is_dir {
                                            go_to = Some(entry.path.clone());
                                        } else {
                                            select = Some(entry.path.clone());
                                            confirm = Some(entry.path.clone());
                                        }
                                    } else if resp.clicked() {
                                        select = Some(entry.path.clone());
                                    }
                                }
                                if let Some(p) = select {
                                    self.selected = Some(p);
                                }
                                if let Some(p) = go_to {
                                    self.navigate(p);
                                }
                                if let Some(p) = confirm {
                                    chosen = Some(p);
                                    self.open = false;
                                }
                                ui.add_space(4.0);
                            });
                    });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let selected_txt = match &self.selected {
                        Some(p) => format!("Selected: {}", p.display()),
                        None => match self.kind {
                            PickKind::Folder => "No folder selected".to_string(),
                            PickKind::BinFile => "No file selected".to_string(),
                        },
                    };
                    ui.add(
                        egui::Label::new(RichText::new(selected_txt).size(11.5).color(theme::MUTED))
                            .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can_confirm = self.can_confirm();
                        if theme::primary_button(ui, confirm_label, can_confirm).clicked() {
                            if let Some(p) = self.selected.clone() {
                                chosen = Some(p);
                                self.open = false;
                            }
                        }
                        if theme::secondary_button(ui, "Cancel").clicked() {
                            self.open = false;
                        }
                    });
                });
            });

        if chosen.is_some() {
            self.open = false;
        } else {
            self.open = open;
        }
        chosen
    }
}
