//! Port of GDPC `editor`: [`Editor`], high-level interaction with the Minecraft world.
//!
//! The editor talks to the GDMC HTTP interface, with a local coordinate system, block buffering
//! and caching, multithreaded buffer flushing and a cached [`WorldSlice`].

mod bulk;

use std::collections::VecDeque;
use std::fmt;
use std::num::NonZeroUsize;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use glam::IVec3;
use ndarray::Array3;
use thiserror::Error;

use crate::block::Block;
use crate::block_state_tools::InvalidRotationStateError;
use crate::error::{OrOverflow, OverflowError, TryArith};
use crate::interface::{BlockUpdates, Client, DEFAULT_HOST, InterfaceError, StructurePlacement};
use crate::position_hash::{PositionMap, PositionSet};
use crate::transform::Transform;
use crate::vector_tools::{self, Rect, Rotation, VectorToolsError, drop_y};
use crate::world_slice::{WorldSlice, WorldSliceError, numpy_index};

/// An error from an [`Editor`] operation.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum EditorError {
    /// A request to the GDMC HTTP interface failed.
    #[error(transparent)]
    Interface(#[from] InterfaceError),
    /// Loading or reading the world slice failed.
    #[error(transparent)]
    WorldSlice(#[from] WorldSliceError),
    /// [`Editor::update_world_slice`] was called without a cached world slice
    /// (GDPC: `RuntimeError`).
    #[error("no world slice is cached; call cache_world_slice first")]
    NoWorldSliceCached,
    /// Computing a shape failed (see [`VectorToolsError`]).
    #[error(transparent)]
    Transform(#[from] VectorToolsError),
    /// A block's "rotation" state is not an integer (GDPC: `ValueError`).
    #[error(transparent)]
    InvalidRotationState(#[from] InvalidRotationStateError),
    /// A coordinate computation overflowed.
    #[error(transparent)]
    Overflow(#[from] OverflowError),
    /// A block was placed in a cached world slice's columns but above its height (GDPC quirk:
    /// `IndexError`, raised after the block was placed).
    #[error("index {index} is out of bounds for the world slice decay axis with size {size}")]
    DecayIndexOutOfBounds {
        /// The local index.
        index: i32,
        /// The axis size.
        size: usize,
    },
}

/// A non-empty palette of blocks: a first block and any number of others (GDPC: a non-empty
/// `Sequence[Block]`; an empty one raises `IndexError` when sampled).
///
/// Being non-empty by construction, sampling it cannot fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette<'a> {
    first: &'a Block,
    rest: &'a [Block],
}

/// A palette built from an empty sequence (GDPC: `IndexError` when sampled).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("cannot choose from an empty sequence")]
pub struct EmptyPaletteError;

impl<'a> Palette<'a> {
    /// The palette of `blocks`, or `None` if it is empty.
    #[must_use]
    pub fn new(blocks: &'a [Block]) -> Option<Self> {
        blocks
            .split_first()
            .map(|(first, rest)| Self { first, rest })
    }

    /// The palette of `first` followed by `rest`.
    #[must_use]
    pub const fn from_parts(first: &'a Block, rest: &'a [Block]) -> Self {
        Self { first, rest }
    }

    /// The first block.
    #[must_use]
    pub const fn first(self) -> &'a Block {
        self.first
    }

    /// The block at `index`, if any.
    #[must_use]
    pub fn get(self, index: usize) -> Option<&'a Block> {
        index
            .checked_sub(1)
            .map_or(Some(self.first), |rest_index| self.rest.get(rest_index))
    }

    /// The number of blocks.
    #[must_use]
    pub const fn len(self) -> NonZeroUsize {
        // `rest.len()` is below `usize::MAX` (it is a slice of non-zero-sized `Block`s), so the
        // sum is exact.
        NonZeroUsize::MIN.saturating_add(self.rest.len())
    }

    /// The blocks, in order.
    pub fn iter(self) -> impl Iterator<Item = &'a Block> {
        std::iter::once(self.first).chain(self.rest)
    }
}

impl<'a> TryFrom<&'a [Block]> for Palette<'a> {
    type Error = EmptyPaletteError;

    fn try_from(blocks: &'a [Block]) -> Result<Self, Self::Error> {
        Self::new(blocks).ok_or(EmptyPaletteError)
    }
}

impl<'a, const N: usize> TryFrom<&'a [Block; N]> for Palette<'a> {
    type Error = EmptyPaletteError;

    fn try_from(blocks: &'a [Block; N]) -> Result<Self, Self::Error> {
        Self::try_from(blocks.as_slice())
    }
}

impl<'a> TryFrom<&'a Vec<Block>> for Palette<'a> {
    type Error = EmptyPaletteError;

    fn try_from(blocks: &'a Vec<Block>) -> Result<Self, Self::Error> {
        Self::try_from(blocks.as_slice())
    }
}

/// A block, or a palette of blocks to sample from (GDPC: `Block | Sequence[Block]`).
///
/// A one-block palette still draws from the palette picker; a single block does not.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum BlockOrPalette<'a> {
    /// Always this block.
    Block(&'a Block),
    /// A block picked by the editor's palette picker (see [`Editor::set_palette_picker`]).
    Palette(Palette<'a>),
}

impl<'a> From<&'a Block> for BlockOrPalette<'a> {
    fn from(block: &'a Block) -> Self {
        Self::Block(block)
    }
}

impl<'a> From<Palette<'a>> for BlockOrPalette<'a> {
    fn from(palette: Palette<'a>) -> Self {
        Self::Palette(palette)
    }
}

impl BlockOrPalette<'_> {
    /// GDPC: `transformedBlockOrPalette`.
    pub(crate) fn transformed(
        self,
        transform: &Transform,
    ) -> Result<OwnedBlockOrPalette, InvalidRotationStateError> {
        let (rotation, flip) = (transform.rotation(), transform.flip());
        Ok(match self {
            Self::Block(block) => OwnedBlockOrPalette::Block(block.transformed(rotation, flip)?),
            Self::Palette(palette) => OwnedBlockOrPalette::Palette(
                palette.first().transformed(rotation, flip)?,
                palette
                    .rest
                    .iter()
                    .map(|b| b.transformed(rotation, flip))
                    .collect::<Result<_, _>>()?,
            ),
        })
    }
}

pub(crate) enum OwnedBlockOrPalette {
    Block(Block),
    /// The first block and the rest.
    Palette(Block, Vec<Block>),
}

impl OwnedBlockOrPalette {
    pub(crate) fn borrowed(&self) -> BlockOrPalette<'_> {
        match self {
            Self::Block(block) => BlockOrPalette::Block(block),
            Self::Palette(first, rest) => BlockOrPalette::Palette(Palette::from_parts(first, rest)),
        }
    }
}

/// The most entries [`OrderedBlocks::presize`] makes room for: GDPC's default cache limit.
const PRESIZE_LIMIT: usize = 8192;

/// Blocks by position, in insertion order; re-inserting a position moves it to the end.
///
/// `slots` holds the entries in order, with `None` for re-inserted (moved) ones; `index` maps
/// each position to its slot's sequence number, where the front slot has number `head`.
#[derive(Debug, Default)]
struct OrderedBlocks {
    slots: VecDeque<Option<(IVec3, Arc<Block>)>>,
    index: PositionMap<usize>,
    head: usize,
}

impl OrderedBlocks {
    fn len(&self) -> usize {
        self.index.len()
    }

    fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    fn get(&self, position: IVec3) -> Option<&Block> {
        let sequence = *self.index.get(&position)?;
        let (_, block) = self.slots.get(sequence.wrapping_sub(self.head))?.as_ref()?;
        Some(block)
    }

    /// Before the first insert, makes room for `limit` entries (at most [`PRESIZE_LIMIT`]), so a
    /// buffer or cache filling up to its limit is not rehashed on the way.
    fn presize(&mut self, limit: usize) {
        if self.index.capacity() == 0 {
            let capacity = limit.min(PRESIZE_LIMIT);
            self.index.reserve(capacity);
            self.slots.reserve(capacity);
        }
    }

