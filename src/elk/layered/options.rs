//! ELK's option enums (`org.eclipse.elk.core.options`, `...alg.layered.options`
//! and `LNode.NodeType`), with their Java names and ordinal order.

use std::marker::PhantomData;

/// A Rust enum mirroring a Java enum: same constants, same ordinal order.
pub(crate) trait JavaEnum: Copy + Eq + std::fmt::Debug + 'static {
    /// Java constant names, by ordinal.
    const NAMES: &'static [&'static str];
    /// All constants, by ordinal.
    const VALUES: &'static [Self];
    /// `ordinal()`.
    fn ordinal(self) -> usize;
    /// `name()`.
    fn name(self) -> &'static str {
        Self::NAMES[self.ordinal()]
    }
    /// `valueOf(name)`.
    fn from_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .position(|n| *n == name)
            .map(|i| Self::VALUES[i])
    }
}

macro_rules! java_enum {
    ($(#[$m:meta])* $name:ident { $($v:ident = $s:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub(crate) enum $name { $($v),* }
        impl JavaEnum for $name {
            const NAMES: &'static [&'static str] = &[$($s),*];
            const VALUES: &'static [Self] = &[$(Self::$v),*];
            fn ordinal(self) -> usize { self as usize }
        }
    };
}
#[allow(unused_imports)]
pub(crate) use java_enum;

/// `java.util.EnumSet`: iterates in ordinal order.
pub(crate) struct EnumSet<T: JavaEnum> {
    bits: u64,
    _t: PhantomData<T>,
}

impl<T: JavaEnum> Clone for EnumSet<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: JavaEnum> Copy for EnumSet<T> {}
impl<T: JavaEnum> PartialEq for EnumSet<T> {
    fn eq(&self, o: &Self) -> bool {
        self.bits == o.bits
    }
}
impl<T: JavaEnum> Eq for EnumSet<T> {}
impl<T: JavaEnum> Default for EnumSet<T> {
    fn default() -> Self {
        Self::none()
    }
}
impl<T: JavaEnum> std::fmt::Debug for EnumSet<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set()
            .entries(self.iter().map(|v| v.name()))
            .finish()
    }
}

impl<T: JavaEnum> EnumSet<T> {
    /// `EnumSet.noneOf`.
    pub const fn none() -> Self {
        EnumSet {
            bits: 0,
            _t: PhantomData,
        }
    }
    /// `EnumSet.of(...)`.
    pub fn of(values: &[T]) -> Self {
        let mut s = Self::none();
        for &v in values {
            s.insert(v);
        }
        s
    }
    /// `EnumSet.allOf`.
    pub fn all() -> Self {
        Self::of(T::VALUES)
    }
    pub fn bits(self) -> u64 {
        self.bits
    }
    pub fn from_bits(bits: u64) -> Self {
        EnumSet {
            bits,
            _t: PhantomData,
        }
    }
    pub fn contains(self, v: T) -> bool {
        self.bits & (1 << v.ordinal()) != 0
    }
    /// `add`; returns whether the set changed.
    pub fn insert(&mut self, v: T) -> bool {
        let had = self.contains(v);
        self.bits |= 1 << v.ordinal();
        !had
    }
    /// `remove`; returns whether the set changed.
    pub fn remove(&mut self, v: T) -> bool {
        let had = self.contains(v);
        self.bits &= !(1 << v.ordinal());
        had
    }
    pub fn is_empty(self) -> bool {
        self.bits == 0
    }
    pub fn len(self) -> usize {
        self.bits.count_ones() as usize
    }
    pub fn iter(self) -> impl Iterator<Item = T> {
        T::VALUES.iter().copied().filter(move |v| self.contains(*v))
    }
}

java_enum!(
    /// `org.eclipse.elk.core.options.Direction`.
    Direction { Undefined = "UNDEFINED", Right = "RIGHT", Left = "LEFT", Down = "DOWN", Up = "UP" }
);

impl Direction {
    /// `Direction.isHorizontal()`.
    pub fn is_horizontal(self) -> bool {
        matches!(self, Direction::Left | Direction::Right)
    }
    /// `Direction.isVertical()`.
    pub fn is_vertical(self) -> bool {
        matches!(self, Direction::Up | Direction::Down)
    }
    /// `Direction.opposite()`.
    pub fn opposite(self) -> Direction {
        match self {
            Direction::Left => Direction::Right,
            Direction::Right => Direction::Left,
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
            Direction::Undefined => Direction::Undefined,
        }
    }
}

