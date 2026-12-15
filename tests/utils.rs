//! Port of gdpc `tests/test_utils.py`. Test names map one-to-one.

use std::cell::RefCell;

use gdrc::utils::{
    OrderedByLookupDict, clamp, eager_all, eager_any, non_zero_sign, read_file_bytes,
    rotate_sequence, sign, with_retries,
};

#[test]
fn test_sign() {
    let ints: Vec<i32> = [-5, -1, 0, 1, 7].into_iter().map(sign).collect();
    assert_eq!(ints, [-1, -1, 0, 1, 1]);
    let floats: Vec<i32> = [-0.5, 0.0, 2.5].into_iter().map(sign).collect();
    assert_eq!(floats, [-1, 0, 1]);
}

#[test]
fn test_non_zero_sign() {
    let ints: Vec<i32> = [-5, -1, 0, 1, 7].into_iter().map(non_zero_sign).collect();
    assert_eq!(ints, [-1, -1, 1, 1, 1]);
    let floats: Vec<i32> = [-0.5, 0.0, 2.5].into_iter().map(non_zero_sign).collect();
    assert_eq!(floats, [-1, 1, 1]);
}

#[test]
fn test_clamp() {
    assert_eq!(clamp(5, 0, 10), 5);
    assert_eq!(clamp(-3, 0, 10), 0);
    assert_eq!(clamp(13, 0, 10), 10);
    assert!((clamp(0.5, 1.0, 2.0) - 1.0_f64).abs() < f64::EPSILON);
}

#[test]
fn test_clamp_inverted_range_returns_minimum() {
    assert_eq!(clamp(5, 10, 0), 10);
    assert_eq!(clamp(-5, 10, 0), 10);
}

#[test]
fn test_eager_all_evaluates_everything() {
    let seen = RefCell::new(Vec::new());
    let check = |v: i32| {
        seen.borrow_mut().push(v);
        v > 0
    };
    assert!(!eager_all([1, -1, 2].into_iter().map(check)));
    assert_eq!(*seen.borrow(), [1, -1, 2]);
    assert!(eager_all(std::iter::empty()));
}

#[test]
fn test_eager_any_evaluates_everything() {
    let seen = RefCell::new(Vec::new());
    let check = |v: i32| {
        seen.borrow_mut().push(v);
        v > 0
    };
    assert!(eager_any([1, -1, 2].into_iter().map(check)));
    assert_eq!(*seen.borrow(), [1, -1, 2]);
    assert!(!eager_any(std::iter::empty()));
}

#[derive(Debug, PartialEq)]
enum TestError {
    Value(usize),
    Key,
}

#[test]
fn test_with_retries_succeeds_after_failures() {
    let mut attempts = 0;
    let mut retry_calls = Vec::new();
    let result = with_retries(
        || {
            attempts += 1;
            if attempts < 3 {
                Err(TestError::Value(attempts))
            } else {
                Ok("ok")
            }
        },
        |e| matches!(e, TestError::Value(_)),
        5,
        |e, n| retry_calls.push((format!("{e:?}"), n)),
    );
    assert_eq!(result, Ok("ok"));
    assert_eq!(
        retry_calls,
        [("Value(1)".to_owned(), 5), ("Value(2)".to_owned(), 4)]
    );
}

#[test]
fn test_with_retries_reraises_last_error() {
    let mut attempts = 0;
    let mut retry_calls = Vec::new();
    let result: Result<(), _> = with_retries(
        || {
            attempts += 1;
            Err(TestError::Value(attempts))
        },
        |e| matches!(e, TestError::Value(_)),
        2,
        |e, n| retry_calls.push((format!("{e:?}"), n)),
    );
    assert_eq!(result, Err(TestError::Value(3)));
    assert_eq!(
        retry_calls,
        [("Value(1)".to_owned(), 2), ("Value(2)".to_owned(), 1)]
    );
}

#[test]
fn test_with_retries_zero_retries_calls_once() {
    let mut attempts = 0;
    let result: Result<(), _> = with_retries(
        || {
            attempts += 1;
            Err(TestError::Value(0))
        },
        |_| true,
        0,
        |_, _| {},
    );
    assert!(result.is_err());
    assert_eq!(attempts, 1);
}

