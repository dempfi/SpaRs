use super::*;
use crate::{ByteOffset, CodePointOffset, Token};

fn reattached(arcs: &[(usize, &str)]) -> Vec<(usize, String)> {
    let tokens = arcs.iter().enumerate().map(|(i, (head, dep))| {
        let mut token = Token::new(
            ByteOffset(i),
            ByteOffset(i + 1),
            CodePointOffset(i),
            "x".into(),
        );
        token.head = Some(TokenIndex(*head));
        token.dep = Some((*dep).into());
        token
    });
    let mut doc = Doc {
        text: "x".repeat(arcs.len()),
        tokens: tokens.collect(),
        entities: None,
        sentences: None,
        noun_chunks: None,
        tensor: Vec::new(),
        span_groups: Default::default(),
        dependency_index: Default::default(),
    };
    deprojectivize(&mut doc).unwrap();
    doc.tokens
        .into_iter()
        .map(|token| (token.head.unwrap().0, token.dep.unwrap()))
        .collect()
}

fn ancestors(heads: &[usize], word: usize) -> Vec<usize> {
    std::iter::successors(Some(word), |&i| (heads[i] != i).then_some(heads[i]))
        .take(heads.len() + 1)
        .collect()
}

#[test]
fn a_span_covers_a_word_and_all_its_descendants_in_every_small_tree() {
    for n in 1_usize..=5 {
        for assignment in 0..n.pow(n as u32) {
            let heads: Vec<_> = (0..n).map(|i| assignment / n.pow(i as u32) % n).collect();
            let ancestors: Vec<_> = (0..n).map(|i| ancestors(&heads, i)).collect();
            if ancestors.iter().any(|path| path.len() > n) {
                continue;
            }
            let expected: Vec<_> = (0..n)
                .map(|head| {
                    let below = || (0..n).filter(|&i| ancestors[i].contains(&head));
                    below().min().unwrap()..=below().max().unwrap()
                })
                .collect();
            assert_eq!(subtree_spans(&heads), expected, "heads: {heads:?}");
        }
    }
}

#[test]
fn a_long_chain_beside_a_decorated_arc_is_walked_once() {
    let n = 1_000_000;
    let chain = (3..n).map(|i| (i - 1, "mo"));
    let arcs: Vec<_> = [(0, "ROOT"), (0, "oa||oc"), (0, "oc")]
        .into_iter()
        .chain(chain)
        .collect();
    assert_eq!(reattached(&arcs)[1], (2, "oa".into()));
}

#[test]
fn a_decorated_arc_moves_to_the_nearest_descendant_with_its_label() {
    let arcs = reattached(&[(0, "ROOT"), (0, "oa||oc"), (0, "mo"), (0, "oc")]);
    assert_eq!(arcs[1], (3, "oa".into()));
}

#[test]
fn a_decorated_arc_without_a_matching_descendant_keeps_its_head() {
    let arcs = reattached(&[(0, "ROOT"), (0, "oa||oc"), (0, "mo")]);
    assert_eq!(arcs[1], (0, "oa".into()));
}

#[test]
fn a_word_already_moved_out_of_a_span_is_not_searched_there() {
    let arcs = reattached(&[
        (0, "ROOT"),
        (0, "oa||oc"),
        (0, "mo"),
        (0, "oc"),
        (0, "re||oa"),
    ]);
    assert_eq!(arcs[1], (3, "oa".into()));
    assert_eq!(arcs[4], (0, "re".into()));
}
