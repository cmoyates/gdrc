# gdrc checklist: likely costs and what must not change

Use the rows as hypotheses; pick the ones the profile supports.

## Shapes (`vector_tools.rs`)

| Signal | Change to try | Must stay identical |
| --- | --- | --- |
| Time grows far faster than the output (e.g. `line_wide`) | Find the dense intermediate (a `Grid` sized by the bounding box, a full-volume scan) and replace it with work proportional to the output, or bound the grid tightly. | The exact point set **and order**; gdpc's duplicates; the same overflow errors for extreme coordinates. |
| Many small `Vec`s, `collect` then dedupe/sort | Reserve from a known count, write into one buffer, avoid intermediate collections. Sort only if gdpc's order requires it. | Order and duplicates (several shapes deliberately keep gdpc's duplicate axis points). |
| Checked arithmetic on every point (`try_add` chains) | Check the bounds once per shape (e.g. prove the whole box fits in `i32`) and use plain ops inside, still behind `TryArith` at the boundary. | Any input that overflowed before must still return the same error, at the same point. |
| Flood fill (`filled_2d/3d`) slow per point | Dense bitset over the bounding box instead of hashing; reuse a work stack. | Visit order where it affects output order; the "bounding box" semantics and `include_input_points`. |
| Box iterators (`points`, `shell`, `wireframe`) | Simple nested loops instead of iterator adaptors; no per-point `Result`. | Iteration order (x, y, z nesting as gdpc). |

## Blocks and transforms (`block.rs`, `block_state_tools.rs`, `transform.rs`)

| Signal | Change to try | Must stay identical |
| --- | --- | --- |
| `Block::transformed` clones then edits strings | Skip blocks with no orientation states; transform in place; compare against `&'static str` tables before allocating. | `BlockStates` key order; quirks of `rotation` (reduced mod 16 only when flipped, see `PORTING.md`). |
| `Display`/`state_string` allocate per state | Write directly into the formatter or one `String`; no `Vec<String>` + `join`. | The exact text, including Python-`repr` quoting in request bodies. |
| Identity transform still does work | Fast path for `Transform::default()` / `Rotation::Zero` without flips. | Results equal to the general path. |

## World reading (`nbt.rs`, `world_slice.rs`)

| Signal | Change to try | Must stay identical |
| --- | --- | --- |
| NBT decode allocates per tag | Pre-size vectors from the length prefixes (bounded, the input is untrusted); avoid copying arrays twice. | Error behavior on truncated or malicious input: keep the bounds checks. |
| `from_nbt` cost ∝ whole slice | Parse sections lazily or store palettes and packed indices instead of expanded blocks. | Every `get_block`/`get_biome` result, heightmaps, block entities. |
| `get_block` does a hash lookup + block construction per call | Cache the decoded palette `Block`s per section and clone (or share) them; precompute the bit-unpacking constants. | Results for positions outside the slice, numpy-style index quirks. |

## Editor path (`editor.rs`, `interface.rs`, `geometry.rs`)

| Signal | Change to try | Must stay identical |
| --- | --- | --- |
| Hundreds of ns per placed block | Profile `place_block*`: transform, `Block::transformed` per block (hoist it out of the loop when the block is the same), `pick`, cache insert/evict, buffer insert. | Request bodies and their order (the replay fixtures compare them), cache/buffer eviction order, palette picks in order. |
| Request body built with `Vec<String>` + `join` | Write into one pre-sized `String`. | The exact body bytes. |
| `OrderedBlocks` insert/evict is O(n) | Check the data structure; an index map or a generation counter. | Insertion-order semantics and the "re-placing moves to the end" behavior gdpc's dict has. |
| HTTP dominates | Not a library cost to optimize away here; note it. Batching is limited by gdpc's `buffer_limit` semantics. | Flush timing and the number of requests (fixtures check them). |

## Don't

- Don't change the fixtures or the tests to make a faster version pass.
- Don't swap `HashMap` hashers or add crates without asking (no new dependencies rule).
- Don't add global state, threads or caches that grow unbounded; the library's caller owns those choices (multithreaded flushing is already opt-in).
