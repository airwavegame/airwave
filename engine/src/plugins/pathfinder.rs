use std::{collections::HashMap, f32};

use bevy::prelude::*;
use petgraph::{
  Graph, Undirected,
  dot::{Config, Dot},
  graph::EdgeIndex,
  visit::{EdgeRef, IntoNodeReferences},
};
use serde::{Deserialize, Serialize};

use crate::{
  geometry::find_line_intersection,
  plugins::world::{
    GateBundle, ImportedTaxiway, RunwayBundle, SpecialTaxiway, Translate,
  },
};

use super::world::Extend;

/// How many inches each end of a runway or taxiway segment is extended before
/// pathfinder calculation and when drawing visuals.
pub const EXTEND_INCHES: f32 = 100.0 * 12.0;

/// Nodes parsed from the parser. They only contain the name, kind, and behavior.
/// These will be used to look-up the nodes within the Pathfinder to get the
/// waypoint positions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedNode {
  pub name: String,
  pub kind: NodeKind,
  pub behavior: NodeBehavior,
}

impl ParsedNode {
  pub fn new(name: String, kind: NodeKind, behavior: NodeBehavior) -> Self {
    Self {
      name,
      kind,
      behavior,
    }
  }
}

/// Objects stored within the pathfinder graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Object {
  pub name: String,
  pub kind: NodeKind,
}

impl From<LineObject> for Object {
  fn from(value: LineObject) -> Self {
    Self {
      name: value.name,
      kind: value.kind,
    }
  }
}

/// Objects with line data used to calculate intersections for path connections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineObject {
  pub name: String,
  pub kind: NodeKind,
  pub line: (IVec2, IVec2),
}

/// Nodes stored on an aircraft that hold information on where they need to go
/// and what they need to do when they reach a node.
#[derive(Debug, Clone, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub struct GroundWaypoint {
  pub name: String,
  pub kind: NodeKind,
  pub pos: IVec2,
  pub behavior: NodeBehavior,
  // TODO: Include the entity this references (don't forget to impl map
  // entities here and for `MapEntities for AircraftMode`).
}

impl GroundWaypoint {
  pub fn new(
    name: String,
    kind: NodeKind,
    pos: IVec2,
    behavior: NodeBehavior,
  ) -> Self {
    Self {
      name,
      kind,
      pos,
      behavior,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum NodeKind {
  Taxiway(Option<SpecialTaxiway>),
  Runway,
  Gate,
}

#[derive(
  Debug, Clone, Copy, Default, PartialEq, Eq, Reflect, Serialize, Deserialize,
)]
pub enum NodeBehavior {
  #[default]
  GoTo,
  HoldShort,

  // Runway specific
  Takeoff,
  LineUp,
}

pub type GroundGraph = Graph<Object, IVec2, Undirected>;

#[derive(Debug, Clone, Default, Component, Serialize, Deserialize)]
pub struct Pathfinder {
  pub graph: GroundGraph,
}

impl Translate for Pathfinder {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    for edge in self.graph.edge_weights_mut() {
      *edge += offset;
    }
    self
  }
}

impl Pathfinder {
  pub fn from_objects(line_objects: Vec<LineObject>) -> Self {
    let mut pathfinder = Self::default();
    pathfinder.calculate(line_objects);
    pathfinder
  }

  pub fn calculate(&mut self, mut line_objects: Vec<LineObject>) {
    self.graph = GroundGraph::new_undirected();
    if line_objects.is_empty() || line_objects.len() < 2 {
      error!("No segments to calculate path for");
      return;
    }

    for obj in line_objects.iter_mut() {
      if obj.kind != NodeKind::Gate {
        obj.extend(EXTEND_INCHES);
      }
    }

    for current in line_objects.iter() {
      let current_node = self
        .graph
        .node_references()
        .find(|(_, n)| **n == Object::from(current.clone()))
        .map(|(i, _)| i)
        .unwrap_or_else(|| self.graph.add_node(current.clone().into()));

      for segment in line_objects.iter() {
        let intersection =
          find_line_intersection(segment.line, current.clone().line);
        if let Some(intersection) = intersection {
          let segment_node = self
            .graph
            .node_references()
            .find(|(_, n)| **n == Object::from(segment.clone()))
            .map(|(i, _)| i)
            .unwrap_or_else(|| self.graph.add_node(segment.clone().into()));

          self
            .graph
            .add_edge(current_node, segment_node, intersection);
        }

        if current.kind == NodeKind::Gate
          && let Some(gate_taxiway) = self.graph.node_references().find(|nr| {
            if let NodeKind::Taxiway(Some(SpecialTaxiway::Gate(ref name))) =
              nr.1.kind
            {
              name == &current.name
            } else {
              false
            }
          })
        {
          self
            .graph
            .add_edge(gate_taxiway.0, current_node, current.line.0);
        }
      }
    }
  }

