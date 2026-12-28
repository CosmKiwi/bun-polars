//! Network & flow connectivity engine (cached CSR adjacency + `.graph.bin` binary serialization).

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::ops::ControlFlow;
use std::sync::OnceLock;

use geo::{Coord, Geometry, Point};
use rstar::{AABB, RTree, RTreeObject};

use crate::length::{CrsMode, geometry_length, validate_geographic_geometry};
use crate::proximity::{point_distance, search_envelopes};
use crate::wkb_io::parse_wkb;

/// Compact iterative path-compressed Union-Find (disjoint-set union).
struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        match self.rank[ra].cmp(&self.rank[rb]) {
            Ordering::Less => self.parent[ra] = rb,
            Ordering::Greater => self.parent[rb] = ra,
            Ordering::Equal => {
                self.parent[rb] = ra;
                self.rank[ra] += 1;
            }
        }
    }
}

const CSR_MAGIC: &[u8; 4] = b"CKGR";
const CSR_VERSION: u16 = 1;
const CSR_FLAG_DIRECTED: u16 = 1 << 0;
const CSR_FLAG_EDGE_IDS: u16 = 1 << 1;

/// Upper bound on dense node table size (`num_nodes`) enforced identically in
/// `NetworkGraph::from_edges()` and `NetworkGraph::from_csr_bytes()` to prevent
/// sparse `u32` IDs from triggering multi-GB allocations.
pub const MAX_GRAPH_NODES: u32 = 50_000_000;