    fn insert_last(&mut self, position: IVec3, block: Arc<Block>) -> Result<(), OverflowError> {
        let sequence = self.head.try_add(self.slots.len())?;
        if let Some(old_sequence) = self.index.insert(position, sequence) {
            if let Some(slot) = self.slots.get_mut(old_sequence.wrapping_sub(self.head)) {
                *slot = None;
            }
        }
        self.slots.push_back(Some((position, block)));
        // Keep the moved-entry holes at most as many as the entries.
        if self.slots.len() > self.index.len().saturating_mul(2).saturating_add(16) {
            self.compact()?;
        }
        Ok(())
    }

    /// Drops the holes, renumbering the slots.
    fn compact(&mut self) -> Result<(), OverflowError> {
        self.slots.retain(Option::is_some);
        for (offset, (position, _)) in self.slots.iter().flatten().enumerate() {
            if let Some(sequence) = self.index.get_mut(position) {
                *sequence = self.head.try_add(offset)?;
            }
        }
        Ok(())
    }

    fn pop_first(&mut self) {
        while let Some(slot) = self.slots.pop_front() {
            self.head = self.head.wrapping_add(1);
            if let Some((position, _)) = slot {
                self.index.remove(&position);
                return;
            }
        }
    }

    fn clear(&mut self) {
        self.slots.clear();
        self.index.clear();
        self.head = 0;
    }

    fn iter(&self) -> impl Iterator<Item = (IVec3, &Block)> {
        self.slots
            .iter()
            .flatten()
            .map(|(position, block)| (*position, &**block))
    }

    fn take(&mut self) -> Vec<(IVec3, Arc<Block>)> {
        let slots = std::mem::take(&mut self.slots);
        self.clear();
        slots.into_iter().flatten().collect()
    }
}

/// A block or palette with a shared copy of each block, so that buffering and caching a placed
/// block need no copy of it.
struct SharedBlocks<'b> {
    blocks: BlockOrPalette<'b>,
    /// The (first) block.
    first: Arc<Block>,
    /// The palette's other blocks, in order.
    rest: Vec<Arc<Block>>,
}

impl<'b> SharedBlocks<'b> {
    /// Shares `blocks`, reusing `last_shared` for the first block if it is equal (and making it
    /// the new `last_shared` otherwise).
    fn new(blocks: BlockOrPalette<'b>, last_shared: &mut Option<Arc<Block>>) -> Self {
        let (first, rest) = match blocks {
            BlockOrPalette::Block(block) => (block, [].as_slice()),
            BlockOrPalette::Palette(palette) => (palette.first(), palette.rest),
        };
        let first = match last_shared {
            Some(last) if **last == *first => Arc::clone(last),
            _ => Arc::clone(last_shared.insert(Arc::new(first.clone()))),
        };
        Self {
            blocks,
            first,
            rest: rest.iter().map(|block| Arc::new(block.clone())).collect(),
        }
    }
}

type FlushJob = Box<dyn FnOnce() + Send>;

/// Worker threads for multithreaded buffer flushing (GDPC: a `ThreadPoolExecutor`).
struct FlushPool {
    sender: Option<mpsc::Sender<FlushJob>>,
    workers: Vec<JoinHandle<()>>,
    pending: Arc<(Mutex<usize>, Condvar)>,
}

impl FlushPool {
    fn new(worker_count: NonZeroUsize) -> Self {
        let (sender, receiver) = mpsc::channel::<FlushJob>();
        let receiver = Arc::new(Mutex::new(receiver));
        let pending = Arc::new((Mutex::new(0_usize), Condvar::new()));
        let workers = (0..worker_count.get())
            .map(|_| {
                let receiver = Arc::clone(&receiver);
                let pending = Arc::clone(&pending);
                thread::spawn(move || {
                    loop {
                        let job = receiver
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .recv();
                        let Ok(job) = job else { break };
                        if panic::catch_unwind(AssertUnwindSafe(job)).is_err() {
                            log::error!("A buffer flush thread panicked");
                        }
                        let (count, done) = &*pending;
                        let mut count = count.lock().unwrap_or_else(PoisonError::into_inner);
                        // Exact: every running job was counted when submitted.
                        *count = count.saturating_sub(1);
                        drop(count);
                        done.notify_all();
                    }
                })
            })
            .collect();
        Self {
            sender: Some(sender),
            workers,
            pending,
        }
    }

    fn submit(&self, job: FlushJob) {
        let (count, _) = &*self.pending;
        {
            let mut count = count.lock().unwrap_or_else(PoisonError::into_inner);
            // Exact in practice: there cannot be `usize::MAX` jobs in memory at once.
            *count = count.saturating_add(1);
        }
        if let Some(sender) = &self.sender {
            if sender.send(job).is_err() {
                // Every worker has exited; nothing will run the job.
                let mut count = count.lock().unwrap_or_else(PoisonError::into_inner);
                *count = count.saturating_sub(1);
            }
        }
    }

    fn wait(&self, timeout: Option<Duration>) {
        let (count, done) = &*self.pending;
        let guard = count.lock().unwrap_or_else(PoisonError::into_inner);
        match timeout {
            None => drop(
                done.wait_while(guard, |pending| *pending > 0)
                    .unwrap_or_else(PoisonError::into_inner),
            ),
            Some(timeout) => drop(
                done.wait_timeout_while(guard, timeout, |pending| *pending > 0)
                    .unwrap_or_else(PoisonError::into_inner),
            ),
        }
    }
}

impl Drop for FlushPool {
    /// Runs the queued flushes, then stops the workers (GDPC: `shutdown(wait=True)`).
    fn drop(&mut self) {
        self.sender = None;
        for worker in self.workers.drain(..) {
            if worker.join().is_err() {
                log::error!("A buffer flush thread panicked");
            }
        }
    }
}

/// How [`Editor::flush_buffer`] sends buffered blocks to the server. GDRC addition.
///
/// The GDMC HTTP interface spends about 20 µs of server time per `PUT /blocks` entry, so for
/// large builds the flush method matters far more than anything on the client. Measured against
/// a local Minecraft 1.21.11 server:
///
/// | | mixed scene, 30k blocks | solid 64×24×64 cuboid, 98k blocks |
/// | --- | ---: | ---: |
/// | `Blocks` | 966 ms | 2.1 s |
/// | `Structure` | 75 ms (49 ms without block updates) | 146 ms (88 ms) |
/// | `Fill` | 343 ms (326 ms) | 80 ms (12 ms) |
/// | `Auto` | 77 ms (49 ms) | about as `Fill` |
///
/// All four produced the same world in that test. The bulk methods report no per-block results:
/// the server's errors are logged per request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FlushMethod {
    /// One `PUT /blocks` request listing every block, like GDPC. Buffered blocks always get
    /// block updates (GDPC quirk), and the server reports a result per block.
    Blocks,
    /// One `POST /structure` request with the buffer as a structure file (palette plus block
    /// list). Honors [`Editor::do_block_updates`]. Blocks with block entity data
    /// ([`Block::data`]) are sent with `PUT /blocks` after it. Unlike `PUT /blocks`, the server
    /// does not "finish" multi-part blocks: place both halves of doors and beds yourself.
    Structure,
    /// One `POST /commands` request with `fill` commands, one per box of equal blocks (greedy
    /// merged, at most 32 768 blocks each). Without [`Editor::do_block_updates`] it uses the
    /// `strict` mode (Minecraft 1.21.5+); with [`Editor::spawn_drops`], `destroy`. `fill` only
    /// works in loaded chunks: boxes whose command fails are then placed as with `Structure`.
    Fill,
    /// [`Fill`](Self::Fill) for boxes of equal blocks of at least 64 blocks, and
    /// [`Structure`](Self::Structure) for the rest. The default (GDRC divergence: GDPC always
    /// flushes as [`Blocks`](Self::Blocks)). On a server whose interface does not report its
    /// data version, the editor flushes as `Blocks` instead.
    #[default]
    Auto,
}

