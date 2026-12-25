// SPDX-License-Identifier: MIT OR Apache-2.0
//! GDI+ 53 `HatchStyle` 8x8 stipple masks, Windows 256-color Halftone palette, and `ROP2`/`ROP3` evaluators.

use crate::ColorRgba;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GdiPlusHatchMask {
    pub id: u8,
    pub name: &'static str,
    pub rows: [u8; 8],
}

pub const GDIPLUS_HATCH_MASKS: [GdiPlusHatchMask; 53] = [
    GdiPlusHatchMask {
        id: 0,
        name: "Horizontal",
        rows: [0xFF, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00],
    },
    GdiPlusHatchMask {
        id: 1,
        name: "Vertical",
        rows: [0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88],
    },
    GdiPlusHatchMask {
        id: 2,
        name: "ForwardDiagonal",
        rows: [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01],
    },
    GdiPlusHatchMask {
        id: 3,
        name: "BackwardDiagonal",
        rows: [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80],
    },
    GdiPlusHatchMask {
        id: 4,
        name: "Cross",
        rows: [0xFF, 0x88, 0x88, 0x88, 0xFF, 0x88, 0x88, 0x88],
    },
    GdiPlusHatchMask {
        id: 5,
        name: "DiagonalCross",
        rows: [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81],
    },
    GdiPlusHatchMask {
        id: 6,
        name: "Percent05",
        rows: [0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x80],
    },
    GdiPlusHatchMask {
        id: 7,
        name: "Percent10",
        rows: [0x00, 0x02, 0x00, 0x88, 0x00, 0x20, 0x00, 0x88],
    },
    GdiPlusHatchMask {
        id: 8,
        name: "Percent20",
        rows: [0x22, 0x00, 0x88, 0x00, 0x22, 0x00, 0x88, 0x00],
    },
    GdiPlusHatchMask {
        id: 9,
        name: "Percent25",
        rows: [0x22, 0x88, 0x22, 0x88, 0x22, 0x88, 0x22, 0x88],
    },
    GdiPlusHatchMask {
        id: 10,
        name: "Percent30",
        rows: [0x22, 0x55, 0x88, 0x55, 0x22, 0x55, 0x88, 0x55],
    },
    GdiPlusHatchMask {
        id: 11,
        name: "Percent40",
        rows: [0xAA, 0x55, 0xAA, 0x11, 0xAA, 0x55, 0xAA, 0x44],
    },
    GdiPlusHatchMask {
        id: 12,
        name: "Percent50",
        rows: [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55],
    },
    GdiPlusHatchMask {
        id: 13,
        name: "Percent60",
        rows: [0xBB, 0x55, 0xEE, 0x55, 0xBB, 0x55, 0xEE, 0x55],
    },
    GdiPlusHatchMask {
        id: 14,
        name: "Percent70",
        rows: [0xDD, 0xAA, 0x77, 0xAA, 0xDD, 0xAA, 0x77, 0xAA],
    },
    GdiPlusHatchMask {
        id: 15,
        name: "Percent75",
        rows: [0xDD, 0x77, 0xDD, 0x77, 0xDD, 0x77, 0xDD, 0x77],
    },
    GdiPlusHatchMask {
        id: 16,
        name: "Percent80",
        rows: [0xFF, 0x77, 0xFF, 0xDD, 0xFF, 0x77, 0xFF, 0xDD],
    },
    GdiPlusHatchMask {
        id: 17,
        name: "Percent90",
        rows: [0xFF, 0xF7, 0xFF, 0xFF, 0xFF, 0x7F, 0xFF, 0xFF],
    },
    GdiPlusHatchMask {
        id: 18,
        name: "LightDownwardDiagonal",
        rows: [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11],
    },
    GdiPlusHatchMask {
        id: 19,
        name: "LightUpwardDiagonal",
        rows: [0x11, 0x22, 0x44, 0x88, 0x11, 0x22, 0x44, 0x88],
    },
    GdiPlusHatchMask {
        id: 20,
        name: "DarkDownwardDiagonal",
        rows: [0xCC, 0x66, 0x33, 0x99, 0xCC, 0x66, 0x33, 0x99],
    },
    GdiPlusHatchMask {
        id: 21,
        name: "DarkUpwardDiagonal",
        rows: [0x99, 0x33, 0x66, 0xCC, 0x99, 0x33, 0x66, 0xCC],
    },
    GdiPlusHatchMask {
        id: 22,
        name: "WideDownwardDiagonal",
        rows: [0xE0, 0x70, 0x38, 0x1C, 0x0E, 0x07, 0x83, 0xC1],
    },
    GdiPlusHatchMask {
        id: 23,
        name: "WideUpwardDiagonal",
        rows: [0xC1, 0x83, 0x07, 0x0E, 0x1C, 0x38, 0x70, 0xE0],
    },
    GdiPlusHatchMask {
        id: 24,
        name: "LightVertical",
        rows: [0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88],
    },
    GdiPlusHatchMask {
        id: 25,
        name: "LightHorizontal",
        rows: [0xFF, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00],
    },
    GdiPlusHatchMask {
        id: 26,
        name: "NarrowVertical",
        rows: [0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA],
    },
    GdiPlusHatchMask {
        id: 27,
        name: "NarrowHorizontal",
        rows: [0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00],
    },
    GdiPlusHatchMask {
        id: 28,
        name: "DarkVertical",
        rows: [0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC],
    },
    GdiPlusHatchMask {
        id: 29,
        name: "DarkHorizontal",
        rows: [0xFF, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x00],
    },
    GdiPlusHatchMask {
        id: 30,
        name: "DashedDownwardDiagonal",
        rows: [0x80, 0x40, 0x20, 0x10, 0x00, 0x00, 0x00, 0x00],
    },
    GdiPlusHatchMask {
        id: 31,
        name: "DashedUpwardDiagonal",
        rows: [0x10, 0x20, 0x40, 0x80, 0x00, 0x00, 0x00, 0x00],
    },
    GdiPlusHatchMask {
        id: 32,
        name: "DashedHorizontal",
        rows: [0xF0, 0x00, 0x00, 0x00, 0x0F, 0x00, 0x00, 0x00],
    },
    GdiPlusHatchMask {
        id: 33,
        name: "DashedVertical",
        rows: [0x80, 0x80, 0x80, 0x80, 0x08, 0x08, 0x08, 0x08],
    },
    GdiPlusHatchMask {
        id: 34,
        name: "SmallConfetti",
        rows: [0x80, 0x04, 0x20, 0x01, 0x08, 0x40, 0x02, 0x10],
    },
    GdiPlusHatchMask {
        id: 35,
        name: "LargeConfetti",
        rows: [0xC0, 0xC6, 0x06, 0x30, 0x38, 0x19, 0x61, 0x60],
    },
    GdiPlusHatchMask {
        id: 36,
        name: "ZigZag",
        rows: [0x84, 0x48, 0x30, 0x00, 0x84, 0x48, 0x30, 0x00],
    },
    GdiPlusHatchMask {
        id: 37,
        name: "Wave",
        rows: [0x30, 0x48, 0x84, 0x03, 0x30, 0x48, 0x84, 0x03],
    },
    GdiPlusHatchMask {
        id: 38,
        name: "DiagonalBrick",
        rows: [0x01, 0x02, 0x04, 0x08, 0x18, 0x24, 0x42, 0x81],
    },
    GdiPlusHatchMask {
        id: 39,
        name: "HorizontalBrick",
        rows: [0xFF, 0x80, 0x80, 0x80, 0xFF, 0x08, 0x08, 0x08],
    },
    GdiPlusHatchMask {
        id: 40,
        name: "Weave",
        rows: [0x82, 0x45, 0x28, 0x10, 0x28, 0x44, 0x82, 0x01],
    },
    GdiPlusHatchMask {
        id: 41,
        name: "Plaid",
        rows: [0xAA, 0x55, 0xAA, 0x55, 0xF0, 0xF0, 0xF0, 0xF0],
    },
    GdiPlusHatchMask {
        id: 42,
        name: "Divot",
        rows: [0x01, 0x02, 0x01, 0x00, 0x10, 0x20, 0x10, 0x00],
    },
    GdiPlusHatchMask {
        id: 43,
        name: "DottedGrid",
        rows: [0xAA, 0x00, 0x80, 0x00, 0x80, 0x00, 0x80, 0x00],
    },
    GdiPlusHatchMask {
        id: 44,
        name: "DottedDiamond",
        rows: [0x80, 0x00, 0x22, 0x00, 0x08, 0x00, 0x22, 0x00],
    },
    GdiPlusHatchMask {
        id: 45,
        name: "Shingle",
        rows: [0x01, 0x01, 0x02, 0x04, 0x18, 0x20, 0x40, 0x80],
    },
    GdiPlusHatchMask {
        id: 46,
        name: "Trellis",
        rows: [0xFF, 0x66, 0xFF, 0x99, 0xFF, 0x66, 0xFF, 0x99],
    },
    GdiPlusHatchMask {
        id: 47,
        name: "Sphere",
        rows: [0x77, 0xF8, 0xF8, 0x77, 0x77, 0x8F, 0x8F, 0x77],
    },
    GdiPlusHatchMask {
        id: 48,
        name: "SmallGrid",
        rows: [0xFF, 0x88, 0x88, 0x88, 0xFF, 0x88, 0x88, 0x88],
    },
    GdiPlusHatchMask {
        id: 49,
        name: "SmallCheckerBoard",
        rows: [0xCC, 0xCC, 0x33, 0x33, 0xCC, 0xCC, 0x33, 0x33],
    },
    GdiPlusHatchMask {
        id: 50,
        name: "LargeCheckerBoard",
        rows: [0xF0, 0xF0, 0xF0, 0xF0, 0x0F, 0x0F, 0x0F, 0x0F],
    },
    GdiPlusHatchMask {
        id: 51,
        name: "OutlinedDiamond",
        rows: [0x81, 0x42, 0x24, 0x18, 0x24, 0x42, 0x81, 0x00],
    },
    GdiPlusHatchMask {
        id: 52,
        name: "SolidDiamond",
        rows: [0x10, 0x38, 0x7C, 0xFE, 0x7C, 0x38, 0x10, 0x00],
    },
];