#[derive(Debug, Clone, Copy)]
pub struct EdgeRecord {
    pub from: u32,
    pub to: u32,
    pub length_m: f64,
    pub is_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TraceDirection {
    #[default]
    Downstream,
    Upstream,
    Both,
}

impl TraceDirection {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "downstream" | "out" | "forward" => Ok(Self::Downstream),
            "upstream" | "in" | "backward" => Ok(Self::Upstream),
            "both" | "undirected" => Ok(Self::Both),
            other => Err(format!(
                "unsupported trace direction '{other}' (expected 'downstream', 'upstream', or 'both')"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CycleHandling {
    #[default]
    Break,
    Error,
}

impl CycleHandling {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "break" | "ignore" => Ok(Self::Break),
            "error" | "strict" => Ok(Self::Error),
            other => Err(format!(
                "unsupported cycleHandling '{other}' (expected 'break' or 'error')"
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TraceOpts {
    pub seeds: Vec<u32>,
    pub direction: TraceDirection,
    pub max_distance_m: Option<f64>,
    pub max_hops: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct ComponentsResult {
    pub component_id: Vec<u32>,
    pub component_size: Vec<u32>,
    pub is_isolated: Vec<bool>,
}

#[derive(Debug, Clone)]
pub struct TraceResult {
    pub is_reachable: Vec<bool>,
    pub hop_count: Vec<i32>,
    pub network_distance_m: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct FlowResult {
    pub cumulative_demand: Vec<f64>,
    pub upstream_edge_count: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct ShortestPathResult {
    pub node_ids: Vec<u32>,
    pub edge_indices: Vec<u32>,
    pub total_cost: f64,
}

#[derive(Clone, Debug)]
struct SnapNode {
    id: u32,
    coord: Coord<f64>,
}

impl RTreeObject for SnapNode {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_point([self.coord.x, self.coord.y])
    }
}

#[derive(Debug, Clone)]
struct CachedCsrAdjacency {
    fwd_row_ptr: Vec<usize>,
    fwd_edges: Vec<(usize, usize, f64)>, // (to_node, edge_idx, length_m)
    rev_row_ptr: Vec<usize>,
    rev_edges: Vec<(usize, usize, f64)>, // (from_node, edge_idx, length_m)
}

/// Topological or spatially-snapped directed/undirected network graph.
#[derive(Debug, Clone)]
pub struct NetworkGraph {
    pub directed: bool,
    pub num_nodes: u32,
    pub edges: Vec<EdgeRecord>,
    cached_adj: OnceLock<CachedCsrAdjacency>,
}

impl NetworkGraph {
    /// Builds a graph from explicit `from` / `to` node columns.
    pub fn from_edges(
        from_nodes: &[u32],
        to_nodes: &[u32],
        lengths_m: &[f64],
        is_open: Option<&[bool]>,
        directed: bool,
    ) -> Result<Self, String> {
        let n = from_nodes.len();
        if to_nodes.len() != n || lengths_m.len() != n {
            return Err("from_nodes, to_nodes, and lengths_m must have equal length".to_string());
        }
        if let Some(open) = is_open
            && open.len() != n
        {
            return Err("is_open length must match edge count".to_string());
        }

        let mut max_node = 0u32;
        let mut has_any = false;
        let mut edges = Vec::with_capacity(n);

        for i in 0..n {
            let from = from_nodes[i];
            let to = to_nodes[i];
            let length_m = lengths_m[i];
            if !length_m.is_finite() || length_m < 0.0 {
                return Err(format!(
                    "invalid edge length_m at index {i}: {length_m} (must be finite and >= 0)"
                ));
            }
            has_any = true;
            max_node = max_node.max(from).max(to);
            edges.push(EdgeRecord {
                from,
                to,
                length_m,
                is_open: is_open.is_none_or(|o| o[i]),
            });
        }

        let num_nodes = if has_any {
            let count = max_node
                .checked_add(1)
                .ok_or_else(|| "node ID overflow (u32::MAX is not allowed)".to_string())?;
            if count > MAX_GRAPH_NODES {
                return Err(format!(
                    "node count {count} exceeds MAX_GRAPH_NODES ({MAX_GRAPH_NODES}); remap sparse node IDs to dense 0..N indices"
                ));
            }
            count
        } else {
            0
        };

        Ok(Self {
            directed,
            num_nodes,
            edges,
            cached_adj: OnceLock::new(),
        })
    }

    /// Builds a graph by spatially snapping `LineString` start/end coordinates within
    /// `snap_tolerance_m` using an `rstar::RTree`.
    pub fn from_wkb_snapped(
        wkbs: &[Option<&[u8]>],
        snap_tolerance_m: f64,
        crs: CrsMode,
        is_open: Option<&[bool]>,
        directed: bool,
    ) -> Result<Self, String> {
        if let Some(open) = is_open
            && open.len() != wkbs.len()
        {
            return Err("is_open length must match geometry count".to_string());
        }

        if !snap_tolerance_m.is_finite() || snap_tolerance_m < 0.0 {
            return Err(format!(
                "invalid snap_tolerance_m: {snap_tolerance_m} (must be finite and >= 0)"
            ));
        }
        let tol_m = snap_tolerance_m;

        let mut tree: RTree<SnapNode> = RTree::new();
        let mut next_node_id = 0u32;
        let mut edges = Vec::with_capacity(wkbs.len());

        let mut get_or_insert_node = |raw_c: Coord<f64>, next_node_id: &mut u32| -> u32 {
            // Normalize geographic longitudes into [-180, 180) so queries crossing ±180°
            // match `proximity::search_envelopes()` in both directions.
            let c = if crs == CrsMode::Geographic && raw_c.x.is_finite() && raw_c.y.is_finite() {
                Coord {
                    x: (raw_c.x + 180.0).rem_euclid(360.0) - 180.0,
                    y: raw_c.y.clamp(-90.0, 90.0),
                }
            } else {
                raw_c
            };
            let envs = search_envelopes(c.x, c.y, tol_m, crs);
            let mut env_buf = [AABB::from_point([0.0, 0.0]); 2];
            let mut best: Option<(u32, f64)> = None;
            for &env in envs.as_slice(&mut env_buf) {
                let _ = tree.locate_in_envelope_intersecting_int(env, |cand| {
                    let d = point_distance(Point::from(c), Point::from(cand.coord), crs);
                    if d <= tol_m && best.is_none_or(|(_, bd)| d < bd) {
                        best = Some((cand.id, d));
                    }
                    ControlFlow::<()>::Continue(())
                });
            }
            if let Some((id, _)) = best {
                id
            } else {
                let id = *next_node_id;
                *next_node_id += 1;
                tree.insert(SnapNode { id, coord: c });
                id
            }
        };

        let push_disabled_placeholder = |edges: &mut Vec<EdgeRecord>, next_node_id: &mut u32| {
            let id = *next_node_id;
            *next_node_id += 1;
            edges.push(EdgeRecord {
                from: id,
                to: id,
                length_m: 0.0,
                is_open: false,
            });
        };

        for (i, opt_wkb) in wkbs.iter().enumerate() {
            let Some(bytes) = opt_wkb else {
                push_disabled_placeholder(&mut edges, &mut next_node_id);
                continue;
            };
            let geom = parse_wkb(bytes)?;
            if crs == CrsMode::Geographic {
                validate_geographic_geometry(&geom)?;
            }
            let endpoints = match &geom {
                Geometry::LineString(ls) if ls.0.len() >= 2 => {
                    Some((*ls.0.first().unwrap(), *ls.0.last().unwrap()))
                }
                Geometry::MultiLineString(mls) if !mls.0.is_empty() => {
                    let first = mls.0.first().and_then(|l| l.0.first()).copied();
                    let last = mls.0.last().and_then(|l| l.0.last()).copied();
                    first.zip(last)
                }
                _ => None,
            };
            let Some((start, end)) = endpoints else {
                push_disabled_placeholder(&mut edges, &mut next_node_id);
                continue;
            };
            let from = get_or_insert_node(start, &mut next_node_id);
            let to = get_or_insert_node(end, &mut next_node_id);
            let length_m = geometry_length(&geom, crs);
            edges.push(EdgeRecord {
                from,
                to,
                length_m,
                is_open: is_open.is_none_or(|o| o[i]),
            });
        }

        Ok(Self {
            directed,
            num_nodes: next_node_id,
            edges,
            cached_adj: OnceLock::new(),
        })
    }

    /// Computes weakly connected components across open edges via Union-Find.
    /// Returns per-edge `(component_id, component_size, is_isolated)`.
    pub fn connected_components(&self) -> ComponentsResult {
        let mut uf = UnionFind::new(self.num_nodes as usize);
        for e in &self.edges {
            if e.is_open {
                uf.union(e.from as usize, e.to as usize);
            }
        }

        let mut comp_counts = std::collections::HashMap::<usize, u32>::new();
        for e in &self.edges {
            if e.is_open {
                let root = uf.find(e.from as usize);
                *comp_counts.entry(root).or_insert(0) += 1;
            }
        }

        // Remap roots to dense 0..K component IDs for clean deterministic output.
        let mut root_to_id = std::collections::HashMap::<usize, u32>::new();
        let mut next_id = 0u32;

        let mut component_id = Vec::with_capacity(self.edges.len());
        let mut component_size = Vec::with_capacity(self.edges.len());
        let mut is_isolated = Vec::with_capacity(self.edges.len());

        for e in &self.edges {
            if !e.is_open {
                let cid = next_id;
                next_id += 1;
                component_id.push(cid);
                component_size.push(0);
                is_isolated.push(true);
                continue;
            }
            let root = uf.find(e.from as usize);
            let cid = *root_to_id.entry(root).or_insert_with(|| {
                let id = next_id;
                next_id += 1;
                id
            });
            let size = *comp_counts.get(&root).unwrap_or(&1);
            component_id.push(cid);
            component_size.push(size);
            is_isolated.push(size <= 1);
        }

        ComponentsResult {
            component_id,
            component_size,
            is_isolated,
        }
    }

    fn adjacency(&self) -> &CachedCsrAdjacency {
        self.cached_adj.get_or_init(|| {
            let n_nodes = self.num_nodes as usize;
            let mut fwd_counts = vec![0usize; n_nodes];
            let mut rev_counts = vec![0usize; n_nodes];
            let mut open_count = 0usize;
            for e in &self.edges {
                if e.is_open {
                    fwd_counts[e.from as usize] += 1;
                    rev_counts[e.to as usize] += 1;
                    open_count += 1;
                }
            }
            let mut fwd_row_ptr = vec![0usize; n_nodes + 1];
            let mut rev_row_ptr = vec![0usize; n_nodes + 1];
            for i in 0..n_nodes {
                fwd_row_ptr[i + 1] = fwd_row_ptr[i] + fwd_counts[i];
                rev_row_ptr[i + 1] = rev_row_ptr[i] + rev_counts[i];
            }
            let mut fwd_cursor = fwd_row_ptr[..n_nodes].to_vec();
            let mut rev_cursor = rev_row_ptr[..n_nodes].to_vec();
            let mut fwd_edges = vec![(0usize, 0usize, 0.0f64); open_count];
            let mut rev_edges = vec![(0usize, 0usize, 0.0f64); open_count];
            for (ei, e) in self.edges.iter().enumerate() {
                if !e.is_open {
                    continue;
                }
                let u = e.from as usize;
                let v = e.to as usize;
                let fs = fwd_cursor[u];
                fwd_cursor[u] += 1;
                fwd_edges[fs] = (v, ei, e.length_m);

                let rs = rev_cursor[v];
                rev_cursor[v] += 1;
                rev_edges[rs] = (u, ei, e.length_m);
            }
            CachedCsrAdjacency {
                fwd_row_ptr,
                fwd_edges,
                rev_row_ptr,
                rev_edges,
            }
        })
    }

    /// Runs upstream/downstream/both Dijkstra traversal from `opts.seeds` respecting
    /// `is_open`, `max_distance_m`, and `max_hops`. Returns per-edge reachability metrics.
    pub fn trace(&self, opts: &TraceOpts) -> TraceResult {
        let n_nodes = self.num_nodes as usize;
        let adj = self.adjacency();

        let dir = if self.directed {
            opts.direction
        } else {
            TraceDirection::Both
        };

        #[derive(Clone, Copy)]
        struct State {
            dist: f64,
            hops: u32,
            node: usize,
        }
        impl PartialEq for State {
            fn eq(&self, other: &Self) -> bool {
                self.dist == other.dist && self.hops == other.hops && self.node == other.node
            }
        }
        impl Eq for State {}
        impl PartialOrd for State {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for State {
            fn cmp(&self, other: &Self) -> Ordering {
                other
                    .dist
                    .total_cmp(&self.dist)
                    .then_with(|| other.hops.cmp(&self.hops))
            }
        }

        let mut best_dist = vec![f64::INFINITY; n_nodes];
        let mut heap = BinaryHeap::new();

        for &seed in &opts.seeds {
            let s = seed as usize;
            if s < n_nodes {
                best_dist[s] = 0.0;
                heap.push(State {
                    dist: 0.0,
                    hops: 0,
                    node: s,
                });
            }
        }

        let mut edge_reachable = vec![false; self.edges.len()];
        let mut edge_hops = vec![-1i32; self.edges.len()];
        let mut edge_dist = vec![f64::NAN; self.edges.len()];

        while let Some(State { dist, hops, node }) = heap.pop() {
            if dist > best_dist[node] {
                continue;
            }
            if opts.max_hops.is_some_and(|mh| hops >= mh) {
                continue;
            }

            let mut visit = |next: usize, edge_idx: usize, w: f64| {
                let nd = dist + w;
                let nh = hops + 1;
                if opts.max_distance_m.is_some_and(|md| nd > md) {
                    return;
                }
                if !edge_reachable[edge_idx] || nd < edge_dist[edge_idx] {
                    edge_reachable[edge_idx] = true;
                    edge_hops[edge_idx] = nh as i32;
                    edge_dist[edge_idx] = nd;
                }
                if nd < best_dist[next] {
                    best_dist[next] = nd;
                    heap.push(State {
                        dist: nd,
                        hops: nh,
                        node: next,
                    });
                }
            };

            if matches!(dir, TraceDirection::Downstream | TraceDirection::Both) {
                for &(next, edge_idx, w) in
                    &adj.fwd_edges[adj.fwd_row_ptr[node]..adj.fwd_row_ptr[node + 1]]
                {
                    visit(next, edge_idx, w);
                }
            }
            if matches!(dir, TraceDirection::Upstream | TraceDirection::Both) {
                for &(next, edge_idx, w) in
                    &adj.rev_edges[adj.rev_row_ptr[node]..adj.rev_row_ptr[node + 1]]
                {
                    visit(next, edge_idx, w);
                }
            }
        }

        TraceResult {
            is_reachable: edge_reachable,
            hop_count: edge_hops,
            network_distance_m: edge_dist,
        }
    }

    /// Sparse variant of `trace()` returning only the sorted `u32` indices of reachable edges.
    pub fn trace_reachable_edge_ids(&self, opts: &TraceOpts) -> Vec<u32> {
        let tr = self.trace(opts);
        tr.is_reachable
            .iter()
            .enumerate()
            .filter_map(|(i, &r)| r.then_some(i as u32))
            .collect()
    }

    /// Accumulates per-edge demand downstream in topological order (from extremities to outfalls).
    ///
    /// ### Flow-Conservation & Cycle-Breaking Contract
    /// - Requires a directed graph (`self.directed == true`) and finite `demand_per_edge` values.
    /// - At any branching (fan-out) node `u` with `k` outgoing DAG edges, incoming `node_demand[u]`
    ///   is split evenly (`node_demand[u] / k`) across each outgoing edge before adding that edge's
    ///   own local demand. Thus **total demand arriving at all sink nodes (`out_degree == 0`)
    ///   equals `sum(demand_per_edge[e])` over all open edges** (exact sink-total conservation).
    /// - Under `CycleHandling::Error`, any directed cycle (including self-loops) returns an error.
    /// - Under `CycleHandling::Break`, computes strongly connected components (iterative Tarjan SCC)
    ///   and deterministically breaks back-edges inside each cycle via iterative DFS starting from
    ///   the lowest-ID entry node (preferring nodes with external incoming edges, traversing edges
    ///   in ascending `edge_idx` order). Broken back-edges retain `cumulative_demand[ei] = own`
    ///   and pre-credit their local demand into `e.to` so upstream demand entering a cycle flows
    ///   through into all downstream DAG branches with zero silently dropped demand.
    pub fn accumulate_flow(
        &self,
        demand_per_edge: &[f64],
        cycle_handling: CycleHandling,
    ) -> Result<FlowResult, String> {
        if !self.directed {
            return Err(
                "accumulateFlow requires a directed NetworkGraph (pass directed: true)".to_string(),
            );
        }
        if demand_per_edge.len() != self.edges.len() {
            return Err(format!(
                "demand length ({}) != edge count ({})",
                demand_per_edge.len(),
                self.edges.len()
            ));
        }
        for (i, &d) in demand_per_edge.iter().enumerate() {
            if !d.is_finite() {
                return Err(format!(
                    "invalid demand_per_edge at index {i}: {d} (must be finite)"
                ));
            }
        }

        let n_nodes = self.num_nodes as usize;
        let mut all_out: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
        let mut has_self_loop = false;
        let mut is_broken = vec![false; self.edges.len()];

        for (ei, e) in self.edges.iter().enumerate() {
            if !e.is_open {
                continue;
            }
            if e.from == e.to {
                has_self_loop = true;
                is_broken[ei] = true;
            } else {
                all_out[e.from as usize].push(ei);
            }
        }

        // Iterative Tarjan's SCC over open non-self-loop edges (safe for deep 100k+ node chains).
        let mut index_counter = 0u32;
        let mut indices = vec![u32::MAX; n_nodes];
        let mut lowlink = vec![0u32; n_nodes];
        let mut on_stack = vec![false; n_nodes];
        let mut tarjan_stack: Vec<usize> = Vec::new();
        let mut scc_id = vec![u32::MAX; n_nodes];
        let mut sccs: Vec<Vec<usize>> = Vec::new();
        let mut call_stack: Vec<(usize, usize)> = Vec::new();

        for start in 0..n_nodes {
            if indices[start] != u32::MAX {
                continue;
            }
            indices[start] = index_counter;
            lowlink[start] = index_counter;
            index_counter += 1;
            tarjan_stack.push(start);
            on_stack[start] = true;
            call_stack.push((start, 0));

            while let Some((u, next_i)) = call_stack.last_mut() {
                let u_node = *u;
                if *next_i < all_out[u_node].len() {
                    let ei = all_out[u_node][*next_i];
                    *next_i += 1;
                    let v = self.edges[ei].to as usize;
                    if indices[v] == u32::MAX {
                        indices[v] = index_counter;
                        lowlink[v] = index_counter;
                        index_counter += 1;
                        tarjan_stack.push(v);
                        on_stack[v] = true;
                        call_stack.push((v, 0));
                    } else if on_stack[v] {
                        lowlink[u_node] = lowlink[u_node].min(indices[v]);
                    }
                } else {
                    call_stack.pop();
                    if let Some(&(parent, _)) = call_stack.last() {
                        lowlink[parent] = lowlink[parent].min(lowlink[u_node]);
                    }
                    if lowlink[u_node] == indices[u_node] {
                        let cid = sccs.len() as u32;
                        let mut comp = Vec::new();
                        while let Some(w) = tarjan_stack.pop() {
                            on_stack[w] = false;
                            scc_id[w] = cid;
                            comp.push(w);
                            if w == u_node {
                                break;
                            }
                        }
                        sccs.push(comp);
                    }
                }
            }
        }

        let has_nontrivial_scc = sccs.iter().any(|c| c.len() > 1);
        if (has_self_loop || has_nontrivial_scc) && cycle_handling == CycleHandling::Error {
            return Err("network graph contains a cycle".to_string());
        }

        // For CycleHandling::Break, deterministically break intra-SCC back-edges via iterative DFS.
        if has_nontrivial_scc {
            let mut has_ext_in = vec![false; n_nodes];
            for e in &self.edges {
                if e.is_open && e.from != e.to && scc_id[e.from as usize] != scc_id[e.to as usize] {
                    has_ext_in[e.to as usize] = true;
                }
            }

            let mut color = vec![0u8; n_nodes]; // 0 = unvisited, 1 = active (on DFS stack), 2 = done
            let mut dfs_stack: Vec<(usize, usize)> = Vec::new();

            for (cid_usize, comp) in sccs.iter().enumerate() {
                if comp.len() <= 1 {
                    continue;
                }
                let cid = cid_usize as u32;
                let mut ordered = comp.clone();
                // Deterministic root order: nodes with external upstream inflows first, then lowest node ID.
                ordered.sort_unstable_by_key(|&u| (!has_ext_in[u], u));

                for &root in &ordered {
                    if color[root] != 0 {
                        continue;
                    }
                    color[root] = 1;
                    dfs_stack.push((root, 0));

                    while let Some((u, next_i)) = dfs_stack.last_mut() {
                        let u_node = *u;
                        if *next_i < all_out[u_node].len() {
                            let ei = all_out[u_node][*next_i];
                            *next_i += 1;
                            let v = self.edges[ei].to as usize;
                            if scc_id[v] != cid {
                                continue;
                            }
                            if color[v] == 1 {
                                // Back-edge closing a cycle inside this SCC -> break it.
                                is_broken[ei] = true;
                            } else if color[v] == 0 {
                                color[v] = 1;
                                dfs_stack.push((v, 0));
                            }
                        } else {
                            color[u_node] = 2;
                            dfs_stack.pop();
                        }
                    }
                }
            }
        }

        // Build the resulting acyclic DAG and pre-credit broken back-edges into their target nodes
        // so zero local demand is dropped when a cycle is broken.
        let mut in_degree = vec![0usize; n_nodes];
        let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
        let mut node_demand = vec![0.0f64; n_nodes];
        let mut node_upstream_edges = vec![0u32; n_nodes];
        let mut cumulative_demand = vec![0.0f64; self.edges.len()];
        let mut upstream_edge_count = vec![0u32; self.edges.len()];

        for (ei, e) in self.edges.iter().enumerate() {
            if !e.is_open {
                continue;
            }
            if is_broken[ei] {
                cumulative_demand[ei] = demand_per_edge[ei];
                node_demand[e.to as usize] += demand_per_edge[ei];
                continue;
            }
            out_edges[e.from as usize].push(ei);
            in_degree[e.to as usize] += 1;
        }

        let mut queue = VecDeque::new();
        for (node, &deg) in in_degree.iter().enumerate() {
            if deg == 0 {
                queue.push_back(node);
            }
        }

        while let Some(u) = queue.pop_front() {
            let outgoing = &out_edges[u];
            if outgoing.is_empty() {
                continue;
            }
            // Split incoming node demand evenly if a node branches into multiple downstream edges.
            let split = outgoing.len() as f64;
            let share_demand = node_demand[u] / split;
            let upstream_cnt = node_upstream_edges[u];

            for &ei in outgoing {
                let own = demand_per_edge[ei];
                let total = share_demand + own;
                cumulative_demand[ei] = total;
                upstream_edge_count[ei] = upstream_cnt;

                let v = self.edges[ei].to as usize;
                node_demand[v] += total;
                node_upstream_edges[v] = node_upstream_edges[v].saturating_add(upstream_cnt + 1);
                in_degree[v] = in_degree[v].saturating_sub(1);
                if in_degree[v] == 0 {
                    queue.push_back(v);
                }
            }
        }

        Ok(FlowResult {
            cumulative_demand,
            upstream_edge_count,
        })
    }

    /// Computes least-cost path between `from_node` and `to_node` over open edges using cached CSR Dijkstra.
    pub fn shortest_path(&self, from_node: u32, to_node: u32) -> Option<ShortestPathResult> {
        self.shortest_path_with_costs(from_node, to_node, None)
            .ok()
            .flatten()
    }

    /// Computes least-cost path using optional per-edge custom costs (falling back to `length_m`)
    /// directly over the cached CSR adjacency without allocating a temporary graph.
    pub fn shortest_path_with_costs(
        &self,
        from_node: u32,
        to_node: u32,
        custom_costs: Option<&[f64]>,
    ) -> Result<Option<ShortestPathResult>, String> {
        if let Some(costs) = custom_costs {
            if costs.len() != self.edges.len() {
                return Err(format!(
                    "custom cost length ({}) != edge count ({})",
                    costs.len(),
                    self.edges.len()
                ));
            }
            for (i, &c) in costs.iter().enumerate() {
                if !c.is_finite() || c < 0.0 {
                    return Err(format!(
                        "invalid custom cost at edge {i}: {c} (must be finite and >= 0)"
                    ));
                }
            }
        }
        if from_node >= self.num_nodes || to_node >= self.num_nodes {
            return Ok(None);
        }
        if from_node == to_node {
            return Ok(Some(ShortestPathResult {
                node_ids: vec![from_node],
                edge_indices: Vec::new(),
                total_cost: 0.0,
            }));
        }

        #[derive(Clone, Copy)]
        struct State {
            cost: f64,
            node: usize,
        }
        impl PartialEq for State {
            fn eq(&self, other: &Self) -> bool {
                self.cost == other.cost && self.node == other.node
            }
        }
        impl Eq for State {}
        impl PartialOrd for State {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for State {
            fn cmp(&self, other: &Self) -> Ordering {
                other
                    .cost
                    .total_cmp(&self.cost)
                    .then_with(|| other.node.cmp(&self.node))
            }
        }

        let n_nodes = self.num_nodes as usize;
        let start = from_node as usize;
        let goal = to_node as usize;
        let adj = self.adjacency();

        let mut dist = vec![f64::INFINITY; n_nodes];
        let mut prev = vec![(u32::MAX, u32::MAX); n_nodes]; // (prev_node, prev_edge_idx)
        let mut heap = BinaryHeap::new();

        dist[start] = 0.0;
        heap.push(State {
            cost: 0.0,
            node: start,
        });

        while let Some(State { cost, node }) = heap.pop() {
            if node == goal {
                let mut node_ids = Vec::new();
                let mut edge_indices = Vec::new();
                let mut cur = goal;
                node_ids.push(cur as u32);
                while cur != start {
                    let (p_node, p_edge) = prev[cur];
                    edge_indices.push(p_edge);
                    cur = p_node as usize;
                    node_ids.push(cur as u32);
                }
                node_ids.reverse();
                edge_indices.reverse();
                return Ok(Some(ShortestPathResult {
                    node_ids,
                    edge_indices,
                    total_cost: cost,
                }));
            }
            if cost > dist[node] {
                continue;
            }

            let mut relax = |next: usize, edge_idx: usize, default_w: f64| {
                let w = custom_costs.map_or(default_w, |c| c[edge_idx]);
                if !w.is_finite() {
                    return;
                }
                let nc = cost + w;
                if nc < dist[next] {
                    dist[next] = nc;
                    prev[next] = (node as u32, edge_idx as u32);
                    heap.push(State {
                        cost: nc,
                        node: next,
                    });
                }
            };

            for &(next, edge_idx, default_w) in
                &adj.fwd_edges[adj.fwd_row_ptr[node]..adj.fwd_row_ptr[node + 1]]
            {
                relax(next, edge_idx, default_w);
            }
            if !self.directed {
                for &(next, edge_idx, default_w) in
                    &adj.rev_edges[adj.rev_row_ptr[node]..adj.rev_row_ptr[node + 1]]
                {
                    relax(next, edge_idx, default_w);
                }
            }
        }

        Ok(None)
    }

    /// Serializes the network graph into a compact binary CSR `.graph.bin` artifact
    /// suitable for sub-millisecond tracing inside Cloudflare Workers (`edge-spatial-wasm`).
    pub fn to_csr_bytes(&self) -> Vec<u8> {
        let n_nodes = self.num_nodes as usize;
        let n_edges = self.edges.len();

        // Build forward CSR layout sorted by `from` node.
        let mut counts = vec![0u32; n_nodes];
        for e in &self.edges {
            counts[e.from as usize] += 1;
        }
        let mut row_ptr = vec![0u32; n_nodes + 1];
        for i in 0..n_nodes {
            row_ptr[i + 1] = row_ptr[i] + counts[i];
        }

        let mut cursor = row_ptr[..n_nodes].to_vec();
        let mut col_idx = vec![0u32; n_edges];
        let mut edge_len = vec![0.0f64; n_edges];
        let mut edge_open = vec![0u8; n_edges];
        let mut orig_edge_idx = vec![0u32; n_edges];

        for (ei, e) in self.edges.iter().enumerate() {
            let slot = cursor[e.from as usize] as usize;
            cursor[e.from as usize] += 1;
            col_idx[slot] = e.to;
            edge_len[slot] = e.length_m;
            edge_open[slot] = u8::from(e.is_open);
            orig_edge_idx[slot] = ei as u32;
        }

        let total_size = 16 + (n_nodes + 1) * 4 + n_edges * (4 + 8 + 1 + 4);
        let mut buf = Vec::with_capacity(total_size);
        buf.extend_from_slice(CSR_MAGIC);
        buf.extend_from_slice(&CSR_VERSION.to_le_bytes());
        let flags: u16 = (if self.directed { CSR_FLAG_DIRECTED } else { 0 }) | CSR_FLAG_EDGE_IDS;
        buf.extend_from_slice(&flags.to_le_bytes());
        buf.extend_from_slice(&self.num_nodes.to_le_bytes());
        buf.extend_from_slice(&(n_edges as u32).to_le_bytes());

        for &rp in &row_ptr {
            buf.extend_from_slice(&rp.to_le_bytes());
        }
        for &ci in &col_idx {
            buf.extend_from_slice(&ci.to_le_bytes());
        }
        for &len in &edge_len {
            buf.extend_from_slice(&len.to_le_bytes());
        }
        buf.extend_from_slice(&edge_open);
        for &ei in &orig_edge_idx {
            buf.extend_from_slice(&ei.to_le_bytes());
        }
        buf
    }

    /// Deserializes a `.graph.bin` CSR binary buffer back into a `NetworkGraph`.
    pub fn from_csr_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 16 {
            return Err("CSR buffer too short".to_string());
        }
        if &bytes[0..4] != CSR_MAGIC {
            return Err("invalid CSR magic header (expected 'CKGR')".to_string());
        }
        let version = u16::from_le_bytes(bytes[4..6].try_into().unwrap());
        if version != CSR_VERSION {
            return Err(format!("unsupported CSR version: {version}"));
        }
        let flags = u16::from_le_bytes(bytes[6..8].try_into().unwrap());
        let known_flags = CSR_FLAG_DIRECTED | CSR_FLAG_EDGE_IDS;
        if (flags & !known_flags) != 0 {
            return Err(format!(
                "unsupported CSR reserved flags: 0x{flags:04x} (known mask: 0x{known_flags:04x})"
            ));
        }
        let directed = (flags & CSR_FLAG_DIRECTED) != 0;
        let has_edge_ids = (flags & CSR_FLAG_EDGE_IDS) != 0;
        let num_nodes = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if num_nodes > MAX_GRAPH_NODES {
            return Err(format!(
                "CSR num_nodes {num_nodes} exceeds MAX_GRAPH_NODES ({MAX_GRAPH_NODES})"
            ));
        }
        let num_edges = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;

        let n_nodes = num_nodes as usize;
        let row_ptr_bytes = n_nodes
            .checked_add(1)
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| "CSR num_nodes overflow".to_string())?;
        let per_edge_bytes = if has_edge_ids {
            4 + 8 + 1 + 4
        } else {
            4 + 8 + 1
        };
        let edge_bytes = num_edges
            .checked_mul(per_edge_bytes)
            .ok_or_else(|| "CSR num_edges overflow".to_string())?;
        let expected_len = 16usize
            .checked_add(row_ptr_bytes)
            .and_then(|v| v.checked_add(edge_bytes))
            .ok_or_else(|| "CSR payload size overflow".to_string())?;
        if bytes.len() != expected_len {
            return Err(format!(
                "invalid CSR buffer length: expected exactly {expected_len} bytes, got {}",
                bytes.len()
            ));
        }

        let mut pos = 16;
        let mut row_ptr = Vec::with_capacity(n_nodes + 1);
        for _ in 0..=n_nodes {
            row_ptr.push(u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()));
            pos += 4;
        }
        if row_ptr[0] != 0 || row_ptr[n_nodes] as usize != num_edges {
            return Err("corrupt CSR row_ptr endpoints".to_string());
        }
        for w in row_ptr.windows(2) {
            if w[0] > w[1] {
                return Err(format!(
                    "corrupt CSR row_ptr: non-monotonic ({} > {})",
                    w[0], w[1]
                ));
            }
        }

        let mut col_idx = Vec::with_capacity(num_edges);
        for _ in 0..num_edges {
            let target = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap());
            if target >= num_nodes {
                return Err(format!(
                    "corrupt CSR col_idx {target} out of bounds for {num_nodes} nodes"
                ));
            }
            col_idx.push(target);
            pos += 4;
        }
        let mut edge_len = Vec::with_capacity(num_edges);
        for _ in 0..num_edges {
            let w = f64::from_le_bytes(bytes[pos..pos + 8].try_into().unwrap());
            if !w.is_finite() || w < 0.0 {
                return Err(format!("corrupt CSR edge weight: {w}"));
            }
            edge_len.push(w);
            pos += 8;
        }
        let edge_open = &bytes[pos..pos + num_edges];
        pos += num_edges;

        let edges = if has_edge_ids {
            let mut orig_edge_idx = Vec::with_capacity(num_edges);
            let mut seen = vec![false; num_edges];
            for _ in 0..num_edges {
                let ei = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
                if ei >= num_edges || seen[ei] {
                    return Err(format!(
                        "corrupt CSR orig_edge_idx {ei} (out of bounds or duplicate for {num_edges} edges)"
                    ));
                }
                seen[ei] = true;
                orig_edge_idx.push(ei);
                pos += 4;
            }

            let mut restored = vec![
                EdgeRecord {
                    from: 0,
                    to: 0,
                    length_m: 0.0,
                    is_open: false,
                };
                num_edges
            ];
            for u in 0..n_nodes {
                let start = row_ptr[u] as usize;
                let end = row_ptr[u + 1] as usize;
                if end < start || end > num_edges {
                    return Err("corrupt CSR row_ptr".to_string());
                }
                for slot in start..end {
                    let orig = orig_edge_idx[slot];
                    restored[orig] = EdgeRecord {
                        from: u as u32,
                        to: col_idx[slot],
                        length_m: edge_len[slot],
                        is_open: edge_open[slot] != 0,
                    };
                }
            }
            restored
        } else {
            let mut restored = Vec::with_capacity(num_edges);
            for u in 0..n_nodes {
                let start = row_ptr[u] as usize;
                let end = row_ptr[u + 1] as usize;
                if end < start || end > num_edges {
                    return Err("corrupt CSR row_ptr".to_string());
                }
                for slot in start..end {
                    restored.push(EdgeRecord {
                        from: u as u32,
                        to: col_idx[slot],
                        length_m: edge_len[slot],
                        is_open: edge_open[slot] != 0,
                    });
                }
            }
            restored
        };

        Ok(Self {
            directed,
            num_nodes,
            edges,
            cached_adj: OnceLock::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wkb_io::encode_wkb;
    use geo::LineString;

    #[test]
    fn trace_respects_closed_valve_and_accumulates_flow() {
        // 0 -> 1 -> 2 -> 3, with a branch 4 -> 2; valve closed on 2 -> 3
        let net = NetworkGraph::from_edges(
            &[0, 1, 2, 4],
            &[1, 2, 3, 2],
            &[10.0, 20.0, 30.0, 15.0],
            Some(&[true, true, false, true]),
            true,
        )
        .unwrap();

        let tr = net.trace(&TraceOpts {
            seeds: vec![0],
            direction: TraceDirection::Downstream,
            max_distance_m: None,
            max_hops: None,
        });
        assert_eq!(tr.is_reachable, vec![true, true, false, false]);
        assert_eq!(tr.hop_count, vec![1, 2, -1, -1]);

        // Open all valves for flow accumulation & shortest path
        let open_net = NetworkGraph::from_edges(
            &[0, 1, 2, 4],
            &[1, 2, 3, 2],
            &[10.0, 20.0, 30.0, 15.0],
            None,
            true,
        )
        .unwrap();

        let flow = open_net
            .accumulate_flow(&[1.0, 2.0, 3.0, 4.0], CycleHandling::Error)
            .unwrap();
        // Edge 0 (0->1): 1.0, Edge 1 (1->2): 1+2=3.0, Edge 3 (4->2): 4.0, Edge 2 (2->3): 3+4+3=10.0
        assert_eq!(flow.cumulative_demand, vec![1.0, 3.0, 10.0, 4.0]);
        assert_eq!(flow.upstream_edge_count, vec![0, 1, 3, 0]);

        let sp = open_net.shortest_path(0, 3).unwrap();
        assert_eq!(sp.node_ids, vec![0, 1, 2, 3]);
        assert!((sp.total_cost - 60.0).abs() < 1e-9);

        // CSR binary roundtrip
        let csr = open_net.to_csr_bytes();
        let restored = NetworkGraph::from_csr_bytes(&csr).unwrap();
        assert_eq!(restored.num_nodes, open_net.num_nodes);
        assert_eq!(restored.edges.len(), open_net.edges.len());
    }

    #[test]
    fn spatial_snapping_clusters_endpoints() {
        let l1 = encode_wkb(&Geometry::LineString(LineString::from(vec![
            (0.0, 0.0),
            (10.0, 0.0),
        ])));
        // Starts 0.2m away from (10, 0) -> snaps to same node with tolerance 0.5m
        let l2 = encode_wkb(&Geometry::LineString(LineString::from(vec![
            (10.2, 0.0),
            (20.0, 0.0),
        ])));

        let net = NetworkGraph::from_wkb_snapped(
            &[Some(l1.as_slice()), Some(l2.as_slice())],
            0.5,
            CrsMode::Projected,
            None,
            false,
        )
        .unwrap();

        assert_eq!(net.num_nodes, 3);
        let comps = net.connected_components();
        assert_eq!(comps.component_id[0], comps.component_id[1]);
        assert_eq!(comps.component_size, vec![2, 2]);
    }

    #[test]
    fn csr_deserializer_rejects_corrupt_overflow_and_out_of_bounds_buffers() {
        assert!(NetworkGraph::from_csr_bytes(&[]).is_err());
        assert!(NetworkGraph::from_csr_bytes(b"NOPE000000000000").is_err());

        // Unsupported version
        let mut bad_ver = Vec::new();
        bad_ver.extend_from_slice(CSR_MAGIC);
        bad_ver.extend_from_slice(&99u16.to_le_bytes());
        bad_ver.extend_from_slice(&0u16.to_le_bytes());
        bad_ver.extend_from_slice(&0u32.to_le_bytes());
        bad_ver.extend_from_slice(&0u32.to_le_bytes());
        assert!(NetworkGraph::from_csr_bytes(&bad_ver).is_err());

        // u32::MAX num_nodes / num_edges overflow check
        let mut overflow = Vec::new();
        overflow.extend_from_slice(CSR_MAGIC);
        overflow.extend_from_slice(&CSR_VERSION.to_le_bytes());
        overflow.extend_from_slice(&1u16.to_le_bytes());
        overflow.extend_from_slice(&u32::MAX.to_le_bytes());
        overflow.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(NetworkGraph::from_csr_bytes(&overflow).is_err());

        // Build a valid 2-node, 1-edge CSR buffer and corrupt col_idx, weight, and row_ptr
        let valid_net = NetworkGraph::from_edges(&[0], &[1], &[10.0], None, true).unwrap();
        let valid = valid_net.to_csr_bytes();

        // Out-of-bounds col_idx (node 99 for 2-node graph)
        let mut bad_col = valid.clone();
        let col_off = 16 + 3 * 4;
        bad_col[col_off..col_off + 4].copy_from_slice(&99u32.to_le_bytes());
        assert!(NetworkGraph::from_csr_bytes(&bad_col).is_err());

        // Negative edge length
        let mut bad_len = valid.clone();
        let len_off = col_off + 4;
        bad_len[len_off..len_off + 8].copy_from_slice(&(-5.0f64).to_le_bytes());
        assert!(NetworkGraph::from_csr_bytes(&bad_len).is_err());

        // NaN edge length
        let mut nan_len = valid.clone();
        nan_len[len_off..len_off + 8].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(NetworkGraph::from_csr_bytes(&nan_len).is_err());

        // Corrupt row_ptr endpoint
        let mut bad_rp = valid.clone();
        bad_rp[16..20].copy_from_slice(&1u32.to_le_bytes());
        assert!(NetworkGraph::from_csr_bytes(&bad_rp).is_err());

        // Deterministic fuzz mutations over valid CSR buffer must never panic
        let mut state = 0xD1B5_4A32_D192_ED03u64;
        for _ in 0..500 {
            let mut mutated = valid.clone();
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let idx = (state as usize) % mutated.len();
            mutated[idx] ^= ((state >> 32) & 0xFF) as u8;
            let _ = NetworkGraph::from_csr_bytes(&mutated);
        }
    }

    #[test]
    fn csr_roundtrip_preserves_original_edge_order() {
        // Unsorted `from` nodes: edge 0 is 2->3, edge 1 is 0->1, edge 2 is 1->2
        let net = NetworkGraph::from_edges(
            &[2, 0, 1],
            &[3, 1, 2],
            &[30.0, 10.0, 20.0],
            Some(&[true, true, true]),
            true,
        )
        .unwrap();

        let csr = net.to_csr_bytes();
        let restored = NetworkGraph::from_csr_bytes(&csr).unwrap();

        assert_eq!(restored.edges.len(), 3);
        assert_eq!(restored.edges[0].from, 2);
        assert_eq!(restored.edges[0].to, 3);
        assert_eq!(restored.edges[1].from, 0);
        assert_eq!(restored.edges[1].to, 1);
        assert_eq!(restored.edges[2].from, 1);
        assert_eq!(restored.edges[2].to, 2);

        let sp = restored.shortest_path(0, 3).unwrap();
        assert_eq!(sp.edge_indices, vec![1, 2, 0]);
    }

    #[test]
    fn from_wkb_preserves_row_alignment_with_nulls_and_points() {
        let l1 = encode_wkb(&Geometry::LineString(LineString::from(vec![
            (0.0, 0.0),
            (10.0, 0.0),
        ])));
        let pt = encode_wkb(&Geometry::Point(Point::new(5.0, 5.0)));
        let l2 = encode_wkb(&Geometry::LineString(LineString::from(vec![
            (10.0, 0.0),
            (20.0, 0.0),
        ])));

        let net = NetworkGraph::from_wkb_snapped(
            &[
                None,
                Some(l1.as_slice()),
                Some(pt.as_slice()),
                Some(l2.as_slice()),
            ],
            0.5,
            CrsMode::Projected,
            None,
            true,
        )
        .unwrap();

        assert_eq!(net.edges.len(), 4);
        assert!(!net.edges[0].is_open);
        assert!(net.edges[1].is_open);
        assert!(!net.edges[2].is_open);
        assert!(net.edges[3].is_open);

        // accumulate_flow must succeed with 4-element demand matching original row count
        let flow = net
            .accumulate_flow(&[0.0, 5.0, 0.0, 3.0], CycleHandling::Error)
            .unwrap();
        assert_eq!(flow.cumulative_demand, vec![0.0, 5.0, 0.0, 8.0]);
    }

    #[test]
    fn connected_components_excludes_closed_edges_from_open_component_size() {
        // Edge 0 (0->1) is open; edge 1 (0->2) is closed.
        // Edge 0 should be isolated (size 1), not inflated to 2 by closed edge 1.
        let net =
            NetworkGraph::from_edges(&[0, 0], &[1, 2], &[10.0, 20.0], Some(&[true, false]), false)
                .unwrap();

        let comps = net.connected_components();
        assert_eq!(comps.component_size, vec![1, 0]);
        assert_eq!(comps.is_isolated, vec![true, true]);
        assert_ne!(comps.component_id[0], comps.component_id[1]);
    }

    #[test]
    fn shortest_path_selects_min_cost_among_parallel_edges() {
        // Two parallel edges 0 -> 1: edge 0 costs 100.0, edge 1 costs 5.0
        let net = NetworkGraph::from_edges(&[0, 0], &[1, 1], &[100.0, 5.0], None, true).unwrap();

        let sp = net.shortest_path(0, 1).unwrap();
        assert_eq!(sp.edge_indices, vec![1]);
        assert!((sp.total_cost - 5.0).abs() < 1e-9);
    }

    #[test]
    fn from_edges_and_custom_costs_reject_invalid_weights_and_sparse_ids() {
        assert!(NetworkGraph::from_edges(&[0], &[1], &[-1.0], None, true).is_err());
        assert!(NetworkGraph::from_edges(&[0], &[1], &[f64::NAN], None, true).is_err());
        assert!(NetworkGraph::from_edges(&[0], &[1], &[f64::INFINITY], None, true).is_err());
        assert!(NetworkGraph::from_edges(&[0], &[u32::MAX], &[1.0], None, true).is_err());
        assert!(NetworkGraph::from_edges(&[0], &[MAX_GRAPH_NODES], &[1.0], None, true).is_err());

        let net = NetworkGraph::from_edges(&[0], &[1], &[10.0], None, true).unwrap();
        assert!(net.shortest_path_with_costs(0, 1, Some(&[-0.5])).is_err());
        assert!(
            net.shortest_path_with_costs(0, 1, Some(&[f64::NAN]))
                .is_err()
        );
        assert!(
            net.shortest_path_with_costs(0, 1, Some(&[f64::INFINITY]))
                .is_err()
        );
    }

    #[test]
    fn from_wkb_snapped_rejects_invalid_tolerance_and_snaps_high_lat_polar_and_antimeridian() {
        // Invalid snap_tolerance_m must error
        assert!(
            NetworkGraph::from_wkb_snapped(&[], -1.0, CrsMode::Geographic, None, true).is_err()
        );
        assert!(
            NetworkGraph::from_wkb_snapped(&[], f64::NAN, CrsMode::Geographic, None, true).is_err()
        );
        assert!(
            NetworkGraph::from_wkb_snapped(&[], f64::INFINITY, CrsMode::Projected, None, true)
                .is_err()
        );

        let line =
            |coords: Vec<(f64, f64)>| encode_wkb(&Geometry::LineString(LineString::from(coords)));

        // 1. Wellington (-41.29°): ~5m separation snaps within 10m tolerance
        let w1 = line(vec![(174.77000, -41.29000), (174.77500, -41.29000)]);
        let w2 = line(vec![(174.77505, -41.29000), (174.78000, -41.29000)]);
        let g_wlg = NetworkGraph::from_wkb_snapped(
            &[Some(w1.as_slice()), Some(w2.as_slice())],
            10.0,
            CrsMode::Geographic,
            None,
            true,
        )
        .unwrap();
        assert_eq!(g_wlg.edges[0].to, g_wlg.edges[1].from);

        // 2. High latitude (78°N, cos(78°) ≈ 0.208 -> old tol/40_000 heuristic failed here!)
        // 0.002° lon at 78°N is ~46.2 m; must snap cleanly with 50 m tolerance.
        let h1 = line(vec![(15.0, 78.0), (15.01, 78.0)]);
        let h2 = line(vec![(15.012, 78.0), (15.02, 78.0)]);
        let g_hi = NetworkGraph::from_wkb_snapped(
            &[Some(h1.as_slice()), Some(h2.as_slice())],
            50.0,
            CrsMode::Geographic,
            None,
            true,
        )
        .unwrap();
        assert_eq!(g_hi.edges[0].to, g_hi.edges[1].from);

        // 3. Near-polar (89.9995°N): opposite longitudes are ~111 m apart; must snap with 150 m tol.
        let p1 = line(vec![(0.0, 89.99), (0.0, 89.9995)]);
        let p2 = line(vec![(180.0, 89.9995), (180.0, 89.99)]);
        let g_pole = NetworkGraph::from_wkb_snapped(
            &[Some(p1.as_slice()), Some(p2.as_slice())],
            150.0,
            CrsMode::Geographic,
            None,
            true,
        )
        .unwrap();
        assert_eq!(g_pole.edges[0].to, g_pole.edges[1].from);

        // 4. Antimeridian (±180°) in BOTH directions (east->west and west->east at lat -44° Chatham)
        // 0.0002° lon at -44° is ~16 m -> snaps with 25 m tolerance.
        let a1 = line(vec![(179.99, -44.0), (179.9999, -44.0)]);
        let a2 = line(vec![(-179.9999, -44.0), (-179.99, -44.0)]);
        let g_am_ew = NetworkGraph::from_wkb_snapped(
            &[Some(a1.as_slice()), Some(a2.as_slice())],
            25.0,
            CrsMode::Geographic,
            None,
            true,
        )
        .unwrap();
        assert_eq!(g_am_ew.edges[0].to, g_am_ew.edges[1].from);

        // Reverse order (west first, then east)
        let g_am_we = NetworkGraph::from_wkb_snapped(
            &[Some(a2.as_slice()), Some(a1.as_slice())],
            25.0,
            CrsMode::Geographic,
            None,
            true,
        )
        .unwrap();
        assert_eq!(g_am_we.edges[1].to, g_am_we.edges[0].from);
    }

    #[test]
    fn accumulate_flow_rejects_undirected_and_non_finite_demand() {
        let undir = NetworkGraph::from_edges(&[0, 1], &[1, 2], &[10.0, 10.0], None, false).unwrap();
        let err = undir
            .accumulate_flow(&[1.0, 2.0], CycleHandling::Break)
            .unwrap_err();
        assert!(err.contains("directed"));

        let dir = NetworkGraph::from_edges(&[0, 1], &[1, 2], &[10.0, 10.0], None, true).unwrap();
        assert!(
            dir.accumulate_flow(&[f64::NAN, 1.0], CycleHandling::Break)
                .is_err()
        );
        assert!(
            dir.accumulate_flow(&[1.0, f64::INFINITY], CycleHandling::Break)
                .is_err()
        );
        assert!(
            dir.accumulate_flow(&[1.0, f64::NEG_INFINITY], CycleHandling::Break)
                .is_err()
        );
    }

    #[test]
    fn accumulate_flow_scc_cycle_breaking_conserves_and_propagates_downstream() {
        // 1. Upstream branch (0->1) -> cycle (1->2->3->1) -> two downstream branches (2->4, 3->5)
        // Edge 0: 0->1 (demand 10)
        // Edge 1: 1->2 (demand 2)
        // Edge 2: 2->3 (demand 3)
        // Edge 3: 3->1 (demand 4)  <-- back-edge broken; pre-credits 4 into node 1
        // Edge 4: 2->4 (demand 5)  <-- sink 4
        // Edge 5: 3->5 (demand 6)  <-- sink 5
        // Total injected demand = 10 + 2 + 3 + 4 + 5 + 6 = 30.0
        let net = NetworkGraph::from_edges(
            &[0, 1, 2, 3, 2, 3],
            &[1, 2, 3, 1, 4, 5],
            &[1.0; 6],
            None,
            true,
        )
        .unwrap();
        let demand = [10.0, 2.0, 3.0, 4.0, 5.0, 6.0];

        // CycleHandling::Error must reject
        assert!(net.accumulate_flow(&demand, CycleHandling::Error).is_err());

        // CycleHandling::Break must propagate ALL upstream + cycle demand to sinks 4 and 5
        let flow = net.accumulate_flow(&demand, CycleHandling::Break).unwrap();
        let flow2 = net.accumulate_flow(&demand, CycleHandling::Break).unwrap();
        assert_eq!(flow.cumulative_demand, flow2.cumulative_demand);
        assert_eq!(flow.upstream_edge_count, flow2.upstream_edge_count);

        // Node 1 receives 10 (from edge 0) + 4 (pre-credited from broken edge 3) = 14
        // Edge 1 (1->2) carries 14 + 2 = 16
        // Node 2 splits 16 evenly across edge 2 (2->3) and edge 4 (2->4): 8 each
        // Edge 4 (sink 4) carries 8 + 5 = 13
        // Edge 2 (2->3) carries 8 + 3 = 11 -> Edge 5 (sink 5) carries 11 + 6 = 17
        // Sink total = 13 + 17 = 30.0 == exact total injected demand!
        assert!((flow.cumulative_demand[0] - 10.0).abs() < 1e-12);
        assert!((flow.cumulative_demand[1] - 16.0).abs() < 1e-12);
        assert!((flow.cumulative_demand[2] - 11.0).abs() < 1e-12);
        assert!((flow.cumulative_demand[3] - 4.0).abs() < 1e-12);
        assert!((flow.cumulative_demand[4] - 13.0).abs() < 1e-12);
        assert!((flow.cumulative_demand[5] - 17.0).abs() < 1e-12);
        assert!((flow.cumulative_demand[4] + flow.cumulative_demand[5] - 30.0).abs() < 1e-12);

        // 2. Self-loop + downstream edge: 0->0 (demand 7), 0->1 (demand 3)
        let self_loop =
            NetworkGraph::from_edges(&[0, 0], &[0, 1], &[1.0, 1.0], None, true).unwrap();
        assert!(
            self_loop
                .accumulate_flow(&[7.0, 3.0], CycleHandling::Error)
                .is_err()
        );
        let sl_flow = self_loop
            .accumulate_flow(&[7.0, 3.0], CycleHandling::Break)
            .unwrap();
        assert!((sl_flow.cumulative_demand[0] - 7.0).abs() < 1e-12);
        assert!((sl_flow.cumulative_demand[1] - 10.0).abs() < 1e-12);

        // 3. Multiple interconnected cycles (figure-8: 0->1->0 and 1->2->1) + outfall 2->3 + disconnected DAG 10->11
        let multi = NetworkGraph::from_edges(
            &[0, 1, 1, 2, 2, 10],
            &[1, 0, 2, 1, 3, 11],
            &[1.0; 6],
            None,
            true,
        )
        .unwrap();
        let m_demand = [1.0, 2.0, 3.0, 4.0, 5.0, 9.0];
        let m_flow = multi
            .accumulate_flow(&m_demand, CycleHandling::Break)
            .unwrap();
        // Outfall edge 4 (2->3) must receive all 1+2+3+4+5 = 15.0; disconnected edge 5 (10->11) = 9.0
        assert!((m_flow.cumulative_demand[4] - 15.0).abs() < 1e-12);
        assert!((m_flow.cumulative_demand[5] - 9.0).abs() < 1e-12);
    }

    #[test]
    fn csr_strict_parser_rejects_trailing_bytes_reserved_flags_and_non_monotonic_row_ptr() {
        let net = NetworkGraph::from_edges(&[0, 1], &[1, 2], &[10.0, 20.0], None, true).unwrap();
        let valid = net.to_csr_bytes();
        assert!(NetworkGraph::from_csr_bytes(&valid).is_ok());

        // 1. Trailing byte must be rejected
        let mut with_trailing = valid.clone();
        with_trailing.push(0x00);
        let err = NetworkGraph::from_csr_bytes(&with_trailing).unwrap_err();
        assert!(err.contains("expected exactly"));

        // 2. Unknown reserved flag bit (bit 2 = 0x0004) must be rejected
        let mut bad_flags = valid.clone();
        let f = u16::from_le_bytes(bad_flags[6..8].try_into().unwrap()) | 0x0004;
        bad_flags[6..8].copy_from_slice(&f.to_le_bytes());
        let err = NetworkGraph::from_csr_bytes(&bad_flags).unwrap_err();
        assert!(err.contains("reserved flags"));

        // 3. Non-monotonic row_ptr ([0, 2, 1, 2]) must be rejected upfront
        let mut bad_rp = valid.clone();
        // row_ptr starts at offset 16: u32[4] for 3 nodes -> [0, 1, 2, 2]
        bad_rp[20..24].copy_from_slice(&2u32.to_le_bytes());
        bad_rp[24..28].copy_from_slice(&1u32.to_le_bytes());
        let err = NetworkGraph::from_csr_bytes(&bad_rp).unwrap_err();
        assert!(err.contains("non-monotonic"));
    }
}
