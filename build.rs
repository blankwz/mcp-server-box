//! Build script: embeds the multi-resolution Windows PE icon (matching the system tray icon)
//! and PE version metadata (FileVersion / ProductVersion / ProductName) into mcp-server-box.exe.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_icon_and_metadata();
    }
}

#[cfg(windows)]
fn embed_windows_icon_and_metadata() {
    use std::path::PathBuf;

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
    let ico_path = out_dir.join("mcp-server-box.ico");

    // Multi-resolution ICO: 16, 32, 48, 256 px (crisp across Explorer, taskbar, Alt-Tab, HiDPI)
    let ico_bytes = build_multi_size_ico(&[16, 32, 48, 256]);
    std::fs::write(&ico_path, &ico_bytes).expect("failed to write generated app.ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico_path.to_str().expect("non-UTF8 OUT_DIR"));
    res.set("ProductName", "mcp-server-box");
    res.set(
        "FileDescription",
        "Cross-platform single-file HTTP MCP server with embedded Web UI",
    );
    res.set("OriginalFilename", "mcp-server-box.exe");
    if let Err(e) = res.compile() {
        panic!("failed to compile Windows PE icon/version resources: {}", e);
    }
}

#[cfg(windows)]
fn build_multi_size_ico(sizes: &[usize]) -> Vec<u8> {
    let images: Vec<(usize, Vec<u8>)> = sizes.iter().map(|&s| (s, render_icon_dib(s))).collect();
    let count = images.len() as u16;

    // ICONDIR (6 bytes) + N * ICONDIRENTRY (16 bytes each)
    let header_len = 6 + (images.len() * 16);
    let total_len: usize = header_len + images.iter().map(|(_, d)| d.len()).sum::<usize>();
    let mut ico = Vec::with_capacity(total_len);

    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = 1 (ICO)
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = header_len as u32;
    for (size, dib) in &images {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        ico.push(dim); // bWidth
        ico.push(dim); // bHeight
        ico.push(0u8); // bColorCount
        ico.push(0u8); // bReserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        ico.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        ico.extend_from_slice(&(dib.len() as u32).to_le_bytes()); // dwBytesInRes
        ico.extend_from_slice(&offset.to_le_bytes()); // dwImageOffset
        offset += dib.len() as u32;
    }

    for (_, dib) in &images {
        ico.extend_from_slice(dib);
    }

    ico
}

/// Render a supersampled 32-bit BGRA Win32 DIB (Indigo-Blue rounded squircle + crisp white 3D cube)
/// matching `src/tray.rs::build_custom_tray_icon_dib()`.
#[cfg(windows)]
fn render_icon_dib(size: usize) -> Vec<u8> {
    let sub: usize = if size >= 128 { 2 } else { 4 };
    const HEADER_SIZE: usize = 40;
    let xor_size = size * size * 4;
    let and_stride = ((size + 31) / 32) * 4;
    let and_size = size * and_stride;

    let mut buf = Vec::with_capacity(HEADER_SIZE + xor_size + and_size);

    // BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
    buf.extend_from_slice(&(size as i32).to_le_bytes());
    buf.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(xor_size as u32).to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    let mut and_mask = vec![0u8; and_size];

    // Cube geometry in 64x64 virtual coordinate space
    let top = (32.0f32, 13.0f32);
    let tr = (48.5f32, 22.5f32);
    let br = (48.5f32, 41.5f32);
    let bot = (32.0f32, 51.0f32);
    let bl = (15.5f32, 41.5f32);
    let tl = (15.5f32, 22.5f32);
    let ctr = (32.0f32, 32.0f32);

    let outer_edges = [
        (top, tr),
        (tr, br),
        (br, bot),
        (bot, bl),
        (bl, tl),
        (tl, top),
    ];
    let inner_edges = [(ctr, tl), (ctr, tr), (ctr, bot)];
    let scale = 64.0f32 / size as f32;

    for dib_row in 0..size {
        let py = size - 1 - dib_row;
        for px in 0..size {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;

            for sy in 0..sub {
                for sx in 0..sub {
                    let x = ((px as f32) + (sx as f32 + 0.5) / sub as f32) * scale;
                    let y = ((py as f32) + (sy as f32 + 0.5) / sub as f32) * scale;

                    let dx = (x - 32.0).abs() - (30.0 - 15.0);
                    let dy = (y - 32.0).abs() - (30.0 - 15.0);
                    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
                    let inside = dx.max(dy).min(0.0);
                    let sdf = outside + inside - 15.0;

                    if sdf > 0.0 {
                        continue;
                    }

                    // Diagonal indigo (#4F46E5) -> royal blue (#2563EB) gradient
                    let t = ((x + y) / 128.0).clamp(0.0, 1.0);
                    let mut r = 79.0 + (37.0 - 79.0) * t;
                    let mut g = 70.0 + (99.0 - 70.0) * t;
                    let mut b = 229.0 + (235.0 - 229.0) * t;

                    if point_in_quad((x, y), top, tr, ctr, tl) {
                        r = r * 0.84 + 255.0 * 0.16;
                        g = g * 0.84 + 255.0 * 0.16;
                        b = b * 0.84 + 255.0 * 0.16;
                    }

                    let on_outer = outer_edges
                        .iter()
                        .any(|&(a, b_pt)| dist_to_segment((x, y), a, b_pt) <= 2.35);
                    let on_inner = inner_edges
                        .iter()
                        .any(|&(a, b_pt)| dist_to_segment((x, y), a, b_pt) <= 2.05);

                    if on_outer {
                        r = 255.0;
                        g = 255.0;
                        b = 255.0;
                    } else if on_inner {
                        r = r * 0.12 + 255.0 * 0.88;
                        g = g * 0.12 + 255.0 * 0.88;
                        b = b * 0.12 + 255.0 * 0.88;
                    }

                    sum_r += r;
                    sum_g += g;
                    sum_b += b;
                    sum_a += 1.0;
                }
            }

            let samples = (sub * sub) as f32;
            let alpha_f = sum_a / samples;
            let (r_u8, g_u8, b_u8, a_u8) = if sum_a > 0.0 {
                (
                    (sum_r / sum_a).round().clamp(0.0, 255.0) as u8,
                    (sum_g / sum_a).round().clamp(0.0, 255.0) as u8,
                    (sum_b / sum_a).round().clamp(0.0, 255.0) as u8,
                    (alpha_f * 255.0).round().clamp(0.0, 255.0) as u8,
                )
            } else {
                (0, 0, 0, 0)
            };

            buf.push(b_u8);
            buf.push(g_u8);
            buf.push(r_u8);
            buf.push(a_u8);

            if a_u8 == 0 {
                let byte_idx = dib_row * and_stride + (px / 8);
                let bit_mask = 0x80u8 >> (px % 8);
                and_mask[byte_idx] |= bit_mask;
            }
        }
    }

    buf.extend_from_slice(&and_mask);
    buf
}

#[cfg(windows)]
fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let wx = p.0 - a.0;
    let wy = p.1 - a.1;
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-6 {
        return (wx * wx + wy * wy).sqrt();
    }
    let t = ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.0 + t * vx;
    let proj_y = a.1 + t * vy;
    ((p.0 - proj_x).powi(2) + (p.1 - proj_y).powi(2)).sqrt()
}

#[cfg(windows)]
fn cross2d(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

#[cfg(windows)]
fn point_in_quad(
    p: (f32, f32),
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    d: (f32, f32),
) -> bool {
    let c1 = cross2d(a, b, p);
    let c2 = cross2d(b, c, p);
    let c3 = cross2d(c, d, p);
    let c4 = cross2d(d, a, p);
    (c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0 && c4 >= 0.0)
        || (c1 <= 0.0 && c2 <= 0.0 && c3 <= 0.0 && c4 <= 0.0)
}
