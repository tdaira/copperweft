//! The routing grid (DESIGN.md, "Routing").
//!
//! A 3-D grid: one 2-D grid per layer, connected vertically (by vias).
//!
//! # The rule for blocking cells
//!
//! A cell is **impassable as soon as any part of it touches a forbidden region**. The naive
//! method of looking only at the centre misses the case where the centre is free but a
//! corner of the cell touches an obstacle. With the whole cell blocked, the segment joining
//! the centres of two free cells (diagonals included) always stays inside those two cells,
//! so **a path found on the grid satisfies the clearance automatically**.
//! This property is pinned down by tests.
//!
//! # Preferred direction
//!
//! Each layer has a preferred direction, horizontal or vertical. Moving against it costs
//! more, so the standard practice for multi-layer boards, "L1 horizontal, L4 vertical,
//! change over with a via", emerges naturally. Without it there is no point in changing
//! layers, and the tracks crowd onto one layer.

use crate::Forbidden;
use copperweft_geom::{Aabb, Point};
use copperweft_model::CopperLayer;
use copperweft_units::Nm;

/// The preferred direction of a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preferred {
    Horizontal,
    Vertical,
    /// Any direction. For when there are few layers, or for boards with a small area.
    #[default]
    Any,
}

impl Preferred {
    /// Whether this move follows the preferred direction. A diagonal always counts as following it.
    const fn favours(self, dx: i32, dy: i32) -> bool {
        match self {
            Preferred::Any => true,
            Preferred::Horizontal => dy == 0 || dx != 0,
            Preferred::Vertical => dx == 0 || dy != 0,
        }
    }
}

/// A layer used for routing and its preferred direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerPlan {
    pub layer: CopperLayer,
    pub preferred: Preferred,
}

impl LayerPlan {
    pub const fn new(layer: CopperLayer, preferred: Preferred) -> Self {
        Self { layer, preferred }
    }
}

/// The area a pad occupies: the bounding rectangle, or the actual copper.
///
/// The marking rules are the same whatever the shape, so only the test is swapped.
/// Written out twice, one copy gets fixed and the other does not, and they disagree.
enum Region<'a> {
    Box(Aabb),
    Copper(&'a Forbidden),
}

impl Region<'_> {
    /// The area to scan.
    fn bounds(&self) -> Aabb {
        match self {
            Region::Box(area) => *area,
            Region::Copper(copper) => copper
                .regions()
                .iter()
                .map(copperweft_geom::Polygon::aabb)
                .fold(Aabb::EMPTY, |all, one| all.union(one)),
        }
    }

    /// Whether this point is inside the area. **This is exactly the test of whether a track centre can be put there.**
    fn holds(&self, point: Point) -> bool {
        match self {
            Region::Box(area) => area.contains(point),
            Region::Copper(copper) => copper.contains(point),
        }
    }

    /// Whether this cell touches the area at all. **Coarse, on the safe side.**
    fn touches(&self, cell: Aabb) -> bool {
        match self {
            Region::Box(area) => area.intersects(cell),
            Region::Copper(copper) => copper.intersects_aabb(cell),
        }
    }
}

/// The sentinel meaning "reserved by no one".
pub(crate) const UNRESERVED: u32 = u32::MAX;
/// A cell that several nets contended for. **No one can pass.**
pub(crate) const CONTESTED: u32 = u32::MAX - 1;

/// The upper limit for a grid that is too large. A safeguard against accidentally allocating tens of GB.
pub(crate) const MAX_NODES: usize = 40_000_000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GridError {
    #[error("the grid pitch is zero or negative")]
    ZeroPitch,
    #[error("the grid is empty")]
    Empty,
    #[error("the grid is too large ({nodes} nodes > limit {MAX_NODES}); use a coarser pitch")]
    TooLarge { nodes: usize },
}

/// The multi-layer routing grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteGrid {
    origin: Point,
    pitch: Nm,
    cols: usize,
    rows: usize,
    layers: Vec<LayerPlan>,
    /// The impassable cells. The length is `cols * rows * layers`.
    blocked: Vec<bool>,
    /// Drill-only exclusion, independent of track ownership.
    no_via: Vec<bool>,
    /// The net that may pass through this cell. [`UNRESERVED`] means no restriction.
    ///
    /// Over a pad, only that pad's net can pass.
    /// Otherwise other nets would cut through the pad copper.
    reserved: Vec<u32>,
    /// The cells the pad copper itself lies on. **The owner does not change.**
    ///
    /// If the negotiation over clearance areas ([`RouteGrid::claim`]) took these away,
    /// the pad's own owner could no longer attach to its own pad.
    owned: Vec<bool>,
    /// When blocking or claiming, how far from the centre of the cell to look (the half side of a square).
    /// `None` means the whole cell (half the pitch).
    touch: Option<Nm>,
}