pub const NAMED_ROP3_OPERATIONS: [(u32, &str); 15] = [
    (0x000042, "BLACKNESS"),
    (0x020C89, "NOTSRCERASE"),
    (0x330008, "NOTSRCCOPY"),
    (0x440328, "SRCERASE"),
    (0x550009, "DSTINVERT"),
    (0x5A0049, "PATINVERT"),
    (0x660046, "SRCINVERT"),
    (0x8800C6, "SRCAND"),
    (0xBB0226, "MERGEPAINT"),
    (0xC000CA, "MERGECOPY"),
    (0xCC0020, "SRCCOPY"),
    (0xEE0086, "SRCPAINT"),
    (0xF00021, "PATCOPY"),
    (0xFB0A09, "PATPAINT"),
    (0xFF0062, "WHITENESS"),
];

pub fn sample_gdiplus_hatch(style_id: u8, x: u32, y: u32) -> bool {
    let mask = GDIPLUS_HATCH_MASKS
        .get(style_id as usize)
        .unwrap_or(&GDIPLUS_HATCH_MASKS[0]);
    let row = mask.rows[(y & 7) as usize];
    ((row >> (7 - (x & 7))) & 1) != 0
}

pub fn eval_rop2_channel(rop2: u16, dst: u8, pen: u8) -> u8 {
    match rop2 {
        1 => 0,
        2 => !(dst | pen),
        3 => dst & !pen,
        4 => !pen,
        5 => pen & !dst,
        6 => !dst,
        7 => dst ^ pen,
        8 => !(dst & pen),
        9 => dst & pen,
        10 => !(dst ^ pen),
        11 => dst,
        12 => dst | !pen,
        13 => pen,
        14 => pen | !dst,
        15 => dst | pen,
        16 => 255,
        _ => pen,
    }
}

