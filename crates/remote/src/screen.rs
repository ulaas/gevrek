//! What is on the displays, as the capturing side last saw it, and what of
//! it each viewer has not been sent yet.
//!
//! Each display has one picture in memory that every viewer is served
//! from. The capturing side says what may have changed; it is compared
//! with what was there, tile by tile, and only what truly differs is
//! marked (Windows' own rectangles are generous, and gevrek's compositor
//! names the whole display). A viewer that takes long is not waited for:
//! what changes meanwhile is one mark on a tile however often it changes,
//! and it is sent the newest picture when it is ready.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::time::Duration;

/// The side of a tile: what is marked as changed at once.
pub const TILE: i32 = 64;

/// A lock that a thread that fell over does not take along.
pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
    pub fn right(&self) -> i32 {
        self.x + self.width
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }
    /// What both have. Empty (with no width) where they do not meet.
    pub fn and(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Rect::new(
            x,
            y,
            (self.right().min(other.right()) - x).max(0),
            (self.bottom().min(other.bottom()) - y).max(0),
        )
    }
    pub fn moved(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.width, self.height)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

/// A part of the picture that is now somewhere else: `to` had its content
/// at (`from_x`, `from_y`) before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    pub from_x: i32,
    pub from_y: i32,
    pub to: Rect,
}

impl Move {
    pub fn from(&self) -> Rect {
        Rect::new(self.from_x, self.from_y, self.to.width, self.to.height)
    }
}

/// Tiles, each marked or not.
#[derive(Debug, Clone)]
pub struct Tiles {
    columns: i32,
    rows: i32,
    width: i32,
    height: i32,
    marks: Vec<bool>,
    count: usize,
}

