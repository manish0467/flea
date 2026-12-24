// Folder jump is requested once per prompt. Typing only filters its ranked reply.
use super::{
    cells::{ellipsis, fit},
    model::Model,
    theme::Theme,
    wire::{count, number, word, Wire},
};
use crate::jsondoc::Json;
use std::{fmt::Write, io, path::Path};

pub const LIMIT: usize = 8;

#[derive(Default)]
pub struct Suggestions {
    id: usize,
    ranked: Vec<String>,
    local: Vec<String>,
    rows: Vec<String>,
    selected: Option<usize>,
}

impl Suggestions {
    pub fn open(&mut self, wire: &mut Wire) -> io::Result<()> {
        *self = Self {
            id: self.id.wrapping_add(1).max(1),
            ..Self::default()
        };
        wire.send(vec![
            ("c", word("jump")),
            ("id", number(self.id)),
            ("favourites", Json::Arr(Vec::new())),
            ("recent", Json::Arr(Vec::new())),
        ])
    }

    pub fn receive(&mut self, value: &Json) {
        if count(value, "id") == self.id {
            self.ranked = value
                .get("zoxide")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(Json::as_str)
                .filter(|path| Path::new(path).is_absolute())
                .map(str::to_owned)
                .collect();
        }
    }

    pub fn reset(&mut self) {
        self.selected = None;
        self.local.clear();
        self.rows.clear();
    }

    pub fn directories(&mut self, paths: Vec<String>) {
        self.local = paths;
    }

    pub fn filter(&mut self, value: &str, places: &[(String, String)]) {
        let selected = self.choice().map(str::to_owned);
        let query = value.to_lowercase();
        let places = places
            .iter()
            .filter(|(name, path)| {
                !query.is_empty()
                    && (name.to_lowercase().starts_with(&query) || path.starts_with(value))
            })
            .map(|(_, path)| path);
        let ranked = self
            .ranked
            .iter()
            .filter(|path| path.to_lowercase().contains(&query));
        self.rows.clear();
        // Leave room for ranked folders even in a directory full of prefix matches.
        for path in places
            .take(3)
            .chain(self.local.iter().take(3))
            .chain(ranked)
        {
            if !self
                .rows
                .iter()
                .any(|row| Path::new(row) == Path::new(path))
            {
                self.rows.push(path.clone());
                if self.rows.len() == LIMIT {
                    break;
                }
            }
        }
        self.selected = selected.and_then(|path| self.rows.iter().position(|row| row == &path));
    }

    pub fn step(&mut self, down: bool) {
        let n = self.rows.len();
        if n != 0 {
            self.selected = Some(if down {
                self.selected.map_or(0, |i| (i + 1) % n)
            } else {
                (self.selected.unwrap_or(0) + n - 1) % n
            });
        }
    }

    pub fn choice(&self) -> Option<&str> {
        self.rows.get(self.selected?).map(String::as_str)
    }
}

pub fn draw(m: &Model, theme: &Theme, columns: usize, lines: usize, overlay: &mut String) {
    if !m.editor.as_ref().is_some_and(|e| e.kind == "path") || columns < 5 {
        return;
    }
    let list = &m.completer.suggestions;
    let height = list.rows.len().min(lines.saturating_sub(2));
    let start = (list.selected.unwrap_or(0) + 1).saturating_sub(height);
    let width = columns - 4;
    for (i, path) in list.rows.iter().enumerate().skip(start).take(height) {
        let y = lines - height + i - start;
        let base = theme.base();
        let (fill, mark) = if list.selected == Some(i) {
            (theme.cursor.as_str(), ">")
        } else {
            ("", " ")
        };
        let _ = write!(
            overlay,
            "\x1b[{y};1H{base}{fill} {mark} {} {base}",
            fit(&ellipsis(path, width), width)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jump_matches_are_ranked_deduplicated_and_scoped_to_the_open_prompt() {
        let mut list = Suggestions {
            id: 2,
            ..Default::default()
        };
        let reply = |id| {
            Json::Obj(vec![
                ("id".into(), number(id)),
                (
                    "zoxide".into(),
                    Json::Arr(vec![word("/dev/rust"), word("/docs"), word("/old/Rust")]),
                ),
            ])
        };
        list.receive(&reply(1));
        list.filter("rust", &[]);
        assert!(list.rows.is_empty());
        list.receive(&reply(2));
        list.filter("rust", &[("Rust".into(), "/dev/rust/".into())]);
        assert_eq!(list.rows, ["/dev/rust/", "/old/Rust"]);
        assert_eq!(list.choice(), None);
        list.step(false);
        assert_eq!(list.choice(), Some("/old/Rust"));
        list.step(true);
        assert_eq!(list.choice(), Some("/dev/rust/"));
        list.reset();
        assert_eq!(list.choice(), None);
    }
}
