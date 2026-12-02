use bevy::prelude::*;
use engine::{
  geometry::move_point_ivec2,
  plugins::world::{
    Airport, AirportBundle, Frequencies, Frequency, Gate, GateBundle,
    ImportedAirportAsset, ImportedTaxiway, Runway, RunwayBundle, RunwayStatus,
    SpecialTaxiway, Taxiway,
  },
};

// Shifted cardinal directions to match the 28 runway heading.
const UP: f32 = 15.0;
const DOWN: f32 = 195.0;
const LEFT: f32 = 285.0;
const RIGHT: f32 = 105.0;

fn main() {
  use std::fs;
  use std::path::Path;

  let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
  let output_dir = manifest_dir.join("..").join("assets");

  let airports = [
    ("ksfo.airport.json", generate_ksfo()),
    // ("default.airport.json", generate_default()),
  ];

  for (filename, airport) in airports {
    let path = output_dir.join(filename);
    let json = serde_json::to_string(&airport).expect("serialize airport");
    fs::write(&path, json).expect("write airport JSON");
    println!("Wrote {}", path.display());

    let dot_path = output_dir.join(filename.replace(".airport.json", ".dot"));
    fs::write(&dot_path, airport.airport.pathfinder.to_dot())
      .expect("write dot file");
    println!("Wrote {}", dot_path.display());
  }
}

fn apron_connection(
  gate_pos: IVec2,
  apron_start: IVec2,
  apron_end: IVec2,
) -> IVec2 {
  let ab = apron_end.as_vec2() - apron_start.as_vec2();
  let ap = gate_pos.as_vec2() - apron_start.as_vec2();
  let t = ap.dot(ab) / ab.dot(ab);
  (apron_start.as_vec2() + t * ab).as_ivec2()
}

