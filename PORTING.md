# Porting notes: GDPC → GDRC

GDRC is a port of [GDPC](https://github.com/avdstaaij/gdpc) 8.1.0 (MIT, see `LICENSE-GDPC`).
The behavior reference is the characterization suite in the GDPC fork (`cmoyates/gdpc`,
branch `characterization-tests`, `tests/`). Each Python test has a Rust test of the same name
in `tests/<module>.rs`.

Naming: GDPC's camelCase becomes snake_case (`nonZeroSign` → `non_zero_sign`), and `2D`/`3D`
suffixes become `_2d`/`_3d`. Runtime failures (I/O, HTTP) become `Result` with error enums.

**Divergence: no panics.** GDRC builds under a strict clippy config (`Cargo.toml` `[lints]`, the
union of BeautifulRust and namtao's 2026 toolkit, all `deny`: no `unwrap`/`expect`/indexing/
`panic!`/unchecked arithmetic in library code). Where GDPC raises `ValueError`/`IndexError`/
`TypeError` on invalid arguments, GDRC returns an error documented under `# Errors` (it panicked in
the first, one-to-one port). Integer arithmetic that could overflow (Python ints can't) is
checked and returns `OverflowError` (`gdrc::error`), alone or wrapped in a module error such as
`VectorToolsError::Overflow`; arithmetic that provably can't overflow is computed exactly (in
`i64`, or with `rem_euclid`/`div_euclid`) and stays infallible. The tests unwrap these results,
so the recorded GDPC errors still match. API changes from the first port:
- `vector_tools`: new `VectorToolsError` (`Overflow`, `ZeroDiameter`, `IndexOutOfBounds`,
  `EmptyPointSet`). Fallible: the rotation helpers, `distance`/`distance2`/`l1_distance`, every shape function
  (`filled_*`, `line_*`, `circle`, `ellipse`, `cylinder`, `ellipsoid`, `sphere`, `fitting_*`,
  `cuboid_*`, `neighbors_*`), and the `Rect`/`Box` methods that add or subtract (`end`, `last`,
  `set_end`, `set_last`, `corners`, `middle`, `center`, `points`, `outline`, `shell`,
  `wireframe`, `translated`, `dilate[d]`, `erode[d]`, `centered_sub_*`, `between`, `bounding`,
  `Box::volume`, `squared_distance_to_vec`, `distance_to_vec`). `area`, `contains` and
  `collides` stay infallible.
- `block_state_tools`: `InvalidRotationStateError` for unparsable rotation states;
  `rotate_rotation`/`flip_rotation`/`transform_rotation` and `Block::transform[ed]` return it.
- `transform`: `apply`, `inv_apply`, `compose`, `inv_compose`, `compose_inv`, `inverted`, `push`,
  `pop`, `invert` return `Result<_, OverflowError>`; `Transform * Transform`,
  `Transform * IVec3` and `!t` output `Result`; `*=` (`MulAssign`) is gone (use
  `t = (t * u)?`). The box-transform helpers return `Result<_, OverflowError>`.
- `world_slice`: lookups (`get_block*`, `get_biome*`, `get_block_state_tag*`,
  `get_chunk_section_position*`, `get_biome_counts_*`, `get_primary_biome_*`) return `Result`;
  corrupt palettes are `WorldSliceError::InvalidChunkData`.
- `editor`: `EditorError` gains `Transform`, `InvalidRotationState`, `Overflow`,
  `DecayIndexOutOfBounds`; `get_*`, `place_*` and `run_command`
  return it. `multithreading_workers` is a `NonZeroUsize` (0 workers can't be expressed).
  `push_transform` returns `Result<R, OverflowError>`.
- `geometry`: every `place_*` returns `Result<(), EditorError>`.
- `editor_tools`: `EditorToolsError` wraps `EditorError` and gains `NotAContainer`,
  `InventoryPosition`; `place_container_block` and `set_container_item` return it, the other
  tools return `EditorError`.
- `minecraft_tools`: `position_to_inventory_index` returns `InventoryPositionError`; `book_data`
  returns `Result<String, OverflowError>`.
- `lookup`: `variate` returns `VariateTypeError` for a `None` variation with a `None` extension.
- `model`: new `ModelError` (`BlockCountMismatch`, `IndexOutOfRange`, `Overflow`, `Editor`);
  `new`, `get_block`, `set_block` and `build` return it.

**Global rules (`clippy.toml` `disallowed-methods`).** Integer methods that overflow without an
operator (`i32/i64::abs`, `pow`, glam's `IVec2/3::{abs, dot, length_squared, distance_squared,
element_sum, element_product}`) are banned in favor of checked/saturating forms, because
`arithmetic_side_effects` only sees operators. All randomness goes through the editor's palette
picker: `rand::{random, random_range, rng}` are banned except in its default (`random_pick`).

**Divergence: illegal states are unrepresentable.** Where GDPC validates an argument at run time,
GDRC uses a type that can only hold valid values, so the check happens once, when the value is
built, and every function taking it is infallible on that account:
- `vector_tools::Rotation` (`Zero`, `Quarter`, `Half`, `ThreeQuarters`) replaces the `int`
  rotation everywhere (`rotate_*`, `flip_rotation_*`, `rotate_size_*`, `direction_to_rotation`,
  `Transform`, the box-transform helpers, the block-state helpers, `Block::transform[ed]`,
  `StructurePlacement::rotate`). Build one with `Rotation::from_quarter_turns` (any integer,
  modulo 4, like GDPC's block-state helpers and `setRotation`), `Rotation::try_from(i32)`
  (`0..=3` only, `InvalidRotationError`, like GDPC's `rotate2D`) or `Rotation::from_degrees`
  (`InvalidDegreesError` unless a multiple of 90). `rotate2Ddeg/3Ddeg` are
  `rotate_2d/3d(v, Rotation::from_degrees(d)?)`. The transform methods can now only overflow.
- `vector_tools::Axis` (`X`, `Y`, `Z`) replaces the `int` dimension/axis of `drop_dimension`,
  `add_dimension` (both now infallible), `cylinder`, `fitting_cylinder` and the striped and
  cylinder placers in `geometry`. `Axis::try_from(usize)` fails with `InvalidAxisError` (GDPC:
  `ValueError`/`IndexError`). `get_dimensionality` still returns indices.
- `editor::Palette` is non-empty by construction (a first block plus the rest);
  `BlockOrPalette::Palette` holds one. Build it with `Palette::new(&[Block]) -> Option` or
  `Palette::try_from` (`EmptyPaletteError`, GDPC: `IndexError` from `random.choice`). The palette
  picker maps a `Palette` to one of its blocks instead of returning an index, so it cannot pick
  out of range. Placing therefore never fails on the palette.
- Flag-plus-payload arguments become enums or optional structs, so an ignored argument can't be
  passed: `minecraft_tools::SignMount` (`Wall { facing }` or `Standing { rotation }`, replacing
  `wall` with both `facing` and `rotation`) for `sign_block`/`place_sign`, and
  `Option<LecternBook { data, page, format }>` (the page only exists with a book) for
  `lectern_data`/`lectern_block`/`place_lectern`.
- `true_mod_2d/3d` take a `NonZeroI32` modulus and are infallible (GDPC: `ZeroDivisionError` on
  0). `ellipsoid`'s zero-diameter error is the more specific `VectorToolsError::ZeroDiameter`.
- Internally, the editor keeps its cached world slice and decay grid in one
  `Option<CachedWorldSlice>`, so a decay grid can't exist without its slice (or the other way
  round).
- `editor_tools::ContainerBlock` is a block checked to be a known container (with its inventory
  size); `place_container_block` takes one. `ContainerBlock::new(&Block)` fails with
  `ContainerBlockError::{MissingBlockId, UnknownContainer}` (GDPC: `ValueError`, also raised
  before any request).

Golden fixtures: much behavior is recorded by running GDPC over many inputs
(`tests/cases_<module>.py` in the fork) into `tests/fixtures/<module>.json`, regenerated with
`tests/generate_fixtures.py`. Python's `test_fixtures_up_to_date` checks the JSON matches GDPC;
on the Rust side it becomes one `fixture_<function>` test per recorded function, which replays
every case, plus `test_fixtures_up_to_date`, which checks that every recorded function has a Rust
test. Values that GDPC builds in a `set` are compared sorted.

## utils

| GDPC | GDRC |
|---|---|
| `sign`, `nonZeroSign` | `utils::sign`, `utils::non_zero_sign` (any `PartialOrd + Default + Copy`) |
| `clamp` | `utils::clamp` |
| `eagerAll`, `eagerAny` | `utils::eager_all`, `utils::eager_any` |
| `withRetries` | `utils::with_retries` |
| `OrderedByLookupDict` | `utils::OrderedByLookupDict` (`d[k]` → `get`, `d.get(k)` → `peek`, `k in d` → `contains_key`, `d[k] = v` → `insert`, `maxSize` → `max_size`/`set_max_size`) |
| `readFileBytes` | `utils::read_file_bytes` |
| `rotateSequence` | `utils::rotate_sequence` (returns an iterator of references) |

Tests: all 18 tests in `test_utils.py` map to the tests with the same names in
`tests/utils.rs`. Python's parametrized `test_rotate_sequence` is one Rust test that loops over
the cases.

Deliberate differences:
- `withRetries(function, exceptionType, ...)`: the exception-type filter becomes an
  `is_retryable(&E)` predicate. The `reRaise=False` mode (swallow the error and return `None`)
  is dropped because GDPC never uses it.
- `visualizeMaps` (deprecated, matplotlib/OpenCV), `normalized` (unused numpy helper),
  `isIterable` and `isSequence` (duck-typing checks; Rust types make them unnecessary) are not
  ported.

Preserved quirks:
- `clamp` with `minimum > maximum` returns `minimum` instead of panicking like `Ord::clamp`.
- `rotate_sequence` does not wrap: `|n| >= len` leaves the sequence unchanged.
- In `OrderedByLookupDict`, only `get` and `insert` count as look-ups, not `peek` or
  `contains_key`.

## vector_tools

| GDPC | GDRC |
|---|---|
| `ivec2`/`ivec3`/`bvec2`/`bvec3` (PyGLM), `Vec2iLike`/`Vec3iLike` | `glam::IVec2`/`IVec3`/`BVec2`/`BVec3` |
| Constants (`EAST_3D`, `ORDERED_CARDINALS`, ...) | Same names; `frozenset`s and `tuple`s become arrays |
| `dropDimension`, `addDimension`, `dropY`, `addY`, `setY` | `drop_dimension`, `add_dimension`, `drop_y`, `add_y`, `set_y` (`dimension: usize`) |
| `trueMod2D/3D`, `perpendicular`, `rotate2D/3D`, `rotate2Ddeg/3Ddeg` | `true_mod_2d/3d` (modulus: `NonZeroI32`), `perpendicular`, `rotate_2d/3d` (taking a `Rotation`); degrees via `Rotation::from_degrees` |
| `flipRotation2D/3D`, `rotateSize2D/3D`, `flipToScale2D/3D`, `scaleToFlip2D/3D` | `flip_rotation_2d/3d`, `rotate_size_2d/3d`, `flip_to_scale_2d/3d`, `scale_to_flip_2d/3d` |
| `toAxisVector2D`, `directionToRotation` | `to_axis_vector_2d`, `direction_to_rotation` |
| `length`, `length2`, `distance`, `distance2`, `l1Norm`, `l1Distance` | Same (snake_case), generic over the `IntVector` trait (`IVec2`/`IVec3`) |
| `orderedCorners2D/3D`, `getDimensionality` | `ordered_corners_2d/3d`, `get_dimensionality` |
| `Rect`, `Box` | `Rect`, `Box` (pub `offset`/`size` fields; property getters are methods, setters are `set_*`; `iter(r)` → `points()`; `repr` → `Display`) |
| `rectSlice`, `setRectSlice`, `boxSlice`, `setBoxSlice` | `rect_slice`, `set_rect_slice`, `box_slice`, `set_box_slice` (ndarray) |
| `loop2D/3D`, `cuboid2D/3D` | `loop_2d/3d`, `cuboid_2d/3d` (lazy iterators) |
| `filled2D/3D`, `filled2DArray/3DArray` | `filled_2d/3d` (return `Vec`) |
| `line2D/3D`, `line2DArray`/`line3Darray`, `lineSequence2D/3D` | `line_2d/3d`, `line_sequence_2d/3d` (return `Vec`) |
| `circle`, `fittingCircle`, `ellipse`, `fittingEllipse` | `circle`, `fitting_circle`, `ellipse`, `fitting_ellipse` |
| `cylinder`, `fittingCylinder`, `ellipsoid`, `fittingEllipsoid`, `sphere`, `fittingSphere` | same, snake_case |
| `neighbors2D/3D` | `neighbors_2d/3d` |

Tests: `test_fixtures_up_to_date` → 104 `fixture_*` tests (1,879 recorded cases) plus
`test_fixtures_up_to_date` and `test_constants`. The named quirk tests map one-to-one:
`test_middle_floors_but_centered_sub_rect_offset_truncates`,
`test_get_dimensionality_sums_flat_indices`, `test_line_between_equal_points_is_empty`,
`test_line_rounds_half_to_even`, `test_true_mod_follows_python_modulo`,
`test_box_wireframe_flat_box_has_duplicates`, `test_ellipsoid_yields_duplicate_octant_points`,
`test_invalid_arguments_raise_value_error`.

Deliberate differences:
- Shapes that GDPC yields from a `set` (`circle`, `ellipse`, `fitting_*` 2D, `cylinder`,
  `fitting_cylinder`, neighbors) come back in a fixed order (sorted, or constant order)
  instead of hash order. The points are the same.
- Lazy generators become `Vec` where GDPC builds the whole set anyway; `points()`, `loop_*`,
  `cuboid_*`, `outline()`, `shell()` and `wireframe()` stay lazy.
- `*Array` variants returning numpy arrays are folded into the `Vec`-returning functions.
- `Rect.bounding`/`Box.bounding` return `Option` (GDPC raises on empty input).
- `loop2D(end)` (one argument) is `loop_2d(IVec2::ZERO, end)`.
- `cylinder(diameters: int)` is `cylinder(IVec2::splat(d), ...)`.
- `area`, `volume`, `squared_distance_to_vec`, `length2`, `l1_norm` return `i64` (Python ints
  don't overflow); other components stay `i32` like glam/PyGLM.
- `filled_2d/3d` take slices. In GDPC, passing a one-shot generator with no bounding rect
  consumes it in `Rect.bounding`, leaving nothing to fill. That can't happen in Rust.
- `set_rect_slice`/`set_box_slice` take a scalar value (numpy also allows arrays).
- `Rect.translated(int)` is not supported (in GDPC it fails at runtime anyway).

Preserved quirks (pinned by fixtures):
- `get_dimensionality` subtracts the *sum* of the flat axis indices, not their count; so
  `fitting_cylinder` misclassifies some flat volumes.
- `middle` floors (`//`) but `centered_sub_rect/box_offset` and `cylinder` truncate (`/`), like
  PyGLM.
- Lines between equal points are empty; coordinates round half to even (numpy `rint`); thick
  lines (`width > 1`) come back in x-major order, not line order.
- Filled circles of diameter 1 or 2 fail with `VectorToolsError::IndexOutOfBounds` (GDPC:
  `IndexError`); unfilled ones contain stray points. `ellipsoid` fails with `ZeroDiameter` on a
  zero diameter (GDPC: `ZeroDivisionError`).
- Out-of-range fill coordinates wrap on the negative side like numpy indexing.
- `ellipsoid` and `wireframe`/`shell` of flat boxes yield duplicate points.
- `collides` counts touching rects/boxes as colliding.
- `length`/`distance` are computed in `f32` (PyGLM `vec2`/`vec3`); `length2`/`distance2`
  truncate an `f32` result.

Rust-side note: the BeautifulRust clippy setting `max-fn-params-bools = 0` is relaxed to clippy's
default (3) because GDPC's API takes bool flags.

## block_state_tools

| GDPC | GDRC |
|---|---|
| `AXIS_VALUES`, `FACING_VALUES`, `ROTATION_VALUES` | same names (arrays of `&str`) |
| `facingToRotation`, `rotationToFacing` | `facing_to_rotation`, `rotation_to_facing` → `Option<&str>` |
| `vectorToAxis`, `axisToVector`, `vectorToFacing`, `facingToVector`, `rotationToVector` | snake_case, → `Option` |
| `rotateAxis`, `transformAxis`, `rotateFacing`, `flipFacing`, `transformFacing`, `invertFacing` | snake_case (`invert_facing` → `Option`) |
| `rotateRotation`, `flipRotation`, `transformRotation` | snake_case |
| `invertHalf`, `flipHalf`, `transformHalf` | snake_case |

Tests: `test_fixtures_up_to_date` → 19 `fixture_*` tests (1,958 cases) plus the constants check in
`test_fixtures_up_to_date`; named tests map one-to-one.

Deliberate differences:
- Lookups that raise `KeyError`/`ValueError` in GDPC return `None`.
- `flip: Vec3bLike | None = None` is a required `BVec3` (pass `BVec3::FALSE`).
- "rotation" states are parsed with `str::trim` + `parse::<i64>`, which accepts what Python's
  `int()` accepts in practice (sign, surrounding whitespace) but not underscores (`"1_0"`) or
  non-ASCII digits. Unparsable values return `InvalidRotationStateError` (GDPC: `ValueError`).

Preserved quirks: unknown strings pass through all transform functions unchanged;
`vector_to_facing` uses only the signs of the components.

## nbt (replaces the Python `nbt` package) and nbt_tools

| GDPC / `nbt` package | GDRC |
|---|---|
| `nbt.TAG_*` classes | `nbt::Tag` enum (`ByteArray` holds `u8`, like `bytearray`); `nbt::List`, `nbt::Compound` (ordered) |
| `nbt.NBTFile(buffer=...)` / `write_file(buffer=...)` | `NbtFile::from_bytes` / `to_bytes` (uncompressed) |
| `nbt.NBTFile(fileobj=...)` / `write_file(fileobj=...)` | `NbtFile::from_gzip_bytes` / `to_gzip_bytes` |
| `nbtToSnbt(tag)` | `nbt_tools::nbt_to_snbt(&Tag)`, `nbt_file_to_snbt(&NbtFile)` |
| `parseNbtFile(path)` | `nbt_tools::parse_nbt_file` (gzip) |
| `saveNbtFile(path, NBTFile)` / `saveNbtFile(path, bytes)` | `save_nbt_file(path, &NbtFile)` (gzip) / `save_nbt_bytes(path, &[u8])` |

Tests: `test_fixtures_up_to_date` parses NBT bytes written by the Python package and checks the
root name and GDPC's SNBT; `test_serialization_matches_python_bytes` checks that writing
reproduces those bytes exactly. The named SNBT quirk tests map one-to-one.

Preserved quirks (GDPC's SNBT is not always valid Minecraft SNBT): strings use Python `repr`
(quotes and `\xNN`/`\uNNNN` escapes); compound keys are never quoted; floats use Python's float
`repr` (`1e+16`, `9.999999747378752e-06f`); byte arrays print unsigned values.

Deliberate differences:
- Python's `repr` escapes every non-printable Unicode character; GDRC escapes control
  characters and whitespace other than the space. They differ only on rare format characters
  (e.g. U+200B, U+FEFF), which GDRC prints raw.
- A `TAG_Float` built in memory in Python keeps a full double until written; GDRC's `Tag::Float`
  is always `f32`, matching GDPC after a binary round trip.
- Negative list/array lengths read as 0; invalid UTF-8 strings are an error (as in the Python
  package). Strings are standard UTF-8 like the Python package, not Java's modified UTF-8.

## block

| GDPC | GDRC |
|---|---|
| `Block(id, states, data)` | `Block { id: Option<SharedStr>, states: BlockStates, data: Option<SharedStr> }` (`SharedStr = Arc<str>`: clones share the strings, so copying a block allocates nothing); `Block::new(id)`; `Default` is stone |
| `dict[str, str]` states | `BlockStates` (insertion-ordered, like a Python `dict`; equality and hashing ignore order, like `dict` equality (`test_block_equality_ignores_state_order`); copy-on-write between clones; `insert` takes `impl Into<Arc<str>>`, `remove` returns `Arc<str>`) |
| `transform`, `transformed`, `stateString`, `__str__` | `transform`, `transformed`, `state_string`, `Display` |
| `fromBlockStateTag` | `Block::from_block_state_tag` → `Option<Block>` (`None` without a string `Name`) |
| `transformedBlockOrPalette` | `Block::transformed` for one block, `block::transformed_palette` for a palette |

Tests: `test_fixtures_up_to_date` → 4 `fixture_*` tests (604 cases); named tests map
one-to-one.

Deliberate differences: `__repr__` (an `eval`-able Python string used for model dumps) is not
ported; `Debug` serves that role. `from_block_state_tag` ignores non-string `Properties` values
(Python would `str()` them; chunk data only has strings).

## transform

| GDPC | GDRC |
|---|---|
| `Transform(translation, rotation, flip)` | `Transform::new(translation, Rotation, flip)`; `Default` is the identity |
| `.translation`/`.rotation`/`.flip` properties | getters, plus `set_*` (`setRotation(int)` is `set_rotation(Rotation::from_quarter_turns(n))`) |
| `apply`, `invApply`, `compose`, `invCompose`, `composeInv`, `push`, `pop`, `inverted`, `invert` | snake_case methods |
| `a @ b`, `t * vec`, `a @= b`, `~t` | `a * b`, `t * vec`, `a = (a * b)?`, `!t` (all `Result`) |
| `__repr__` | `Display` (same text, Python `True`/`False`) |
| `TransformLike`, `toTransform` | `impl From<IVec3> for Transform`; `to_transform(impl Into<Transform>)` |
| `rotatedBoxTransform`, `rotatedBoxTransformAndSize`, `flippedBoxTransform` | snake_case |

Tests: `test_fixtures_up_to_date` → 15 `fixture_*` tests (2040 cases); named tests map
one-to-one.

Dropped quirk: GDPC's constructor keeps an out-of-range rotation and `apply` then raises
`ValueError`; a `Rotation` cannot be out of range (`Rotation::try_from(5)` is the error instead).

NBT reading safety (GDRC addition): nesting deeper than `nbt::MAX_DEPTH` (512, Minecraft's limit)
is rejected with `NbtError::TooDeep` instead of overflowing the stack. The decompressed size of
gzip NBT is not limited, because structure files can be large; the data comes from local files
or the local GDMC server.

## lookup (deprecated upstream)

The 602 constants are generated, not transcribed: GDPC `tests/generate_lookup_rs.py` writes
`src/lookup/data.rs` and `tests/lookup_generated/mod.rs` (run `cargo fmt` afterwards).

| GDPC | GDRC |
|---|---|
| `set[str]` constants (561) | `&[&str]`, sorted |
| sets containing `None` (25, e.g. `SAND_TYPES`) | `&[Option<&str>]`, `None` first |
| `dict` constants | `&[(K, V)]` in insertion order; `BLOCK_TO_COLOR` and `CONTAINER_BLOCK_TO_INVENTORY_SIZE` sorted by key (their Python order depends on string hashing) |
| color ints, `BOOK_*` ints | `u32` |
| `ivec2` keys/values | `glam::IVec2` |
| `variate(variations, extensions, isPrefix, separator, namespace)` | `variate(impl IntoIterator<Item = impl Into<Option<&str>>>, Extensions, bool, &str, Option<&str>) -> BTreeSet<String>` |

Tests: `test_fixtures_up_to_date` → `fixture_variate` (13 cases) plus a check of every constant
against the fixture; named tests map one-to-one.

Deliberate differences: membership checks are linear scans of the slices (fine for a deprecated
module); the module-level loop variables GDPC leaks (`hexval`, `bid`, `size`, `ids`) are not
ported.

Preserved quirks: with no extensions, a `None` variation becomes `"None"`; a `None` variation
with a `None` extension returns `VariateTypeError` (GDPC: `TypeError`).

## minecraft_tools

| GDPC | GDRC |
|---|---|
| `signData(frontLine1, ..., isWaxed)` (13 keyword args) | `sign_data(&SignData)`; `SignData { front: SignSide, back: SignSide, is_waxed, format }`, `SignSide { lines: [&str; 4], color, is_glowing }`, all `Default` |
| `lecternData(bookData, page)` | `lectern_data(Option<LecternBook { data, page, format }>)` |
| `bookData(text, title, author, description, desccolor, descIsItalic)` | `book_data(text, &BookOptions)`; `BookOptions::default()` has GDPC's defaults |
| `signBlock(wood, wall, facing, rotation: str \| int, <sign args>)` | `sign_block(wood, SignMount::Wall { facing } \| SignMount::Standing { rotation }, &SignData)` |
| `lecternBlock(facing, bookData, page)` | `lectern_block(facing, Option<LecternBook>)` |
| `positionToInventoryIndex` | `position_to_inventory_index(IVec2, IVec2) -> Result<i32, InventoryPositionError>` (outside the inventory, GDPC: `ValueError`) |
| `getObtrusiveness` (`@deprecated`) | `get_obtrusiveness(&Block) -> u8` (`#[deprecated]`) |

Tests: `test_fixtures_up_to_date` → 7 `fixture_*` tests (68 cases, including 24 book layouts),
run with `TextFormat::Json`; named tests map one-to-one. `snbt_*` tests cover the SNBT format.

Deliberate difference (GitHub issue #7): GDPC writes text in the pre-1.21.5 format, which
Minecraft 1.21.5+ shows as raw JSON. `SignData`, `BookOptions` and `LecternBook` take a
`format: TextFormat`: `Snbt` (the default) writes SNBT text components (`"line"`, lore as
`{text: "d", color: "gold", italic: 1b}`) with the current field names (`color`,
`has_glowing_text`, `"minecraft:lore"`, `count: 1`, lectern `Page` beside `Book`); `Json` is
GDPC's output byte for byte (`Color`, `GlowingText`, `"lore"`, `Count: 1b`, `Page` inside the
book item). Book page layout is the same in both.

Python behaviour matched exactly: `json.dumps` with `ensure_ascii` (`\uXXXX`, surrogate pairs)
inside Python `repr`; `str.split()` whitespace (Rust whitespace plus U+001C..U+001F); character
counts are code points.

Preserved quirks: the 100-page book limit is never applied (`pages_left` is never decremented);
centered (`\c`) and right-aligned (`\r`) lines lose their last character.

## interface

GDPC's module-level functions take `retries`, `timeout` and `host` on every call; GDRC puts
them in a `Client` (`Client::new(host).with_retries(n).with_timeout(Some(d))`, `Default` uses
`DEFAULT_HOST`).

| GDPC | GDRC (`Client` methods) |
|---|---|
| `getBlocks(position, size, dimension, includeState, includeData)` | `get_blocks(...) -> Vec<(IVec3, Block)>` |
| `getBiomes` | `get_biomes -> Vec<(IVec3, String)>` |
| `placeBlocks(blocks, dimension, doBlockUpdates, spawnDrops, customFlags)` | `place_blocks(blocks, dimension, &BlockUpdates) -> Vec<Result<i64, String>>` (GDPC: `(success, status \| message)`) |
| `runCommand` | `run_command -> Vec<CommandResult { success, message }>` |
| `getBuildArea` | `get_build_area -> Box` |
| `getChunks(..., asBytes)` | `get_chunks_text` / `get_chunks_bytes` |
| `placeStructure(structureData: bytes \| NBTFile, position, mirror, rotate, pivot, includeEntities, dimension, <updates>)` | `place_structure(&[u8], position, &StructurePlacement) -> Value` (for an `NbtFile`, pass `file.to_bytes()`, as GDPC does) |
| `getStructure(..., returnCompressed)` | `get_structure(position, size, dimension, include_entities, compressed: bool)` |
| `getHeightmap(position, size, heightmapType, blocks, yMin, yMax, dimension)` | `get_heightmap(&HeightmapRequest) -> Array2<i32>` |
| `placeEntities`, `updateEntities`, `removeEntities`, `getEntities`, `getPlayers` | snake_case; JSON in/out as `serde_json::Value` |
| `getVersion` | `get_version -> String` |
| (none) | `get_data_version -> i32` (`OPTIONS /`, GDRC addition: the data version structure files need) |
| (none) | `get_interface_version -> Option<String>` (`OPTIONS /`'s `interfaceVersion`, such as `"1.8.4-1.21.11"`; `None` on older interfaces that don't report it; GDRC addition, #30) |
| `InterfaceConnectionError`, `InterfaceInternalError`, `BuildAreaNotSetError` | `InterfaceError::{Connection, Internal, BuildAreaNotSet}`; malformed responses (GDPC: `JSONDecodeError`/`KeyError`/`TypeError`) are `InvalidResponse`; other `requests` errors are `Http` |

Tests: the fixture is recorded by running GDPC against a local HTTP server with canned responses
(GDPC `tests/cases_interface.py`). Each Rust `fixture_*` test (15, 46 cases) replays the
same responses with mockito and checks the result or error and the request: method, path with
query string, `Accept`, `Accept-Encoding` and body. Named tests map one-to-one.

Matched exactly: query parameter order and encoding (`urlencode`/`quote_plus`, `None`
dropped, booleans as `True`/`False`); `Accept-Encoding: gzip, deflate` on every request
(`requests`' default) and transparent `gzip`/`deflate` response decoding; the `placeBlocks`
body byte for byte; connection errors retried `retries` times, 3 s apart, with a warning
logged.

Deliberate differences:
- Entity request bodies are compact `serde_json` with sorted keys instead of `json.dumps`
  (same JSON, different whitespace/key order; tests compare them parsed).
- Response text is decoded as UTF-8 (`requests` guesses the charset).
- Block states keep the server's order, but must be strings; biome IDs must be strings; statuses
  must be integers or booleans (Python would `str()`/`int()` other values).
- A non-rectangular heightmap is an `InvalidResponse` error (numpy: `ValueError`).
- **Security fix:** GDPC writes block IDs into the `placeBlocks` body unescaped, so an ID
  containing `"` injects JSON. GDRC escapes the ID as a JSON string, which gives identical bytes
  for every valid Minecraft ID (`test_place_blocks_escapes_block_ids`).

Preserved quirks: `get_structure(compressed: false)` still accepts gzip; block data is sent as
a Python `repr` string, so the `placeBlocks` body is not strict JSON; mirroring on both axes
becomes a rotation by 2.

## world_slice

| GDPC | GDRC |
|---|---|
| `WorldSlice(rect, dimension, heightmapTypes, retries, timeout, host)` | `WorldSlice::new(&Client, rect, dimension, Option<&[&str]>) -> Result<_, WorldSliceError>` |
| (none) | `WorldSlice::from_nbt(rect, NbtFile, heightmap_types)`: build from chunk data you already have (GDRC addition, for offline use and tests) |
| `__repr__` | `Display` (`WorldSliceRect((x, z), (w, d))`) |
| `rect`, `chunkRect`, `yBegin`, `yEnd`, `ySize`, `nbt` | `rect()`, `chunk_rect()`, `y_begin()`, `y_end()`, `y_size()`, `nbt()` |
| `box` | `bounding_box()` (`box` is a reserved word) |
| `heightmaps: dict[str, ndarray]` | `heightmaps() -> &[(String, Array2<i32>)]` (request order), `heightmap(name)` |
| `getChunkSectionPosition[Global]`, `getBlockStateTag[Global]`, `getBlock[Global]`, `getBiome[Global]`, `getBiomeCountsInChunk[Global]`, `getPrimaryBiomeInChunk[Global]` | snake_case with `_global` suffix; counts are `Vec<(String, usize)>` in first-seen order (GDPC's dict order) |
| (none) | `biome_str[_global](position) -> Result<&str, WorldSliceError>`: `get_biome[_global]` without allocating a `String` (GDRC addition; same results and errors, `""` if not loaded; #25) |
| (none) | `sections() -> impl Iterator<Item = Section>` (GDRC addition; #29): each loaded 16³ section's `origin()`, block state `palette()` and `block_indices(&mut [u16; SECTION_VOLUME])` in storage order (`y * 256 + z * 16 + x`), for bulk scans. Covers exactly the blocks the per-block lookups find loaded; an out-of-range index anywhere in the section is `InvalidChunkData` |
| `TypeError` for a non-`Rect` | the type system |
| `KeyError`/`IndexError`/`ValueError` on malformed chunk data; `MalformedFileError` on bad NBT | `WorldSliceError::InvalidChunkData` / `WorldSliceError::Nbt` |

Tests: no GDMC server is needed. GDPC `tests/cases_world_slice.py` generates chunk NBT with
bit-packed block states, biomes and heightmaps (full, single-palette, empty and missing
sections; block entities), loads it with `interface.getChunks` patched, and records properties,
heightmaps, ~340 local and 40 global lookups per scenario, chunk biome counts, the chunk request,
and three error cases. The Rust tests load the same bytes with `from_nbt` (and once through
`new` with mockito, checking the request); named tests map one-to-one. GDRC-only:
`biome_str_matches_get_biome` checks `biome_str[_global]` against `get_biome[_global]` across and
just outside every scenario's chunks and height range.

Preserved quirks:
- Heightmaps use `ceil(log2(ySize))` bits per entry (Minecraft: `ceil(log2(ySize + 1))`), so a
  256-high world decodes with 8 bits instead of 9.
- Heightmap writes use numpy indexing: positions left of the rect wrap around (later writes
  overwrite them) and others out of range are skipped.
- Lookups only check whether the chunk section is loaded, not the rect.
- Biome ties in `get_primary_biome_in_chunk` go to the first biome found.

Corrupt palette indices (out of range) return `WorldSliceError::InvalidChunkData` at lookup time
(GDPC: `IndexError`).

## editor

| GDPC | GDRC |
|---|---|
| `Editor(transformLike, dimension, buffering, bufferLimit, caching, cacheLimit, multithreading, multithreadingWorkers, retries, timeout, host)` | `Editor::new(EditorOptions)`; `EditorOptions::default()` has GDPC's defaults (4 retries) |
| property `x` / setter | `x()` / `set_x(..)`; setters that may flush (`dimension`, `buffering`, `bufferLimit`, `doBlockUpdates`, `spawnDrops`, `host`) return `Result` |
| `transform` (`TransformLike`) | `transform()`, `transform_mut()`, `set_transform(impl Into<Transform>)` |
| `with editor.pushTransform(t):` | `editor.push_transform(t, \|editor\| ...)` |
| `worldSlice`, `worldSliceDecay` (read-only view) | `world_slice() -> Option<&WorldSlice>`, `world_slice_decay() -> Option<&Array3<bool>>` |
| `runCommand[Global](command, position, syncWithBuffer)` | `run_command[_global](&str, Option<IVec3>, bool)` |
| `getBuildArea`, `setBuildArea`, `getMinecraftVersion`, `checkConnection` | snake_case |
| `getBlock[Global]`, `getBiome[Global]` | `get_block[_global]` (`&mut self`: caching writes), `get_biome[_global]` |
| `placeBlock[Global](position \| positions, block \| palette, replace)` | `place_block[_global]` (one position) and `place_blocks[_global]` (an iterator); `block: impl Into<BlockOrPalette>` (`&Block`, `&[Block]`, `&[Block; N]`, `&Vec<Block>`); `replace: Option<&[&str]>` |
| `random.choice` for palettes | `set_palette_picker(for<'p> FnMut(Palette<'p>) -> &'p Block)`; default uniform via `rand` |
| `flushBuffer`, `awaitBufferFlushes(timeout)` | `flush_buffer()`, `await_buffer_flushes(Option<Duration>)` |
| `loadWorldSlice(rect, heightmapTypes, cache)` | `load_world_slice(rect, types) -> WorldSlice` (`cache=False`), `cache_world_slice(rect, types) -> &WorldSlice` (`cache=True`) |
| (none) | `set_world_slice(Arc<WorldSlice>)` and `world_slice_shared() -> Option<Arc<WorldSlice>>` (GDRC additions): share a slice loaded outside the editor, or read the editor's while it is borrowed mutably. A set slice starts with no blocks marked outdated |
| `updateWorldSlice` (`RuntimeError` if none cached) | `update_world_slice()` (`EditorError::NoWorldSliceCached`) |
| `__del__` / `atexit` cleanup | `Drop`: flush, wait for flushes, join workers; errors are logged |
| `ThreadPoolExecutor` | std threads over an `mpsc` channel with a pending-count `Condvar` |
| (none) | `FlushMethod` (GDRC addition, `EditorOptions::flush_method` / `set_flush_method`): `Blocks` (GDPC's `PUT /blocks`), `Structure` (one `POST /structure`), `Fill` (merged `fill` commands), `Auto` (both; **the default, a deliberate divergence from GDPC**, falling back to `Blocks` when `OPTIONS /` has no `DataVersion`). The GDPC characterization tests and the output snapshots pin `Blocks`. The bulk methods honor the live `do_block_updates` (no buffered-updates quirk); failed `fill` commands fall back to the structure. See `docs/PERFORMANCE.md` |
| (none) | `ReplaceReads` (GDRC addition, `EditorOptions::replace_reads` / `set_replace_reads`): `PerBlock` (GDPC: one `GET /blocks` per block a `replace` filter checks) or `Batched` (**the default, a deliberate divergence**: `place_blocks[_global]`, the `geometry` functions and `Model::build` read the blocks the cache, buffer and world slice can't answer before placing, one `GET /blocks?dx&dy&dz` per 16³ section, IDs only, not cached). Same result as `PerBlock` except for changes made by others during the call; a failed batch read fails the call before it places anything. The GDPC characterization tests pin `PerBlock`; `tests/replace_reads.rs` checks both modes leave the same world |

Tests: GDPC `tests/cases_editor.py` runs six scripted scenarios (direct, buffering, caching,
world_slice, multithreading, drop) against a fake GDMC server with simple rules and records each
operation's result and the full request/response transcript. The Rust tests replay the responses in
order from mockito and compare results and requests byte-for-byte (`fixture_<scenario>`). Palette
draws use an `n % len` picker on both sides. The pytest quirk tests map to the Rust tests with the
same names, except the two aliasing tests (see below). A mutation check (buffered flushes using the
live `do_block_updates`) fails `fixture_buffering` as expected.

Deliberate differences:
- GDPC's `getBlockGlobal` returns a shallow copy of a cached or buffered block, and `getBlock`
  rotates its states in place. With a non-identity transform, every `getBlock` turns the stored
  block further, which changes later lookups and what a buffered flush sends
  (`test_get_block_rotates_{cached,buffered}_block_on_every_call`). GDRC clones, so stored blocks
  never change (`test_get_block_leaves_{cached,buffered}_block_unchanged`). The fixtures avoid
  that combination.
- Multithreaded flushes capture the client, dimension and update flags when they are submitted;
  GDPC reads them on the worker thread, which races with setters that flush without waiting.
  Errors in worker flushes are logged; GDPC drops them silently.
- An empty interface response to the single-block lookups is an `InterfaceError`; GDPC raises
  `IndexError`.

Preserved quirks:
- Buffered flushes always send the `doBlockUpdates` the editor was created with (GDPC sets
  `_bufferDoBlockUpdates` once), while `spawnDrops` is read live. Direct placements use the
  current values.
- The cache evicts the least recently *written* position: lookups use `dict.get`, which skips
  `OrderedByLookupDict`'s move-to-end (`test_cache_lookups_do_not_refresh_recency`). A cache limit
  of 0 means unlimited.
- Lookups check the cache before the buffer.
- Re-placing a buffered position moves it to the end of the buffer. The buffer flushes when it is
  full *before* an insert.
- `set_build_area` sends the box's exclusive end as the command's inclusive end, so a round
  trip grows the area by one along each axis (`test_set_build_area_sends_exclusive_end`).
- **Deliberate divergence (#30):** `set_build_area` and `editor_tools::center_build_area_on_player`
  send `buildarea set`, which GDMC HTTP Interface 1.8 renamed `setbuildarea` to; GDPC always sends
  `setbuildarea`, unknown on 1.8+. The editor asks `OPTIONS /` on first use and keeps the answer:
  an `interfaceVersion` below 1.8, or none, gets `setbuildarea`; 1.8+ or an unparseable version
  gets `buildarea set`. An unanswered `OPTIONS /` (error status, bad body, timeout; a connection
  error is returned) gets `buildarea set` for that call only, and the next call asks again.
  The fixture harness serves a 1.8.4 `OPTIONS /` and maps GDPC's recorded `setbuildarea` to
  `buildarea set` (`tests/build_area_command.rs` covers detection). The `BuildAreaNotSet` message
  names `/buildarea set` (and `/setbuildarea` for older interfaces).
- `place_blocks[_global]` turns buffering on through the setter. Restoring it to off flushes. After
  an error mid-way, buffering stays on.
- Placing in a cached world slice's columns but outside its height: below, the decay index wraps
  around numpy-style and marks the top layer; above, it returns
  `EditorError::DecayIndexOutOfBounds` (GDPC `IndexError`) after the block
  was placed and cached (`test_placing_{above,below}_cached_world_slice_*`).
- `run_command` logs only the first result's failure. Buffered commands log every failure.
- A one-block palette still draws from the picker. The replace check runs before the palette
  draw, and that runs before the "nothing" block check.
- A non-multithreaded flush clears the block buffer only after a successful request, and the
  command buffer only after its own request.
- More than one worker logs GDPC's warning; 0 workers (GDPC `ValueError` when multithreading
  starts) can't be expressed: `multithreading_workers` is a `NonZeroUsize`.

## geometry

| GDPC | GDRC |
|---|---|
| `placeCuboid[Hollow\|Wireframe](editor, first, last, block, replace)` | `place_cuboid[_hollow\|_wireframe](&mut Editor, first, last, impl Into<BlockOrPalette>, Option<&[&str]>)` |
| `placeBox[Hollow\|Wireframe](editor, box, ...)`, `placeRect[Outline](editor, rect, y, ...)` | `place_box[_hollow\|_wireframe]`, `place_rect[_outline]` |
| `placeCheckered{Cuboid,Box}`, `placeStriped{Cuboid,Box}` (`block2=None`) | `place_checkered_*`, `place_striped_*` (`block2: Option<BlockOrPalette>`, `axis: usize`) |
| `placeLine`, `placeLineSequence(points: Iterable)` | `place_line`, `place_line_sequence(&[IVec3])` |
| `placeCylinder(diameters: Vec2 \| int)`, `placeFittingCylinder`, `placeSphere`, `placeFittingSphere`, `placeEllipsoid`, `placeFittingEllipsoid` | snake_case; `diameters: IVec2` (`IVec2::splat(d)` for the int form) |
| return `None` | `Result<(), InterfaceError>` |

Tests: GDPC `tests/cases_geometry.py` runs 44 calls covering every function (palettes, replace,
zero and negative sizes, open/closed sequences, tube/hollow cylinders) through the editor scenario
runner, once with the identity transform and once rotated, flipped and translated. Each call is
followed by a flush, so each call's blocks arrive in one request. `fixture_identity` and
`fixture_transformed` replay both scenarios. Shapes that GDRC yields in a different order than
GDPC's sets (cylinders, lines wider than 1; see vector_tools) are marked `unordered`, use single
blocks, and are compared as multisets of placed blocks.

Preserved quirks:
- Shapes built from corners (`place_cuboid*`, `place_box*`, `place_rect*`, `place_line`,
  `place_fitting_*`) transform only the corners and build the shape in global space. The others
  (`place_line_sequence`, `place_cylinder`, `place_sphere`, `place_ellipsoid`, checkered and
  striped patterns) build in local space and transform every point.
- `place_box*` skip boxes with a zero size component, but a negative size places the box between
  `offset` and `end - 1` (`test_place_box_with_negative_size_places_mirrored_box`). Checkered and
  striped boxes with negative sizes place nothing
  (`test_checkered_box_with_negative_size_places_nothing`).
- Checkered and striped patterns are placed block by block (each its own request without
  buffering).
- `axis > 2` in striped patterns can't be expressed (GDPC raises `IndexError` on the first block;
  GDRC's `Axis::try_from(3)` fails before anything is placed,
  `test_striped_box_with_invalid_axis_raises`).

## editor_tools

| GDPC | GDRC |
|---|---|
| `centerBuildAreaOnPlayer(editor, size)` | `center_build_area_on_player(&mut Editor, IVec3) -> Result<Box, _>` |
| `flood_search_3D(editor, origin, boundingBox, search_block_ids, diagonal, depth) -> set` | `flood_search_3d(.., &[&str], bool, i32) -> Result<HashSet<IVec3>, _>` |
| `placeSign(editor, position, wood, wall, facing, rotation, frontLine1, ..., isWaxed)` | `place_sign(editor, position, wood, SignMount, &SignData)` (see minecraft_tools) |
| `placeLectern(editor, position, facing, bookData, page)` | `place_lectern(editor, position, facing, Option<LecternBook>)` |
| `placeContainerBlock(editor, position, block=None, items=None, replace=True)` | `place_container_block(editor, position, Option<ContainerBlock>, &[(IVec2, &str, i32)], bool)`; give GDPC's 2-tuples amount 1 |
| `setContainerItem(editor, position, itemPosition, item, amount)` | `set_container_item(..) -> Result<(), EditorToolsError>` |
| `getOptimalFacingDirection` (deprecated) | `#[deprecated] get_optimal_facing_direction -> Result<Vec<&'static str>, _>` |
| `_CONTAINER_BLOCK_ID_TO_INVENTORY_SIZE` | private `CONTAINER_INVENTORY_SIZES` (same 28 IDs) |

Tests: GDPC `tests/cases_editor_tools.py` runs 28 calls through the editor scenario runner in three
scenarios (identity transform, transformed, buffered + rotated). They cover build area centering
(including a negative radius), flood searches (orthogonal and diagonal), every sign/lectern
option, containers (default chest, items with and without amounts, `replace=False` both ways, the
three `ValueError`s), container items, and optimal facing.

Flood searches visit neighbors in GDPC's set order, which GDRC does not reproduce. Their requests
are marked `unordered`: the replay server answers each one with the response recorded for the same
request, and the test compares the requests as a multiset.

Deliberate differences:
- `set_container_item` on a block that is not a container returns
  `EditorToolsError::NotAContainer` (GDPC: `ValueError`), because it depends on the world, not on
  the arguments. An out-of-range item position in `place_container_block` returns
  `InventoryPosition`.
- `flood_search_3d` is iterative, so it has no recursion limit (GDPC raises `RecursionError` for
  regions about 1000 blocks deep). It visits the same positions and returns the same set.

Preserved quirks:
- `flood_search_3d` ignores `depth` (`test_flood_search_ignores_depth`).
- `place_container_block` with `replace = false` places only where a block with the same ID already
  is (`test_place_container_block_without_replace_only_places_over_same_block`).
- An out-of-range inventory position returns an error after the block and the earlier items were placed
  (`test_invalid_container_item_raises_after_placing`).
- `center_build_area_on_player` floors the radius, so size 0 gives `~1 ... ~-1`
  (`test_center_build_area_floors_negative_radius`).
- Item commands use `sync_with_buffer`, so with buffering they run after the next flush.

## model

| GDPC | GDRC |
|---|---|
| `Model(size, blocks=None)` | `Model::new(IVec3, Option<Vec<Option<Block>>>)` |
| `size`, `blocks` (a list copy sharing the blocks) | `size()`, `blocks() -> &[Option<Block>]`, `blocks_mut() -> &mut [Option<Block>]` |
| `getBlock`, `setBlock` | `get_block -> Option<&Block>`, `set_block(position, Option<Block>)` |
| `build(editor, transformLike=None, substitutions=None, replace=None)` | `build(&mut Editor, impl Into<Transform>, &HashMap<Option<&str>, &str>, Option<&[&str]>) -> Result<(), InterfaceError>` |
| `__repr__` (`eval`-able) | not ported, like `Block.__repr__`; `Debug` instead |

Tests: GDPC `tests/cases_model.py` runs 13 model scripts (construction, lookups including wrapped
and aliased positions, the size and length errors, and builds with transforms, substitutions and
`replace`) through the editor scenario runner in three scenarios (identity, transformed,
buffered + caching). The named quirk tests map one-to-one.

Preserved quirks:
- Positions are not bounds-checked per axis. Out-of-size positions alias other blocks, negative
  flat indices count from the end, and only flat indices out of range fail with
  `ModelError::IndexOutOfRange` (GDPC `IndexError`;
  `test_positions_are_not_bounds_checked_per_axis`).
- A negative size component gives an empty model, and any `blocks` for it is
  `ModelError::BlockCountMismatch` (GDPC
  `ValueError`; `test_negative_size_model_is_empty_and_rejects_blocks`).
- Substitution keys include `None`, so nothing blocks can be substituted into real ones
  (`test_substitutions_can_fill_nothing_blocks`).
- Each block is placed separately (a request per block without buffering).

Related upstream bug (editor): `pushTransform` applies `@=` to the live transform object and then
restores a deep copy, so a reference to `editor.transform` taken before the `with` block ends up
changed (`test_push_transform_mutates_the_previous_transform_object` in GDPC). GDRC's
`transform()` returns a reference, so this cannot happen.

## Verification

All 14 GDPC modules are ported (`visualizeMaps` is dropped). Commands and results at the last port
commit:

- GDPC fork, branch `characterization-tests`: `.venv/bin/python -m pytest tests -q`: 94 passed.
  `tests/generate_fixtures.py` regenerates every fixture; each module's `test_fixtures_up_to_date`
  checks the committed JSON matches.
- GDRC: `cargo fmt`, `cargo clippy --all-targets --all-features -- -D warnings` (clean),
  `cargo nextest run` (278 passed), `cargo test --doc` (ok).
- Editor-based modules were also mutation-checked by hand. Breaking buffered `doBlockUpdates`,
  cylinder `tube`/`hollow`, flood-search `diagonal` or model substitutions each fails the
  matching fixture tests.
