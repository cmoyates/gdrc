# Porting notes: gdpc → gdrc

gdrc is a port of [gdpc](https://github.com/avdstaaij/gdpc) 8.1.0 (MIT, see `LICENSE-GDPC`).
The behavior reference is the characterization suite in the gdpc fork (`cmoyates/gdpc`,
branch `characterization-tests`, `tests/`). Each Python test has a Rust test of the same name
in `tests/<module>.rs`.

Naming: gdpc's camelCase becomes snake_case (`nonZeroSign` → `non_zero_sign`). Exceptions
become `Result` with error enums.

## utils

| gdpc | gdrc |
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
  is dropped because gdpc never uses it.
- `visualizeMaps` (deprecated, matplotlib/OpenCV), `normalized` (unused numpy helper),
  `isIterable` and `isSequence` (duck-typing checks; Rust types make them unnecessary) are not
  ported.

Preserved quirks:
- `clamp` with `minimum > maximum` returns `minimum` instead of panicking like `Ord::clamp`.
- `rotate_sequence` does not wrap: `|n| >= len` leaves the sequence unchanged.
- In `OrderedByLookupDict`, only `get` and `insert` count as look-ups, not `peek` or
  `contains_key`.