/// How a `replace` filter reads the blocks it would overwrite. GDRC addition.
///
/// With `replace`, a placement only overwrites blocks with one of the given IDs, so the editor
/// first reads the block at each position: from the block cache, the buffer, or a cached world
/// slice if they have it, else from the server. Reading one block per request is slow: for a 16³
/// cube, 4096 requests (about 1.5 s against a real server).
///
/// Writing a hand-made loop of single [`Editor::place_block`] calls always reads per block: use
/// [`Editor::place_blocks`] (or a `geometry::place_*` function) instead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReplaceReads {
    /// One request per block, when it is placed, like GDPC.
    PerBlock,
    /// The default (GDRC divergence). Multi-block placements ([`Editor::place_blocks`], every
    /// `geometry::place_*` function, [`Model::build`](crate::model::Model::build)) read the
    /// blocks the cache, buffer and world slice don't have before placing, one request per
    /// 16×16×16 section they touch.
    ///
    /// The result is the same as with `PerBlock`, except that blocks other programs or players
    /// change while the call runs are not seen: the reads are a snapshot taken at the start of
    /// the call. The call's own placements are seen as before. If a read fails, the call fails
    /// before placing anything. Blocks read this way (IDs only) are not added to the block cache.
    #[default]
    Batched,
}

/// The edge of the cubes [`ReplaceReads::Batched`] reads with one request: a chunk section.
const REPLACE_READ_CELL: i32 = 16;

/// Smallest box [`FlushMethod::Auto`] sends as a `fill` command. Measured on a mixed scene
/// (terrain, a house, a dome, a tower; 30k blocks): 16 was 1.6x slower than 64, and 64 to 256
/// were equal within noise.
const AUTO_FILL_MIN_VOLUME: i32 = 64;

/// Places `blocks` with `method` and logs the ones the server rejected. `data_version` is needed
/// for [`FlushMethod::Structure`].
fn flush_blocks<'b>(
    client: &Client,
    dimension: Option<&str>,
    updates: &BlockUpdates,
    method: FlushMethod,
    data_version: Option<i32>,
    blocks: impl IntoIterator<Item = (IVec3, &'b Block)>,
) -> Result<(), InterfaceError> {
    let mode = match updates {
        BlockUpdates::Flags {
            spawn_drops: true, ..
        } => " destroy",
        BlockUpdates::Flags {
            do_block_updates: false,
            ..
        } => " strict",
        BlockUpdates::Flags { .. } | BlockUpdates::Custom(_) => "",
    };
    match (method, data_version) {
        (FlushMethod::Fill | FlushMethod::Auto, Some(data_version)) => {
            let min_volume = if method == FlushMethod::Fill {
                1
            } else {
                AUTO_FILL_MIN_VOLUME
            };
            let blocks: Vec<_> = blocks.into_iter().collect();
            let (commands, mut rest) = bulk::split_fill(&blocks, mode, min_volume)?;
            if !commands.is_empty() {
                let script = commands
                    .iter()
                    .map(|fill| fill.command.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let results = client.run_command(&script, dimension)?;
                // `fill` fails in unloaded chunks (and on other errors, or when the area
                // already holds the block): place those boxes with the structure instead, which
                // loads its chunks.
                for (index, fill) in commands.iter().enumerate() {
                    if !results.get(index).is_some_and(|result| result.success) {
                        rest.extend(fill.placements());
                    }
                }
            }
            flush_blocks(
                client,
                dimension,
                updates,
                FlushMethod::Structure,
                Some(data_version),
                rest,
            )
        }
        (FlushMethod::Structure, Some(data_version)) => {
            let batch = bulk::structure_batch(blocks, data_version)?;
            if let Some(structure) = &batch.structure {
                let options = StructurePlacement {
                    dimension,
                    updates: updates.clone(),
                    ..StructurePlacement::default()
                };
                let response =
                    client.place_structure(&structure.nbt, structure.origin, &options)?;
                if let Some(message) = response.get("message") {
                    log::error!(
                        "Server returned error upon placing buffered structure:\n  {message}"
                    );
                }
            }
            if !batch.leftovers.is_empty() {
                flush_blocks_individually(client, dimension, updates, batch.leftovers)?;
            }
            Ok(())
        }
        _ => flush_blocks_individually(client, dimension, updates, blocks),
    }
}

/// Places `blocks` with `PUT /blocks` and logs the ones the server rejected.
fn flush_blocks_individually<'b>(
    client: &Client,
    dimension: Option<&str>,
    updates: &BlockUpdates,
    blocks: impl IntoIterator<Item = (IVec3, &'b Block)>,
) -> Result<(), InterfaceError> {
    for result in client.place_blocks(blocks, dimension, updates)? {
        if let Err(message) = result {
            log::error!("Server returned error upon placing buffered block:\n  {message}");
        }
    }
    Ok(())
}

/// Runs `commands` as one request and logs the ones that failed.
fn flush_commands(
    client: &Client,
    dimension: Option<&str>,
    commands: &[String],
) -> Result<(), InterfaceError> {
    for result in client.run_command(&commands.join("\n"), dimension)? {
        if !result.success {
            log::error!(
                "Server returned error upon running buffered command:\n  {}",
                result.message.as_deref().unwrap_or("None")
            );
        }
    }
    Ok(())
}

/// [`Editor`] settings (GDPC: the `Editor` constructor's keyword arguments).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorOptions {
    /// The local coordinate system; see [`Editor::transform`].
    pub transform: Transform,
    /// See [`Editor::dimension`].
    pub dimension: Option<String>,
    /// See [`Editor::buffering`].
    pub buffering: bool,
    /// See [`Editor::buffer_limit`].
    pub buffer_limit: usize,
    /// See [`Editor::caching`].
    pub caching: bool,
    /// See [`Editor::cache_limit`].
    pub cache_limit: usize,
    /// See [`Editor::multithreading`].
    pub multithreading: bool,
    /// See [`Editor::multithreading_workers`]. GDPC raises `ValueError` for 0; here 0 is not
    /// representable.
    pub multithreading_workers: NonZeroUsize,
    /// See [`Editor::retries`].
    pub retries: u32,
    /// See [`Editor::timeout`].
    pub timeout: Option<Duration>,
    /// See [`Editor::host`].
    pub host: String,
    /// See [`Editor::flush_method`]. GDRC addition.
    pub flush_method: FlushMethod,
    /// See [`Editor::replace_reads`]. GDRC addition.
    pub replace_reads: ReplaceReads,
}

impl Default for EditorOptions {
    /// GDPC's defaults: identity transform, no dimension, no buffering (limit 1024), no caching
    /// (limit 8192), no multithreading (1 worker), 4 retries, no timeout, [`DEFAULT_HOST`].
    fn default() -> Self {
        Self {
            transform: Transform::default(),
            dimension: None,
            buffering: false,
            buffer_limit: 1024,
            caching: false,
            cache_limit: 8192,
            multithreading: false,
            multithreading_workers: NonZeroUsize::MIN,
            retries: 4,
            timeout: None,
            host: DEFAULT_HOST.to_owned(),
            flush_method: FlushMethod::Auto,
            replace_reads: ReplaceReads::Batched,
        }
    }
}

/// Whether placed blocks get block updates and whether overwritten blocks drop items.
#[derive(Debug, Clone, Copy)]
struct UpdateFlags {
    do_block_updates: bool,
    spawn_drops: bool,
}

type PalettePicker = Box<dyn for<'p> FnMut(Palette<'p>) -> &'p Block + Send>;

/// High-level interaction with the Minecraft world through the GDMC HTTP interface.
///
/// Holds settings, a block buffer, a block cache, a cached [`WorldSlice`], and a [`Transform`]
/// that defines a local coordinate system. Dropping the editor flushes the buffer and waits for
/// pending multithreaded flushes; errors are then logged, not returned.
pub struct Editor {
    client: Client,
    transform: Transform,
    dimension: Option<String>,
    buffering: bool,
    buffer_limit: usize,
    buffer: OrderedBlocks,
    command_buffer: Vec<String>,
    caching: bool,
    cache: OrderedBlocks,
    cache_limit: usize,
    multithreading_workers: NonZeroUsize,
    flush_pool: Option<FlushPool>,
    updates: UpdateFlags,
    buffer_do_block_updates: bool,
    /// The cached world slice and its decay grid: both or neither.
    world_slice: Option<CachedWorldSlice>,
    palette_picker: PalettePicker,
    flush_method: FlushMethod,
    /// The server's data version, fetched on the first bulk flush.
    data_version: DataVersion,
    /// The build area command the server accepts, detected on first use.
    build_area_command: Option<BuildAreaCommand>,
    /// The shared copy of the last placed (first) block, reused while equal blocks are placed:
    /// saves an allocation per call, and lets bulk flushes recognize repeated blocks by pointer.
    last_shared: Option<Arc<Block>>,
    replace_reads: ReplaceReads,
    /// During a batched `replace` placement: the IDs read for it, by position. Positions the
    /// call places are removed, so later visits read them again.
    replace_snapshot: Option<PositionMap<Arc<str>>>,
}