pub fn generate_ksfo() -> ImportedAirportAsset {
  let runway19r_length = 7650 * 12;
  let runway19r_start =
    move_point_ivec2(IVec2::ZERO, DOWN, -runway19r_length / 2);

  let runway19l_start = IVec2::new(1800 * 12, 4000 * 12);
  let runway19l_length = 8650 * 12;

  let runway28r_length = 11900 * 12;
  let runway28r_start = move_point_ivec2(
    move_point_ivec2(IVec2::ZERO, LEFT, -runway28r_length / 2),
    DOWN,
    -1500 * 12,
  );

  let runway28l_length = 11400 * 12;
  let runway28l_start = move_point_ivec2(runway28r_start, DOWN, 750 * 12);

  let runway19r = RunwayBundle {
    id: Name::from("19R"),
    runway: Runway {
      start: runway19r_start,
      heading: DOWN,
      length: runway19r_length as u32,
    },
    status: RunwayStatus::BOTH,
  };

  let runway19l = RunwayBundle {
    id: Name::from("19L"),
    runway: Runway {
      start: runway19l_start,
      heading: DOWN,
      length: runway19l_length,
    },
    status: RunwayStatus::BOTH,
  };

  let runway28r = RunwayBundle {
    id: Name::from("28R"),
    runway: Runway {
      start: runway28r_start,
      heading: LEFT,
      length: runway28r_length as u32,
    },
    status: RunwayStatus::BOTH,
  };

  let runway28l = RunwayBundle {
    id: Name::from("28L"),
    runway: Runway {
      start: runway28l_start,
      heading: LEFT,
      length: runway28l_length as u32,
    },
    status: RunwayStatus::BOTH,
  };

  let taxiway_s_a = move_point_ivec2(runway28l_start, LEFT, runway28l_length);
  let taxiway_s_b = move_point_ivec2(runway28r_start, LEFT, runway28r_length);
  let taxiway_s = ImportedTaxiway {
    id: Name::from("S"),
    taxiway: Taxiway {
      a: taxiway_s_a,
      b: taxiway_s_b,
    },
    kind: None,
  };

  let taxiway_l_a = move_point_ivec2(runway19l_start, RIGHT, 500 * 12);
  let taxiway_l_b =
    move_point_ivec2(taxiway_l_a, DOWN, runway19l_length as i32);
  let taxiway_l = ImportedTaxiway {
    id: Name::from("L"),
    taxiway: Taxiway {
      a: taxiway_l_a,
      b: taxiway_l_b,
    },
    kind: None,
  };

  let taxiway_l1 = ImportedTaxiway {
    id: Name::from("L1"),
    taxiway: Taxiway {
      a: runway19l_start,
      b: taxiway_l_a,
    },
    kind: None,
  };

  let taxiway_l2_a =
    move_point_ivec2(runway19l_start, DOWN, runway19l_length as i32);
  let taxiway_l2 = ImportedTaxiway {
    id: Name::from("L2"),
    taxiway: Taxiway {
      a: taxiway_l2_a,
      b: taxiway_l_b,
    },
    kind: None,
  };

  let taxiway_e_a = move_point_ivec2(runway19r_start, LEFT, 500 * 12);
  let taxiway_e_b = move_point_ivec2(taxiway_e_a, DOWN, runway19r_length);
  let taxiway_e = ImportedTaxiway {
    id: Name::from("E"),
    taxiway: Taxiway {
      a: taxiway_e_a,
      b: taxiway_e_b,
    },
    kind: None,
  };

  let taxiway_e1_b = move_point_ivec2(runway19r_start, RIGHT, 1200 * 12);
  let taxiway_e1 = ImportedTaxiway {
    id: Name::from("E1"),
    taxiway: Taxiway {
      a: taxiway_e_a,
      b: taxiway_e1_b,
    },
    kind: None,
  };

  let taxiway_v_a = move_point_ivec2(taxiway_e_a, DOWN, 700 * 12);
  let taxiway_v_b = move_point_ivec2(taxiway_e1_b, DOWN, 700 * 12);
  let taxiway_v = ImportedTaxiway {
    id: Name::from("V"),
    taxiway: Taxiway {
      a: taxiway_v_a,
      b: taxiway_v_b,
    },
    kind: None,
  };

  let taxiway_m_a = move_point_ivec2(taxiway_e_a, DOWN, runway19r_length);
  let taxiway_m_b = move_point_ivec2(taxiway_e1_b, DOWN, runway19r_length);
  let taxiway_m = ImportedTaxiway {
    id: Name::from("M"),
    taxiway: Taxiway {
      a: taxiway_m_a,
      b: taxiway_m_b,
    },
    kind: None,
  };

  let taxiway_g_a = move_point_ivec2(taxiway_m_a, UP, 2200 * 12);
  let taxiway_g_b = move_point_ivec2(taxiway_m_b, UP, 2200 * 12);
  let taxiway_g = ImportedTaxiway {
    id: Name::from("G"),
    taxiway: Taxiway {
      a: taxiway_g_a,
      b: taxiway_g_b,
    },
    kind: None,
  };

  let taxiway_c_a = move_point_ivec2(
    move_point_ivec2(runway28r_start, LEFT, runway28r_length),
    UP,
    500 * 12,
  );
  let taxiway_c_b = move_point_ivec2(runway28r_start, UP, 500 * 12);
  let taxiway_c = ImportedTaxiway {
    id: Name::from("C"),
    taxiway: Taxiway {
      a: taxiway_c_a,
      b: taxiway_c_b,
    },
    kind: None,
  };

  let taxiway_c1_b = move_point_ivec2(runway28l_start, DOWN, 500 * 12);
  let taxiway_c1 = ImportedTaxiway {
    id: Name::from("C1"),
    taxiway: Taxiway {
      a: taxiway_c_b,
      b: taxiway_c1_b,
    },
    kind: None,
  };

  let taxiway_n_a = move_point_ivec2(taxiway_c_b, LEFT, 2500 * 12);
  let taxiway_n_b = move_point_ivec2(taxiway_c1_b, LEFT, 2500 * 12);
  let taxiway_n = ImportedTaxiway {
    id: Name::from("N"),
    taxiway: Taxiway {
      a: taxiway_n_a,
      b: taxiway_n_b,
    },
    kind: None,
  };

  let taxiway_p_a = move_point_ivec2(taxiway_c_b, LEFT, 3500 * 12);
  let taxiway_p_b = move_point_ivec2(taxiway_c1_b, LEFT, 3500 * 12);
  let taxiway_p = ImportedTaxiway {
    id: Name::from("P"),
    taxiway: Taxiway {
      a: taxiway_p_a,
      b: taxiway_p_b,
    },
    kind: None,
  };

  let taxiway_c3_b = move_point_ivec2(runway28r_start, LEFT, runway28r_length);
  let taxiway_c3 = ImportedTaxiway {
    id: Name::from("C3"),
    taxiway: Taxiway {
      a: taxiway_c_a,
      b: taxiway_c3_b,
    },
    kind: None,
  };

  let taxiway_r_a = move_point_ivec2(taxiway_c_a, RIGHT, 1000 * 12);
  let taxiway_r_b = move_point_ivec2(taxiway_r_a, DOWN, 1750 * 12);
  let taxiway_r = ImportedTaxiway {
    id: Name::from("R"),
    taxiway: Taxiway {
      a: taxiway_r_a,
      b: taxiway_r_b,
    },
    kind: None,
  };

  let taxiway_d_a = move_point_ivec2(taxiway_r_a, RIGHT, 3000 * 12);
  let taxiway_d_b = move_point_ivec2(taxiway_r_b, RIGHT, 3000 * 12);
  let taxiway_d_b = move_point_ivec2(taxiway_d_b, DOWN, 300 * 12);
  let taxiway_d = ImportedTaxiway {
    id: Name::from("D"),
    taxiway: Taxiway {
      a: taxiway_d_a,
      b: taxiway_d_b,
    },
    kind: None,
  };

  let taxiway_k_a = move_point_ivec2(taxiway_d_a, LEFT, 1000 * 12);
  let taxiway_k_b = move_point_ivec2(taxiway_d_b, LEFT, 1000 * 12);
  let taxiway_k = ImportedTaxiway {
    id: Name::from("K"),
    taxiway: Taxiway {
      a: taxiway_k_a,
      b: taxiway_k_b,
    },
    kind: None,
  };

  let taxiway_b = ImportedTaxiway {
    id: Name::from("B"),
    taxiway: Taxiway {
      a: taxiway_r_b,
      b: taxiway_c1_b,
    },
    kind: None,
  };

  let taxiway_a_a = move_point_ivec2(taxiway_k_b, LEFT, 1000 * 12);
  let taxiway_a_b = move_point_ivec2(taxiway_d_b, RIGHT, 1400 * 12);
  let taxiway_a = ImportedTaxiway {
    id: Name::from("A"),
    taxiway: Taxiway {
      a: taxiway_a_a,
      b: taxiway_a_b,
    },
    kind: None,
  };

  let mut gates: Vec<GateBundle> = Vec::new();
  let mut gate_taxiways: Vec<ImportedTaxiway> = Vec::new();

  let count = 5;
  let gate_size = 175 * 12;
  let gate_spacing = 30 * 12;
  let terminal_padding = 100 * 12 + gate_spacing;
  let terminal_size = terminal_padding + (gate_size + gate_spacing) * count;

  // Terminal A
  let terminal_a_a = move_point_ivec2(taxiway_a_b, LEFT, 50 * 12);
  let terminal_a_b =
    move_point_ivec2(taxiway_a_b, LEFT, 50 * 12 + gate_size * 4);
  let terminal_a_c = move_point_ivec2(terminal_a_b, DOWN, terminal_size);
  let terminal_a_d = move_point_ivec2(terminal_a_a, DOWN, terminal_size);

  let apron_a_start = (terminal_a_a + terminal_a_b) / 2;
  let apron_a_end = (terminal_a_c + terminal_a_d) / 2;
  let apron_terminal_a = ImportedTaxiway {
    id: Name::from("APRON_A"),
    taxiway: Taxiway {
      a: apron_a_start,
      b: apron_a_end,
    },
    kind: Some(SpecialTaxiway::Apron),
  };

  let terminal_a_lerp_start =
    move_point_ivec2(terminal_a_b, DOWN, terminal_padding);
  for i in 1..=count {
    let t = i as f32 / count as f32;
    let pos = move_point_ivec2(
      move_point_ivec2(
        terminal_a_lerp_start
          .as_vec2()
          .lerp(terminal_a_c.as_vec2(), t)
          .as_ivec2(),
        RIGHT,
        gate_size / 2 + gate_spacing,
      ),
      UP,
      gate_size / 2 + gate_spacing,
    );
    gates.push(GateBundle {
      id: Name::from(format!("A{i}")),
      gate: Gate {
        pos,
        heading: LEFT,
        occupied: false,
      },
    });
    gate_taxiways.push(ImportedTaxiway {
      id: Name::from(format!("A{i}")),
      taxiway: Taxiway {
        a: pos,
        b: apron_connection(pos, apron_a_start, apron_a_end),
      },
      kind: Some(SpecialTaxiway::Gate(format!("A{i}"))),
    });
  }
  let terminal_a_lerp_start_2 =
    move_point_ivec2(terminal_a_a, DOWN, terminal_padding);
  for i in 1..=count {
    let t = i as f32 / count as f32;
    let pos = move_point_ivec2(
      move_point_ivec2(
        terminal_a_lerp_start_2
          .as_vec2()
          .lerp(terminal_a_d.as_vec2(), t)
          .as_ivec2(),
        LEFT,
        gate_size / 2 + gate_spacing,
      ),
      UP,
      gate_size / 2 + gate_spacing,
    );
    gates.push(GateBundle {
      id: Name::from(format!("A{}", count + i)),
      gate: Gate {
        pos,
        heading: RIGHT,
        occupied: false,
      },
    });
    gate_taxiways.push(ImportedTaxiway {
      id: Name::from(format!("A{}", count + i)),
      taxiway: Taxiway {
        a: pos,
        b: apron_connection(pos, apron_a_start, apron_a_end),
      },
      kind: Some(SpecialTaxiway::Gate(format!("A{}", count + i))),
    });
  }

  // Terminal B
  let terminal_b_a = move_point_ivec2(terminal_a_b, LEFT, gate_size);
  let terminal_b_b = move_point_ivec2(terminal_a_b, LEFT, gate_size * 5);
  let terminal_b_c = move_point_ivec2(terminal_b_b, DOWN, terminal_size);
  let terminal_b_d = move_point_ivec2(terminal_b_a, DOWN, terminal_size);

  let apron_b_start = (terminal_b_a + terminal_b_b) / 2;
  let apron_b_end = (terminal_b_c + terminal_b_d) / 2;
  let apron_terminal_b = ImportedTaxiway {
    id: Name::from("APRON_B"),
    taxiway: Taxiway {
      a: apron_b_start,
      b: apron_b_end,
    },
    kind: Some(SpecialTaxiway::Apron),
  };

  let terminal_b_lerp_start =
    move_point_ivec2(terminal_b_b, DOWN, terminal_padding);
  for i in 1..=count {
    let t = i as f32 / count as f32;
    let pos = move_point_ivec2(
      move_point_ivec2(
        terminal_b_lerp_start
          .as_vec2()
          .lerp(terminal_b_c.as_vec2(), t)
          .as_ivec2(),
        RIGHT,
        gate_size / 2 + gate_spacing,
      ),
      UP,
      gate_size / 2 + gate_spacing,
    );
    gates.push(GateBundle {
      id: Name::from(format!("B{i}")),
      gate: Gate {
        pos,
        heading: LEFT,
        occupied: false,
      },
    });
    gate_taxiways.push(ImportedTaxiway {
      id: Name::from(format!("B{i}")),
      taxiway: Taxiway {
        a: pos,
        b: apron_connection(pos, apron_b_start, apron_b_end),
      },
      kind: Some(SpecialTaxiway::Gate(format!("B{i}"))),
    });
  }
  let terminal_b_lerp_start_2 =
    move_point_ivec2(terminal_b_a, DOWN, terminal_padding);
  for i in 1..=count {
    let t = i as f32 / count as f32;
    let pos = move_point_ivec2(
      move_point_ivec2(
        terminal_b_lerp_start_2
          .as_vec2()
          .lerp(terminal_b_d.as_vec2(), t)
          .as_ivec2(),
        LEFT,
        gate_size / 2 + gate_spacing,
      ),
      UP,
      gate_size / 2 + gate_spacing,
    );
    gates.push(GateBundle {
      id: Name::from(format!("B{}", count + i)),
      gate: Gate {
        pos,
        heading: RIGHT,
        occupied: false,
      },
    });
    gate_taxiways.push(ImportedTaxiway {
      id: Name::from(format!("B{}", count + i)),
      taxiway: Taxiway {
        a: pos,
        b: apron_connection(pos, apron_b_start, apron_b_end),
      },
      kind: Some(SpecialTaxiway::Gate(format!("B{}", count + i))),
    });
  }

  // Terminal C
  let terminal_c_a = move_point_ivec2(
    move_point_ivec2(terminal_a_d, RIGHT, 100 * 12),
    DOWN,
    gate_size,
  );
  let terminal_c_b = move_point_ivec2(
    move_point_ivec2(terminal_a_d, RIGHT, 100 * 12),
    DOWN,
    gate_size * 5,
  );
  let terminal_c_c = move_point_ivec2(terminal_c_b, LEFT, terminal_size);
  let terminal_c_d = move_point_ivec2(terminal_c_a, LEFT, terminal_size);

  let apron_c_start = (terminal_c_a + terminal_c_b) / 2;
  let apron_c_end = (terminal_c_c + terminal_c_d) / 2;
  let apron_terminal_c = ImportedTaxiway {
    id: Name::from("APRON_C"),
    taxiway: Taxiway {
      a: apron_c_start,
      b: apron_c_end,
    },
    kind: Some(SpecialTaxiway::Apron),
  };

  let terminal_c_lerp_start =
    move_point_ivec2(terminal_c_a, LEFT, terminal_padding);
  for i in 1..=count {
    let t = i as f32 / count as f32;
    let pos = move_point_ivec2(
      move_point_ivec2(
        terminal_c_lerp_start
          .as_vec2()
          .lerp(terminal_c_d.as_vec2(), t)
          .as_ivec2(),
        DOWN,
        gate_size / 2 + gate_spacing,
      ),
      RIGHT,
      gate_size / 2 + gate_spacing,
    );
    gates.push(GateBundle {
      id: Name::from(format!("C{i}")),
      gate: Gate {
        pos,
        heading: UP,
        occupied: false,
      },
    });
    gate_taxiways.push(ImportedTaxiway {
      id: Name::from(format!("C{i}")),
      taxiway: Taxiway {
        a: pos,
        b: apron_connection(pos, apron_c_start, apron_c_end),
      },
      kind: Some(SpecialTaxiway::Gate(format!("C{i}"))),
    });
  }
  let terminal_c_lerp_start_2 =
    move_point_ivec2(terminal_c_b, LEFT, terminal_padding);
  for i in 1..=count {
    let t = i as f32 / count as f32;
    let pos = move_point_ivec2(
      move_point_ivec2(
        terminal_c_lerp_start_2
          .as_vec2()
          .lerp(terminal_c_c.as_vec2(), t)
          .as_ivec2(),
        UP,
        gate_size / 2 + gate_spacing,
      ),
      RIGHT,
      gate_size / 2 + gate_spacing,
    );
    gates.push(GateBundle {
      id: Name::from(format!("C{}", count + i)),
      gate: Gate {
        pos,
        heading: DOWN,
        occupied: false,
      },
    });
    gate_taxiways.push(ImportedTaxiway {
      id: Name::from(format!("C{}", count + i)),
      taxiway: Taxiway {
        a: pos,
        b: apron_connection(pos, apron_c_start, apron_c_end),
      },
      kind: Some(SpecialTaxiway::Gate(format!("C{}", count + i))),
    });
  }

  let mut asset = ImportedAirportAsset {
    airport: AirportBundle {
      id: Name::from("KSFO"),
      airport: Airport {
        origin: IVec2::ZERO,
        visual_center: IVec2::ZERO,
        visual_zoom: 0.033,
      },
      frequencies: Frequencies {
        approach: Frequency::DEFAULT,
        departure: Frequency::DEFAULT,
        tower: Frequency::DEFAULT,
        ground: Frequency::DEFAULT,
        center: Frequency::DEFAULT,
      },
      statuses: Default::default(),
      pathfinder: Default::default(),
    },
    runways: vec![
      runway19r.new_inverse(RunwayStatus::INACTIVE),
      runway19l.new_inverse(RunwayStatus::INACTIVE),
      runway28r.new_inverse(RunwayStatus::INACTIVE),
      runway28l.new_inverse(RunwayStatus::INACTIVE),
      runway19r,
      runway19l,
      runway28r,
      runway28l,
    ],
    taxiways: {
      let mut taxiways = vec![
        taxiway_a,
        taxiway_b,
        taxiway_c,
        taxiway_c1,
        taxiway_c3,
        taxiway_d,
        taxiway_e,
        taxiway_e1,
        taxiway_g,
        taxiway_k,
        taxiway_l,
        taxiway_l1,
        taxiway_l2,
        taxiway_m,
        taxiway_n,
        taxiway_p,
        taxiway_r,
        taxiway_s,
        taxiway_v,
        apron_terminal_a,
        apron_terminal_b,
        apron_terminal_c,
      ];
      taxiways.extend(gate_taxiways);
      taxiways
    },
    gates,
  };

  asset.airport.pathfinder.calculate(asset.line_objects());
  let center = asset.airport.find_center_from_pathfinder();
  asset.airport.airport.origin = center;
  asset.airport.airport.visual_center = center;

  asset
}