impl RouteGrid {
    /// Builds a grid that covers the area.
    pub fn covering(area: Aabb, pitch: Nm, layers: Vec<LayerPlan>) -> Result<Self, GridError> {
        if pitch.as_nm() <= 0 {
            return Err(GridError::ZeroPitch);
        }
        if layers.is_empty() || area == Aabb::EMPTY {
            return Err(GridError::Empty);
        }
        let span = |length: Nm| -> usize {
            let steps = length.as_nm() / pitch.as_nm();
            usize::try_from(steps).unwrap_or(0) + 1
        };
        let cols = span(area.width());
        let rows = span(area.height());
        let nodes = cols
            .checked_mul(rows)
            .and_then(|plane| plane.checked_mul(layers.len()))
            .ok_or(GridError::TooLarge { nodes: usize::MAX })?;
        if nodes == 0 {
            return Err(GridError::Empty);
        }
        if nodes > MAX_NODES {
            return Err(GridError::TooLarge { nodes });
        }
        Ok(Self {
            origin: area.min(),
            pitch,
            cols,
            rows,
            layers,
            blocked: vec![false; nodes],
            no_via: vec![false; cols * rows],
            reserved: vec![UNRESERVED; nodes],
            owned: vec![false; nodes],
            touch: None,
        })
    }

    /// Narrows the area looked at when blocking or claiming, from the whole cell to **`margin` around the centre**.
    ///
    /// # Why it can be narrowed
    ///
    /// Looking at the whole cell widens the forbidden area by an extra half cell (0.127mm
    /// for a pitch of 0.254mm, 0.18mm at the corners). On a 0.4mm-pitch QFN, the areas of
    /// the tips of neighbouring escape paths (one cell apart, a placement that is correct
    /// by the rules) overlapped in the outward cells, became contested, and the tracks
    /// **could not take a single step from the tip** (40 of 48 could not be routed).
    ///
    /// A track passes through the centres of cells and along the edges joining the centres.
    /// - A diagonal step requires both shoulder cells to be passable (on the search side),
    ///   so if the centres of the shoulders are outside the area, the edge does not enter
    ///   the area either (the area is a union of convex shapes with rounded corners).
    /// - The depth to which a straight step grazes the rounded corner of an area is 0.05mm
    ///   for a pitch of 0.254mm and an area radius of 0.19mm. `margin` is set to a value
    ///   that covers this.
    pub fn with_touch_margin(mut self, margin: Nm) -> Self {
        self.touch = Some(margin);
        self
    }