/// The default palette picker: uniform, like GDPC's `random.choice`.
#[expect(
    clippy::disallowed_methods,
    reason = "the one sanctioned source of randomness; replaceable via Editor::set_palette_picker"
)]
fn random_pick(palette: Palette<'_>) -> &Block {
    palette
        .get(rand::random_range(0..palette.len().get()))
        .unwrap_or_else(|| palette.first())
}

/// The server's data version, which bulk flushes need for structure files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DataVersion {
    /// Not asked yet.
    Unknown,
    Known(i32),
    /// The server did not report it: bulk flushes fall back to `PUT /blocks`.
    Unavailable,
}

/// The in-game command that sets the build area, which GDMC HTTP Interface 1.8 renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuildAreaCommand {
    /// `buildarea set`: GDMC HTTP Interface 1.8 and later.
    Set,
    /// `setbuildarea`: interfaces before 1.8 (gdpc always sends it).
    Legacy,
}

impl BuildAreaCommand {
    /// The command for interface `version` (`OPTIONS /`'s `interfaceVersion`, such as
    /// `"1.8.4-1.21.11"`). Interfaces that report no version predate 1.8; a version that does
    /// not start with `major.minor` gets the current command.
    fn for_interface_version(version: Option<&str>) -> Self {
        let Some(version) = version else {
            return Self::Legacy;
        };
        let mut numbers = version.split(['.', '-']).map(str::parse::<u32>);
        match (numbers.next(), numbers.next()) {
            (Some(Ok(major)), Some(Ok(minor))) if (major, minor) < (1, 8) => Self::Legacy,
            _ => Self::Set,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Set => "buildarea set",
            Self::Legacy => "setbuildarea",
        }
    }
}

/// A cached world slice with, for each of its blocks, whether it is outdated.
struct CachedWorldSlice {
    /// Shared: see [`Editor::set_world_slice`] and [`Editor::world_slice_shared`].
    slice: Arc<WorldSlice>,
    /// Indexed `[x, y, z]` from the slice's bounding box offset; the shape of its bounding box.
    decay: Array3<bool>,
}

impl fmt::Debug for Editor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Editor")
            .field("client", &self.client)
            .field("transform", &self.transform)
            .field("dimension", &self.dimension)
            .field("buffering", &self.buffering)
            .field("buffered_blocks", &self.buffer.len())
            .field("caching", &self.caching)
            .field("cached_blocks", &self.cache.len())
            .field("multithreading", &self.multithreading())
            .field("world_slice", &self.world_slice().map(WorldSlice::rect))
            .finish_non_exhaustive()
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self::new(EditorOptions::default())
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if let Err(error) = self.flush_buffer() {
            log::error!("Failed to flush the block buffer of a dropped editor: {error}");
        }
        self.await_buffer_flushes(None);
    }
}

impl Editor {
    /// Creates an editor with the given settings. Palette blocks are sampled uniformly at random.
    #[must_use]
    pub fn new(options: EditorOptions) -> Self {
        let client = Client::new(options.host)
            .with_retries(options.retries)
            .with_timeout(options.timeout);
        let mut editor = Self {
            client,
            transform: options.transform,
            dimension: options.dimension,
            buffering: options.buffering,
            buffer_limit: options.buffer_limit,
            buffer: OrderedBlocks::default(),
            command_buffer: Vec::new(),
            caching: options.caching,
            cache: OrderedBlocks::default(),
            cache_limit: options.cache_limit,
            multithreading_workers: options.multithreading_workers,
            flush_pool: None,
            updates: UpdateFlags {
                do_block_updates: true,
                spawn_drops: false,
            },
            buffer_do_block_updates: true,
            world_slice: None,
            palette_picker: Box::new(random_pick),
            last_shared: None,
            flush_method: options.flush_method,
            data_version: DataVersion::Unknown,
            build_area_command: None,
            replace_reads: options.replace_reads,
            replace_snapshot: None,
        };
        editor.set_multithreading(options.multithreading);
        editor
    }