// pub fn generate_default() -> CompiledAirport {
//   const TAXIWAY_DISTANCE: f32 = 400.0;

//   let runway13_start = Vec2::new(-1500.0, 0.0);
//   let runway13_heading = 135.0;
//   let runway13_length = 7000.0;

//   let runway22_start = Vec2::new(1500.0, 0.0);
//   let runway22_heading = 225.0;
//   let runway22_length = 7000.0;

//   let runway13 = CompiledRunway {
//     id: "13".to_string(),
//     start: to_arr(runway13_start),
//     heading: runway13_heading,
//     length: runway13_length,
//   };

//   let runway22 = CompiledRunway {
//     id: "22".to_string(),
//     start: to_arr(runway22_start),
//     heading: runway22_heading,
//     length: runway22_length,
//   };

//   let taxiway_a_a =
//     move_point_ivec2(runway22_start, runway22_heading + 90.0, TAXIWAY_DISTANCE);
//   let taxiway_a_b = move_point_ivec2(
//     move_point_ivec2(runway22_start, runway22_heading, runway22_length),
//     runway22_heading + 90.0,
//     TAXIWAY_DISTANCE,
//   );
//   let taxiway_a = ImportedTaxiway {
//     id: "A".to_string(),
//     a: to_arr(taxiway_a_a),
//     b: to_arr(taxiway_a_b),
//   };

