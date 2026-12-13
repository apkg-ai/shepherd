use std::collections::{HashMap, HashSet};

use super::find_cycle;

fn reaches(edges: &[(u32, u32)], from: u32, to: u32) -> bool {
    let mut adjacent: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(a, b) in edges {
        adjacent.entry(a).or_default().push(b);
    }
    let mut stack = vec![from];
    let mut seen = HashSet::new();
    while let Some(node) = stack.pop() {
        if node == to {
            return true;
        }
        if seen.insert(node) {
            stack.extend(adjacent.get(&node).into_iter().flatten());
        }
    }
    false
}

// An edge a→b is on a cycle exactly when b reaches a.
fn on_cycle(edges: &[(u32, u32)], index: usize) -> bool {
    let (from, to) = edges[index];
    reaches(edges, to, from)
}

fn has_cycle(edges: &[(u32, u32)]) -> bool {
    (0..edges.len()).any(|index| on_cycle(edges, index))
}

#[test]
fn acyclic_graphs_have_no_cycle() {
    let cases: [&[(u32, u32)]; 4] = [
        &[],
        &[(1, 2), (2, 3), (3, 4)],
        &[(1, 2), (1, 3), (2, 4), (3, 4)],
        &[(1, 2), (3, 4), (5, 4)],
    ];
    for edges in cases {
        assert_eq!(find_cycle(edges), None, "{edges:?}");
    }
}

#[test]
fn reports_an_edge_on_the_cycle() {
    let cases: [&[(u32, u32)]; 4] = [
        &[(7, 7)],
        &[(1, 2), (2, 1)],
        &[(1, 2), (2, 3), (3, 4), (4, 2), (4, 5)],
        &[(9, 1), (8, 9), (1, 2), (2, 3), (3, 1)],
    ];
    for edges in cases {
        let index = find_cycle(edges).unwrap_or_else(|| panic!("cycle missed: {edges:?}"));
        assert!(on_cycle(edges, index), "{edges:?} reported {index}");
    }
}

// Every HashMap gets its own seed: repeated calls would expose map order.
#[test]
fn reports_the_same_edge_every_time() {
    let edges = [(1, 2), (2, 3), (3, 1), (5, 6), (6, 5)];
    let first = find_cycle(&edges);
    for _ in 0..50 {
        assert_eq!(find_cycle(&edges), first);
    }
}

// Fixed-seed xorshift keeps the cases reproducible without a dependency.
fn graphs() -> impl Iterator<Item = Vec<(u32, u32)>> {
    let mut state: u64 = 0x5eed_0f0d_a65e;
    let mut next = move |bound: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % bound
    };
    (0..500).map(move |_| {
        let nodes = 1 + next(12);
        (0..next(20))
            .map(|_| (next(nodes) as u32, next(nodes) as u32))
            .collect()
    })
}

#[test]
fn agrees_with_a_reference_search_on_random_graphs() {
    for edges in graphs() {
        match find_cycle(&edges) {
            Some(index) => assert!(on_cycle(&edges, index), "{edges:?} reported {index}"),
            None => assert!(!has_cycle(&edges), "cycle missed: {edges:?}"),
        }
    }
}