    /// Replaces how blocks are picked from a palette: `picker(palette)` returns one of its
    /// blocks. GDRC addition (GDPC always uses `random.choice`), for deterministic placement.
    pub fn set_palette_picker(
        &mut self,
        picker: impl for<'p> FnMut(Palette<'p>) -> &'p Block + Send + 'static,
    ) {
        self.palette_picker = Box::new(picker);
    }

    /// The local coordinate system: most methods without `_global` interpret positions relative
    /// to it, and orient blocks from its point of view.
    #[must_use]
    pub const fn transform(&self) -> &Transform {
        &self.transform
    }

    /// Mutable access to [`transform`](Self::transform).
    pub const fn transform_mut(&mut self) -> &mut Transform {
        &mut self.transform
    }

    /// Sets [`transform`](Self::transform); a vector is taken as a translation.
    pub fn set_transform(&mut self, transform: impl Into<Transform>) {
        self.transform = transform.into();
    }

    /// Runs `f` with `transform` pushed onto [`transform`](Self::transform), then restores the
    /// original transform (GDPC: the `pushTransform` context manager). Pass
    /// `Transform::default()` to only restore. The transform is not restored if `f` panics.
    ///
    /// # Errors
    ///
    /// Returns an error, without running `f`, if pushing the transform fails (see
    /// [`Transform::push`]).
    pub fn push_transform<R>(
        &mut self,
        transform: impl Into<Transform>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> Result<R, OverflowError> {
        let original = self.transform;
        self.transform.push(&transform.into())?;
        let result = f(self);
        self.transform = original;
        Ok(result)
    }

    /// The dimension this editor works in; `None` means the interface's default (the overworld).
    #[must_use]
    pub fn dimension(&self) -> Option<&str> {
        self.dimension.as_deref()
    }

    /// Sets [`dimension`](Self::dimension). A change flushes the buffer and clears the block cache
    /// and the cached world slice; the transform is not adjusted.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing fails; nothing is changed then.
    pub fn set_dimension(&mut self, dimension: Option<&str>) -> Result<(), InterfaceError> {
        if dimension != self.dimension.as_deref() {
            self.flush_buffer()?;
            self.cache.clear();
            self.world_slice = None;
        }
        self.dimension = dimension.map(str::to_owned);
        Ok(())
    }

    /// Whether block placements are buffered and sent together once
    /// [`buffer_limit`](Self::buffer_limit) blocks are buffered. Block lookups see buffered
    /// blocks.
    #[must_use]
    pub const fn buffering(&self) -> bool {
        self.buffering
    }

    /// Sets [`buffering`](Self::buffering); turning it off flushes the buffer.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing fails; nothing is changed then.
    pub fn set_buffering(&mut self, buffering: bool) -> Result<(), InterfaceError> {
        if self.buffering && !buffering {
            self.flush_buffer()?;
        }
        self.buffering = buffering;
        Ok(())
    }

    /// The block buffer size.
    #[must_use]
    pub const fn buffer_limit(&self) -> usize {
        self.buffer_limit
    }

    /// Sets [`buffer_limit`](Self::buffer_limit), flushing if the buffer is that full already.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing fails; the limit is changed anyway.
    pub fn set_buffer_limit(&mut self, buffer_limit: usize) -> Result<(), InterfaceError> {
        self.buffer_limit = buffer_limit;
        if self.buffer.len() >= self.buffer_limit {
            self.flush_buffer()?;
        }
        Ok(())
    }

    /// Whether the last [`cache_limit`](Self::cache_limit) placed and retrieved blocks are
    /// cached, so lookups at those positions need no request. The buffer takes precedence.
    #[must_use]
    pub const fn caching(&self) -> bool {
        self.caching
    }

    /// Sets [`caching`](Self::caching).
    pub const fn set_caching(&mut self, caching: bool) {
        self.caching = caching;
    }

    /// The block cache size; 0 means unlimited. The cache evicts the least recently *written*
    /// position (see `PORTING.md`).
    #[must_use]
    pub const fn cache_limit(&self) -> usize {
        self.cache_limit
    }

    /// Sets [`cache_limit`](Self::cache_limit), evicting the oldest entries if needed.
    pub fn set_cache_limit(&mut self, cache_limit: usize) {
        self.cache_limit = cache_limit;
        self.evict_cache();
    }

    /// Whether buffer flushes run on worker threads.
    #[must_use]
    pub const fn multithreading(&self) -> bool {
        self.flush_pool.is_some()
    }

    /// Sets [`multithreading`](Self::multithreading). Turning it off waits for pending flushes.
    pub fn set_multithreading(&mut self, multithreading: bool) {
        if multithreading && self.flush_pool.is_none() {
            self.flush_pool = Some(FlushPool::new(self.multithreading_workers));
            if self.multithreading_workers > NonZeroUsize::MIN {
                log::warn!(
                    "Multithreading with more than one worker thread.\n\
                     An editor has been set to use multithreaded buffer flushing with more than one\n\
                     worker thread.\n\
                     The editor can no longer guarantee that blocks will be placed in the same order\n\
                     as they were sent. If buffering or caching is used, this can also cause the\n\
                     caches to become inconsistent with the actual world.\n\
                     Multithreading with more than one worker thread can speed up block placement on\n\
                     some machines, which can be nice during development, but it is NOT RECOMMENDED\n\
                     for production code."
                );
            }
        } else if !multithreading {
            self.flush_pool = None;
        }
    }

    /// The number of buffer flush worker threads.
    #[must_use]
    pub const fn multithreading_workers(&self) -> NonZeroUsize {
        self.multithreading_workers
    }

    /// Sets [`multithreading_workers`](Self::multithreading_workers), restarting the workers if
    /// multithreading is on.
    pub fn set_multithreading_workers(&mut self, workers: NonZeroUsize) {
        let restart = self.multithreading() && self.multithreading_workers != workers;
        self.multithreading_workers = workers;
        if restart {
            self.set_multithreading(false);
            self.set_multithreading(true);
        }
    }

    /// Whether placed blocks get a block update, as when a player places them.
    ///
    /// Buffered placements always use the value the editor was created with (see `PORTING.md`).
    #[must_use]
    pub const fn do_block_updates(&self) -> bool {
        self.updates.do_block_updates
    }

    /// Sets [`do_block_updates`](Self::do_block_updates); a change flushes the buffer.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing fails; nothing is changed then.
    pub fn set_do_block_updates(&mut self, do_block_updates: bool) -> Result<(), InterfaceError> {
        if self.buffering && do_block_updates != self.updates.do_block_updates {
            self.flush_buffer()?;
        }
        self.updates.do_block_updates = do_block_updates;
        Ok(())
    }

    /// Whether overwritten blocks drop as items (with their inventory).
    #[must_use]
    pub const fn spawn_drops(&self) -> bool {
        self.updates.spawn_drops
    }

    /// Sets [`spawn_drops`](Self::spawn_drops); a change flushes the buffer.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing fails; nothing is changed then.
    pub fn set_spawn_drops(&mut self, spawn_drops: bool) -> Result<(), InterfaceError> {
        if self.buffering && spawn_drops != self.updates.spawn_drops {
            self.flush_buffer()?;
        }
        self.updates.spawn_drops = spawn_drops;
        Ok(())
    }

    /// How buffered blocks are sent to the server; see [`FlushMethod`]. GDRC addition.
    #[must_use]
    pub const fn flush_method(&self) -> FlushMethod {
        self.flush_method
    }

    /// Sets [`flush_method`](Self::flush_method). It applies from the next flush on.
    pub const fn set_flush_method(&mut self, flush_method: FlushMethod) {
        self.flush_method = flush_method;
    }

    /// How `replace` filters read the blocks they would overwrite; see [`ReplaceReads`]. GDRC
    /// addition.
    #[must_use]
    pub const fn replace_reads(&self) -> ReplaceReads {
        self.replace_reads
    }

    /// Sets [`replace_reads`](Self::replace_reads). It applies from the next placement on.
    pub const fn set_replace_reads(&mut self, replace_reads: ReplaceReads) {
        self.replace_reads = replace_reads;
    }

    /// How many times a request that fails to connect is retried.
    #[must_use]
    pub const fn retries(&self) -> u32 {
        self.client.retries()
    }

    /// Sets [`retries`](Self::retries).
    pub fn set_retries(&mut self, retries: u32) {
        self.client = self.client.clone().with_retries(retries);
    }

    /// The timeout for each request.
    #[must_use]
    pub const fn timeout(&self) -> Option<Duration> {
        self.client.timeout()
    }

    /// Sets [`timeout`](Self::timeout).
    pub fn set_timeout(&mut self, timeout: Option<Duration>) {
        self.client = self.client.clone().with_timeout(timeout);
    }

    /// The GDMC HTTP interface address.
    #[must_use]
    pub fn host(&self) -> &str {
        self.client.host()
    }

    /// Sets [`host`](Self::host). A change flushes the buffer, waits for pending flushes, and
    /// clears the block cache and the cached world slice; the transform is not adjusted.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing fails; nothing is changed then.
    pub fn set_host(&mut self, host: impl Into<String>) -> Result<(), InterfaceError> {
        let host = host.into();
        if host != self.client.host() {
            self.flush_buffer()?;
            self.await_buffer_flushes(None);
            self.cache.clear();
            self.world_slice = None;
        }
        self.client = Client::new(host)
            .with_retries(self.client.retries())
            .with_timeout(self.client.timeout());
        Ok(())
    }

    /// The cached world slice (see [`cache_world_slice`](Self::cache_world_slice)).
    #[must_use]
    pub fn world_slice(&self) -> Option<&WorldSlice> {
        self.world_slice.as_ref().map(|cached| &*cached.slice)
    }

    /// A shared handle to the cached world slice, to read it while the editor is borrowed
    /// mutably (for example while placing). GDRC addition.
    ///
    /// The handle keeps the slice as it is now: after
    /// [`update_world_slice`](Self::update_world_slice) or
    /// [`cache_world_slice`](Self::cache_world_slice), the editor uses a new slice and the handle
    /// still has the old one. The editor's own placements are not written into either: it only
    /// marks them outdated ([`world_slice_decay`](Self::world_slice_decay)).
    #[must_use]
    pub fn world_slice_shared(&self) -> Option<Arc<WorldSlice>> {
        self.world_slice
            .as_ref()
            .map(|cached| Arc::clone(&cached.slice))
    }

    /// Makes `slice` the cached world slice (replacing any cached one), for faster block and
    /// biome lookups and `replace` filters: use it when you loaded the slice yourself (for
    /// example with [`load_world_slice`](Self::load_world_slice)) and want the editor to read
    /// it too, without loading it twice. Keep a clone of the `Arc` to read it yourself. GDRC
    /// addition.
    ///
    /// The editor takes the slice as current: none of its blocks are marked outdated. Set it
    /// before placing blocks in its area; blocks this editor placed after the slice was loaded
    /// would otherwise read as they were. Like [`cache_world_slice`](Self::cache_world_slice),
    /// the editor assumes only it changes that part of the world.
    pub fn set_world_slice(&mut self, slice: Arc<WorldSlice>) {
        let size = slice.bounding_box().size;
        let extent = |n: i32| usize::try_from(n).unwrap_or(0);
        let decay = Array3::from_elem((extent(size.x), extent(size.y), extent(size.z)), false);
        self.world_slice = Some(CachedWorldSlice { slice, decay });
    }

    /// Whether each block of the cached world slice is outdated, indexed `[x, y, z]` from the
    /// slice's bounding box offset (so the lowest layer is `y = 0`). `None` without a cached
    /// slice.
    #[must_use]
    pub fn world_slice_decay(&self) -> Option<&Array3<bool>> {
        self.world_slice.as_ref().map(|cached| &cached.decay)
    }

    /// Runs one or more commands (separated by newlines, without the leading `/`).
    ///
    /// With `position`, the command runs at `transform * position` ("~ ~ ~" is that position),
    /// but the transform's rotation and flip do not apply to the command itself. With buffering
    /// on and `sync_with_buffer`, the command is deferred until after the next buffer flush.
    /// Failed commands are logged, not returned.
    ///
    /// # Errors
    ///
    /// Returns an error if applying the transform or the request fails.
    pub fn run_command(
        &mut self,
        command: &str,
        position: Option<IVec3>,
        sync_with_buffer: bool,
    ) -> Result<(), EditorError> {
        let position = position
            .map(|position| self.transform.apply(position))
            .transpose()?;
        Ok(self.run_command_global(command, position, sync_with_buffer)?)
    }

    /// [`run_command`](Self::run_command), ignoring the transform.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails.
    pub fn run_command_global(
        &mut self,
        command: &str,
        position: Option<IVec3>,
        sync_with_buffer: bool,
    ) -> Result<(), InterfaceError> {
        let command = position.map_or_else(
            || command.to_owned(),
            |p| format!("execute positioned {} {} {} run {command}", p.x, p.y, p.z),
        );
        if self.buffering && sync_with_buffer {
            self.command_buffer.push(command);
            return Ok(());
        }
        let results = self
            .client
            .run_command(&command, self.dimension.as_deref())?;
        if let Some(result) = results.first().filter(|result| !result.success) {
            log::error!(
                "Server returned error upon running command:\n  {}",
                result.message.as_deref().unwrap_or("None")
            );
        }
        Ok(())
    }

    /// Returns the build area set with `/buildarea set` (`/setbuildarea` before GDMC HTTP
    /// Interface 1.8), in global coordinates.
    ///
    /// # Errors
    ///
    /// Returns [`InterfaceError::BuildAreaNotSet`] if no build area is set, or another error if
    /// the request fails.
    pub fn get_build_area(&self) -> Result<vector_tools::Box, InterfaceError> {
        self.client.get_build_area()
    }

    /// Sets the build area (in global coordinates) and returns the new one.
    ///
    /// Sends `/buildarea set`, or `/setbuildarea` to GDMC HTTP Interface versions before 1.8
    /// (gdpc always sends `/setbuildarea`); the first call asks the server its version. Sends the
    /// box's exclusive end as the command's inclusive end, so the build area grows by one block
    /// along each axis (GDPC quirk).
    ///
    /// # Errors
    ///
    /// Returns an error if the box's end overflows or a request fails.
    pub fn set_build_area(
        &mut self,
        build_area: &vector_tools::Box,
    ) -> Result<vector_tools::Box, InterfaceError> {
        let (begin, end) = (build_area.offset, build_area.end()?);
        let command = self.build_area_command()?.as_str();
        self.run_command_global(
            &format!(
                "{command} {} {} {} {} {} {}",
                begin.x, begin.y, begin.z, end.x, end.y, end.z
            ),
            None,
            false,
        )?;
        self.get_build_area()
    }

    /// The build area command the server accepts, from its interface version, asked until the
    /// server answers. If it does not answer `OPTIONS /` (other than with a connection error), this
    /// call gets the current command and the next one asks again.
    pub(crate) fn build_area_command(&mut self) -> Result<BuildAreaCommand, InterfaceError> {
        if let Some(command) = self.build_area_command {
            return Ok(command);
        }
        let command = match self.client.get_interface_version() {
            Ok(version) => BuildAreaCommand::for_interface_version(version.as_deref()),
            Err(error @ InterfaceError::Connection { .. }) => return Err(error),
            Err(error) => {
                log::warn!(
                    "The server did not report its interface version ({error}); setting the \
                     build area with /buildarea set"
                );
                return Ok(BuildAreaCommand::Set);
            }
        };
        self.build_area_command = Some(command);
        Ok(command)
    }

    /// Returns the block at local `position`, oriented from the transform's point of view.
    /// Invalid positions give `minecraft:void_air`.
    ///
    /// # Errors
    ///
    /// Returns an error if applying the transform, a needed request, or reading the cached world
    /// slice fails.
    pub fn get_block(&mut self, position: IVec3) -> Result<Block, EditorError> {
        let mut block = self.get_block_global(self.transform.apply(position)?)?;
        let inverse = self.transform.inverted()?;
        // Without rotation or flip, `Block::transform` changes only a "rotation" state
        // (normalizing it, or failing on a non-integer one).
        if inverse.rotation() != Rotation::Zero
            || inverse.flip().any()
            || block.states.get("rotation").is_some()
        {
            block.transform(inverse.rotation(), inverse.flip())?;
        }
        Ok(block)
    }

    /// Returns the block at global `position`, from the cache, the buffer, the cached world slice
    /// (if still valid there) or the interface, in that order.
    ///
    /// # Errors
    ///
    /// Returns an error if a needed request or reading the cached world slice fails.
    pub fn get_block_global(&mut self, position: IVec3) -> Result<Block, EditorError> {
        if self.caching {
            if let Some(block) = self.cache.get(position) {
                return Ok(block.clone());
            }
        }
        if self.buffering {
            if let Some(block) = self.buffer.get(position) {
                return Ok(block.clone());
            }
        }
        let block = match self.valid_world_slice(position)? {
            Some(slice) => slice.get_block_global(position)?,
            None => self
                .client
                .get_blocks(position, None, self.dimension.as_deref(), true, true)?
                .into_iter()
                .next()
                .map(|(_, block)| block)
                .ok_or_else(|| InterfaceError::InvalidResponse("no block returned".to_owned()))?,
        };
        if self.caching {
            self.cache_insert(position, Arc::new(block.clone()))?;
        }
        Ok(block)
    }

    /// Returns the biome at local `position`; invalid positions give an empty string.
    ///
    /// # Errors
    ///
    /// Returns an error if applying the transform, a needed request, or reading the cached world
    /// slice fails.
    pub fn get_biome(&self, position: IVec3) -> Result<String, EditorError> {
        self.get_biome_global(self.transform.apply(position)?)
    }

    /// Returns the biome at global `position`, from the cached world slice (if still valid there)
    /// or the interface.
    ///
    /// # Errors
    ///
    /// Returns an error if a needed request or reading the cached world slice fails.
    pub fn get_biome_global(&self, position: IVec3) -> Result<String, EditorError> {
        if let Some(slice) = self.valid_world_slice(position)? {
            return Ok(slice.get_biome_global(position)?);
        }
        Ok(self
            .client
            .get_biomes(position, None, self.dimension.as_deref())?
            .into_iter()
            .next()
            .map(|(_, biome)| biome)
            .ok_or_else(|| InterfaceError::InvalidResponse("no biome returned".to_owned()))?)
    }

    /// Places `block` (oriented from the transform's point of view) at local `position`.
    ///
    /// With `replace`, only replaces blocks with one of those IDs. "Nothing" blocks (no ID) are
    /// skipped. Returns whether the placement succeeded; server-side failures are logged.
    ///
    /// # Errors
    ///
    /// Returns an error if applying the transform or a request fails, if `block` is an empty
    /// palette, or if `position` is in a cached world slice's columns but above its height (GDPC
    /// quirk: `IndexError`, after the block was placed).
    pub fn place_block<'b>(
        &mut self,
        position: IVec3,
        block: impl Into<BlockOrPalette<'b>>,
        replace: Option<&[&str]>,
    ) -> Result<bool, EditorError> {
        let blocks = block.into().transformed(&self.transform)?;
        let position = self.transform.apply(position)?;
        let blocks = SharedBlocks::new(blocks.borrowed(), &mut self.last_shared);
        self.place_single_block_global(position, &blocks, replace)
    }

    /// Places `block` at each local position, buffering while doing so. Palette blocks are
    /// picked per position. Returns whether every placement succeeded.
    ///
    /// # Errors
    ///
    /// See [`place_block`](Self::place_block); buffering then stays on (GDPC quirk).
    pub fn place_blocks<'b>(
        &mut self,
        positions: impl IntoIterator<Item = IVec3>,
        block: impl Into<BlockOrPalette<'b>>,
        replace: Option<&[&str]>,
    ) -> Result<bool, EditorError> {
        let transform = self.transform;
        let blocks = block.into().transformed(&transform)?;
        self.place_fallible_blocks_global(
            positions
                .into_iter()
                .map(|position| transform.apply(position).map_err(EditorError::from)),
            blocks.borrowed(),
            replace,
        )
    }

    /// [`place_block`](Self::place_block), ignoring the transform.
    ///
    /// # Errors
    ///
    /// See [`place_block`](Self::place_block).
    pub fn place_block_global<'b>(
        &mut self,
        position: IVec3,
        block: impl Into<BlockOrPalette<'b>>,
        replace: Option<&[&str]>,
    ) -> Result<bool, EditorError> {
        let blocks = SharedBlocks::new(block.into(), &mut self.last_shared);
        self.place_single_block_global(position, &blocks, replace)
    }

    /// [`place_blocks`](Self::place_blocks), ignoring the transform.
    ///
    /// # Errors
    ///
    /// See [`place_block`](Self::place_block); buffering then stays on (GDPC quirk).
    pub fn place_blocks_global<'b>(
        &mut self,
        positions: impl IntoIterator<Item = IVec3>,
        block: impl Into<BlockOrPalette<'b>>,
        replace: Option<&[&str]>,
    ) -> Result<bool, EditorError> {
        self.place_fallible_blocks_global(positions.into_iter().map(Ok), block.into(), replace)
    }

    /// [`place_blocks_global`](Self::place_blocks_global) for positions that may have failed to
    /// compute; the first failure stops the placement.
    fn place_fallible_blocks_global(
        &mut self,
        positions: impl IntoIterator<Item = Result<IVec3, EditorError>>,
        block: BlockOrPalette<'_>,
        replace: Option<&[&str]>,
    ) -> Result<bool, EditorError> {
        let old_buffering = self.buffering;
        self.set_buffering(true)?;
        let block = SharedBlocks::new(block, &mut self.last_shared);
        let mut success = true;
        if replace.is_some() && self.replace_reads == ReplaceReads::Batched {
            // The positions up to the first that fails: those are placed, then the call fails.
            let mut collected = Vec::new();
            let mut failure = None;
            for position in positions {
                match position {
                    Ok(position) => collected.push(position),
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            self.with_replace_snapshot(&collected, |editor| {
                for &position in &collected {
                    success &= editor.place_single_block_global(position, &block, replace)?;
                }
                Ok::<_, EditorError>(())
            })?;
            if let Some(error) = failure {
                return Err(error);
            }
        } else {
            for position in positions {
                success &= self.place_single_block_global(position?, &block, replace)?;
            }
        }
        self.set_buffering(old_buffering)?;
        Ok(success)
    }

    /// Runs `f` with the blocks at `positions` read for a `replace` filter in a few requests
    /// ([`ReplaceReads::Batched`]), then drops what was read. Inside an outer call, uses its
    /// reads.
    pub(crate) fn with_replace_snapshot<R, E: From<EditorError>>(
        &mut self,
        positions: &[IVec3],
        f: impl FnOnce(&mut Self) -> Result<R, E>,
    ) -> Result<R, E> {
        if self.replace_snapshot.is_some() {
            return f(self);
        }
        self.replace_snapshot = self.read_for_replace(positions).map_err(E::from)?;
        let result = f(self);
        self.replace_snapshot = None;
        result
    }

    /// The IDs at the `positions` the cache, buffer and world slice can't answer, read with one
    /// `GET /blocks` per 16³ section they touch (the box around them in it). `None` if fewer than
    /// two need reading: one read is one request either way.
    fn read_for_replace(
        &self,
        positions: &[IVec3],
    ) -> Result<Option<PositionMap<Arc<str>>>, EditorError> {
        let mut seen = PositionSet::default();
        // Per section: the smallest and largest corner of the positions to read in it.
        let mut boxes: PositionMap<(IVec3, IVec3)> = PositionMap::default();
        let mut needed = 0_usize;
        for &position in positions {
            if !seen.insert(position) || self.answers_locally(position)? {
                continue;
            }
            needed = needed.saturating_add(1);
            let section = IVec3::new(
                position.x.div_euclid(REPLACE_READ_CELL),
                position.y.div_euclid(REPLACE_READ_CELL),
                position.z.div_euclid(REPLACE_READ_CELL),
            );
            boxes
                .entry(section)
                .and_modify(|(min, max)| {
                    *min = min.min(position);
                    *max = max.max(position);
                })
                .or_insert((position, position));
        }
        if needed < 2 {
            return Ok(None);
        }
        let mut boxes: Vec<(IVec3, (IVec3, IVec3))> = boxes.into_iter().collect();
        boxes.sort_unstable_by_key(|(section, _)| section.to_array());
        let mut ids = PositionMap::default();
        ids.reserve(needed);
        for (_, (min, max)) in boxes {
            let size = max.try_sub(min)?.try_add(IVec3::ONE)?;
            let blocks =
                self.client
                    .get_blocks(min, Some(size), self.dimension.as_deref(), false, false)?;
            for (position, block) in blocks {
                if let Some(id) = block.id {
                    ids.insert(position, id);
                }
            }
        }
        Ok(Some(ids))
    }

    /// Whether [`get_block_global`](Self::get_block_global) answers `position` without a
    /// request: from the block cache, the buffer or a valid world slice.
    fn answers_locally(&self, position: IVec3) -> Result<bool, OverflowError> {
        Ok((self.caching && self.cache.get(position).is_some())
            || (self.buffering && self.buffer.get(position).is_some())
            || self.valid_world_slice(position)?.is_some())
    }

    /// The ID at `position` for a `replace` filter: from a batched read if there is one for it
    /// and nothing nearer answers, else as [`get_block_global`](Self::get_block_global) reads it.
    fn id_for_replace(&mut self, position: IVec3) -> Result<Option<Arc<str>>, EditorError> {
        if let Some(ids) = &self.replace_snapshot
            && let Some(id) = ids.get(&position)
            && !self.answers_locally(position)?
        {
            return Ok(Some(Arc::clone(id)));
        }
        Ok(self.get_block_global(position)?.id)
    }

    fn place_single_block_global(
        &mut self,
        position: IVec3,
        block: &SharedBlocks<'_>,
        replace: Option<&[&str]>,
    ) -> Result<bool, EditorError> {
        if let Some(replace) = replace {
            let current = self.id_for_replace(position)?;
            if !current.as_deref().is_some_and(|id| replace.contains(&id)) {
                return Ok(true);
            }
        }
        let block = self.pick(block);
        if block.is_nothing() {
            return Ok(true);
        }

        if self.buffering {
            if self.buffer.len() >= self.buffer_limit {
                self.flush_buffer()?;
            }
            self.buffer.presize(self.buffer_limit);
            self.buffer.insert_last(position, Arc::clone(&block))?;
        } else {
            let results = self.client.place_blocks(
                [(position, &*block)],
                self.dimension.as_deref(),
                &BlockUpdates::Flags {
                    do_block_updates: self.updates.do_block_updates,
                    spawn_drops: self.updates.spawn_drops,
                },
            )?;
            if let Some(Err(message)) = results.first() {
                log::error!("Server returned error upon placing block:\n  {message}");
                return Ok(false);
            }
        }

        if self.caching {
            self.cache_insert(position, block)?;
        }
        self.mark_decayed(position)?;
        // A later visit in the same call reads the block placed here, as without batching.
        if let Some(ids) = &mut self.replace_snapshot {
            ids.remove(&position);
        }
        Ok(true)
    }

    /// Sends the buffered blocks, then the buffered commands. With multithreading, this happens
    /// on a worker thread (see [`await_buffer_flushes`](Self::await_buffer_flushes)), and errors
    /// are logged instead of returned.
    ///
    /// Buffered blocks always get the block-update setting the editor was created with (GDPC
    /// quirk).
    ///
    /// # Errors
    ///
    /// Returns an error if a request fails; the unsent part of the buffer is kept.
    pub fn flush_buffer(&mut self) -> Result<(), InterfaceError> {
        if self.flush_method != FlushMethod::Blocks
            && self.data_version == DataVersion::Unknown
            && !self.buffer.is_empty()
        {
            match self.client.get_data_version() {
                Ok(version) => self.data_version = DataVersion::Known(version),
                Err(error @ InterfaceError::Connection { .. }) => return Err(error),
                Err(error) => {
                    log::warn!(
                        "The server did not report its data version ({error}); flushing blocks \
                         one by one (FlushMethod::Blocks)"
                    );
                    self.data_version = DataVersion::Unavailable;
                }
            }
        }
        let data_version = match self.data_version {
            DataVersion::Known(version) => Some(version),
            DataVersion::Unknown | DataVersion::Unavailable => None,
        };
        let method = if data_version.is_some() {
            self.flush_method
        } else {
            FlushMethod::Blocks
        };
        let updates = BlockUpdates::Flags {
            // The GDPC quirk applies only to GDPC's flush method.
            do_block_updates: if method == FlushMethod::Blocks {
                self.buffer_do_block_updates
            } else {
                self.updates.do_block_updates
            },
            spawn_drops: self.updates.spawn_drops,
        };
        if let Some(pool) = &self.flush_pool {
            let blocks = self.buffer.take();
            let commands = std::mem::take(&mut self.command_buffer);
            let client = self.client.clone();
            let dimension = self.dimension.clone();
            pool.submit(Box::new(move || {
                let dimension = dimension.as_deref();
                let result = (|| {
                    if !blocks.is_empty() {
                        flush_blocks(
                            &client,
                            dimension,
                            &updates,
                            method,
                            data_version,
                            blocks.iter().map(|(p, b)| (*p, &**b)),
                        )?;
                    }
                    if !commands.is_empty() {
                        flush_commands(&client, dimension, &commands)?;
                    }
                    Ok::<_, InterfaceError>(())
                })();
                if let Err(error) = result {
                    log::error!("Multithreaded buffer flush failed: {error}");
                }
            }));
            return Ok(());
        }
        let dimension = self.dimension.as_deref();
        if !self.buffer.is_empty() {
            flush_blocks(
                &self.client,
                dimension,
                &updates,
                method,
                data_version,
                self.buffer.iter(),
            )?;
            self.buffer.clear();
        }
        if !self.command_buffer.is_empty() {
            flush_commands(&self.client, dimension, &self.command_buffer)?;
            self.command_buffer.clear();
        }
        Ok(())
    }

    /// Waits for pending multithreaded buffer flushes, for at most `timeout` if given.
    pub fn await_buffer_flushes(&self, timeout: Option<Duration>) {
        if let Some(pool) = &self.flush_pool {
            pool.wait(timeout);
        }
    }

    /// Loads the world slice of `rect` (global coordinates), or of the build area's rect if
    /// `None`, with `heightmap_types` (default: all). The slice is not cached; see
    /// [`cache_world_slice`](Self::cache_world_slice).
    ///
    /// # Errors
    ///
    /// Returns an error if a request fails or the chunk data is malformed.
    pub fn load_world_slice(
        &self,
        rect: Option<Rect>,
        heightmap_types: Option<&[&str]>,
    ) -> Result<WorldSlice, EditorError> {
        let rect = match rect {
            Some(rect) => rect,
            None => self.get_build_area()?.to_rect(),
        };
        Ok(WorldSlice::new(
            &self.client,
            rect,
            self.dimension.as_deref(),
            heightmap_types,
        )?)
    }

    /// [`load_world_slice`](Self::load_world_slice), then caches the slice (replacing any cached
    /// one) for faster block and biome lookups (GDPC: `loadWorldSlice(cache=True)`).
    ///
    /// The editor assumes only it changes that part of the world; call
    /// [`update_world_slice`](Self::update_world_slice) after other changes.
    ///
    /// # Errors
    ///
    /// Returns an error if a request fails or the chunk data is malformed.
    pub fn cache_world_slice(
        &mut self,
        rect: Option<Rect>,
        heightmap_types: Option<&[&str]>,
    ) -> Result<&WorldSlice, EditorError> {
        let slice = self.load_world_slice(rect, heightmap_types)?;
        self.set_world_slice(Arc::new(slice));
        self.world_slice().ok_or(EditorError::NoWorldSliceCached)
    }

    /// Reloads the cached world slice, for the same rect and heightmaps.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError::NoWorldSliceCached`] if no slice is cached, or another error if
    /// loading fails.
    pub fn update_world_slice(&mut self) -> Result<&WorldSlice, EditorError> {
        let slice = self.world_slice().ok_or(EditorError::NoWorldSliceCached)?;
        let rect = slice.rect();
        let names: Vec<String> = slice
            .heightmaps()
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        self.cache_world_slice(Some(rect), Some(&names))
    }

    /// Returns the Minecraft version.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails.
    pub fn get_minecraft_version(&self) -> Result<String, InterfaceError> {
        self.client.get_version()
    }

    /// Checks that the interface can be reached, without retries.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails.
    pub fn check_connection(&self) -> Result<(), InterfaceError> {
        self.client.clone().with_retries(0).get_version().map(drop)
    }

    /// GDPC: `random.choice` for palettes.
    fn pick(&mut self, blocks: &SharedBlocks<'_>) -> Arc<Block> {
        let palette = match blocks.blocks {
            BlockOrPalette::Block(_) => return Arc::clone(&blocks.first),
            BlockOrPalette::Palette(palette) => palette,
        };
        let picked = (self.palette_picker)(palette);
        if std::ptr::eq(picked, palette.first()) {
            return Arc::clone(&blocks.first);
        }
        palette
            .rest
            .iter()
            .position(|block| std::ptr::eq(block, picked))
            .and_then(|index| blocks.rest.get(index))
            .map_or_else(|| Arc::new(picked.clone()), Arc::clone)
    }

    fn cache_insert(&mut self, position: IVec3, block: Arc<Block>) -> Result<(), OverflowError> {
        self.cache.presize(self.cache_limit);
        self.cache.insert_last(position, block)?;
        self.evict_cache();
        Ok(())
    }

    fn evict_cache(&mut self) {
        if self.cache_limit > 0 {
            while self.cache.len() > self.cache_limit {
                self.cache.pop_first();
            }
        }
    }

    /// The cached world slice, if it covers `position` and the block there is not outdated.
    fn valid_world_slice(&self, position: IVec3) -> Result<Option<&WorldSlice>, OverflowError> {
        let Some(CachedWorldSlice { slice, decay }) = &self.world_slice else {
            return Ok(None);
        };
        let bounds = slice.bounding_box();
        if !bounds.contains(position) {
            return Ok(None);
        }
        let local = position.try_sub(bounds.offset)?;
        let index = |n: i32| usize::try_from(n).or_overflow();
        let decayed = decay
            .get([index(local.x)?, index(local.y)?, index(local.z)?])
            .copied()
            .unwrap_or(true);
        Ok((!decayed).then_some(slice))
    }

    /// Marks `position` outdated in the cached world slice. Like GDPC, only checks the columns:
    /// below the slice, y wraps around numpy-style; above it, this fails.
    fn mark_decayed(&mut self, position: IVec3) -> Result<(), EditorError> {
        let Some(CachedWorldSlice { slice, decay }) = &mut self.world_slice else {
            return Ok(());
        };
        if !slice.rect().contains(drop_y(position)) {
            return Ok(());
        }
        let local = position.try_sub(slice.bounding_box().offset)?;
        let (size_x, size_y, size_z) = decay.dim();
        let index = |n: i32, size: usize| {
            numpy_index(n, size).ok_or(EditorError::DecayIndexOutOfBounds { index: n, size })
        };
        let position = [
            index(local.x, size_x)?,
            index(local.y, size_y)?,
            index(local.z, size_z)?,
        ];
        if let Some(decayed) = decay.get_mut(position) {
            *decayed = true;
        }
        Ok(())
    }
}