//   let taxiway_b_a =
//     move_point_ivec2(runway22_start, runway22_heading - 90.0, TAXIWAY_DISTANCE);
//   let taxiway_b_b = move_point_ivec2(
//     move_point_ivec2(runway22_start, runway22_heading, runway22_length),
//     runway22_heading - 90.0,
//     TAXIWAY_DISTANCE,
//   );
//   let taxiway_b = ImportedTaxiway {
//     id: "B".to_string(),
//     a: to_arr(taxiway_b_a),
//     b: to_arr(taxiway_b_b),
//   };

//   let taxiway_c_a =
//     move_point_ivec2(runway13_start, runway13_heading + 90.0, TAXIWAY_DISTANCE);
//   let taxiway_c_b = move_point_ivec2(
//     move_point_ivec2(runway13_start, runway13_heading, runway13_length),
//     runway13_heading + 90.0,
//     TAXIWAY_DISTANCE,
//   );
//   let taxiway_c = ImportedTaxiway {
//     id: "C".to_string(),
//     a: to_arr(taxiway_c_a),
//     b: to_arr(taxiway_c_b),
//   };

//   let taxiway_d_a =
//     move_point_ivec2(runway13_start, runway13_heading - 90.0, TAXIWAY_DISTANCE);
//   let taxiway_d_b = move_point_ivec2(
//     move_point_ivec2(runway13_start, runway13_heading, runway13_length),
//     runway13_heading - 90.0,
//     TAXIWAY_DISTANCE,
//   );
//   let taxiway_d = ImportedTaxiway {
//     id: "D".to_string(),
//     a: to_arr(taxiway_d_a),
//     b: to_arr(taxiway_d_b),
//   };

