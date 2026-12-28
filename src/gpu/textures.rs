// SPDX-License-Identifier: AGPL-3.0-or-later
use wgpu::{Extent3d, TextureDimension::D2, util::DeviceExt};

type Pixel = [u8; 4];

pub(super) fn texture(
    ctx: &super::Context,
    bytes: &[u8],
    limit: u32,
) -> Result<wgpu::TextureView, String> {
    let (size, pixels) = mipmaps(
        bytes,
        limit.min(ctx.device.limits().max_texture_dimension_2d),
    )?;
    let texture = ctx.device.create_texture_with_data(
        &ctx.queue,
        &wgpu::TextureDescriptor {
            label: Some("Material"),
            size,
            mip_level_count: size.max_mips(D2),
            sample_count: 1,
            dimension: D2,
            format: super::COLOR,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        wgpu::util::TextureDataOrder::MipMajor,
        bytemuck::cast_slice(&pixels),
    );
    Ok(texture.create_view(&Default::default()))
}

fn pixel_count(size: Extent3d) -> usize {
    size.width as usize * size.height as usize
}

fn mipmaps(bytes: &[u8], limit: u32) -> Result<(Extent3d, Vec<Pixel>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    if reader.output_color_type().0 != png::ColorType::Rgba {
        return Err("Material benötigt RGB, RGBA oder eine Farbpalette".into());
    }
    let mut size = Extent3d {
        width: reader.info().width,
        height: reader.info().height,
        depth_or_array_layers: 1,
    };
    let length = reader.output_buffer_size().ok_or("Textur zu groß")? / 4;
    let mut base = size;
    while base.width.max(base.height) > limit.max(1) {
        base = base.mip_level_size(1, D2);
    }
    let total = (0..base.max_mips(D2))
        .map(|level| pixel_count(base.mip_level_size(level, D2)))
        .sum::<usize>();
    let mut pixels = Vec::with_capacity(length.max(total));
    pixels.resize(length, [0; 4]);
    reader
        .next_frame(bytemuck::cast_slice_mut(&mut pixels))
        .map_err(|e| e.to_string())?;

    // Smaller devices can reuse the decoded image buffer for all discarded levels.
    let mut start = 0;
    loop {
        let keep = size.width <= base.width && size.height <= base.height;
        if keep {
            extend_edges(&mut pixels[start..], size.width as usize);
        }
        if size.width == 1 && size.height == 1 {
            break;
        }
        let next = size.mip_level_size(1, D2);
        let output = if keep { pixels.len() } else { 0 };
        if keep {
            pixels.resize(output + pixel_count(next), [0; 4]);
        }
        // Traversal in row order always reads source pixels before overwriting them.
        for y in 0..next.height as usize {
            for x in 0..next.width as usize {
                pixels[output + y * next.width as usize + x] =
                    filtered(&pixels[start..], size, x, y);
            }
        }
        pixels.truncate(output + pixel_count(next));
        size = next;
        start = output;
    }
    Ok((base, pixels))
}

// One texel of color on every side is enough for bilinear sampling at each mip.
// Ignore transparent neighbors, including pixels just written in this pass.
fn extend_edges(pixels: &mut [Pixel], width: usize) {
    let height = pixels.len() / width;
    for i in 0..pixels.len() {
        if pixels[i][3] != 0 {
            continue;
        }
        let (x, y) = (i % width, i / width);
        let mut color = [0; 4];
        for row in y.saturating_sub(1)..=(y + 1).min(height - 1) {
            for col in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                let p = pixels[row * width + col];
                if p[3] > color[3] {
                    color = p;
                }
            }
        }
        color[3] = 0;
        pixels[i] = color;
    }
}

// For 2n+1 source texels each footprint spans two whole texels plus 1/n.
// Integer overlap weights split the shared texel without losing the last edge.
fn weights(length: usize, index: usize) -> [u64; 3] {
    if length == 1 {
        return [1, 0, 0];
    }
    if length.is_multiple_of(2) {
        return [1, 1, 0];
    }
    let n = length / 2;
    [(n - index) as u64, n as u64, (index + 1) as u64]
}

fn filtered(src: &[Pixel], size: Extent3d, x: usize, y: usize) -> Pixel {
    let width = size.width as usize;
    let wx = weights(width, x);
    let wy = weights(size.height as usize, y);
    let mut rgb = [0u64; 3];
    let mut alpha = 0;
    let mut area = 0;
    for (dy, v) in wy.into_iter().enumerate() {
        if v == 0 {
            break;
        }
        for (dx, u) in wx.into_iter().enumerate() {
            if u == 0 {
                break;
            }
            let p = src[(2 * y + dy) * width + 2 * x + dx];
            let weight = u * v * u64::from(p[3]);
            for c in 0..3 {
                rgb[c] += u64::from(p[c]) * weight;
            }
            alpha += weight;
            area += u * v;
        }
    }
    if alpha == 0 {
        return [0; 4];
    }
    let [r, g, b] = rgb.map(|sum| ((sum + alpha / 2) / alpha) as u8);
    [r, g, b, ((alpha + area / 2) / area) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;
    use png::ColorType;

    fn encode(width: u32, height: u32, color: ColorType, data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        if color == ColorType::Indexed {
            encoder.set_palette(&[24, 80, 14, 0, 0, 0]);
            encoder.set_trns(&[255, 0]);
        }
        encoder
            .write_header()
            .unwrap()
            .write_image_data(data)
            .unwrap();
        bytes
    }

    #[test]
    fn rgb_limit_and_odd_edges() {
        let mut rgb = [0; 5 * 3 * 3];
        for row in rgb.as_chunks_mut::<15>().0 {
            row[12] = 250;
        }
        rgb[2 * 15 + 1] = 150;
        let png = encode(5, 3, ColorType::Rgb, &rgb);
        let (size, pixels) = mipmaps(&png, 3).unwrap();
        assert_eq!((size.width, size.height), (2, 1));
        assert_eq!(
            pixels,
            [[0, 20, 0, 255], [100, 0, 0, 255], [50, 10, 0, 255]]
        );
    }

    #[test]
    fn reducing_in_place_matches_the_full_chain() {
        let rgba: Vec<_> = (0..7 * 19).flat_map(|i| [i, 42, 170, i % 7 * 40]).collect();
        let png = encode(7, 19, ColorType::Rgba, &rgba);
        let (_, full) = mipmaps(&png, 19).unwrap();
        let (size, small) = mipmaps(&png, 4).unwrap();
        assert_eq!((size.width, size.height), (1, 4));
        assert_eq!(small, full[7 * 19 + 3 * 9..]);
    }

    #[test]
    fn palette_transparency_gets_edge_color_even_diagonally() {
        let png = encode(2, 2, ColorType::Indexed, &[0, 1, 1, 1]);
        let (_, pixels) = mipmaps(&png, 2).unwrap();
        assert_eq!(pixels[0], [24, 80, 14, 255]);
        assert_eq!(pixels[1..4], [[24, 80, 14, 0]; 3]);
        assert_eq!(pixels[4], [24, 80, 14, 64]);
    }

    #[test]
    fn translucent_colors_are_weighted_at_every_level() {
        let png = encode(
            1,
            4,
            ColorType::Rgba,
            &[200, 0, 0, 192, 0, 0, 200, 64, 0, 0, 0, 0, 0, 0, 0, 0],
        );
        let (_, pixels) = mipmaps(&png, 4).unwrap();
        assert_eq!(
            &pixels[4..],
            &[[150, 0, 50, 128], [150, 0, 50, 0], [150, 0, 50, 64]]
        );
    }
}