java_enum!(
    /// `org.eclipse.elk.core.options.PortSide`.
    PortSide { Undefined = "UNDEFINED", North = "NORTH", East = "EAST", South = "SOUTH", West = "WEST" }
);

impl PortSide {
    /// `PortSide.opposed()`.
    pub fn opposed(self) -> PortSide {
        match self {
            PortSide::North => PortSide::South,
            PortSide::East => PortSide::West,
            PortSide::South => PortSide::North,
            PortSide::West => PortSide::East,
            PortSide::Undefined => PortSide::Undefined,
        }
    }
    /// `PortSide.right()`: the next side clockwise.
    pub fn right(self) -> PortSide {
        match self {
            PortSide::North => PortSide::East,
            PortSide::East => PortSide::South,
            PortSide::South => PortSide::West,
            PortSide::West => PortSide::North,
            PortSide::Undefined => PortSide::Undefined,
        }
    }
    /// `PortSide.left()`: the next side counterclockwise.
    pub fn left(self) -> PortSide {
        match self {
            PortSide::North => PortSide::West,
            PortSide::East => PortSide::North,
            PortSide::South => PortSide::East,
            PortSide::West => PortSide::South,
            PortSide::Undefined => PortSide::Undefined,
        }
    }
    /// `PortSide.areAdjacent`-style helper: north or south.
    pub fn is_vertical(self) -> bool {
        matches!(self, PortSide::North | PortSide::South)
    }
    /// East or west.
    pub fn is_horizontal(self) -> bool {
        matches!(self, PortSide::East | PortSide::West)
    }
}

java_enum!(
    /// `LNode.NodeType`.
    NodeType {
        Normal = "NORMAL",
        LongEdge = "LONG_EDGE",
        ExternalPort = "EXTERNAL_PORT",
        NorthSouthPort = "NORTH_SOUTH_PORT",
        Label = "LABEL",
        BreakingPoint = "BREAKING_POINT",
        Placeholder = "PLACEHOLDER",
        NonshiftingPlaceholder = "NONSHIFTING_PLACEHOLDER",
    }
);

java_enum!(
    PortConstraints {
        Undefined = "UNDEFINED",
        Free = "FREE",
        FixedSide = "FIXED_SIDE",
        FixedOrder = "FIXED_ORDER",
        FixedRatio = "FIXED_RATIO",
        FixedPos = "FIXED_POS",
    }
);

impl PortConstraints {
    /// `isSideFixed()`.
    pub fn is_side_fixed(self) -> bool {
        !matches!(self, PortConstraints::Undefined | PortConstraints::Free)
    }
    /// `isOrderFixed()`.
    pub fn is_order_fixed(self) -> bool {
        matches!(
            self,
            PortConstraints::FixedOrder | PortConstraints::FixedRatio | PortConstraints::FixedPos
        )
    }
    /// `isRatioFixed()`.
    pub fn is_ratio_fixed(self) -> bool {
        matches!(self, PortConstraints::FixedRatio)
    }
    /// `isPosFixed()`.
    pub fn is_pos_fixed(self) -> bool {
        matches!(self, PortConstraints::FixedPos)
    }
}

