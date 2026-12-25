//! Reads STL, OBJ, 3MF and STEP, writes STL and 3MF.

use crate::mesh::Mesh;
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;
use std::io::{Read, Seek, Write};
use std::path::Path;

/// How long one unit of a file is, in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    /// What the file says. STL and OBJ say nothing, then it is mm.
    File,
    Size(f64),
}

pub fn unit(name: &str) -> Option<f64> {
    Some(match name {
        "micron" => 0.001,
        "mm" | "millimeter" => 1.0,
        "cm" | "centimeter" => 10.0,
        "in" | "inch" => 25.4,
        "ft" | "foot" => 304.8,
        "m" | "meter" => 1000.0,
        _ => return None,
    })
}

pub fn read(path: &Path, size: Unit) -> Result<Mesh, String> {
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = || std::fs::read(path).map_err(|e| format!("cannot read {name}: {e}"));
    let mut mesh = match kind.as_str() {
        "stl" => read_stl(&bytes()?),
        "obj" => read_obj(&String::from_utf8_lossy(&bytes()?)),
        "3mf" => {
            let file = std::fs::File::open(path).map_err(|e| format!("cannot read {name}: {e}"))?;
            read_3mf(std::io::BufReader::new(file))
        }
        "step" | "stp" => read_step(&bytes()?),
        _ => return Err(format!("{name} is not an STL, OBJ, 3MF or STEP file")),
    }
    .map_err(|e| format!("{name}: {e}"))?;
    if mesh.triangles.is_empty() {
        return Err(format!("{name} contains no triangles"));
    }
    if mesh.points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(format!("{name} contains positions that are not numbers"));
    }
    if let Unit::Size(f) = size {
        mesh.points.iter_mut().flatten().for_each(|v| *v = (*v as f64 * f) as f32);
    }
    Ok(mesh)
}

/// The exact surfaces of a CAD program as triangles that are at most 0.01 mm away from them. Files
/// with something that cannot be drawn faithfully are refused.
pub fn read_step(b: &[u8]) -> Result<Mesh, String> {
    // CAD programs leave small gaps between an edge and its surfaces.
    let mut way = stepmesh::Options::default();
    (way.linear_deflection, way.angular_deflection, way.max_boundary_gap, way.max_triangles) = (0.01, 0.1, Some(0.05), Some(20_000_000));
    let read = stepmesh::read_step(b, &way).map_err(|e| format!("{e}. An STL or 3MF file from the CAD program may work"))?;
    let mut mesh = Mesh::default();
    for s in &read.solids {
        let first = mesh.points.len() as u32;
        mesh.points.extend(s.positions.iter().map(|p| p.map(|v| v as f32)));
        mesh.triangles.extend(s.triangles.iter().map(|t| t.map(|i| i + first)));
    }
    Ok(mesh)
}

pub fn read_stl(b: &[u8]) -> Result<Mesh, String> {
    let mut mesh = Mesh::default();
    let mut add = |p: [[f32; 3]; 3]| {
        let n = mesh.points.len() as u32;
        mesh.points.extend(p);
        mesh.triangles.push([n, n + 1, n + 2]);
    };
    // Some binary files also begin with "solid", so the length decides.
    let count = b.get(80..84).map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize);
    let binary = b.len() >= 84 && (b.len() == 84 + 50 * count || !b.trim_ascii_start().starts_with(b"solid"));
    if binary {
        if b.len() < 84 + 50 * count {
            return Err(format!("the file ends too early: {count} triangles are announced, {} are there", (b.len() - 84) / 50));
        }
        for t in b[84..84 + 50 * count].as_chunks::<50>().0 {
            let v = |i: usize| f32::from_le_bytes([t[i], t[i + 1], t[i + 2], t[i + 3]]);
            add(std::array::from_fn(|c| std::array::from_fn(|a| v(12 + 12 * c + 4 * a))));
        }
        return Ok(mesh);
    }
    let text = std::str::from_utf8(b).map_err(|_| "neither a text nor a binary STL file")?;
    let mut words = text.split_ascii_whitespace();
    let mut corners = Vec::with_capacity(3);
    while let Some(w) = words.next() {
        if w.eq_ignore_ascii_case("vertex") {
            let mut p = [0f32; 3];
            for v in &mut p {
                let w = words.next().ok_or("the file ends inside of a triangle")?;
                *v = w.parse().map_err(|_| format!("\"{w}\" is not a number"))?;
            }
            corners.push(p);
        } else if w.eq_ignore_ascii_case("endfacet") {
            let c: [[f32; 3]; 3] = corners.as_slice().try_into().map_err(|_| "a triangle does not have three corners")?;
            add(c);
            corners.clear();
        }
    }
    Ok(mesh)
}

