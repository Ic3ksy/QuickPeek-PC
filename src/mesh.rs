//! Chargement minimal de maillages 3D (STL binaire/ASCII, OBJ).
//! Sortie : triangles non indexés, centrés et normalisés dans une boîte unité,
//! avec normales plates (pas de dépendance, peu de mémoire).

use std::path::Path;

pub struct Mesh {
    /// xyz par sommet, 3 sommets par triangle.
    pub positions: Vec<f32>,
    /// une normale par sommet (même longueur que `positions`).
    pub normals: Vec<f32>,
    pub triangles: usize,
}

pub fn is_mesh_ext(ext: &str) -> bool {
    matches!(ext, "stl" | "obj")
}

pub fn load(path: &Path) -> Result<Mesh, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let positions = match ext.as_str() {
        "stl" => parse_stl(&data)?,
        "obj" => parse_obj(&data)?,
        _ => return Err("format 3D non géré".into()),
    };
    if positions.is_empty() {
        return Err("aucun triangle trouvé".into());
    }
    Ok(finish(positions))
}

fn parse_stl(data: &[u8]) -> Result<Vec<f32>, String> {
    if data.len() >= 84 {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        if 84 + n * 50 == data.len() {
            let mut out = Vec::with_capacity(n * 9);
            for t in 0..n {
                let base = 84 + t * 50 + 12; // saute la normale
                for i in 0..9 {
                    let o = base + i * 4;
                    out.push(f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]));
                }
            }
            return Ok(out);
        }
    }
    // ASCII
    let text = String::from_utf8_lossy(data);
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("vertex") {
            for v in rest.split_whitespace().take(3) {
                out.push(v.parse::<f32>().map_err(|_| "STL ASCII invalide")?);
            }
        }
    }
    if out.len() % 9 != 0 {
        return Err("STL ASCII tronqué".into());
    }
    Ok(out)
}

fn parse_obj(data: &[u8]) -> Result<Vec<f32>, String> {
    let text = String::from_utf8_lossy(data);
    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("v ") {
            let mut it = rest.split_whitespace().map(|s| s.parse::<f32>().unwrap_or(0.0));
            verts.push([
                it.next().unwrap_or(0.0),
                it.next().unwrap_or(0.0),
                it.next().unwrap_or(0.0),
            ]);
        } else if let Some(rest) = line.strip_prefix("f ") {
            let idx: Vec<usize> = rest
                .split_whitespace()
                .filter_map(|tok| {
                    let i: i64 = tok.split('/').next()?.parse().ok()?;
                    let r = if i < 0 { verts.len() as i64 + i } else { i - 1 };
                    (r >= 0 && (r as usize) < verts.len()).then_some(r as usize)
                })
                .collect();
            // triangulation en éventail
            for k in 1..idx.len().saturating_sub(1) {
                for &i in &[idx[0], idx[k], idx[k + 1]] {
                    out.extend_from_slice(&verts[i]);
                }
            }
        }
    }
    Ok(out)
}

fn finish(mut p: Vec<f32>) -> Mesh {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in p.chunks_exact(3) {
        for a in 0..3 {
            min[a] = min[a].min(v[a]);
            max[a] = max[a].max(v[a]);
        }
    }
    let center = [
        (min[0] + max[0]) / 2.0,
        (min[1] + max[1]) / 2.0,
        (min[2] + max[2]) / 2.0,
    ];
    let size = (max[0] - min[0]).max(max[1] - min[1]).max(max[2] - min[2]).max(1e-9);
    let scale = 2.0 / size;
    for v in p.chunks_exact_mut(3) {
        for a in 0..3 {
            v[a] = (v[a] - center[a]) * scale;
        }
    }
    let mut normals = Vec::with_capacity(p.len());
    for t in p.chunks_exact(9) {
        let e1 = [t[3] - t[0], t[4] - t[1], t[5] - t[2]];
        let e2 = [t[6] - t[0], t[7] - t[1], t[8] - t[2]];
        let mut n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        for c in &mut n {
            *c /= l;
        }
        for _ in 0..3 {
            normals.extend_from_slice(&n);
        }
    }
    let triangles = p.len() / 9;
    Mesh { positions: p, normals, triangles }
}