//   let taxiway_e1 = ImportedTaxiway {
//     id: "E1".to_string(),
//     a: to_arr(taxiway_a_b.lerp(taxiway_a_a, 1.0)),
//     b: to_arr(taxiway_b_b.lerp(taxiway_b_a, 1.0)),
//   };

//   let taxiway_e2 = ImportedTaxiway {
//     id: "E2".to_string(),
//     a: to_arr(taxiway_a_b.lerp(taxiway_a_a, 0.5)),
//     b: to_arr(taxiway_b_b.lerp(taxiway_b_a, 0.5)),
//   };

//   let taxiway_e3 = ImportedTaxiway {
//     id: "E3".to_string(),
//     a: to_arr(taxiway_a_b.lerp(taxiway_a_a, 0.25)),
//     b: to_arr(taxiway_b_b.lerp(taxiway_b_a, 0.25)),
//   };

//   let taxiway_e4 = ImportedTaxiway {
//     id: "E4".to_string(),
//     a: to_arr(taxiway_a_b.lerp(taxiway_a_a, 0.0)),
//     b: to_arr(taxiway_b_b.lerp(taxiway_b_a, 0.0)),
//   };

//   let taxiway_f1 = ImportedTaxiway {
//     id: "F1".to_string(),
//     a: to_arr(taxiway_c_b.lerp(taxiway_c_a, 1.0)),
//     b: to_arr(taxiway_d_b.lerp(taxiway_d_a, 1.0)),
//   };