#[test]
fn test_with_retries_other_exception_not_retried() {
    let mut attempts = 0;
    let result: Result<(), _> = with_retries(
        || {
            attempts += 1;
            Err(TestError::Key)
        },
        |e| matches!(e, TestError::Value(_)),
        3,
        |_, _| {},
    );
    assert_eq!(result, Err(TestError::Key));
    assert_eq!(attempts, 1);
}

fn items<K: Clone + std::hash::Hash + Eq, V: Clone>(d: &OrderedByLookupDict<K, V>) -> Vec<(K, V)> {
    d.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

#[test]
fn test_ordered_by_lookup_dict_evicts_least_recently_looked_up() {
    let mut d = OrderedByLookupDict::new(3);
    d.insert("a", 1);
    d.insert("b", 2);
    d.insert("c", 3);
    assert_eq!(d.get(&"a"), Some(&1));
    d.insert("d", 4);
    assert_eq!(items(&d), [("c", 3), ("a", 1), ("d", 4)]);
}

#[test]
fn test_ordered_by_lookup_dict_set_existing_moves_to_end() {
    let mut d = OrderedByLookupDict::new(3);
    d.insert("a", 1);
    d.insert("b", 2);
    d.insert("a", 10);
    assert_eq!(items(&d), [("b", 2), ("a", 10)]);
}

#[test]
fn test_ordered_by_lookup_dict_zero_max_size_is_unbounded() {
    let mut d = OrderedByLookupDict::new(0);
    for i in 0..100 {
        d.insert(i, i);
    }
    assert_eq!(d.len(), 100);
}

#[test]
fn test_ordered_by_lookup_dict_shrinking_max_size_evicts_oldest() {
    let mut d = OrderedByLookupDict::new(0);
    for i in 0..5 {
        d.insert(i, i);
    }
    d.set_max_size(2);
    assert_eq!(d.keys().copied().collect::<Vec<_>>(), [3, 4]);
    assert_eq!(d.max_size(), 2);
}

#[test]
fn test_ordered_by_lookup_dict_contains_and_get_do_not_reorder() {
    // Python's `in` and `.get()` map to `contains_key` and `peek`.
    let mut d = OrderedByLookupDict::new(2);
    d.insert("a", 1);
    d.insert("b", 2);
    assert!(d.contains_key(&"a"));
    assert_eq!(d.peek(&"a"), Some(&1));
    d.insert("c", 3);
    assert_eq!(d.keys().copied().collect::<Vec<_>>(), ["b", "c"]);
}

#[test]
fn test_read_file_bytes() {
    let dir = std::env::temp_dir().join(format!("gdrc-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.bin");
    std::fs::write(&path, b"\x00\x01abc").unwrap();
    assert_eq!(read_file_bytes(&path).unwrap(), b"\x00\x01abc");
    assert_eq!(
        read_file_bytes(path.to_str().unwrap()).unwrap(),
        b"\x00\x01abc"
    );
}

#[test]
fn test_rotate_sequence() {
    let cases: [(isize, [i32; 4]); 7] = [
        (0, [1, 2, 3, 4]),
        (1, [2, 3, 4, 1]),
        (3, [4, 1, 2, 3]),
        (4, [1, 2, 3, 4]),
        (6, [1, 2, 3, 4]),
        (-1, [4, 1, 2, 3]),
        (-6, [1, 2, 3, 4]),
    ];
    for (n, expected) in cases {
        let rotated: Vec<i32> = rotate_sequence(&[1, 2, 3, 4], n).copied().collect();
        assert_eq!(rotated, expected, "n = {n}");
    }
}

#[test]
fn test_rotate_sequence_default_and_empty() {
    let rotated: Vec<i32> = rotate_sequence(&[1, 2, 3], 1).copied().collect();
    assert_eq!(rotated, [2, 3, 1]);
    assert_eq!(rotate_sequence::<i32>(&[], 2).count(), 0);
}
