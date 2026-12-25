// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust PNG visual diff engine computing pixel mismatch %, MAE, RMSE, PSNR,
//! 8x8 luminance SSIM approximation, and optional visual diff PNG output.

use docx4_image::decode_png;

use crate::{RenderError, RgbaPixmap};

#[derive(Debug, Clone, PartialEq)]
pub struct RenderDiffMetrics {
    pub width: u32,
    pub height: u32,
    pub total_pixels: u64,
    pub mismatched_pixels: u64,
    pub mismatch_percent: f64,
    pub mae: f64,
    pub rmse: f64,
    pub psnr: f64,
    pub ssim_approx: f64,
    pub threshold: f64,
    pub passed: bool,
}

impl RenderDiffMetrics {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"width\":{},\"height\":{},\"total_pixels\":{},\"mismatched_pixels\":{},\"mismatch_percent\":{:.4},\"mae\":{:.4},\"rmse\":{:.4},\"psnr\":{:.4},\"ssim_approx\":{:.6},\"threshold\":{:.4},\"passed\":{}}}",
            self.width,
            self.height,
            self.total_pixels,
            self.mismatched_pixels,
            self.mismatch_percent,
            self.mae,
            self.rmse,
            self.psnr,
            self.ssim_approx,
            self.threshold,
            self.passed
        )
    }
}

#[inline]
fn rgba_luma(r: u8, g: u8, b: u8) -> f64 {
    0.299 * (r as f64) + 0.587 * (g as f64) + 0.114 * (b as f64)
}

fn compute_ssim_8x8(a_rgba: &[u8], b_rgba: &[u8], width: usize, height: usize) -> f64 {
    if width == 0 || height == 0 {
        return 1.0;
    }
    const C1: f64 = 6.5025; // (0.01 * 255)^2
    const C2: f64 = 58.5225; // (0.03 * 255)^2
    let step = 8usize;
    let mut ssim_sum = 0.0f64;
    let mut blocks = 0u64;

    let mut y0 = 0usize;
    while y0 < height {
        let y1 = (y0 + step).min(height);
        let mut x0 = 0usize;
        while x0 < width {
            let x1 = (x0 + step).min(width);
            let mut n = 0.0f64;
            let mut sum_a = 0.0f64;
            let mut sum_b = 0.0f64;
            for y in y0..y1 {
                let row = y * width;
                for x in x0..x1 {
                    let off = (row + x) * 4;
                    sum_a += rgba_luma(a_rgba[off], a_rgba[off + 1], a_rgba[off + 2]);
                    sum_b += rgba_luma(b_rgba[off], b_rgba[off + 1], b_rgba[off + 2]);
                    n += 1.0;
                }
            }
            if n > 0.0 {
                let mu_a = sum_a / n;
                let mu_b = sum_b / n;
                let mut var_a = 0.0f64;
                let mut var_b = 0.0f64;
                let mut cov = 0.0f64;
                for y in y0..y1 {
                    let row = y * width;
                    for x in x0..x1 {
                        let off = (row + x) * 4;
                        let da = rgba_luma(a_rgba[off], a_rgba[off + 1], a_rgba[off + 2]) - mu_a;
                        let db = rgba_luma(b_rgba[off], b_rgba[off + 1], b_rgba[off + 2]) - mu_b;
                        var_a += da * da;
                        var_b += db * db;
                        cov += da * db;
                    }
                }
                var_a /= n;
                var_b /= n;
                cov /= n;
                let num = (2.0 * mu_a * mu_b + C1) * (2.0 * cov + C2);
                let den = (mu_a * mu_a + mu_b * mu_b + C1) * (var_a + var_b + C2);
                if den > 0.0 {
                    ssim_sum += (num / den).clamp(-1.0, 1.0);
                    blocks += 1;
                }
            }
            x0 += step;
        }
        y0 += step;
    }

    if blocks == 0 {
        1.0
    } else {
        (ssim_sum / (blocks as f64)).clamp(0.0, 1.0)
    }
}

