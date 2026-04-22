//! Persistent file tree sidebar.
//!
//! A root-layer [`Component`] that renders a lazily-loaded, `.gitignore`-aware
//! directory tree on the left edge of the editor. This MVP handles keyboard
//! navigation and basic mouse focus/click. Filesystem watching and
//! reveal-current-file are follow-ups — see the plan file.

use std::{
    io,
    path::{Path, PathBuf},
};

use helix_view::{
    editor::{Action, FileTreeConfig},
    graphics::{CursorKind, Rect},
    input::{Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    Editor,
};
use tui::buffer::Buffer as Surface;

use crate::compositor::{Component, Context, EventResult};

pub const ID: &str = "file-tree";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeKind {
    Dir { expanded: bool },
    File,
}

#[derive(Debug, Clone)]
struct Node {
    path: PathBuf,
    kind: NodeKind,
    depth: u16,
}

pub struct FileTree {
    root: PathBuf,
    nodes: Vec<Node>,
    selection: usize,
    scroll: usize,
    focused: bool,
    width: u16,
    last_viewport_height: usize,
}

impl FileTree {
    pub fn new(root: PathBuf, editor: &Editor) -> io::Result<Self> {
        let cfg = &editor.config().file_tree;
        let width = cfg.width.clamp(10, 80);
        let mut nodes = Vec::new();
        nodes.push(Node {
            path: root.clone(),
            kind: NodeKind::Dir { expanded: true },
            depth: 0,
        });
        for (path, is_dir) in walk_children(&root, cfg)? {
            let kind = if is_dir {
                NodeKind::Dir { expanded: false }
            } else {
                NodeKind::File
            };
            nodes.push(Node {
                path,
                kind,
                depth: 1,
            });
        }
        Ok(Self {
            root,
            selection: if nodes.len() > 1 { 1 } else { 0 },
            nodes,
            scroll: 0,
            focused: true,
            width,
            last_viewport_height: 20,
        })
    }

    pub fn focus(&mut self) {
        self.focused = true;
    }

    pub fn blur(&mut self) {
        self.focused = false;
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    /// Index one past the last descendant of `idx`.
    fn descendant_end(&self, idx: usize) -> usize {
        let depth = self.nodes[idx].depth;
        let mut end = idx + 1;
        while end < self.nodes.len() && self.nodes[end].depth > depth {
            end += 1;
        }
        end
    }

    fn expand_at(&mut self, idx: usize, cfg: &FileTreeConfig) {
        let (path, depth) = (self.nodes[idx].path.clone(), self.nodes[idx].depth);
        if let NodeKind::Dir { expanded } = &mut self.nodes[idx].kind {
            if *expanded {
                return;
            }
            *expanded = true;
        } else {
            return;
        }
        let Ok(children) = walk_children(&path, cfg) else {
            return;
        };
        let mut insert_at = idx + 1;
        for (p, is_dir) in children {
            let kind = if is_dir {
                NodeKind::Dir { expanded: false }
            } else {
                NodeKind::File
            };
            self.nodes.insert(
                insert_at,
                Node {
                    path: p,
                    kind,
                    depth: depth + 1,
                },
            );
            insert_at += 1;
        }
    }

    fn collapse_at(&mut self, idx: usize) {
        if let NodeKind::Dir { expanded } = &mut self.nodes[idx].kind {
            if !*expanded {
                return;
            }
            *expanded = false;
        } else {
            return;
        }
        let end = self.descendant_end(idx);
        self.nodes.drain(idx + 1..end);
        if self.selection >= self.nodes.len() {
            self.selection = self.nodes.len().saturating_sub(1);
        }
    }

    fn parent_index(&self, idx: usize) -> Option<usize> {
        if idx == 0 {
            return None;
        }
        let depth = self.nodes[idx].depth;
        if depth == 0 {
            return None;
        }
        (0..idx).rev().find(|&i| self.nodes[i].depth < depth)
    }

    fn scroll_into_view(&mut self, viewport_height: usize) {
        if viewport_height == 0 {
            return;
        }
        if self.selection < self.scroll {
            self.scroll = self.selection;
        } else if self.selection >= self.scroll + viewport_height {
            self.scroll = self.selection + 1 - viewport_height;
        }
    }

    fn open_current(&mut self, cx: &mut Context, blur: bool) {
        let Some(node) = self.nodes.get(self.selection) else {
            return;
        };
        if !matches!(node.kind, NodeKind::File) {
            return;
        }
        let path = node.path.clone();
        if let Err(e) = cx.editor.open(&path, Action::Replace) {
            cx.editor
                .set_error(format!("Failed to open {}: {}", path.display(), e));
            return;
        }
        if blur {
            self.focused = false;
            cx.editor.sidebar_focused = false;
        }
    }
}

/// Walk one level of `dir`, producing `(path, is_dir)` entries sorted dirs-first.
fn walk_children(dir: &Path, cfg: &FileTreeConfig) -> io::Result<Vec<(PathBuf, bool)>> {
    use ignore::WalkBuilder;
    let mut wb = WalkBuilder::new(dir);
    wb.hidden(cfg.hidden)
        .parents(cfg.parents)
        .ignore(cfg.ignore)
        .follow_links(cfg.follow_symlinks)
        .git_ignore(cfg.git_ignore)
        .git_global(cfg.git_global)
        .git_exclude(cfg.git_exclude)
        .max_depth(Some(1))
        .add_custom_ignore_filename(helix_loader::config_dir().join("ignore"))
        .add_custom_ignore_filename(".helix/ignore");

    let mut out: Vec<(PathBuf, bool)> = wb
        .build()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path().to_path_buf();
            if path == dir {
                return None;
            }
            let is_dir = path.is_dir();
            Some((path, is_dir))
        })
        .collect();
    out.sort_by(|(p1, d1), (p2, d2)| (!d1, p1).cmp(&(!d2, p2)));
    Ok(out)
}