impl Tiles {
    pub fn new(width: i32, height: i32) -> Self {
        let columns = (width + TILE - 1) / TILE;
        let rows = (height + TILE - 1) / TILE;
        Self {
            columns,
            rows,
            width,
            height,
            marks: vec![false; (columns * rows) as usize],
            count: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn clear(&mut self) {
        self.marks.fill(false);
        self.count = 0;
    }

    /// Mark what is marked there too.
    fn add(&mut self, other: &Tiles) {
        if other.count > 0 {
            for (mark, other) in self.marks.iter_mut().zip(&other.marks) {
                self.count += usize::from(*other && !*mark);
                *mark |= other;
            }
        }
    }

    fn put(&mut self, column: i32, row: i32, on: bool) {
        let mark = &mut self.marks[(row * self.columns + column) as usize];
        if *mark != on {
            *mark = on;
            if on {
                self.count += 1;
            } else {
                self.count -= 1;
            }
        }
    }

    fn within(&self, rect: &Rect) -> (std::ops::Range<i32>, std::ops::Range<i32>) {
        let rect = rect.and(&Rect::new(0, 0, self.width, self.height));
        if rect.is_empty() {
            return (0..0, 0..0);
        }
        (
            rect.x / TILE..(rect.right() - 1) / TILE + 1,
            rect.y / TILE..(rect.bottom() - 1) / TILE + 1,
        )
    }

    /// Mark every tile the rectangle touches.
    pub fn mark(&mut self, rect: &Rect) {
        self.set(rect, true);
    }

    pub fn unmark(&mut self, rect: &Rect) {
        self.set(rect, false);
    }

    fn set(&mut self, rect: &Rect, on: bool) {
        let (columns, rows) = self.within(rect);
        for row in rows {
            for column in columns.clone() {
                self.put(column, row, on);
            }
        }
    }

    pub fn touches(&self, rect: &Rect) -> bool {
        let (columns, rows) = self.within(rect);
        rows.into_iter().any(|row| {
            columns
                .clone()
                .any(|column| self.marks[(row * self.columns + column) as usize])
        })
    }

    /// Take the marked tiles, put together into blocks no larger than so
    /// many tiles across and down, until about `most` pixels are taken.
    /// They are unmarked.
    pub fn take(&mut self, across: i32, down: i32, most: i64) -> Vec<Rect> {
        let mut blocks = Vec::new();
        let mut taken = 0i64;
        for row in 0..self.rows {
            let mut column = 0;
            while column < self.columns && self.count > 0 {
                if taken >= most {
                    return blocks;
                }
                let marked = |tiles: &Self, column, row| {
                    tiles.marks[(row * tiles.columns + column) as usize]
                };
                if !marked(self, column, row) {
                    column += 1;
                    continue;
                }
                let mut wide = 1;
                while wide < across
                    && column + wide < self.columns
                    && marked(self, column + wide, row)
                {
                    wide += 1;
                }
                let mut high = 1;
                while high < down
                    && row + high < self.rows
                    && (column..column + wide).all(|column| marked(self, column, row + high))
                {
                    high += 1;
                }
                for r in row..row + high {
                    for c in column..column + wide {
                        self.put(c, r, false);
                    }
                }
                let block = Rect::new(column * TILE, row * TILE, wide * TILE, high * TILE)
                    .and(&Rect::new(0, 0, self.width, self.height));
                taken += i64::from(block.width) * i64::from(block.height);
                blocks.push(block);
                column += wide;
            }
        }
        blocks
    }
}

/// What a viewer has still to be sent of one display.
struct Owed {
    changed: Tiles,
    /// What it can move by itself, before the changed tiles. Only ever
    /// gathered while it has everything else: what it moves is then what
    /// was there.
    moves: Vec<Move>,
    /// Tiles it was sent less than exactly (JPEG), to be sent again once
    /// they stay as they are: the ones sent lately, the ones before, and
    /// those whose time has come.
    rough: [Tiles; 3],
}

struct Picture {
    /// A pixel is `0x00RRGGBB`.
    pixels: Vec<u32>,
    owed: HashMap<u64, Owed>,
}

/// One display's picture.
pub struct Surface {
    pub name: String,
    pub width: i32,
    pub height: i32,
    picture: Mutex<Picture>,
}

/// A block of a display's picture, copied to be encoded.
pub struct Block {
    pub rect: Rect,
    pub pixels: Vec<u32>,
}

/// What is taken for one update of a viewer.
#[derive(Default)]
pub struct Taken {
    pub moves: Vec<Move>,
    pub blocks: Vec<Block>,
}

/// The most moves worth telling at once.
const MOST_MOVES: usize = 16;

impl Surface {
    pub fn new(name: &str, width: i32, height: i32) -> Self {
        Self {
            name: name.to_string(),
            width,
            height,
            picture: Mutex::new(Picture {
                pixels: vec![0; (width * height) as usize],
                owed: HashMap::new(),
            }),
        }
    }

    pub fn whole(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// The display showed something new. `bytes` is all of it, `stride`
    /// bytes a row, four bytes a pixel, blue first; it is read within
    /// `changed` and the moves' targets only. Whether anything differs.
    pub fn show(&self, bytes: &[u8], stride: usize, moves: &[Move], changed: &[Rect]) -> bool {
        let whole = self.whole();
        let mut guard = locked(&self.picture);
        let picture = &mut *guard;
        let mut any = false;
        let moves: Vec<Move> = moves
            .iter()
            .copied()
            .filter(|step| {
                !step.to.is_empty()
                    && step.to.and(&whole) == step.to
                    && step.from().and(&whole) == step.from()
            })
            .collect();
        for step in &moves {
            any = true;
            move_within(&mut picture.pixels, self.width as usize, step);
            for owed in picture.owed.values_mut() {
                if owed.changed.is_empty() && owed.moves.len() < MOST_MOVES {
                    owed.moves.push(*step);
                    if owed.rough.iter().any(|age| age.touches(&step.from())) {
                        owed.rough[0].mark(&step.to);
                    }
                } else {
                    owed.changed.mark(&step.to);
                }
            }
        }
        // (What was moved is compared too: what the system said of it is
        // believed only as far as it is so.)
        let looked_at = changed.iter().copied().chain(moves.iter().map(|m| m.to));
        for rect in looked_at {
            let rect = rect.and(&whole);
            if rect.is_empty() {
                continue;
            }
            for row in rect.y / TILE..=(rect.bottom() - 1) / TILE {
                for column in rect.x / TILE..=(rect.right() - 1) / TILE {
                    let part = Rect::new(column * TILE, row * TILE, TILE, TILE).and(&rect);
                    if take_over(
                        &mut picture.pixels,
                        self.width as usize,
                        bytes,
                        stride,
                        &part,
                    ) {
                        any = true;
                        for owed in picture.owed.values_mut() {
                            owed.changed.mark(&part);
                        }
                    }
                }
            }
        }
        any
    }

    /// The display cannot be seen (Windows' lock screen): nothing of what
    /// was on it is left to look at.
    pub fn blank(&self) -> bool {
        let empty = vec![0u8; (self.width * self.height) as usize * 4];
        self.show(&empty, self.width as usize * 4, &[], &[self.whole()])
    }

    fn join(&self, viewer: u64) {
        let mut changed = Tiles::new(self.width, self.height);
        changed.mark(&self.whole());
        locked(&self.picture).owed.insert(
            viewer,
            Owed {
                changed,
                moves: Vec::new(),
                rough: std::array::from_fn(|_| Tiles::new(self.width, self.height)),
            },
        );
    }

    fn leave(&self, viewer: u64) {
        locked(&self.picture).owed.remove(&viewer);
    }

    /// The viewer wants this part again, whatever it was sent.
    pub fn ask_again(&self, viewer: u64, rect: &Rect) {
        if let Some(owed) = locked(&self.picture).owed.get_mut(&viewer) {
            owed.changed.mark(rect);
        }
    }

    pub fn owes(&self, viewer: u64) -> bool {
        locked(&self.picture)
            .owed
            .get(&viewer)
            .is_some_and(|owed| !owed.changed.is_empty() || !owed.moves.is_empty())
    }

    pub fn is_rough(&self, viewer: u64) -> bool {
        locked(&self.picture)
            .owed
            .get(&viewer)
            .is_some_and(|owed| owed.rough.iter().any(|age| !age.is_empty()))
    }

    /// What the viewer is owed, copied. After it is sent, the viewer has
    /// the display as it was at this moment. `can_move`: it can move parts
    /// of its picture by itself. `most`: about so many pixels at the most
    /// (the rest stays owed).
    pub fn take(&self, viewer: u64, can_move: bool, most: i64) -> Taken {
        let mut guard = locked(&self.picture);
        let picture = &mut *guard;
        let Some(owed) = picture.owed.get_mut(&viewer) else {
            return Taken::default();
        };
        let mut moves = std::mem::take(&mut owed.moves);
        if !can_move {
            for step in moves.drain(..) {
                owed.changed.mark(&step.to);
            }
        }
        let blocks = owed.changed.take(8, 4, most);
        for block in &blocks {
            owed.rough.iter_mut().for_each(|age| age.unmark(block));
        }
        let pixels = &picture.pixels;
        Taken {
            moves,
            blocks: blocks
                .into_iter()
                .map(|rect| self.copy(pixels, rect))
                .collect(),
        }
    }

    /// Some time went by: what was sent roughly is so much older.
    pub fn ripen(&self, viewer: u64) {
        if let Some(owed) = locked(&self.picture).owed.get_mut(&viewer) {
            let [new, before, ripe] = &mut owed.rough;
            ripe.add(before);
            std::mem::swap(new, before);
            new.clear();
        }
    }

    /// What the viewer has only roughly and has not changed for a while, to
    /// be sent exactly.
    pub fn take_rough(&self, viewer: u64, most: i64) -> Vec<Block> {
        let mut guard = locked(&self.picture);
        let picture = &mut *guard;
        let Some(owed) = picture.owed.get_mut(&viewer) else {
            return Vec::new();
        };
        // (What moved since is moved first: the viewer moves what it has.)
        if !owed.moves.is_empty() {
            return Vec::new();
        }
        let blocks = owed.rough[2].take(8, 4, most);
        let pixels = &picture.pixels;
        blocks
            .into_iter()
            .map(|rect| self.copy(pixels, rect))
            .collect()
    }

    /// The viewer was sent these less than exactly.
    pub fn sent_roughly(&self, viewer: u64, blocks: &[Rect]) {
        if let Some(owed) = locked(&self.picture).owed.get_mut(&viewer) {
            for block in blocks {
                owed.rough[0].mark(block);
            }
        }
    }

    fn copy(&self, pixels: &[u32], rect: Rect) -> Block {
        let mut copy = Vec::with_capacity((rect.width * rect.height) as usize);
        for y in rect.y..rect.bottom() {
            let start = (y * self.width + rect.x) as usize;
            copy.extend_from_slice(&pixels[start..start + rect.width as usize]);
        }
        Block { rect, pixels: copy }
    }
}

/// Move a part of a picture within it, also over itself.
fn move_within(pixels: &mut [u32], width: usize, step: &Move) {
    let count = step.to.width as usize;
    let mut row = |line: i32| {
        let from = (step.from_y + line) as usize * width + step.from_x as usize;
        let to = (step.to.y + line) as usize * width + step.to.x as usize;
        pixels.copy_within(from..from + count, to);
    };
    if step.to.y > step.from_y {
        (0..step.to.height).rev().for_each(&mut row);
    } else {
        (0..step.to.height).for_each(&mut row);
    }
}

/// Copy a part of a captured picture over ours. Whether it was another.
fn take_over(pixels: &mut [u32], width: usize, bytes: &[u8], stride: usize, part: &Rect) -> bool {
    let count = part.width as usize;
    let mut differs = false;
    for y in part.y as usize..part.bottom() as usize {
        let start = y * stride + part.x as usize * 4;
        let new = &bytes[start..start + count * 4];
        let old = &mut pixels[y * width + part.x as usize..][..count];
        // (Without a branch for each pixel: the compiler makes wide
        // instructions of it. The fourth byte means nothing.)
        let mut other = 0u32;
        for (old, new) in old.iter_mut().zip(new.as_chunks::<4>().0) {
            let new = u32::from_le_bytes([new[0], new[1], new[2], 0]);
            other |= *old ^ new;
            *old = new;
        }
        differs |= other != 0;
    }
    differs
}

/// A display and where it stands in the whole picture.
#[derive(Clone)]
pub struct Placed {
    pub x: i32,
    pub y: i32,
    pub surface: Arc<Surface>,
}

impl Placed {
    pub fn rect(&self) -> Rect {
        self.surface.whole().moved(self.x, self.y)
    }
}

/// The displays there are. Another set is another layout, with a number
/// of its own.
#[derive(Clone, Default)]
pub struct Layout {
    pub number: u64,
    pub displays: Vec<Placed>,
}

/// The pointer's picture: four bytes a pixel, red first, the colours
/// multiplied by how solid the pixel is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shape {
    pub width: i32,
    pub height: i32,
    pub hot_x: i32,
    pub hot_y: i32,
    pub pixels: Vec<u8>,
}

/// Where the pointer is in the whole picture, and what it looks like.
#[derive(Clone, Default)]
pub struct Pointer {
    pub x: i32,
    pub y: i32,
    pub visible: bool,
    pub shape: Arc<Shape>,
    /// Counts the shapes.
    pub shape_number: u64,
}

/// What wakes a viewer's thread: something may be there to send.
#[derive(Default)]
pub struct Bell {
    rung: Mutex<bool>,
    heard: Condvar,
}

impl Bell {
    pub fn ring(&self) {
        *locked(&self.rung) = true;
        self.heard.notify_all();
    }

    /// Wait until it is rung, or so long.
    pub fn wait(&self, most: Duration) {
        let mut rung = locked(&self.rung);
        if !*rung {
            rung = self
                .heard
                .wait_timeout(rung, most)
                .map(|(guard, _)| guard)
                .unwrap_or_else(|poisoned| poisoned.into_inner().0);
        }
        *rung = false;
    }
}

/// Everything the capturing side and the viewers share.
#[derive(Default)]
pub struct Screen {
    layout: RwLock<Layout>,
    pointer: Mutex<Pointer>,
    viewers: Mutex<HashMap<u64, Arc<Bell>>>,
    next: AtomicU64,
    /// The capturing side waits here while nobody looks.
    pub watched: Bell,
    /// The desktop is out of reach (Windows' lock screen).
    unseen: std::sync::atomic::AtomicBool,
    /// The clipboard's text, with a number that counts the changes, and
    /// the viewer it came from (0: this machine).
    clipboard: Mutex<(u64, u64, Arc<str>)>,
    /// Of the window that is shown, where it is one.
    title: Mutex<Option<String>>,
}

impl Screen {
    pub fn layout(&self) -> Layout {
        self.layout
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The displays are these now. (A display that is as it was should be
    /// handed in with the surface it had.)
    pub fn set_displays(&self, displays: Vec<Placed>) {
        {
            let viewers = locked(&self.viewers);
            let mut layout = self
                .layout
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for display in &displays {
                for viewer in viewers.keys() {
                    display.surface.join(*viewer);
                }
            }
            *layout = Layout {
                number: layout.number + 1,
                displays,
            };
        }
        self.ring();
    }

    /// Wake every viewer's thread.
    pub fn ring(&self) {
        for bell in locked(&self.viewers).values() {
            bell.ring();
        }
    }

    pub fn is_watched(&self) -> bool {
        !locked(&self.viewers).is_empty()
    }

    pub fn join(&self) -> (u64, Arc<Bell>) {
        let viewer = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let bell = Arc::new(Bell::default());
        {
            let mut viewers = locked(&self.viewers);
            viewers.insert(viewer, Arc::clone(&bell));
            for display in &self.layout().displays {
                display.surface.join(viewer);
            }
        }
        self.watched.ring();
        (viewer, bell)
    }

    pub fn leave(&self, viewer: u64) {
        let mut viewers = locked(&self.viewers);
        viewers.remove(&viewer);
        for display in &self.layout().displays {
            display.surface.leave(viewer);
        }
        drop(viewers);
        self.watched.ring();
    }

    pub fn pointer(&self) -> Pointer {
        locked(&self.pointer).clone()
    }

    pub fn pointer_at(&self, x: i32, y: i32, visible: bool) {
        {
            let mut pointer = locked(&self.pointer);
            if (pointer.x, pointer.y, pointer.visible) == (x, y, visible) {
                return;
            }
            (pointer.x, pointer.y, pointer.visible) = (x, y, visible);
        }
        self.ring();
    }

    pub fn pointer_looks(&self, shape: Shape) {
        {
            let mut pointer = locked(&self.pointer);
            if *pointer.shape == shape {
                return;
            }
            pointer.shape = Arc::new(shape);
            pointer.shape_number += 1;
        }
        self.ring();
    }

    pub fn set_title(&self, title: &str) {
        {
            let mut known = locked(&self.title);
            if known.as_deref() == Some(title) {
                return;
            }
            *known = Some(title.to_string());
        }
        self.ring();
    }

    pub fn title(&self) -> Option<String> {
        locked(&self.title).clone()
    }

    pub fn set_unseen(&self, unseen: bool) {
        if self.unseen.swap(unseen, Ordering::SeqCst) != unseen {
            self.ring();
        }
    }

    pub fn unseen(&self) -> bool {
        self.unseen.load(Ordering::SeqCst)
    }

    pub fn copied(&self, from: u64, text: &str) {
        // (Offered, it would arrive as nothing, in place of what is there.)
        if text.len() > crate::clipboard::LONGEST {
            log::info!(
                "a text of {} bytes is not shared: it is too long",
                text.len()
            );
            return;
        }
        {
            let mut clipboard = locked(&self.clipboard);
            // (What a viewer put there comes back as the system's own.)
            if &*clipboard.2 == text {
                return;
            }
            *clipboard = (clipboard.0 + 1, from, text.into());
        }
        self.ring();
    }

    pub fn clipboard(&self) -> (u64, u64, Arc<str>) {
        locked(&self.clipboard).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(width: i32, height: i32, colour: impl Fn(i32, i32) -> u32) -> Vec<u8> {
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| colour(x, y).to_le_bytes())
            .collect()
    }

    fn one_display(width: i32, height: i32) -> (Screen, Arc<Surface>) {
        let screen = Screen::default();
        let surface = Arc::new(Surface::new("one", width, height));
        screen.set_displays(vec![Placed {
            x: 0,
            y: 0,
            surface: Arc::clone(&surface),
        }]);
        (screen, surface)
    }

    #[test]
    fn only_what_differs_is_owed() {
        let (screen, surface) = one_display(200, 100);
        let (viewer, _bell) = screen.join();
        // At first: everything.
        let first = surface.take(viewer, true, i64::MAX);
        let area: i32 = first
            .blocks
            .iter()
            .map(|b| b.rect.width * b.rect.height)
            .sum();
        assert_eq!(area, 200 * 100);
        assert!(!surface.owes(viewer));
        // The whole display is said to have changed; one pixel did.
        let new = bytes(200, 100, |x, y| u32::from((x, y) == (150, 70)) * 0xff);
        assert!(surface.show(&new, 800, &[], &[surface.whole()]));
        let taken = surface.take(viewer, true, i64::MAX);
        assert_eq!(taken.blocks.len(), 1);
        assert_eq!(taken.blocks[0].rect, Rect::new(128, 64, 64, 36));
        assert_eq!(taken.blocks[0].pixels[6 * 64 + 22], 0xff);
        // The same again is nothing.
        assert!(!surface.show(&new, 800, &[], &[surface.whole()]));
        assert!(!surface.owes(viewer));
    }

    /// Whatever moves and changes, and however late a viewer takes it, it
    /// ends with the display's picture.
    #[test]
    fn a_viewer_that_moves_by_itself_has_the_same_picture() {
        const W: i32 = 300;
        const H: i32 = 200;
        let (screen, surface) = one_display(W, H);
        let (viewer, _bell) = screen.join();
        let mut truth = vec![0u32; (W * H) as usize];
        let mut has = vec![0xdead_u32; (W * H) as usize];
        let mut dice = 7u32;
        let mut roll = |sides: i32| {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((dice >> 16) as i32) % sides
        };
        for round in 0..400 {
            let (w, h) = (1 + roll(120), 1 + roll(120));
            let step = Move {
                from_x: roll(W - w),
                from_y: roll(H - h),
                to: Rect::new(roll(W - w), roll(H - h), w, h),
            };
            move_within(&mut truth, W as usize, &step);
            let painted = Rect::new(roll(W - 40), roll(H - 30), 40, 30);
            for y in painted.y..painted.bottom() {
                for x in painted.x..painted.right() {
                    truth[(y * W + x) as usize] = (round * 7919 + x * y) as u32 & 0xff_ffff;
                }
            }
            let shown = bytes(W, H, |x, y| truth[(y * W + x) as usize]);
            surface.show(&shown, W as usize * 4, &[step], &[painted]);
            if roll(3) > 0 {
                let taken = surface.take(viewer, true, i64::MAX);
                for step in &taken.moves {
                    move_within(&mut has, W as usize, step);
                }
                for block in &taken.blocks {
                    let r = block.rect;
                    for y in 0..r.height {
                        for x in 0..r.width {
                            has[((r.y + y) * W + r.x + x) as usize] =
                                block.pixels[(y * r.width + x) as usize];
                        }
                    }
                }
                assert!(has == truth, "after round {round}");
            }
        }
    }

    #[test]
    fn what_was_sent_roughly_is_sent_again_unless_it_changed() {
        let (screen, surface) = one_display(128, 64);
        let (viewer, _bell) = screen.join();
        surface.take(viewer, true, i64::MAX);
        surface.sent_roughly(viewer, &[surface.whole()]);
        surface.ripen(viewer);
        assert!(surface.take_rough(viewer, i64::MAX).is_empty());
        surface.ripen(viewer);
        let new = bytes(128, 64, |x, _| u32::from(x < 10));
        surface.show(&new, 512, &[], &[surface.whole()]);
        // The left tile is sent anew, so only the right one is still rough.
        surface.take(viewer, true, i64::MAX);
        let rough = surface.take_rough(viewer, i64::MAX);
        assert_eq!(rough.len(), 1);
        assert_eq!(rough[0].rect, Rect::new(64, 0, 64, 64));
        assert!(!surface.is_rough(viewer));
    }

    #[test]
    fn a_viewer_that_left_is_owed_nothing_and_a_new_display_everything() {
        let (screen, surface) = one_display(64, 64);
        let (viewer, _bell) = screen.join();
        assert!(screen.is_watched());
        let other = Arc::new(Surface::new("two", 64, 64));
        let number = screen.layout().number;
        screen.set_displays(vec![
            Placed {
                x: 0,
                y: 0,
                surface: Arc::clone(&surface),
            },
            Placed {
                x: 64,
                y: 0,
                surface: Arc::clone(&other),
            },
        ]);
        assert!(screen.layout().number > number && other.owes(viewer));
        screen.leave(viewer);
        assert!(!screen.is_watched() && !other.owes(viewer) && !surface.owes(viewer));
    }
}