    /// The square looked at when blocking or claiming.
    fn touch_area(&self, node: usize) -> Aabb {
        match self.touch {
            None => self.cell_area(node),
            Some(margin) => {
                let center = self.position(node);
                Aabb::from_corners(
                    Point::new(center.x - margin, center.y - margin),
                    Point::new(center.x + margin, center.y + margin),
                )
            }
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn pitch(&self) -> Nm {
        self.pitch
    }

    pub fn layers(&self) -> &[LayerPlan] {
        &self.layers
    }

    pub fn node_count(&self) -> usize {
        self.blocked.len()
    }

    pub(crate) fn plane(&self) -> usize {
        self.cols * self.rows
    }

    /// The index of a cell. `None` if out of range.
    pub fn node(&self, col: usize, row: usize, layer: usize) -> Option<usize> {
        (col < self.cols && row < self.rows && layer < self.layers.len())
            .then(|| layer * self.plane() + row * self.cols + col)
    }

    pub(crate) const fn split(&self, node: usize) -> (usize, usize, usize) {
        let plane = self.cols * self.rows;
        let layer = node / plane;
        let rest = node % plane;
        (rest % self.cols, rest / self.cols, layer)
    }

    /// The coordinates of the centre of a cell.
    pub fn position(&self, node: usize) -> Point {
        let (col, row, _) = self.split(node);
        Point::new(
            self.origin.x + self.pitch * i64::try_from(col).unwrap_or(0),
            self.origin.y + self.pitch * i64::try_from(row).unwrap_or(0),
        )
    }

    pub fn layer_of(&self, node: usize) -> CopperLayer {
        self.layers[node / self.plane()].layer
    }

    /// The square a cell occupies.
    pub fn cell_area(&self, node: usize) -> Aabb {
        let center = self.position(node);
        let half = self.pitch / 2;
        Aabb::from_corners(
            Point::new(center.x - half, center.y - half),
            Point::new(center.x + half, center.y + half),
        )
    }

    /// The cell nearest to the coordinates. Out-of-range points are rounded to the edge.
    pub fn nearest(&self, point: Point, layer: usize) -> Option<usize> {
        if layer >= self.layers.len() {
            return None;
        }
        let index = |value: Nm, origin: Nm, limit: usize| -> usize {
            let raw = (value - origin + self.pitch / 2).as_nm() / self.pitch.as_nm();
            usize::try_from(raw).unwrap_or(0).min(limit - 1)
        };
        let col = index(point.x, self.origin.x, self.cols);
        let row = index(point.y, self.origin.y, self.rows);
        self.node(col, row, layer)
    }

    /// Looks up the layer index from a [`CopperLayer`].
    pub fn layer_index(&self, layer: CopperLayer) -> Option<usize> {
        self.layers.iter().position(|plan| plan.layer == layer)
    }

    pub fn is_blocked(&self, node: usize) -> bool {
        self.blocked[node]
    }

    /// Whether this net can pass through this cell.
    ///
    /// # An obstacle yields to no one
    ///
    /// `reserved == net` is not a condition on its own: with it,
    /// **even a blocked cell could be passed if the owner was the net itself**.
    /// [`RouteGrid::claim`] writes an owner into obstacle cells too, so when a clearance
    /// area overlaps another net's pad or fixed copper, that net alone would be able to cut
    /// through it.
    ///
    /// The copper of a net's own pad is explicitly unblocked by [`RouteGrid::own`],
    /// so attaching to a terminal still works under this rule.
    pub fn is_passable(&self, node: usize, net: u32) -> bool {
        !self.blocked[node]
            && (matches!(self.reserved[node], UNRESERVED) || self.reserved[node] == net)
    }

    pub(crate) fn preferred(&self, layer: usize) -> Preferred {
        self.layers[layer].preferred
    }

    /// Blocks the impassable cells from the forbidden regions.
    ///
    /// A cell is blocked if it overlaps at all. This errs towards the narrow side, so
    /// **a path judged passable is never impassable in reality**.
    pub fn block_from(&mut self, layer: usize, forbidden: &Forbidden) {
        if layer >= self.layers.len() || forbidden.is_empty() {
            return;
        }
        let base = layer * self.plane();
        for offset in 0..self.plane() {
            let node = base + offset;
            if self.blocked[node] {
                continue;
            }
            if forbidden.intersects_aabb(self.touch_area(node)) {
                self.blocked[node] = true;
            }
        }
    }

    /// Blocks one cell.
    pub fn block_node(&mut self, node: usize) {
        self.blocked[node] = true;
    }

    /// Marks a pad and its clearance area, with an owner.
    ///
    /// # Why "block it as an obstacle" will not do
    ///
    /// Simply blocking a pad means the net that has the pad cannot attach to it either.
    /// Yet reopening just the net's own part afterwards
    /// **opens the neighbouring net's pad along with it** (on fine-pitch parts they are adjacent).
    /// This is where clearance violations come from.
    ///
    /// So each cell is given an owner.
    ///
    /// | State | Meaning |
    /// |------|------|
    /// | No owner | Anyone can pass |
    /// | One owner | Only that net can pass (a pad and its clearance area) |
    /// | Contested | **No one can pass.** The clearance areas of two pads overlap |
    pub fn claim(&mut self, layer: usize, area: Aabb, net: u32) {
        self.claim_region(layer, &Region::Box(area), net);
    }

    /// [`RouteGrid::claim`] with **the actual shape of the copper**.
    ///
    /// # There are gaps the bounding rectangle cannot get through
    ///
    /// Marking a round land by its bounding rectangle blocks up to `(√2−1)/2 × diameter` extra
    /// at the corners. For a via land 0.6mm in diameter that is 0.124mm, the equivalent of
    /// one clearance.
    ///
    /// A gap wide enough for a track then looks closed. DRC measures against the actual
    /// copper, so the loss takes the form of
    /// **a path that could be produced but is not found**.
    pub fn claim_copper(&mut self, layer: usize, copper: &Forbidden, net: u32) {
        self.claim_region(layer, &Region::Copper(copper), net);
    }

    fn claim_region(&mut self, layer: usize, area: &Region<'_>, net: u32) {
        if layer >= self.layers.len() {
            return;
        }
        let Some((min_col, min_row, max_col, max_row)) = self.cell_range(area.bounds()) else {
            return;
        };
        for row in min_row..=max_row {
            for col in min_col..=max_col {
                let Some(node) = self.node(col, row, layer) else {
                    continue;
                };
                // Only **the copper of the net's own pad** is exempt from the clearance.
                //
                // With "skip it if it is anyone's pad copper", the other net's pad copper
                // that cuts into our area stays **a passable cell** for the other net.
                // The other net routes a track there and gets too close to our pad.
                //
                // If it is the other net's pad, make it contested. It is the other net's
                // copper, so we cannot pass; it is our area, so the other net cannot pass
                // either. Giving it to neither is correct.
                //
                // However, **only when taking a cell away is the test made at the cell centre**.
                // The marking rule "claim it if it touches at all" is coarse on the safe
                // side and includes positions that are in fact legal. Taking the other
                // net's copper away with that coarseness makes a pad that should be
                // passable unusable (a whole fine-pitch part dies).
                // Whether the centre is inside the area is exactly the test of whether a
                // track can be put there.
                if self.owned[node] {
                    if self.reserved[node] != net && area.holds(self.position(node)) {
                        self.reserved[node] = CONTESTED;
                    }
                    continue;
                }
                // **Claim the cell if it touches at all.** The same rule as when blocking obstacles.
                //
                // Testing the centre only leaves the cells on the rim of the area belonging
                // to no one. A track passes not only through cell centres but also along
                // **the edges joining the centres**, so it can enter the area part-way even
                // when both ends are outside it (this happens because the area is a
                // rectangle, hence convex), and that is a pad-to-track clearance violation.
                if !area.touches(self.touch_area(node)) {
                    continue;
                }
                match self.reserved[node] {
                    UNRESERVED => self.reserved[node] = net,
                    owner if owner == net => {}
                    // It overlapped another net's clearance area. Give it to neither.
                    _ => {
                        self.reserved[node] = CONTESTED;
                        self.blocked[node] = true;
                    }
                }
            }
        }
    }

    /// Settles the pad copper itself as belonging to this net.
    ///
    /// It is not drawn into the negotiation over clearance areas ([`RouteGrid::claim`]).
    /// However, **if it claims the same cell as another pad's copper, the cell is given to neither**,
    /// because pads closer together than the pitch cannot be told apart on the grid.
    pub fn own(&mut self, layer: usize, area: Aabb, net: u32) {
        self.own_region(layer, &Region::Box(area), net);
    }

    /// [`RouteGrid::own`] with **the actual shape of the copper**. For the reason, see [`RouteGrid::claim_copper`].
    pub fn own_copper(&mut self, layer: usize, copper: &Forbidden, net: u32) {
        self.own_region(layer, &Region::Copper(copper), net);
    }

    fn own_region(&mut self, layer: usize, area: &Region<'_>, net: u32) {
        if layer >= self.layers.len() {
            return;
        }
        let Some((min_col, min_row, max_col, max_row)) = self.cell_range(area.bounds()) else {
            return;
        };
        for row in min_row..=max_row {
            for col in min_col..=max_col {
                let Some(node) = self.node(col, row, layer) else {
                    continue;
                };
                // Here the test is made at **the cell centre**.
                //
                // Only "a track running over the copper" is exempt from the clearance.
                // With "claim the cell if it touches at all", even cells sticking out of
                // the pad by half a cell would be exempt, and a track passing
                // there gets too close to the neighbouring pad.
                if !area.holds(self.position(node)) {
                    continue;
                }
                // **If two pads claim the same cell, it is given to neither.**
                // Overwriting unconditionally lets the pad that comes later take the
                // earlier pad's cell, and the track of the net that lost it cuts into the
                // other pad.
                if self.owned[node] && self.reserved[node] != net {
                    self.reserved[node] = CONTESTED;
                    self.blocked[node] = true;
                    continue;
                }
                self.reserved[node] = net;
                self.blocked[node] = false;
                self.owned[node] = true;
            }
        }
    }

    /// Reserve drill sites without blocking surface tracks and pad terminals.
    pub fn block_vias_in(&mut self, area: Aabb, blocked: impl Fn(Point) -> bool) {
        let Some((x0, y0, x1, y1)) = self.cell_range(area) else {
            return;
        };
        for row in y0..=y1 {
            for col in x0..=x1 {
                let i = row * self.cols + col;
                if blocked(self.position(i)) {
                    self.no_via[i] = true;
                }
            }
        }
    }

    /// The indices of the cells the area touches. `None` if the area is outside the grid.
    fn cell_range(&self, area: Aabb) -> Option<(usize, usize, usize, usize)> {
        let low = |value: Nm, origin: Nm| -> i64 {
            (value - origin).as_nm().div_euclid(self.pitch.as_nm())
        };
        let min_col = low(area.min().x, self.origin.x).max(0);
        let min_row = low(area.min().y, self.origin.y).max(0);
        let max_col = low(area.max().x, self.origin.x) + 1;
        let max_row = low(area.max().y, self.origin.y) + 1;
        if max_col < 0 || max_row < 0 {
            return None;
        }
        let clamp = |value: i64, limit: usize| -> usize {
            usize::try_from(value)
                .unwrap_or(0)
                .min(limit.saturating_sub(1))
        };
        Some((
            clamp(min_col, self.cols),
            clamp(min_row, self.rows),
            clamp(max_col, self.cols),
            clamp(max_row, self.rows),
        ))
    }

    /// Makes one cell exclusive to this net. **Does not take what belongs to another net.**
    ///
    /// # Obstacles are not opened
    ///
    /// Opening a blocked cell here would make a hole in a neighbouring pad's clearance area
    /// or in a keepout. It is **a hole only that net can pass through**, so nothing is
    /// inconsistent on the grid, but on the real thing it is a clearance violation.
    /// The pad copper itself is opened by [`RouteGrid::own`],
    /// so there is no need to open it here.
    pub fn reserve_node(&mut self, node: usize, net: u32) -> bool {
        if self.blocked[node] {
            return false;
        }
        if self.reserved[node] == UNRESERVED {
            self.reserved[node] = net;
        }
        self.reserved[node] == net
    }

    /// Finds a point of attachment to a terminal.
    ///
    /// # Why "the nearest cell" is not enough
    ///
    /// On fine-pitch parts, the neighbouring pad's copper sometimes reaches as far as the
    /// cell at the centre of the net's own pad. That cell belongs to the neighbouring net
    /// and cannot be used, and it would end with "cannot attach to the terminal".
    /// But **a pad is larger than a cell**, so shifting a little finds a free cell on the
    /// net's own copper.
    ///
    /// So the search widens outwards from the centre, looking for a cell the net can make its own.
    /// `limit` is the range searched (in cells). It is kept small so as not to move too far from the pad.
    ///
    /// # Connect with copper all the way to the shifted point
    ///
    /// When the point of attachment is off the centre, writing out
    /// **adds a straight line from the real coordinates of the pad to the point of attachment**.
    /// This line does not run on the grid, so unless the cells in between are checked and
    /// reserved, it crosses the neighbouring pad's clearance area diagonally.
    ///
    /// The cells of the rectangle enclosing the centre cell and the point of attachment
    /// are secured together. The straight line lies entirely inside this rectangle, so if
    /// it can be secured the line is safe.
    pub fn access_point(
        &mut self,
        at: Point,
        layer: usize,
        net: u32,
        limit: usize,
    ) -> Option<usize> {
        let center = self.nearest(at, layer)?;
        if self.reserve_node(center, net) {
            return Some(center);
        }
        let (col, row, _) = self.split(center);
        for ring in 1..=limit {
            let reach = ring;
            for dy in -(reach as isize)..=(reach as isize) {
                for dx in -(reach as isize)..=(reach as isize) {
                    if dx.unsigned_abs() != reach && dy.unsigned_abs() != reach {
                        continue;
                    }
                    let (Some(near_col), Some(near_row)) =
                        (col.checked_add_signed(dx), row.checked_add_signed(dy))
                    else {
                        continue;
                    };
                    if self.node(near_col, near_row, layer).is_none() {
                        continue;
                    }
                    if let Some(node) =
                        self.reserve_hull((col, row), (near_col, near_row), layer, net)
                    {
                        return Some(node);
                    }
                }
            }
        }
        None
    }

    /// Secures the rectangle enclosing two cells in one go. If even one cell cannot be taken, does nothing.
    ///
    /// Returns the destination cell.
    fn reserve_hull(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        layer: usize,
        net: u32,
    ) -> Option<usize> {
        let (min_col, max_col) = (from.0.min(to.0), from.0.max(to.0));
        let (min_row, max_row) = (from.1.min(to.1), from.1.max(to.1));
        // Look at everything first. **Giving up part-way would leave half-secured cells behind.**
        for row in min_row..=max_row {
            for col in min_col..=max_col {
                let node = self.node(col, row, layer)?;
                if self.blocked[node] {
                    return None;
                }
                if !matches!(self.reserved[node], UNRESERVED) && self.reserved[node] != net {
                    return None;
                }
            }
        }
        for row in min_row..=max_row {
            for col in min_col..=max_col {
                if let Some(node) = self.node(col, row, layer) {
                    self.reserved[node] = net;
                }
            }
        }
        self.node(to.0, to.1, layer)
    }

    /// The finest pitch at which this width and clearance can be routed safely.
    ///
    /// **Another net's track arrives in the adjacent cell**, so the spacing of the cells is
    /// exactly the centre-to-centre distance of the tracks.
    /// Finer than `width + clearance`, the result is tracks that do not overlap on the grid
    /// but are in fact a clearance violation.
    pub fn required_pitch(width: Nm, clearance: Nm) -> Nm {
        width + clearance
    }

    /// Whether the area the land fits in is free of **anything other than this net**.
    ///
    /// `via_sites` requires "reserved by no one", but
    /// **dropping a via on the net's own pad** is correct (dog-bone).
    /// A terminal surrounded by pads cannot take a single step unless this is possible.
    ///
    /// Takes the via's footprint ([`Self::via_footprint`]) already worked out: it is
    /// the same at every place, and the search asks about thousands of places.
    pub fn via_room_in(&self, node: usize, net: u32, footprint: &[(isize, isize)]) -> bool {
        if self.no_via[node % self.plane()] {
            return false;
        }
        let (col, row, _) = self.split(node);
        for &(dx, dy) in footprint {
            let (Some(near_col), Some(near_row)) =
                (col.checked_add_signed(dx), row.checked_add_signed(dy))
            else {
                return false;
            };
            for layer in 0..self.layers.len() {
                let Some(cell) = self.node(near_col, near_row, layer) else {
                    return false;
                };
                if self.blocked[cell] {
                    return false;
                }
                if !matches!(self.reserved[cell], UNRESERVED) && self.reserved[cell] != net {
                    return false;
                }
            }
        }
        true
    }

    /// The cells a via requires around it (as offsets from the via's cell).
    ///
    /// # Rounding up to a square blocks 3 times as much
    ///
    /// A via's forbidden area is a **circle** (land radius + clearance + half the track width).
    /// Seen as a square whose radius is rounded up to the pitch, with a pitch of 0.254mm and
    /// a forbidden area of 0.42mm it becomes 5×5 cells (1.27mm square). The centres that
    /// really fall inside the forbidden area are 3×3 cells only, and a cell 0.508mm away is
    /// passable by the rules. **One via takes 25 cells on every layer**, so on a board with
    /// many vias the passages fill up with the apparent walls around the vias and nets
    /// that could be routed are left unrouted.
    ///
    /// On a grid whose looked-at area is narrowed ([`RouteGrid::with_touch_margin`]) the count uses the circle.
    /// The allowance is the same `margin`: it covers the depth to which an edge joining
    /// cell centres grazes the circle.
    pub fn via_footprint(&self, keepout: Nm) -> Vec<(isize, isize)> {
        let reach = isize::try_from(self.keepout_radius(keepout)).unwrap_or(1);
        let pitch = i128::from(self.pitch.as_nm());
        let limit = self
            .touch
            .map(|margin| i128::from((keepout + margin).as_nm()));
        let mut cells = Vec::new();
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                if let Some(limit) = limit {
                    let (x, y) = (dx as i128 * pitch, dy as i128 * pitch);
                    if x * x + y * y >= limit * limit {
                        continue;
                    }
                }
                cells.push((dx, dy));
            }
        }
        cells
    }