impl Component for FileTree {
    fn id(&self) -> Option<&'static str> {
        Some(ID)
    }

    fn render(&mut self, area: Rect, surface: &mut Surface, ctx: &mut Context) {
        // Advertise state to EditorView (which needs it to clip the editor area).
        ctx.editor.sidebar_width = self.width;
        ctx.editor.sidebar_focused = self.focused;

        let sidebar_area = Rect {
            x: area.x,
            y: area.y,
            width: self.width.min(area.width),
            // Leave the bottom row for the commandline, matching EditorView.
            height: area.height.saturating_sub(1),
        };

        let theme = &ctx.editor.theme;
        let bg = theme
            .try_get("ui.file-tree.background")
            .unwrap_or_else(|| theme.get("ui.background"));
        surface.set_style(sidebar_area, bg);

        let text_style = theme.get("ui.text");
        let dir_style = theme.try_get("ui.text.directory").unwrap_or(text_style);
        let sel_style = if self.focused {
            theme
                .try_get("ui.cursorline.primary")
                .unwrap_or_else(|| theme.get("ui.selection"))
        } else {
            theme.get("ui.selection")
        };
        let border_style = theme.get("ui.window");

        // Reserve the rightmost column for the vertical border separating the
        // sidebar from the editor area.
        let (content_area, border_x) = if sidebar_area.width > 0 {
            (
                Rect {
                    width: sidebar_area.width - 1,
                    ..sidebar_area
                },
                Some(sidebar_area.x + sidebar_area.width - 1),
            )
        } else {
            (sidebar_area, None)
        };

        let viewport_h = content_area.height as usize;
        self.last_viewport_height = viewport_h;
        self.scroll_into_view(viewport_h);

        for row in 0..viewport_h {
            let idx = self.scroll + row;
            if idx >= self.nodes.len() {
                break;
            }
            let node = &self.nodes[idx];
            let y = content_area.y + row as u16;
            let is_selected = idx == self.selection;

            let (prefix, label, base_style) = if idx == 0 {
                let name = self
                    .root
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| self.root.display().to_string());
                ("▾ ".to_string(), name, dir_style)
            } else {
                let indent = "  ".repeat(node.depth.saturating_sub(1) as usize);
                let (glyph, style) = match node.kind {
                    NodeKind::Dir { expanded } => (if expanded { "▾ " } else { "▸ " }, dir_style),
                    NodeKind::File => ("  ", text_style),
                };
                let name = node
                    .path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| node.path.display().to_string());
                (format!("{indent}{glyph}"), name, style)
            };

            let row_style = if is_selected { sel_style } else { bg };
            let row_area = Rect {
                x: content_area.x,
                y,
                width: content_area.width,
                height: 1,
            };
            surface.set_style(row_area, row_style);

            let effective_style = if is_selected {
                base_style.patch(sel_style)
            } else {
                base_style
            };
            let line = format!("{prefix}{label}");
            surface.set_stringn(
                content_area.x,
                y,
                &line,
                content_area.width as usize,
                effective_style,
            );
        }

        // Draw the vertical border column.
        if let Some(x) = border_x {
            for row in 0..sidebar_area.height {
                let y = sidebar_area.y + row;
                surface.set_string(x, y, "│", border_style);
            }
        }
    }

    fn handle_event(&mut self, event: &Event, cx: &mut Context) -> EventResult {
        match event {
            Event::Key(key) => {
                if !self.focused {
                    return EventResult::Ignored(None);
                }
                self.handle_key(*key, cx)
            }
            Event::Mouse(ev) => self.handle_mouse(ev, cx),
            _ => EventResult::Ignored(None),
        }
    }

    fn cursor(&self, _area: Rect, _editor: &Editor) -> (Option<helix_core::Position>, CursorKind) {
        (None, CursorKind::Hidden)
    }
}

