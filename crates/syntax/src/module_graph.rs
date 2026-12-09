//! Dependency-first ordering of an already resolved local module graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphError {
    Budget,
    InvalidTarget { from: usize, to: usize },
    Cycle(Vec<usize>),
}

#[derive(Clone, Copy, Debug)]
pub struct GraphLimits {
    pub nodes: usize,
    pub edges: usize,
    pub depth: usize,
}

/// Each adjacency list contains direct dependencies in source order.
/// Every node is emitted once; dependencies precede their importers.
pub fn dependency_order(
    edges: &[Vec<usize>],
    limits: GraphLimits,
) -> Result<Vec<usize>, GraphError> {
    if edges.len() > limits.nodes {
        return Err(GraphError::Budget);
    }
    let mut remaining = limits.edges;
    for (from, deps) in edges.iter().enumerate() {
        remaining = remaining.checked_sub(deps.len()).ok_or(GraphError::Budget)?;
        for &to in deps {
            if to >= edges.len() {
                return Err(GraphError::InvalidTarget { from, to });
            }
        }
    }
    let mut state = vec![0u8; edges.len()];
    let mut height = vec![0usize; edges.len()];
    let mut order = Vec::with_capacity(edges.len());
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for root in 0..edges.len() {
        if state[root] != 0 {
            continue;
        }
        if limits.depth == 0 {
            return Err(GraphError::Budget);
        }
        state[root] = 1;
        stack.push((root, 0));
        while let Some(&(node, next)) = stack.last() {
            if next == edges[node].len() {
                let h = edges[node].iter().map(|&d| height[d]).max().unwrap_or(0);
                height[node] = h.checked_add(1).ok_or(GraphError::Budget)?;
                if height[node] > limits.depth {
                    return Err(GraphError::Budget);
                }
                state[node] = 2;
                order.push(node);
                stack.pop();
                continue;
            }
            stack.last_mut().expect("nonempty stack").1 += 1;
            let dep = edges[node][next];
            match state[dep] {
                0 => {
                    if stack.len() >= limits.depth {
                        return Err(GraphError::Budget);
                    }
                    state[dep] = 1;
                    stack.push((dep, 0));
                }
                1 => {
                    let mut cycle: Vec<_> = stack.iter().map(|&(n, _)| n)
                        .skip_while(|&n| n != dep).collect();
                    cycle.push(dep);
                    return Err(GraphError::Cycle(cycle));
                }
                _ => {}
            }
        }
    }
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;
    const LIMITS: GraphLimits = GraphLimits { nodes: 8, edges: 16, depth: 8 };

    #[test]
    fn diamond_is_ordered_once() {
        let graph = vec![vec![1, 2], vec![3], vec![3], vec![]];
        assert_eq!(dependency_order(&graph, LIMITS), Ok(vec![3, 1, 2, 0]));
    }

    #[test]
    fn rejects_cycles_and_invalid_edges() {
        assert_eq!(dependency_order(&[vec![1], vec![0]], LIMITS),
            Err(GraphError::Cycle(vec![0, 1, 0])));
        assert_eq!(dependency_order(&[vec![0]], LIMITS),
            Err(GraphError::Cycle(vec![0, 0])));
        assert_eq!(dependency_order(&[vec![1]], LIMITS),
            Err(GraphError::InvalidTarget { from: 0, to: 1 }));
    }

    #[test]
    fn budgets_include_previously_visited_dependencies() {
        let graph = vec![vec![], vec![0], vec![1]];
        assert_eq!(dependency_order(&graph, GraphLimits { depth: 2, ..LIMITS }),
            Err(GraphError::Budget));
        assert_eq!(dependency_order(&graph, GraphLimits { nodes: 2, ..LIMITS }),
            Err(GraphError::Budget));
        assert_eq!(dependency_order(&graph, GraphLimits { edges: 1, ..LIMITS }),
            Err(GraphError::Budget));
    }
}


/// Propagate exact source-change seeds to all transitive importers.
/// This is an in-memory invalidation primitive, not a persistent cache key.
pub fn affected_modules(
    edges: &[Vec<usize>], changed: &[bool], limits: GraphLimits,
) -> Result<Vec<bool>, GraphError> {
    let order = dependency_order(edges, limits)?;
    if changed.len() != edges.len() {
        return Err(GraphError::Budget);
    }
    let mut affected = changed.to_vec();
    for node in order {
        affected[node] = affected[node] || edges[node].iter().any(|&dep| affected[dep]);
    }
    Ok(affected)
}

#[cfg(test)]
mod invalidation_tests {
    use super::*;
    const LIMITS: GraphLimits = GraphLimits { nodes: 8, edges: 16, depth: 8 };

    #[test]
    fn private_branch_change_preserves_unrelated_modules() {
        let edges = vec![vec![1, 2], vec![3], vec![3], vec![]];
        assert_eq!(affected_modules(&edges, &[false, true, false, false], LIMITS),
            Ok(vec![true, true, false, false]));
        assert_eq!(affected_modules(&edges, &[false, false, false, true], LIMITS),
            Ok(vec![true, true, true, true]));
        assert_eq!(affected_modules(&edges, &[false; 4], LIMITS), Ok(vec![false; 4]));
    }

    #[test]
    fn invalidation_rejects_invalid_graph_or_seed_count() {
        assert!(affected_modules(&[vec![0]], &[true], LIMITS).is_err());
        assert!(affected_modules(&[vec![]], &[], LIMITS).is_err());
    }
}