//   let taxiway_f2 = ImportedTaxiway {
//     id: "F2".to_string(),
//     a: to_arr(taxiway_c_b.lerp(taxiway_c_a, 0.5)),
//     b: to_arr(taxiway_d_b.lerp(taxiway_d_a, 0.5)),
//   };

//   let taxiway_f3 = ImportedTaxiway {
//     id: "F3".to_string(),
//     a: to_arr(taxiway_c_b.lerp(taxiway_c_a, 0.25)),
//     b: to_arr(taxiway_d_b.lerp(taxiway_d_a, 0.25)),
//   };

//   let taxiway_f4 = ImportedTaxiway {
//     id: "F4".to_string(),
//     a: to_arr(taxiway_c_b.lerp(taxiway_c_a, 0.0)),
//     b: to_arr(taxiway_d_b.lerp(taxiway_d_a, 0.0)),
//   };

//   const TERMINAL_SIZE: f32 = 2730.0;

//   let taxiway_e4_b = taxiway_b_b.lerp(taxiway_b_a, 0.0);
//   let taxiway_e3_b = taxiway_b_b.lerp(taxiway_b_a, 0.25);
//   let taxiway_f4_a = taxiway_c_b.lerp(taxiway_c_a, 0.0);
//   let taxiway_f3_a = taxiway_c_b.lerp(taxiway_c_a, 0.25);

