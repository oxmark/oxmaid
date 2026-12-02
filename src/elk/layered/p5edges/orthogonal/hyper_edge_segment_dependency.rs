//! `HyperEdgeSegmentDependency`: a dependency between two hyperedge segments
//! (the source wants to be left of the target).

use super::hyper_edge_segment::{SegId, SegmentArena};

/// A [`HyperEdgeSegmentDependency`] in a [`SegmentArena`].
pub(crate) type DepId = usize;

/// `DependencyType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DependencyType {
    /// Ignoring it may cause additional crossings.
    Regular,
    /// Ignoring it results in edge overlaps.
    Critical,
}

/// `CRITICAL_DEPENDENCY_WEIGHT`.
pub(crate) const CRITICAL_DEPENDENCY_WEIGHT: i32 = 1;

/// `HyperEdgeSegmentDependency`.
#[derive(Clone, Debug)]
pub(crate) struct HyperEdgeSegmentDependency {
    pub ty: DependencyType,
    pub source: Option<SegId>,
    pub target: Option<SegId>,
    pub weight: i32,
}

impl SegmentArena {
    fn new_dependency(
        &mut self,
        ty: DependencyType,
        source: SegId,
        target: SegId,
        weight: i32,
    ) -> DepId {
        self.deps.push(HyperEdgeSegmentDependency {
            ty,
            source: None,
            target: None,
            weight,
        });
        let d = self.deps.len() - 1;
        self.set_dependency_source(d, Some(source));
        self.set_dependency_target(d, Some(target));
        d
    }

    /// `createAndAddRegular(source, target, weight)`.
    pub fn create_and_add_regular(&mut self, source: SegId, target: SegId, weight: i32) -> DepId {
        self.new_dependency(DependencyType::Regular, source, target, weight)
    }

    /// `createAndAddCritical(source, target)`.
    pub fn create_and_add_critical(&mut self, source: SegId, target: SegId) -> DepId {
        self.new_dependency(
            DependencyType::Critical,
            source,
            target,
            CRITICAL_DEPENDENCY_WEIGHT,
        )
    }

    /// `HyperEdgeSegmentDependency.remove()`.
    pub fn remove_dependency(&mut self, d: DepId) {
        self.set_dependency_source(d, None);
        self.set_dependency_target(d, None);
    }

    /// `HyperEdgeSegmentDependency.reverse()`.
    pub fn reverse_dependency(&mut self, d: DepId) {
        let old_source = self.deps[d].source;
        let old_target = self.deps[d].target;
        self.set_dependency_source(d, old_target);
        self.set_dependency_target(d, old_source);
    }

    /// `HyperEdgeSegmentDependency.setSource(newSource)`.
    pub fn set_dependency_source(&mut self, d: DepId, new_source: Option<SegId>) {
        if let Some(s) = self.deps[d].source {
            let list = &mut self.segs[s].outgoing_segment_dependencies;
            if let Some(i) = list.iter().position(|&x| x == d) {
                list.remove(i);
            }
        }
        self.deps[d].source = new_source;
        if let Some(s) = new_source {
            self.segs[s].outgoing_segment_dependencies.push(d);
        }
    }

    /// `HyperEdgeSegmentDependency.setTarget(newTarget)`.
    pub fn set_dependency_target(&mut self, d: DepId, new_target: Option<SegId>) {
        if let Some(t) = self.deps[d].target {
            let list = &mut self.segs[t].incoming_segment_dependencies;
            if let Some(i) = list.iter().position(|&x| x == d) {
                list.remove(i);
            }
        }
        self.deps[d].target = new_target;
        if let Some(t) = new_target {
            self.segs[t].incoming_segment_dependencies.push(d);
        }
    }

    /// The source of a connected dependency.
    pub fn dep_source(&self, d: DepId) -> SegId {
        self.deps[d].source.expect("dependency without source")
    }

    /// The target of a connected dependency.
    pub fn dep_target(&self, d: DepId) -> SegId {
        self.deps[d].target.expect("dependency without target")
    }
}