    fn keepout_radius(&self, keepout: Nm) -> usize {
        let pitch = self.pitch.as_nm().max(1);
        usize::try_from(keepout.as_nm().div_euclid(pitch) + i64::from(keepout.as_nm() % pitch != 0))
            .unwrap_or(1)
    }

    /// The table of cells where a via may be placed.
    ///
    /// A via's land is larger than a cell, so **looking at one cell only makes it collide
    /// with a neighbouring pad or track**. Only cells where the whole area the land fits in
    /// is free are allowed. This is checked on every layer (it is a through via).
    ///
    /// Even where this is false, a via may be placed if [`RouteGrid::via_room_in`] is true.
    pub fn via_sites(&self, keepout: Nm) -> Vec<bool> {
        let footprint = self.via_footprint(keepout);
        let mut sites = vec![false; self.plane()];
        for row in 0..self.rows {
            for col in 0..self.cols {
                sites[row * self.cols + col] =
                    !self.no_via[row * self.cols + col] && self.disc_is_free(col, row, &footprint);
            }
        }
        sites
    }

    fn disc_is_free(&self, col: usize, row: usize, footprint: &[(isize, isize)]) -> bool {
        for &(dx, dy) in footprint {
            let (Some(near_col), Some(near_row)) =
                (col.checked_add_signed(dx), row.checked_add_signed(dy))
            else {
                return false;
            };
            for layer in 0..self.layers.len() {
                let Some(node) = self.node(near_col, near_row, layer) else {
                    return false;
                };
                if self.blocked[node] || self.reserved[node] != UNRESERVED {
                    return false;
                }
            }
        }
        true
    }
}