pub fn read_obj(text: &str) -> Result<Mesh, String> {
    let mut mesh = Mesh::default();
    for (n, line) in text.lines().enumerate() {
        let bad = |what: &str| format!("line {}: {what}", n + 1);
        let mut w = line.split_ascii_whitespace();
        match w.next() {
            Some("v") => {
                let mut p = [0f32; 3];
                for v in &mut p {
                    *v = w.next().and_then(|w| w.parse().ok()).ok_or_else(|| bad("a point needs three numbers"))?;
                }
                mesh.points.push(p);
            }
            Some("f") => {
                let mut ring = Vec::new();
                for c in w {
                    let i: i64 = c.split('/').next().and_then(|i| i.parse().ok()).ok_or_else(|| bad("a face needs numbers of points"))?;
                    // Numbers below zero count back from the last point.
                    let i = if i < 0 { mesh.points.len() as i64 + i } else { i - 1 };
                    if i < 0 || i as usize >= mesh.points.len() {
                        return Err(bad("a face uses a point that is not there"));
                    }
                    ring.push(i as u32);
                }
                if ring.len() < 3 {
                    return Err(bad("a face needs three corners"));
                }
                for k in 1..ring.len() - 1 {
                    mesh.triangles.push([ring[0], ring[k], ring[k + 1]]);
                }
            }
            _ => {}
        }
    }
    Ok(mesh)
}

/// Three axes and a shift, as 3MF writes them.
type Move = [f64; 12];
const STAY: Move = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

fn moved(m: &Move, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|a| p[0] * m[a] + p[1] * m[3 + a] + p[2] * m[6 + a] + m[9 + a])
}

/// First `a`, then `b`.
fn chain(a: &Move, b: &Move) -> Move {
    let mut out = [0.0; 12];
    for r in 0..4 {
        let row = [a[3 * r], a[3 * r + 1], a[3 * r + 2]];
        let q = moved(b, row);
        for c in 0..3 {
            out[3 * r + c] = if r < 3 { q[c] - b[9 + c] } else { q[c] };
        }
    }
    out
}

#[derive(Default)]
struct Thing {
    mesh: Mesh,
    /// Other things it is made of: file, number and where they sit.
    parts: Vec<(String, u32, Move)>,
}

#[derive(Default)]
struct Model {
    things: HashMap<u32, Thing>,
    build: Vec<(String, u32, Move)>,
    unit: f64,
}

pub fn read_3mf(file: impl Read + Seek) -> Result<Mesh, String> {
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "not a 3MF file")?;
    let names: Vec<String> = zip.file_names().map(String::from).collect();
    let mut models = HashMap::new();
    for name in names.iter().filter(|n| n.to_lowercase().ends_with(".model")) {
        let mut text = String::new();
        zip.by_name(name).map_err(|e| e.to_string())?.read_to_string(&mut text).map_err(|e| e.to_string())?;
        models.insert(name.trim_start_matches('/').to_lowercase(), read_model(&text)?);
    }
    let main = "3d/3dmodel.model".to_string();
    let main =
        if models.contains_key(&main) { main } else { models.iter().find(|m| !m.1.build.is_empty()).map(|m| m.0.clone()).ok_or("there is no model inside")? };
    let root = &models[&main];
    let mut out = Mesh::default();
    let mut todo: Vec<(String, u32, Move, usize)> =
        root.build.iter().map(|(p, i, m)| (if p.is_empty() { main.clone() } else { p.clone() }, *i, *m, 0)).collect();
    while let Some((path, id, m, depth)) = todo.pop() {
        if depth > 16 {
            return Err("the objects contain each other".into());
        }
        let thing = models.get(&path).and_then(|f| f.things.get(&id)).ok_or_else(|| format!("object {id} is missing"))?;
        let first = out.points.len() as u32;
        out.points.extend(thing.mesh.points.iter().map(|p| moved(&m, p.map(f64::from)).map(|v| (v * root.unit) as f32)));
        // A mirrored object turns its triangles round.
        let mirror = m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6]) < 0.0;
        for t in &thing.mesh.triangles {
            if t.iter().any(|i| *i as usize >= thing.mesh.points.len()) {
                return Err("a triangle uses a point that is not there".into());
            }
            let t = t.map(|i| i + first);
            out.triangles.push(if mirror { [t[0], t[2], t[1]] } else { t });
        }
        for (p, i, own) in &thing.parts {
            todo.push((if p.is_empty() { path.clone() } else { p.clone() }, *i, chain(own, &m), depth + 1));
        }
    }
    Ok(out)
}

