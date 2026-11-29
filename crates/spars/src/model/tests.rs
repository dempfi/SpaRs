use super::*;

#[test]
fn vector_keys_reject_mismatched_or_unsorted_arrays() {
    assert!(VectorKeys::new(vec![1, 2], vec![0]).is_err());
    assert!(VectorKeys::new(vec![2, 1], vec![0, 1]).is_err());
    assert!(VectorKeys::new(vec![1, 1], vec![0, 1]).is_err());
    let keys = VectorKeys::new(vec![3, 7, 9], vec![2, 0, 1]).unwrap();
    assert_eq!(
        [3, 7, 9, 5].map(|key| keys.get(key)),
        [Some(2), Some(0), Some(1), None]
    );
}

#[test]
fn vector_keys_from_manifest_match_the_map_they_came_from() {
    let map = HashMap::from([(9, 1), (3, 2), (7, 0)]);
    let keys = VectorKeys::from_map(map.clone()).unwrap();
    for (key, row) in map {
        assert_eq!(keys.get(key), Some(row));
    }
}

#[cfg(target_pointer_width = "64")]
#[test]
fn vector_rows_beyond_u32_are_rejected_not_truncated() {
    let map = HashMap::from([(1, u32::MAX as usize + 1)]);
    assert!(VectorKeys::from_map(map).is_err());
}

#[test]
fn tensors_reject_empty_overflowing_or_nonfinite_data() {
    assert!(Tensor::admit(2, "embed", vec![0, 4], vec![]).is_err());
    assert!(Tensor::admit(2, "vectors", vec![0, 4], vec![]).is_err());
    assert!(Tensor::admit(2, "embed", vec![usize::MAX, 2], vec![0.]).is_err());
    assert!(Tensor::admit(2, "embed", vec![2, 2], vec![0.; 3]).is_err());
    assert!(Tensor::admit(2, "embed", vec![1, 2], vec![0., f32::NAN]).is_err());
    assert!(Tensor::admit(1, "vectors", vec![0, 0], vec![]).is_err());
    assert!(Tensor::admit(2, "vectors", vec![0, 0], vec![]).is_ok());
    assert!(Tensor::admit(2, "embed", vec![1, 2], vec![0., 1.]).is_ok());
}