java_enum!(HierarchyHandling { Inherit = "INHERIT", IncludeChildren = "INCLUDE_CHILDREN", SeparateChildren = "SEPARATE_CHILDREN" });
java_enum!(LayerConstraint { None = "NONE", First = "FIRST", FirstSeparate = "FIRST_SEPARATE", Last = "LAST", LastSeparate = "LAST_SEPARATE" });
java_enum!(InLayerConstraint { None = "NONE", Top = "TOP", Bottom = "BOTTOM" });
java_enum!(EdgeConstraint { None = "NONE", IncomingOnly = "INCOMING_ONLY", OutgoingOnly = "OUTGOING_ONLY" });
java_enum!(LabelSide { Unknown = "UNKNOWN", Above = "ABOVE", Below = "BELOW", Inline = "INLINE" });
java_enum!(EdgeLabelPlacement { Center = "CENTER", Head = "HEAD", Tail = "TAIL" });
java_enum!(
    NodeLabelPlacement {
        HLeft = "H_LEFT",
        HCenter = "H_CENTER",
        HRight = "H_RIGHT",
        VTop = "V_TOP",
        VCenter = "V_CENTER",
        VBottom = "V_BOTTOM",
        Inside = "INSIDE",
        Outside = "OUTSIDE",
        HPriority = "H_PRIORITY",
    }
);
java_enum!(SizeConstraint { Ports = "PORTS", PortLabels = "PORT_LABELS", NodeLabels = "NODE_LABELS", MinimumSize = "MINIMUM_SIZE" });
java_enum!(
    SizeOptions {
        DefaultMinimumSize = "DEFAULT_MINIMUM_SIZE",
        MinimumSizeAccountsForPadding = "MINIMUM_SIZE_ACCOUNTS_FOR_PADDING",
        ComputePadding = "COMPUTE_PADDING",
        OutsideNodeLabelsOverhang = "OUTSIDE_NODE_LABELS_OVERHANG",
        PortsOverhang = "PORTS_OVERHANG",
        UniformPortSpacing = "UNIFORM_PORT_SPACING",
        ForceTabularNodeLabels = "FORCE_TABULAR_NODE_LABELS",
        Asymmetrical = "ASYMMETRICAL",
    }
);
java_enum!(
    PortLabelPlacement {
        Outside = "OUTSIDE",
        Inside = "INSIDE",
        NextToPortIfPossible = "NEXT_TO_PORT_IF_POSSIBLE",
        AlwaysSameSide = "ALWAYS_SAME_SIDE",
        AlwaysOtherSameSide = "ALWAYS_OTHER_SAME_SIDE",
        SpaceEfficient = "SPACE_EFFICIENT",
    }
);
java_enum!(ContentAlignment { VTop = "V_TOP", VCenter = "V_CENTER", VBottom = "V_BOTTOM", HLeft = "H_LEFT", HCenter = "H_CENTER", HRight = "H_RIGHT" });
java_enum!(
    GraphProperties {
        Comments = "COMMENTS",
        ExternalPorts = "EXTERNAL_PORTS",
        Hyperedges = "HYPEREDGES",
        Hypernodes = "HYPERNODES",
        NonFreePorts = "NON_FREE_PORTS",
        NorthSouthPorts = "NORTH_SOUTH_PORTS",
        SelfLoops = "SELF_LOOPS",
        CenterLabels = "CENTER_LABELS",
        EndLabels = "END_LABELS",
        Partitions = "PARTITIONS",
    }
);
java_enum!(
    CycleBreakingStrategy {
        Greedy = "GREEDY",
        DepthFirst = "DEPTH_FIRST",
        ModelOrder = "MODEL_ORDER",
        GreedyModelOrder = "GREEDY_MODEL_ORDER",
        SccConnectivity = "SCC_CONNECTIVITY",
        SccNodeType = "SCC_NODE_TYPE",
        DfsNodeOrder = "DFS_NODE_ORDER",
        BfsNodeOrder = "BFS_NODE_ORDER",
    }
);
java_enum!(LayeringStrategy { NetworkSimplex = "NETWORK_SIMPLEX", LongestPath = "LONGEST_PATH", LongestPathSource = "LONGEST_PATH_SOURCE" });
java_enum!(NodePlacementStrategy { Simple = "SIMPLE", LinearSegments = "LINEAR_SEGMENTS", BrandesKoepf = "BRANDES_KOEPF", NetworkSimplex = "NETWORK_SIMPLEX" });
java_enum!(FixedAlignment { None = "NONE", LeftUp = "LEFTUP", RightUp = "RIGHTUP", LeftDown = "LEFTDOWN", RightDown = "RIGHTDOWN", Balanced = "BALANCED" });
java_enum!(NodeFlexibility { None = "NONE", PortPosition = "PORT_POSITION", NodeSize = "NODE_SIZE" });
java_enum!(OrderingStrategy { None = "NONE", NodesAndEdges = "NODES_AND_EDGES", PreferEdges = "PREFER_EDGES", PreferNodes = "PREFER_NODES" });
java_enum!(GreedySwitchType { OneSided = "ONE_SIDED", TwoSided = "TWO_SIDED", Off = "OFF" });
java_enum!(SelfLoopDistributionStrategy { Equally = "EQUALLY", North = "NORTH", NorthSouth = "NORTH_SOUTH" });
java_enum!(
    EdgeLabelSideSelection {
        AlwaysUp = "ALWAYS_UP",
        AlwaysDown = "ALWAYS_DOWN",
        DirectionUp = "DIRECTION_UP",
        DirectionDown = "DIRECTION_DOWN",
        SmartUp = "SMART_UP",
        SmartDown = "SMART_DOWN",
    }
);
java_enum!(PortAlignment { Distributed = "DISTRIBUTED", Justified = "JUSTIFIED", Begin = "BEGIN", Center = "CENTER", End = "END" });
java_enum!(PortType { Undefined = "UNDEFINED", Input = "INPUT", Output = "OUTPUT" });
java_enum!(EdgeRouting { Undefined = "UNDEFINED", Polyline = "POLYLINE", Orthogonal = "ORTHOGONAL", Splines = "SPLINES" });
java_enum!(Alignment { Automatic = "AUTOMATIC", Left = "LEFT", Right = "RIGHT", Top = "TOP", Bottom = "BOTTOM", Center = "CENTER" });
java_enum!(CrossingMinimizationStrategy { LayerSweep = "LAYER_SWEEP", MedianLayerSweep = "MEDIAN_LAYER_SWEEP", None = "NONE" });
java_enum!(GroupOrderStrategy { OnlyWithinGroup = "ONLY_WITHIN_GROUP", ModelOrder = "MODEL_ORDER", Enforced = "ENFORCED" });
java_enum!(InteractiveReferencePoint { Center = "CENTER", TopLeft = "TOP_LEFT" });
java_enum!(PortSortingStrategy { InputOrder = "INPUT_ORDER", PortDegree = "PORT_DEGREE" });
java_enum!(SelfLoopOrderingStrategy { Stacked = "STACKED", ReverseStacked = "REVERSE_STACKED", Sequenced = "SEQUENCED" });
java_enum!(EdgeStraighteningStrategy { None = "NONE", ImproveStraightness = "IMPROVE_STRAIGHTNESS" });
java_enum!(WrappingStrategy { Off = "OFF", SingleEdge = "SINGLE_EDGE", MultiEdge = "MULTI_EDGE" });
java_enum!(
    CenterEdgeLabelPlacementStrategy {
        MedianLayer = "MEDIAN_LAYER",
        TailLayer = "TAIL_LAYER",
        HeadLayer = "HEAD_LAYER",
        SpaceEfficientLayer = "SPACE_EFFICIENT_LAYER",
        WidestLayer = "WIDEST_LAYER",
        CenterLayer = "CENTER_LAYER",
    }
);
java_enum!(
    NodePromotionStrategy {
        None = "NONE",
        Nikolov = "NIKOLOV",
        NikolovPixel = "NIKOLOV_PIXEL",
        ModelOrderLeftToRight = "MODEL_ORDER_LEFT_TO_RIGHT",
        ModelOrderRightToLeft = "MODEL_ORDER_RIGHT_TO_LEFT",
    }
);
java_enum!(LongEdgeOrderingStrategy { DummyNodeOver = "DUMMY_NODE_OVER", DummyNodeUnder = "DUMMY_NODE_UNDER", Equal = "EQUAL" });
java_enum!(
    GraphCompactionStrategy {
        None = "NONE",
        Left = "LEFT",
        Right = "RIGHT",
        LeftRightConstraintLocking = "LEFT_RIGHT_CONSTRAINT_LOCKING",
        LeftRightConnectionLocking = "LEFT_RIGHT_CONNECTION_LOCKING",
        EdgeLength = "EDGE_LENGTH",
    }
);
java_enum!(DirectionCongruency { ReadingDirection = "READING_DIRECTION", Rotation = "ROTATION" });
java_enum!(SplineRoutingMode { Conservative = "CONSERVATIVE", ConservativeSoft = "CONSERVATIVE_SOFT", Sloppy = "SLOPPY" });
java_enum!(
    EdgeType {
        None = "NONE",
        Directed = "DIRECTED",
        Undirected = "UNDIRECTED",
        Association = "ASSOCIATION",
        Generalization = "GENERALIZATION",
        Dependency = "DEPENDENCY",
    }
);
java_enum!(ComponentOrderingStrategy { None = "NONE", InsidePortSideGroups = "INSIDE_PORT_SIDE_GROUPS", GroupModelOrder = "GROUP_MODEL_ORDER", ModelOrder = "MODEL_ORDER" });
java_enum!(ConstraintCalculationStrategy { Quadratic = "QUADRATIC", Scanline = "SCANLINE" });
java_enum!(CuttingStrategy { Ard = "ARD", Msd = "MSD", Manual = "MANUAL" });
java_enum!(LayerUnzippingStrategy { None = "NONE", Alternating = "ALTERNATING" });
java_enum!(TopdownNodeTypes { ParallelNode = "PARALLEL_NODE", HierarchicalNode = "HIERARCHICAL_NODE", RootNode = "ROOT_NODE" });
java_enum!(ValidifyStrategy { No = "NO", Greedy = "GREEDY", LookBack = "LOOK_BACK" });