  pub fn find_direct_path(
    &self,
    from: &ParsedNode,
    to: &ParsedNode,
  ) -> Option<IVec2> {
    let from_node = self
      .graph
      .node_references()
      .find(|(_, obj)| obj.kind == from.kind && obj.name == from.name)?;
    let to_node = self
      .graph
      .node_references()
      .find(|(_, obj)| obj.kind == to.kind && obj.name == to.name)?;

    self
      .graph
      .edges_connecting(from_node.0, to_node.0)
      .next()
      .map(|e| e.weight())
      .copied()
  }

  /// Finds a path from `from` to `to`, returning one waypoint per hop.
  pub fn find_astar_path(
    &self,
    pos: IVec2,
    from: &ParsedNode,
    to: &ParsedNode,
  ) -> Option<Vec<(IVec2, String, NodeKind)>> {
    let from_node = self
      .graph
      .node_references()
      .find(|(_, obj)| obj.kind == from.kind && obj.name == from.name)?;
    let to_node = self
      .graph
      .node_references()
      .find(|(_, obj)| obj.kind == to.kind && obj.name == to.name)?;

    let pos = pos.as_i64vec2();
    let mut edge_map: HashMap<EdgeIndex, i64> =
      HashMap::with_capacity(self.graph.edge_count());
    for edge in self.graph.edge_references() {
      let edge_pos = edge.weight().as_i64vec2();
      edge_map.insert(edge.id(), pos.distance_squared(edge_pos));
    }

    if let Some(path) = petgraph::algo::astar(
      &self.graph,
      from_node.0,
      |finish| finish == to_node.0,
      |e| *edge_map.get(&e.id()).unwrap(),
      |_| 0,
    ) {
      return Some(
        path
          .1
          .windows(2)
          .filter_map(|pair| {
            let a = pair.first().unwrap();
            let b = pair.last().unwrap();
            let entered = self.graph.node_weight(*b)?;
            self.graph.edges_connecting(*a, *b).next().map(|edge| {
              (*edge.weight(), entered.name.clone(), entered.kind.clone())
            })
          })
          .collect::<Vec<(IVec2, String, NodeKind)>>(),
      );
    }

    None
  }

  pub fn to_dot(&self) -> String {
    format!(
      "{:?}",
      Dot::with_attr_getters(
        &self.graph,
        &[Config::EdgeNoLabel],
        &|_, edge| {
          let w = edge.weight();
          format!("label=\"({}, {})\"", w.x, w.y)
        },
        &|_, (_, node)| {
          let shape = match node.kind {
            NodeKind::Gate => "box",
            NodeKind::Runway => "diamond",
            NodeKind::Taxiway(..) => "ellipse",
          };
          format!(
            "label=\"{}\\n{}\" shape={}",
            format!("{:?}", node.kind).replace("\"", "\\\""),
            node.name,
            shape
          )
        },
      )
    )
  }
}

impl Extend for LineObject {
  fn extend(&mut self, inches: f32) -> &mut Self {
    let a = self.line.0.as_vec2();
    let b = self.line.1.as_vec2();
    let dir = (a - b).normalize_or_zero();
    self.line.0 = (a + dir * inches).as_ivec2();
    self.line.1 = (b - dir * inches).as_ivec2();
    self
  }
}

impl From<&ImportedTaxiway> for LineObject {
  fn from(value: &ImportedTaxiway) -> Self {
    Self {
      name: value.id.to_string(),
      kind: NodeKind::Taxiway(value.kind.clone()),
      line: (value.taxiway.a, value.taxiway.b),
    }
  }
}

impl From<ImportedTaxiway> for LineObject {
  fn from(value: ImportedTaxiway) -> Self {
    Self::from(&value)
  }
}

impl From<&RunwayBundle> for LineObject {
  fn from(value: &RunwayBundle) -> Self {
    Self {
      name: value.id.to_string(),
      kind: NodeKind::Runway,
      line: (value.runway.start, value.runway.end()),
    }
  }
}

impl From<RunwayBundle> for LineObject {
  fn from(value: RunwayBundle) -> Self {
    Self::from(&value)
  }
}

impl From<&GateBundle> for LineObject {
  fn from(value: &GateBundle) -> Self {
    Self {
      name: value.id.to_string(),
      kind: NodeKind::Gate,
      line: (value.gate.pos, value.gate.pos),
    }
  }
}

impl From<GateBundle> for LineObject {
  fn from(value: GateBundle) -> Self {
    Self::from(&value)
  }
}