//   let terminal_a_a = move_point_ivec2(taxiway_e4_b, runway13_heading, -1.0);
//   let terminal_a_b = move_point_ivec2(taxiway_e3_b, runway13_heading, -1.0);
//   let terminal_a_c = move_point_ivec2(taxiway_e3_b, runway13_heading, TERMINAL_SIZE);
//   let terminal_a_d = move_point_ivec2(taxiway_e4_b, runway13_heading, TERMINAL_SIZE);

//   let terminal_a_apron_0 = terminal_a_a.midpoint(terminal_a_b);
//   let terminal_a_apron_1 = terminal_a_c.midpoint(terminal_a_d);

//   let mut terminal_a_gates = Vec::new();
//   let total_gates = 6;
//   let ab_dist = terminal_a_a.distance(terminal_a_b);

//   for i in 1..=total_gates {
//     let t = i as f32 / (total_gates + 1) as f32;
//     let pos = move_point_ivec2(
//       terminal_a_apron_0.lerp(terminal_a_apron_1, t),
//       inverse_degrees(runway22_heading),
//       ab_dist * 0.35,
//     );
//     terminal_a_gates.push(CompiledGate {
//       id: format!("A{i}"),
//       pos: to_arr(pos),
//       heading: inverse_degrees(runway22_heading),
//       available: false,
//     });
//   }
//   for i in 1..=total_gates {
//     let t = i as f32 / (total_gates + 1) as f32;
//     let pos = move_point_ivec2(
//       terminal_a_apron_0.lerp(terminal_a_apron_1, t),
//       runway22_heading,
//       ab_dist * 0.35,
//     );
//     terminal_a_gates.push(CompiledGate {
//       id: format!("A{}", i + total_gates),
//       pos: to_arr(pos),
//       heading: runway22_heading,
//       available: false,
//     });
//   }

