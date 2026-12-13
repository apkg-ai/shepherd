use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// Index of an edge that lies on a cycle, if the directed edges contain one.
/// Kahn's algorithm over endpoints only, so memory grows with the edge count
/// and never with the records the edges come from.
pub fn find_cycle<N: Copy + Eq + Hash>(edges: &[(N, N)]) -> Option<usize> {
    let mut indegree: HashMap<N, usize> = HashMap::new();
    let mut outgoing: HashMap<N, Vec<usize>> = HashMap::new();
    for (index, &(from, to)) in edges.iter().enumerate() {
        indegree.entry(from).or_insert(0);
        *indegree.entry(to).or_insert(0) += 1;
        outgoing.entry(from).or_default().push(index);
    }
    let mut ready: Vec<N> = indegree
        .iter()
        .filter(|&(_, &degree)| degree == 0)
        .map(|(&node, _)| node)
        .collect();
    while let Some(node) = ready.pop() {
        indegree.remove(&node);
        for &index in outgoing.get(&node).into_iter().flatten() {
            let next = edges[index].1;
            if let Some(degree) = indegree.get_mut(&next) {
                *degree -= 1;
                if *degree == 0 {
                    ready.push(next);
                }
            }
        }
    }
    // Every node left keeps a predecessor that is also left, so walking
    // predecessors must revisit a node, and the edge into it closes a cycle.
    let incoming: HashMap<N, usize> = edges
        .iter()
        .enumerate()
        .filter(|(_, (from, to))| indegree.contains_key(from) && indegree.contains_key(to))
        .map(|(index, &(_, to))| (to, index))
        .collect();
    // Start from the first remaining edge, not map order, so a graph always
    // reports the same edge.
    let (_, mut node) = *edges
        .iter()
        .find(|(from, to)| indegree.contains_key(from) && indegree.contains_key(to))?;
    let mut seen = HashSet::new();
    while seen.insert(node) {
        node = edges[incoming[&node]].0;
    }
    Some(incoming[&node])
}

#[cfg(test)]
mod tests;