impl FileTree {
    fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) -> EventResult {
        use KeyCode::*;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match (key.code, ctrl) {
            (Char('j'), false) | (Down, false) => {
                if self.selection + 1 < self.nodes.len() {
                    self.selection += 1;
                }
            }
            (Char('k'), false) | (Up, false) => {
                self.selection = self.selection.saturating_sub(1);
            }
            (Char('h'), false) | (Left, false) => {
                let idx = self.selection;
                let is_expanded_dir = matches!(
                    self.nodes.get(idx).map(|n| n.kind),
                    Some(NodeKind::Dir { expanded: true })
                );
                if is_expanded_dir {
                    self.collapse_at(idx);
                } else if let Some(p) = self.parent_index(idx) {
                    self.selection = p;
                }
            }
            (Char('l'), false) | (Right, false) => {
                let idx = self.selection;
                match self.nodes.get(idx).map(|n| n.kind) {
                    Some(NodeKind::Dir { expanded: false }) => {
                        let cfg = cx.editor.config().file_tree.clone();
                        self.expand_at(idx, &cfg);
                    }
                    Some(NodeKind::Dir { expanded: true }) => {
                        if idx + 1 < self.nodes.len()
                            && self.nodes[idx + 1].depth > self.nodes[idx].depth
                        {
                            self.selection = idx + 1;
                        }
                    }
                    Some(NodeKind::File) => self.open_current(cx, false),
                    None => {}
                }
            }
            (Enter, false) => match self.nodes.get(self.selection).map(|n| n.kind) {
                Some(NodeKind::File) => self.open_current(cx, /*blur=*/ true),
                Some(NodeKind::Dir { expanded }) => {
                    let idx = self.selection;
                    if expanded {
                        self.collapse_at(idx);
                    } else {
                        let cfg = cx.editor.config().file_tree.clone();
                        self.expand_at(idx, &cfg);
                    }
                }
                None => {}
            },
            (Char('o'), false) => self.open_current(cx, /*blur=*/ false),
            (Char('g'), false) => self.selection = 0,
            (Char('G'), false) => {
                if !self.nodes.is_empty() {
                    self.selection = self.nodes.len() - 1;
                }
            }
            (Char('d'), true) => {
                let jump = (self.last_viewport_height / 2).max(1);
                self.selection = (self.selection + jump).min(self.nodes.len().saturating_sub(1));
            }
            (Char('u'), true) => {
                let jump = (self.last_viewport_height / 2).max(1);
                self.selection = self.selection.saturating_sub(jump);
            }
            (Esc, false) => {
                self.focused = false;
                cx.editor.sidebar_focused = false;
            }
            _ => {}
        }
        EventResult::Consumed(None)
    }

    fn handle_mouse(&mut self, ev: &MouseEvent, cx: &mut Context) -> EventResult {
        if ev.kind == MouseEventKind::Moved {
            return EventResult::Ignored(None);
        }
        let in_sidebar = ev.column < self.width;
        if !in_sidebar {
            // Editor-area click: blur the sidebar, let the event fall through.
            if self.focused {
                self.focused = false;
                cx.editor.sidebar_focused = false;
            }
            return EventResult::Ignored(None);
        }

        match ev.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.focused = true;
                cx.editor.sidebar_focused = true;
                let row = ev.row as usize;
                let target = self.scroll + row;
                if target < self.nodes.len() {
                    self.selection = target;
                }
                EventResult::Consumed(None)
            }
            MouseEventKind::ScrollUp => {
                self.selection = self.selection.saturating_sub(3);
                EventResult::Consumed(None)
            }
            MouseEventKind::ScrollDown => {
                self.selection = (self.selection + 3).min(self.nodes.len().saturating_sub(1));
                EventResult::Consumed(None)
            }
            _ => EventResult::Consumed(None),
        }
    }
}