//   let terminal_a = CompiledTerminal {
//     id: "A".to_string(),
//     a: to_arr(terminal_a_a),
//     b: to_arr(terminal_a_b),
//     c: to_arr(terminal_a_c),
//     d: to_arr(terminal_a_d),
//     gates: terminal_a_gates,
//     apron: [to_arr(terminal_a_apron_0), to_arr(terminal_a_apron_1)],
//   };

//   let terminal_b_a = move_point_ivec2(taxiway_f4_a, runway22_heading, -1.0);
//   let terminal_b_b = move_point_ivec2(taxiway_f3_a, runway22_heading, -1.0);
//   let terminal_b_c = move_point_ivec2(taxiway_f3_a, runway22_heading, TERMINAL_SIZE);
//   let terminal_b_d = move_point_ivec2(taxiway_f4_a, runway22_heading, TERMINAL_SIZE);

//   let terminal_b_apron_0 = terminal_b_a.midpoint(terminal_b_b);
//   let terminal_b_apron_1 = terminal_b_c.midpoint(terminal_b_d);

//   let terminal_b_ab_dist = terminal_b_a.distance(terminal_b_b);

//   let mut terminal_b_gates = Vec::new();
//   for i in 1..=total_gates {
//     let t = i as f32 / (total_gates + 1) as f32;
//     let pos = move_point_ivec2(
//       terminal_b_apron_0.lerp(terminal_b_apron_1, t),
//       inverse_degrees(runway13_heading),
//       terminal_b_ab_dist * 0.35,
//     );
//     terminal_b_gates.push(CompiledGate {
//       id: format!("B{i}"),
//       pos: to_arr(pos),
//       heading: inverse_degrees(runway13_heading),
//       available: false,
//     });
//   }
//   for i in 1..=total_gates {
//     let t = i as f32 / (total_gates + 1) as f32;
//     let pos = move_point_ivec2(
//       terminal_b_apron_0.lerp(terminal_b_apron_1, t),
//       runway13_heading,
//       terminal_b_ab_dist * 0.35,
//     );
//     terminal_b_gates.push(CompiledGate {
//       id: format!("B{}", i + total_gates),
//       pos: to_arr(pos),
//       heading: runway13_heading,
//       available: false,
//     });
//   }

//   let terminal_b = CompiledTerminal {
//     id: "B".to_string(),
//     a: to_arr(terminal_b_a),
//     b: to_arr(terminal_b_b),
//     c: to_arr(terminal_b_c),
//     d: to_arr(terminal_b_d),
//     gates: terminal_b_gates,
//     apron: [to_arr(terminal_b_apron_0), to_arr(terminal_b_apron_1)],
//   };

//   CompiledAirport {
//     id: "KDEF".to_string(),
//     frequencies: CompiledFrequencies {
//       approach: 118.6,
//       departure: 118.6,
//       tower: 118.6,
//       ground: 118.6,
//       center: 118.7,
//     },
//     center: [0.0, -3000.0],
//     runways: vec![runway13, runway22],
//     taxiways: vec![
//       taxiway_a, taxiway_b, taxiway_c, taxiway_d, taxiway_e1, taxiway_e2,
//       taxiway_e3, taxiway_e4, taxiway_f1, taxiway_f2, taxiway_f3, taxiway_f4,
//     ],
//     terminals: vec![terminal_a, terminal_b],
//   }
// }