pub fn eval_rop3_rgba(rop3: u32, dst: ColorRgba, src: ColorRgba, pat: ColorRgba) -> ColorRgba {
    let table = ((rop3 >> 16) & 0xFF) as u8;
    let eval_byte = |d: u8, s: u8, p: u8| -> u8 {
        let mut out = 0u8;
        for bit in 0..8 {
            let db = (d >> bit) & 1;
            let sb = (s >> bit) & 1;
            let pb = (p >> bit) & 1;
            let idx = (pb << 2) | (sb << 1) | db;
            let rb = (table >> idx) & 1;
            out |= rb << bit;
        }
        out
    };
    ColorRgba {
        r: eval_byte(dst.r, src.r, pat.r),
        g: eval_byte(dst.g, src.g, pat.g),
        b: eval_byte(dst.b, src.b, pat.b),
        a: 255,
    }
}

pub fn windows_halftone_256_palette() -> Vec<ColorRgba> {
    let mut pal = Vec::with_capacity(256);
    let vga16 = [
        (0, 0, 0),
        (128, 0, 0),
        (0, 128, 0),
        (128, 128, 0),
        (0, 0, 128),
        (128, 0, 128),
        (0, 128, 128),
        (192, 192, 192),
        (128, 128, 128),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (0, 0, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    for &(r, g, b) in &vga16[..8] {
        pal.push(ColorRgba { r, g, b, a: 255 });
    }
    let steps = [0u8, 51, 102, 153, 204, 255];
    for &r in &steps {
        for &g in &steps {
            for &b in &steps {
                pal.push(ColorRgba { r, g, b, a: 255 });
            }
        }
    }
    while pal.len() < 248 {
        let v = ((pal.len() - 224) * 10) as u8;
        pal.push(ColorRgba {
            r: v,
            g: v,
            b: v,
            a: 255,
        });
    }
    for &(r, g, b) in &vga16[8..] {
        pal.push(ColorRgba { r, g, b, a: 255 });
    }
    pal
}