/// The 8 neighbours in the plane, as (dx, dy).
pub(crate) const STEPS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// Whether the move follows the preferred direction.
pub(crate) fn favoured(preferred: Preferred, step: usize) -> bool {
    let (dx, dy) = STEPS[step];
    preferred.favours(dx, dy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Contour, Polygon};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn plans() -> Vec<LayerPlan> {
        vec![
            LayerPlan::new(CopperLayer(0), Preferred::Horizontal),
            LayerPlan::new(CopperLayer(3), Preferred::Vertical),
        ]
    }

    /// A grid with a pitch of 0.254mm (width 0.127 + clearance 0.127).
    fn fine_grid() -> RouteGrid {
        RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("10", "10")),
            mm("0.254").unwrap(),
            plans(),
        )
        .expect("grid")
    }

    /// ★ What a via blocks is a circle. **It is not rounded up to a square.**
    ///
    /// A forbidden area of 0.4155mm (half of the 0.45 land + the 0.127 clearance + half the
    /// width) rounds up to 2 cells at a pitch of 0.254mm. Counted as a square that is
    /// 5×5 = 25 cells; the centres that really fall inside the area are 3×3 = 9 cells only.
    /// A cell 0.508mm away is passable.
    #[test]
    fn a_via_blocks_a_disc_not_a_square() {
        let keepout = mm("0.4155").unwrap();
        // A grid that looks at whole cells keeps the square, on the safe side.
        assert_eq!(fine_grid().via_footprint(keepout).len(), 25);
        let cells = fine_grid()
            .with_touch_margin(mm("0.001").unwrap())
            .via_footprint(keepout);
        assert_eq!(cells.len(), 9, "{cells:?}");
        assert!(
            cells.contains(&(1, 1)),
            "the diagonal neighbour (0.359mm) is inside the area"
        );
        assert!(
            !cells.contains(&(2, 0)),
            "2 cells away (0.508mm) is outside the area"
        );
    }

    /// ★ The next row is not blocked when it is at exactly the distance the rules require.
    ///
    /// The pitch is `width + clearance`. The forbidden area of a track running along the row
    /// y=5.08 (half the width + clearance + half the width = slightly inside 0.254mm) does
    /// not reach the **centres** of the cells in the next row. Looking at whole cells widens
    /// it by half a cell and blocks the next row too, and the cells on both sides of a track
    /// leaving a 0.4mm-pitch terminal become unusable.
    #[test]
    fn the_next_row_stays_open_beside_a_keepout_one_pitch_wide() {
        let row = mm("5.08").unwrap(); // row 20 (0.254 × 20)
        let reach = mm("0.251").unwrap(); // 3µm inside 0.254
        let band = Forbidden::new(vec![Polygon::new(Contour::from_aabb(Aabb::from_corners(
            Point::new(mm("2").unwrap(), row - reach),
            Point::new(mm("8").unwrap(), row + reach),
        )))]);
        let beside = |grid: &RouteGrid| {
            grid.nearest(p("5.08", "5.334"), 0)
                .expect("the cell in the next row")
        };

        let mut whole = fine_grid();
        whole.block_from(0, &band);
        assert!(
            whole.is_blocked(beside(&whole)),
            "with whole cells it is blocked"
        );

        let mut centred = fine_grid().with_touch_margin(mm("0.001").unwrap());
        centred.block_from(0, &band);
        assert!(
            !centred.is_blocked(beside(&centred)),
            "it blocked the next row too"
        );
        let on_row = centred.nearest(p("5.08", "5.08"), 0).expect("that row");
        assert!(centred.is_blocked(on_row), "the track's own row is blocked");
    }

    fn grid() -> RouteGrid {
        RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("10", "10")),
            mm("0.5").unwrap(),
            plans(),
        )
        .expect("grid")
    }

    #[test]
    fn the_grid_covers_the_whole_area() {
        let grid = grid();
        assert_eq!(grid.cols(), 21);
        assert_eq!(grid.rows(), 21);
        assert_eq!(grid.node_count(), 21 * 21 * 2);
        let last = grid.node(20, 20, 0).expect("edge");
        assert_eq!(grid.position(last), p("10", "10"));
    }

    #[test]
    fn a_coarse_pitch_still_reaches_the_far_edge() {
        // Even for an area the pitch does not divide evenly, the last cell stays inside the area.
        let grid = RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("10.3", "10.3")),
            mm("0.5").unwrap(),
            plans(),
        )
        .expect("grid");
        let last = grid
            .node(grid.cols() - 1, grid.rows() - 1, 0)
            .expect("edge");
        assert!(grid.position(last).x <= mm("10.3").unwrap());
        assert!(grid.position(last).x >= mm("9.8").unwrap());
    }

    #[test]
    fn node_and_split_round_trip() {
        let grid = grid();
        for (col, row, layer) in [(0, 0, 0), (5, 7, 1), (20, 20, 1), (3, 0, 0)] {
            let node = grid.node(col, row, layer).expect("node");
            assert_eq!(grid.split(node), (col, row, layer));
        }
    }

    #[test]
    fn nearest_snaps_to_the_closest_cell() {
        let grid = grid();
        let node = grid.nearest(p("2.4", "2.6"), 0).expect("node");
        assert_eq!(grid.position(node), p("2.5", "2.5"));
    }

    #[test]
    fn nearest_clamps_outside_points_to_the_edge() {
        let grid = grid();
        let node = grid.nearest(p("99", "99"), 0).expect("node");
        assert_eq!(grid.split(node), (20, 20, 0));
    }

    /// This invariant is what the correctness of grid routing rests on.
    ///
    /// Whole cells are blocked, so the segment joining two free cells always lies inside those two cells.
    /// That is, **a path on the grid satisfies the clearance automatically**.
    #[test]
    fn a_cell_touched_by_an_obstacle_is_blocked_even_if_its_centre_is_free() {
        let mut grid = grid();
        // The centre of cell (5,5) is (2.5, 2.5). A small obstacle that misses the centre and touches only a corner.
        let obstacle = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("2.7", "2.7"),
            p("2.9", "2.9"),
        )));
        let forbidden = Forbidden::new(vec![obstacle]);
        grid.block_from(0, &forbidden);

        let node = grid.node(5, 5, 0).expect("node");
        assert!(
            grid.is_blocked(node),
            "a cell whose centre is free but whose corner touches an obstacle is not blocked"
        );
        // The other layer is not affected.
        assert!(!grid.is_blocked(grid.node(5, 5, 1).expect("node")));
    }

    #[test]
    fn blocking_leaves_distant_cells_open() {
        let mut grid = grid();
        let obstacle = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("4", "4"),
            p("6", "6"),
        )));
        grid.block_from(0, &Forbidden::new(vec![obstacle]));
        assert!(grid.is_blocked(grid.node(10, 10, 0).expect("node")));
        assert!(!grid.is_blocked(grid.node(2, 2, 0).expect("node")));
        assert!(!grid.is_blocked(grid.node(18, 18, 0).expect("node")));
    }

    #[test]
    fn a_reserved_cell_admits_only_its_own_net() {
        let mut grid = grid();
        let node = grid.node(4, 4, 0).expect("node");
        grid.reserve_node(node, 7);
        assert!(grid.is_passable(node, 7));
        assert!(!grid.is_passable(node, 8));
        assert!(!grid.is_passable(node, UNRESERVED));
    }

    /// A blocked cell must not have a hole opened in it.
    ///
    /// Opening one makes a loophole only that net can pass through. Nothing is inconsistent
    /// on the grid, but on the real thing it cuts into a neighbouring pad or a keepout.
    #[test]
    fn a_blocked_cell_is_never_reopened_by_reserving() {
        let mut grid = grid();
        let node = grid.node(4, 4, 0).expect("node");
        grid.block_node(node);
        assert!(
            !grid.reserve_node(node, 3),
            "it opens a hole in an obstacle"
        );
        assert!(!grid.is_passable(node, 3));
        assert!(grid.is_blocked(node));
    }

    #[test]
    fn reserving_reopens_a_blocked_pad_cell() {
        let mut grid = grid();
        let pad = Aabb::from_corners(p("1.9", "1.9"), p("2.1", "2.1"));
        grid.block_from(
            0,
            &Forbidden::new(vec![Polygon::new(Contour::from_aabb(pad))]),
        );
        let node = grid.node(4, 4, 0).expect("node");
        assert!(
            grid.is_blocked(node),
            "it should be blocked by the pad copper"
        );

        // The pad copper is opened by `own`. A reservation does not open holes.
        grid.own(0, pad.inflated(mm("0.3").unwrap()), 3);
        assert!(!grid.is_blocked(node));
        assert!(grid.is_passable(node, 3));
        assert!(!grid.is_passable(node, 4), "other nets cannot pass");
    }

    /// A clearance area writes an owner into obstacle cells too.
    /// **Becoming the owner does not make a blocked cell passable.**
    ///
    /// Relaxing this lets a net whose area overlaps another net's pad or fixed copper, and
    /// only that net, cut through that copper.
    #[test]
    fn owning_a_clearance_ring_does_not_open_an_obstacle() {
        let mut grid = grid();
        let other = Aabb::from_corners(p("1.9", "1.9"), p("2.1", "2.1"));
        grid.block_from(
            0,
            &Forbidden::new(vec![Polygon::new(Contour::from_aabb(other))]),
        );
        let node = grid.node(4, 4, 0).expect("node");
        assert!(grid.is_blocked(node));

        // Another net's clearance area overlapped this obstacle.
        grid.claim(0, other.inflated(mm("0.3").unwrap()), 7);
        assert!(
            !grid.is_passable(node, 7),
            "merely becoming the owner lets it pass through an obstacle"
        );
    }

    #[test]
    fn preferred_direction_rejects_the_crossing_axis() {
        assert!(Preferred::Horizontal.favours(1, 0));
        assert!(!Preferred::Horizontal.favours(0, 1));
        assert!(
            Preferred::Horizontal.favours(1, 1),
            "a diagonal is always allowed"
        );
        assert!(Preferred::Vertical.favours(0, 1));
        assert!(!Preferred::Vertical.favours(1, 0));
        assert!(Preferred::Any.favours(1, 0));
        assert!(Preferred::Any.favours(0, 1));
    }

    #[test]
    fn pad_exclusion_blocks_both_via_searches_but_leaves_tracks_passable() {
        let mut grid = fine_grid();
        let i = grid.nearest(p("5", "5"), 0).unwrap();
        let centre = grid.position(i);
        grid.block_vias_in(grid.cell_area(i), |at| at == centre);
        assert!(grid.is_passable(i, 1));
        assert!(!grid.via_sites(Nm::ZERO)[i]);
        assert!(!grid.via_room_in(i, 1, &[(0, 0)]));
        assert!(grid.via_sites(Nm::ZERO)[i + 1]);
    }

    /// Even on a fine grid, a via can be placed where there is free space.
    #[test]
    fn a_fine_grid_still_allows_vias_in_open_space() {
        let fine = RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("20", "20")),
            mm("0.0834").unwrap(),
            plans(),
        )
        .expect("grid");
        let sites = fine.via_sites(mm("0.45").unwrap());
        let middle = fine.cols() / 2 + (fine.rows() / 2) * fine.cols();
        assert!(
            sites[middle],
            "a via cannot be placed in the middle of an open board"
        );
        assert!(
            !sites[0],
            "at the corner of the board the land sticks out, so it cannot be placed"
        );
    }

    #[test]
    fn a_zero_pitch_is_rejected() {
        assert_eq!(
            RouteGrid::covering(
                Aabb::from_corners(p("0", "0"), p("10", "10")),
                Nm::ZERO,
                plans()
            ),
            Err(GridError::ZeroPitch)
        );
    }

    #[test]
    fn an_absurdly_fine_pitch_is_rejected_instead_of_exhausting_memory() {
        let result = RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("300", "300")),
            Nm::new(10),
            plans(),
        );
        assert!(matches!(result, Err(GridError::TooLarge { .. })));
    }

    #[test]
    fn no_layers_is_rejected() {
        assert_eq!(
            RouteGrid::covering(
                Aabb::from_corners(p("0", "0"), p("10", "10")),
                mm("0.5").unwrap(),
                Vec::new()
            ),
            Err(GridError::Empty)
        );
    }
}