/// Compares two PNG images pixel-by-pixel and returns visual diff metrics plus an optional
/// diff visualization PNG (dimmed grayscale base with crimson mismatch highlights).
pub fn compare_png_bytes(
    a_png: &[u8],
    b_png: &[u8],
    threshold: f64,
    generate_diff_png: bool,
) -> Result<(RenderDiffMetrics, Option<Vec<u8>>), RenderError> {
    let img_a = decode_png(a_png)
        .map_err(|e| RenderError::from(format!("decode left PNG failed: {}", e)))?;
    let img_b = decode_png(b_png)
        .map_err(|e| RenderError::from(format!("decode right PNG failed: {}", e)))?;
    if img_a.width != img_b.width || img_a.height != img_b.height {
        return Err(RenderError::from(format!(
            "PNG dimension mismatch: left={}x{} vs right={}x{}",
            img_a.width, img_a.height, img_b.width, img_b.height
        )));
    }
    let width = img_a.width;
    let height = img_a.height;
    let total_pixels = (width as u64).saturating_mul(height as u64);
    let expected_len = (total_pixels as usize).saturating_mul(4);
    if img_a.rgba.len() != expected_len || img_b.rgba.len() != expected_len {
        return Err(RenderError::from(
            "decoded RGBA buffer length mismatch".to_string(),
        ));
    }

    let mut mismatched_pixels = 0u64;
    let mut sum_abs = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut diff_pixels = if generate_diff_png {
        vec![0u8; expected_len]
    } else {
        Vec::new()
    };

    for px in 0..(total_pixels as usize) {
        let off = px * 4;
        let dr = (img_a.rgba[off] as i32 - img_b.rgba[off] as i32).abs();
        let dg = (img_a.rgba[off + 1] as i32 - img_b.rgba[off + 1] as i32).abs();
        let db = (img_a.rgba[off + 2] as i32 - img_b.rgba[off + 2] as i32).abs();
        let da = (img_a.rgba[off + 3] as i32 - img_b.rgba[off + 3] as i32).abs();

        let is_diff = (dr | dg | db | da) != 0;
        if is_diff {
            mismatched_pixels += 1;
        }
        sum_abs += (dr + dg + db) as f64;
        sum_sq += (dr * dr + dg * dg + db * db) as f64;

        if generate_diff_png {
            if is_diff {
                let mag = dr.max(dg).max(db).max(da);
                let boost = (140 + (mag * 115) / 255).clamp(140, 255) as u8;
                diff_pixels[off] = boost;
                diff_pixels[off + 1] = 28;
                diff_pixels[off + 2] = 96;
                diff_pixels[off + 3] = 255;
            } else {
                let luma = rgba_luma(img_a.rgba[off], img_a.rgba[off + 1], img_a.rgba[off + 2]);
                let muted = (210.0 + (luma / 255.0) * 45.0).clamp(0.0, 255.0) as u8;
                diff_pixels[off] = muted;
                diff_pixels[off + 1] = muted;
                diff_pixels[off + 2] = muted;
                diff_pixels[off + 3] = 255;
            }
        }
    }

    let mismatch_percent = if total_pixels == 0 {
        0.0
    } else {
        (mismatched_pixels as f64) * 100.0 / (total_pixels as f64)
    };
    let channels = (total_pixels as f64) * 3.0;
    let mae = if channels > 0.0 {
        sum_abs / channels
    } else {
        0.0
    };
    let mse = if channels > 0.0 {
        sum_sq / channels
    } else {
        0.0
    };
    let rmse = mse.sqrt();
    let psnr = if mse <= 1e-12 {
        100.0
    } else {
        (20.0 * (255.0 / rmse).log10()).min(100.0)
    };
    let ssim_approx = compute_ssim_8x8(&img_a.rgba, &img_b.rgba, width as usize, height as usize);
    let passed = mismatch_percent <= threshold;

    let diff_png = if generate_diff_png {
        let pix = RgbaPixmap {
            width,
            height,
            pixels: diff_pixels,
        };
        Some(pix.encode_png()?)
    } else {
        None
    };

    Ok((
        RenderDiffMetrics {
            width,
            height,
            total_pixels,
            mismatched_pixels,
            mismatch_percent,
            mae,
            rmse,
            psnr,
            ssim_approx,
            threshold,
            passed,
        },
        diff_png,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_png_identical_and_mutated_images_reports_exact_metrics() {
        let base = RgbaPixmap::new_solid(16, 16, [255, 255, 255, 255]);
        let a_png = base.encode_png().unwrap();

        let (same, diff_none) = compare_png_bytes(&a_png, &a_png, 2.0, false).unwrap();
        assert!(same.passed);
        assert_eq!(same.mismatched_pixels, 0);
        assert_eq!(same.mismatch_percent, 0.0);
        assert_eq!(same.mae, 0.0);
        assert_eq!(same.psnr, 100.0);
        assert!((same.ssim_approx - 1.0).abs() < 1e-6);
        assert!(diff_none.is_none());

        let mut mutated = base.clone();
        mutated.fill_rect(0, 0, 8, 8, [0, 0, 0, 255]); // 64 / 256 = 25%
        let b_png = mutated.encode_png().unwrap();
        let (diff, diff_png) = compare_png_bytes(&a_png, &b_png, 2.0, true).unwrap();
        assert!(!diff.passed);
        assert_eq!(diff.mismatched_pixels, 64);
        assert!((diff.mismatch_percent - 25.0).abs() < 1e-6);
        assert!(diff.mae > 60.0);
        assert!(diff.rmse > 100.0);
        assert!(diff.psnr < 20.0);
        assert!(diff.ssim_approx < 0.85);
        assert!(diff_png.unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