fn read_model(text: &str) -> Result<Model, String> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut model = Model { unit: 1.0, ..Default::default() };
    let mut now: Option<(u32, Thing)> = None;
    let get = |e: &BytesStart, name: &str| -> Option<String> {
        e.attributes().flatten().find(|a| a.key.local_name().as_ref() == name.as_bytes()).and_then(|a| String::from_utf8(a.value.to_vec()).ok())
    };
    let place = |e: &BytesStart| -> Result<Move, String> {
        let Some(t) = get(e, "transform") else { return Ok(STAY) };
        let v: Vec<f64> = t.split_ascii_whitespace().filter_map(|w| w.parse().ok()).collect();
        v.try_into().map_err(|_| "a transform does not have twelve numbers".into())
    };
    let path = |e: &BytesStart| get(e, "path").unwrap_or_default().trim_start_matches('/').to_lowercase();
    loop {
        match reader.read_event().map_err(|e| format!("damaged model: {e}"))? {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"model" => {
                    if let Some(u) = get(&e, "unit") {
                        model.unit = unit(&u).ok_or_else(|| format!("unknown unit {u}"))?;
                    }
                }
                b"object" => {
                    let id = get(&e, "id").and_then(|v| v.parse().ok()).ok_or("an object has no number")?;
                    now = Some((id, Thing::default()));
                }
                b"vertex" => {
                    if let Some((_, t)) = &mut now {
                        let mut p = [0f32; 3];
                        for (v, n) in p.iter_mut().zip(["x", "y", "z"]) {
                            *v = get(&e, n).and_then(|v| v.parse().ok()).ok_or("a point needs three numbers")?;
                        }
                        t.mesh.points.push(p);
                    }
                }
                b"triangle" => {
                    if let Some((_, t)) = &mut now {
                        let mut c = [0u32; 3];
                        for (v, n) in c.iter_mut().zip(["v1", "v2", "v3"]) {
                            *v = get(&e, n).and_then(|v| v.parse().ok()).ok_or("a triangle needs three points")?;
                        }
                        t.mesh.triangles.push(c);
                    }
                }
                b"component" | b"item" => {
                    let id = get(&e, "objectid").and_then(|v| v.parse().ok()).ok_or("a part of an object has no number")?;
                    let entry = (path(&e), id, place(&e)?);
                    match &mut now {
                        Some((_, t)) if e.local_name().as_ref() == b"component" => t.parts.push(entry),
                        _ => model.build.push(entry),
                    }
                }
                _ => {}
            },
            Event::End(e) if e.local_name().as_ref() == b"object" => {
                if let Some((id, t)) = now.take() {
                    model.things.insert(id, t);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(model)
}

/// Size of a binary STL file.
pub fn stl_bytes(triangles: usize) -> usize {
    84 + 50 * triangles
}

pub fn write_stl(mesh: &Mesh, out: &mut impl Write) -> std::io::Result<()> {
    let mut head = [0u8; 80];
    let text = b"Latticewright, millimetres";
    head[..text.len()].copy_from_slice(text);
    out.write_all(&head)?;
    out.write_all(&(mesh.triangles.len() as u32).to_le_bytes())?;
    let mut buffer = Vec::with_capacity(50 << 10);
    for (t, c) in mesh.triangles.iter().enumerate() {
        let n = crate::vec3::unit(mesh.normal(t));
        n.iter().for_each(|v| buffer.extend((*v as f32).to_le_bytes()));
        for i in c {
            mesh.points[*i as usize].iter().for_each(|v| buffer.extend(v.to_le_bytes()));
        }
        buffer.extend([0, 0]);
        if buffer.len() >= 50 << 10 {
            out.write_all(&buffer)?;
            buffer.clear();
        }
    }
    out.write_all(&buffer)
}

pub fn write_3mf(mesh: &Mesh, title: &str, out: impl Write + Seek) -> Result<(), String> {
    let mut zip = zip::ZipWriter::new(out);
    let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(mesh.triangles.len() > 20_000_000);
    let e = |e: zip::result::ZipError| e.to_string();
    let i = |e: std::io::Error| e.to_string();
    zip.start_file("[Content_Types].xml", how).map_err(e)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>
"#).map_err(i)?;
    zip.start_file("_rels/.rels", how).map_err(e)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>
"#).map_err(i)?;
    zip.start_file("3D/3dmodel.model", how).map_err(e)?;
    let mut w = std::io::BufWriter::with_capacity(1 << 16, zip);
    let title: String = title.chars().map(|c| if matches!(c, '<' | '>' | '&' | '"') || c.is_control() { ' ' } else { c }).collect();
    let mut body = || -> std::io::Result<()> {
        writeln!(w, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
        writeln!(w, r#"<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">"#)?;
        writeln!(w, r#"<metadata name="Title">{title}</metadata><metadata name="Application">Latticewright {}</metadata>"#, env!("CARGO_PKG_VERSION"))?;
        writeln!(w, r#"<resources><object id="1" type="model"><mesh><vertices>"#)?;
        for [x, y, z] in &mesh.points {
            writeln!(w, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)?;
        }
        writeln!(w, "</vertices><triangles>")?;
        for [a, b, c] in &mesh.triangles {
            writeln!(w, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#)?;
        }
        writeln!(w, r#"</triangles></mesh></object></resources><build><item objectid="1"/></build></model>"#)?;
        w.flush()
    };
    body().map_err(i)?;
    w.into_inner().map_err(|e| e.to_string())?.finish().map_err(e)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::shapes;
    use std::io::Cursor;

    fn same(a: &Mesh, b: &Mesh) {
        assert_eq!(a.triangles.len(), b.triangles.len());
        for (s, t) in a.triangles.iter().zip(&b.triangles) {
            assert_eq!(s.map(|i| a.points[i as usize]), t.map(|i| b.points[i as usize]));
        }
    }

    #[test]
    fn what_is_written_comes_back() {
        let m = shapes::ball([1.0, 2.0, 3.0], 7.3, 2);
        let mut stl = Vec::new();
        write_stl(&m, &mut stl).unwrap();
        assert_eq!(stl.len(), stl_bytes(m.triangles.len()));
        let mut back = read_stl(&stl).unwrap();
        same(&m, &back);
        back.repair();
        assert!(back.faults().none());
        let mut file = Cursor::new(Vec::new());
        write_3mf(&m, "a <ball> & more", &mut file).unwrap();
        let back = read_3mf(file).unwrap();
        same(&m, &back);
        assert_eq!(back.points, m.points);
    }

    #[test]
    fn text_files_are_read() {
        let stl = "solid x\nfacet normal 0 0 1\n outer loop\n vertex 0 0 0\n vertex 1e0 0 0\n vertex 0 1 0\n endloop\nendfacet\nendsolid";
        let m = read_stl(stl.as_bytes()).unwrap();
        assert_eq!((m.triangles.len(), m.points[1]), (1, [1.0, 0.0, 0.0]));
        assert!(read_stl(b"solid x facet vertex 0 0").is_err());
        let obj = "# a square\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nf 1/1 2/1/1 3//1 -1\n";
        let m = read_obj(obj).unwrap();
        assert_eq!(m.triangles, [[0, 1, 2], [0, 2, 3]]);
        assert!(read_obj("v 0 0 0\nf 1 2 3").unwrap_err().contains("line 2"));
    }

    #[test]
    fn parts_of_a_3mf_go_to_their_places() {
        let model = r#"<model unit="centimeter" xmlns="x" xmlns:p="y"><resources>
<object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>
<object id="2"><components><component objectid="1" transform="0 1 0 -1 0 0 0 0 1 5 0 0"/><component p:path="/3D/other.model" objectid="7"/></components></object></resources>
<build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 2"/></build></model>"#;
        let other = r#"<model xmlns="x"><resources><object id="7"><mesh><vertices><vertex x="9" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources><build/></model>"#;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let how = zip::write::SimpleFileOptions::default();
        for (n, t) in [("3D/3dmodel.model", model), ("3D/other.model", other)] {
            zip.start_file(n, how).unwrap();
            zip.write_all(t.as_bytes()).unwrap();
        }
        let m = read_3mf(zip.finish().unwrap()).unwrap();
        assert_eq!(m.triangles.len(), 2);
        // 1 along x turns into 1 along y, then 5 along x and 2 up, in cm.
        assert!(m.points.contains(&[50.0, 10.0, 20.0]) && m.points.contains(&[90.0, 0.0, 20.0]));
    }
}
