/// Build a crisp 32x32 32-bit BGRA Win32 DIB icon buffer (Indigo-Blue rounded squircle + white 3D cube)
/// using 4x4 supersampling so edges and diagonal lines render smoothly at 16x16 and 32x32 in the tray.
pub fn build_custom_tray_icon_dib() -> Vec<u8> {
    const SIZE: usize = 32;
    const SUB: usize = 4;
    const HEADER_SIZE: usize = 40;
    const XOR_SIZE: usize = SIZE * SIZE * 4;
    const AND_SIZE: usize = SIZE * (SIZE / 8); // 32 * 4 = 128 bytes

    let mut buf = Vec::with_capacity(HEADER_SIZE + XOR_SIZE + AND_SIZE);

    // BITMAPINFOHEADER (40 bytes, little-endian)
    buf.extend_from_slice(&(HEADER_SIZE as u32).to_le_bytes()); // biSize
    buf.extend_from_slice(&(SIZE as i32).to_le_bytes()); // biWidth
    buf.extend_from_slice(&((SIZE * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    buf.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    buf.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    buf.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    buf.extend_from_slice(&(XOR_SIZE as u32).to_le_bytes()); // biSizeImage
    buf.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    buf.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    buf.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    buf.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    let mut and_mask = vec![0u8; AND_SIZE];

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

    // Bottom-up rows for Win32 DIB (row 31 down to 0)
    for dib_row in 0..SIZE {
        let py = SIZE - 1 - dib_row;
        for px in 0..SIZE {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;

            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = ((px as f32) + (sx as f32 + 0.5) / SUB as f32) * 2.0;
                    let y = ((py as f32) + (sy as f32 + 0.5) / SUB as f32) * 2.0;

                    // Rounded squircle SDF centered at (32, 32), half-extent 30, radius 15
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

                    // Subtle top-face highlight inside the cube's upper diamond for 3D depth
                    if point_in_quad((x, y), top, tr, ctr, tl) {
                        r = r * 0.84 + 255.0 * 0.16;
                        g = g * 0.84 + 255.0 * 0.16;
                        b = b * 0.84 + 255.0 * 0.16;
                    }

                    // Crisp white cube strokes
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

            let samples = (SUB * SUB) as f32;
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
                let byte_idx = dib_row * 4 + (px / 8);
                let bit_mask = 0x80u8 >> (px % 8);
                and_mask[byte_idx] |= bit_mask;
            }
        }
    }

    buf.extend_from_slice(&and_mask);
    buf
}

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

fn cross2d(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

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

/// Parse a human-readable global hotkey string such as `"Alt+Q"`, `"Ctrl+Shift+P"`, `"Ctrl+Alt+V"`,

/// Convert the 32x32 bottom-up BGRA DIB into a top-down 32x32 RGBA pixel buffer (for macOS tray icon).
#[allow(dead_code)]
pub fn build_custom_tray_icon_rgba() -> Vec<u8> {
    const SIZE: usize = 32;
    const HEADER_SIZE: usize = 40;
    let dib = build_custom_tray_icon_dib();
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        let dib_row = SIZE - 1 - y;
        for x in 0..SIZE {
            let src = HEADER_SIZE + (dib_row * SIZE + x) * 4;
            let dst = (y * SIZE + x) * 4;
            if src + 3 < dib.len() {
                rgba[dst] = dib[src + 2]; // R
                rgba[dst + 1] = dib[src + 1]; // G
                rgba[dst + 2] = dib[src]; // B
                rgba[dst + 3] = dib[src + 3]; // A
            }
        }
    }
    rgba
}
