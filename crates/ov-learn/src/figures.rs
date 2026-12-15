//! The drawings beside the texts: what they show is computed where it can be
//! (a profile, its derivative, an eroded grid, a distribution), not sketched.

use std::f64::consts::{PI, TAU};

use ov_core::learning::{Figure, FigureAlign, FigureShape, FigureTone};

use FigureTone::{Accent, Bad, Faint, Good, Line, Part, Second};

type At = [f64; 2];

/// A drawing in the making.
struct Draw(Vec<FigureShape>);

impl Draw {
    fn path(&mut self, points: &[At], tone: FigureTone) -> &mut Self {
        self.line(points.to_vec(), tone, false, false)
    }
    fn line(&mut self, points: Vec<At>, tone: FigureTone, dashed: bool, filled: bool) -> &mut Self {
        self.0.push(FigureShape::Line {
            points,
            tone,
            smooth: false,
            dashed,
            filled,
            arrow: false,
        });
        self
    }
    fn dashed(&mut self, points: &[At], tone: FigureTone) -> &mut Self {
        self.line(points.to_vec(), tone, true, false)
    }
    fn fill(&mut self, points: &[At], tone: FigureTone) -> &mut Self {
        self.line(points.to_vec(), tone, false, true)
    }
    fn arrow(&mut self, from: At, to: At, tone: FigureTone) -> &mut Self {
        self.0.push(FigureShape::Line {
            points: vec![from, to],
            tone,
            smooth: false,
            dashed: false,
            filled: false,
            arrow: true,
        });
        self
    }
    fn rect(&mut self, at: At, size: At, angle: f64, tone: FigureTone, filled: bool) -> &mut Self {
        self.0.push(FigureShape::Box {
            at,
            size,
            angle,
            tone,
            dashed: false,
            filled,
        });
        self
    }
    fn disc(&mut self, at: At, radius: f64, tone: FigureTone, filled: bool) -> &mut Self {
        self.0.push(FigureShape::Disc {
            at,
            radius,
            tone,
            dashed: false,
            filled,
        });
        self
    }
    fn text(&mut self, at: At, text: &str, tone: FigureTone) -> &mut Self {
        self.aligned(at, text, tone, FigureAlign::Middle)
    }
    fn left(&mut self, at: At, text: &str, tone: FigureTone) -> &mut Self {
        self.aligned(at, text, tone, FigureAlign::Start)
    }
    fn aligned(&mut self, at: At, text: &str, tone: FigureTone, align: FigureAlign) -> &mut Self {
        self.0.push(FigureShape::Text {
            at,
            text: text.into(),
            tone,
            align,
        });
        self
    }
    fn measure(&mut self, from: At, to: At, text: &str, tone: FigureTone) -> &mut Self {
        self.0.push(FigureShape::Measure {
            from,
            to,
            text: text.into(),
            tone,
        });
        self
    }
    fn pixels(&mut self, at: At, cell: f64, rows: Vec<Vec<u8>>) -> &mut Self {
        self.0.push(FigureShape::Pixels { at, cell, rows });
        self
    }
}

fn figure(
    size: At,
    describes: &str,
    caption: &str,
    draw: impl FnOnce(&mut Draw),
) -> Option<Figure> {
    let mut shapes = Draw(Vec::new());
    draw(&mut shapes);
    Some(Figure {
        width: size[0],
        height: size[1],
        describes: describes.into(),
        caption: caption.into(),
        shapes: shapes.0,
    })
}

/// The drawing of an entry, if it has one.
pub fn of(id: &str) -> Option<Figure> {
    match id.strip_prefix("openvision.")? {
        "concept.caliper" | "node.caliper" => caliper(),
        "concept.subpixel" => subpixel(),
        "concept.robust-fit" => robust(),
        "concept.threshold" | "node.threshold" => histogram(),
        "concept.morphology" | "node.morphology" => morphology(),
        "concept.blob" => blob(),
        "concept.fixture" => fixture(),
        "concept.frame" => frames(),
        "concept.pattern" => pattern(),
        "concept.calibration" => height(),
        "concept.distortion" => distortion(),
        "concept.reprojection" => reprojection(),
        "concept.uncertainty" | "node.conform" => uncertainty(),
        "concept.gauge" => targets(),
        "concept.false-acceptance" | "concept.false-rejection" => errors(),
        "concept.precision" | "concept.recall" => counts(),
        "concept.overfitting" => overfitting(),
        "concept.iou" => overlap(),
        "node.find-circle" => radial(),
        "node.edge-pair" => pair(),
        "node.surface" => background(),
        "node.bead" => bead(),
        _ => None,
    }
}

/// How bright it is at `x` of a blurred step at `at`, 0 to 1.
fn step(x: f64, at: f64, blur: f64) -> f64 {
    1.0 / (1.0 + (-(x - at) / blur).exp())
}

/// A curve over `from..to`, y measured upwards from `base`.
fn curve(from: f64, to: f64, base: f64, value: impl Fn(f64) -> f64) -> Vec<At> {
    let n = 60;
    let at = |i: i32| from + (to - from) * f64::from(i) / f64::from(n);
    (0..=n).map(|i| [at(i), base - value(at(i))]).collect()
}

fn caliper() -> Option<Figure> {
    figure(
        [320.0, 214.0],
        "A caliper across the edge of a part. Below it the averaged gray values rise at the edge, \
         and their gradient has its maximum there.",
        "The edge lies at the maximum of the gradient of the averaged gray values.",
        |d| {
            d.rect([235.0, 38.0], [170.0, 60.0], 0.0, Part, true)
                .rect([160.0, 38.0], [240.0, 26.0], 0.0, Accent, false)
                .arrow([48.0, 38.0], [272.0, 38.0], Accent)
                .left([8.0, 42.0], "Image", Line);
            let gray = |x: f64| 8.0 + 34.0 * step(x, 150.0, 4.0);
            let slope = |x: f64| {
                let s = step(x, 150.0, 4.0);
                136.0 * s * (1.0 - s)
            };
            d.path(&[[40.0, 128.0], [280.0, 128.0]], Faint)
                .path(&curve(40.0, 280.0, 128.0, gray), Line)
                .left([196.0, 80.0], "Mean gray value", Line)
                .path(&[[40.0, 190.0], [280.0, 190.0]], Faint)
                .path(&curve(40.0, 280.0, 190.0, slope), Second)
                .left([196.0, 166.0], "Gradient", Second)
                .dashed(&[[40.0, 178.0], [280.0, 178.0]], Faint)
                .left([44.0, 174.0], "Minimum contrast", Faint)
                .dashed(&[[150.0, 10.0], [150.0, 196.0]], Accent)
                .text([150.0, 209.0], "Edge", Accent);
        },
    )
}

fn pair() -> Option<Figure> {
    figure(
        [320.0, 96.0],
        "A caliper across a bright web. The first edge leads from dark to light, the second from \
         light to dark; their distance is the width.",
        "A bright web: dark to light, then light to dark. For a dark gap the order is reversed.",
        |d| {
            d.rect([160.0, 38.0], [90.0, 64.0], 0.0, Part, true)
                .rect([160.0, 38.0], [240.0, 24.0], 0.0, Accent, false)
                .arrow([48.0, 38.0], [272.0, 38.0], Accent)
                .path(&[[115.0, 22.0], [115.0, 54.0]], Second)
                .path(&[[205.0, 22.0], [205.0, 54.0]], Second)
                .measure([115.0, 80.0], [205.0, 80.0], "Width", Second)
                .text([76.0, 20.0], "First", Second)
                .text([246.0, 20.0], "Second", Second);
        },
    )
}

fn subpixel() -> Option<Figure> {
    let values: Vec<f64> = (0..9)
        .map(|i| 30.0 + 190.0 * step(f64::from(i) + 0.5, 4.8, 0.75))
        .collect();
    figure(
        [320.0, 172.0],
        "A row of nine pixels from dark to bright. The curve through their gray values shows that \
         the edge lies within the fifth pixel, not at its border.",
        "Nine pixels across one edge. The course of their values locates the edge within a pixel.",
        |d| {
            let x = |i: f64| 25.0 + i * 30.0;
            let row = values.iter().map(|v| v.round() as u8).collect();
            d.pixels([25.0, 8.0], 30.0, vec![row]);
            d.path(&[[25.0, 150.0], [295.0, 150.0]], Faint).path(
                &curve(25.0, 295.0, 150.0, |at| {
                    10.0 + 80.0 * step((at - 25.0) / 30.0, 4.8, 0.75)
                }),
                Line,
            );
            for (i, v) in (0..).zip(&values) {
                let y = 150.0 - 10.0 - 80.0 * (v - 30.0) / 190.0;
                d.disc([x(f64::from(i) + 0.5), y], 3.5, Second, true);
            }
            d.dashed(&[[x(4.8), 4.0], [x(4.8), 154.0]], Accent).text(
                [x(4.8), 167.0],
                "Edge at 4.8",
                Accent,
            );
        },
    )
}

fn robust() -> Option<Figure> {
    // Points on y = 96 − 0.12 x with a little scatter, and three wrong ones.
    let scatter = [1.5, -2.0, 0.5, 2.0, -1.0, 1.0, -1.5, 0.0, 2.0, -0.5];
    let mut points: Vec<At> = (0..)
        .zip(scatter)
        .map(|(i, s)| {
            let x = 30.0 + 26.0 * f64::from(i);
            [x, 96.0 - 0.12 * x + s]
        })
        .collect();
    let wrong: [At; 3] = [[238.0, 16.0], [262.0, 10.0], [288.0, 18.0]];
    let all: Vec<At> = points.iter().chain(&wrong).copied().collect();
    let n = all.len() as f64;
    let mean = |k: usize| all.iter().map(|p| p[k]).sum::<f64>() / n;
    let (mx, my) = (mean(0), mean(1));
    let slope = all.iter().map(|p| (p[0] - mx) * (p[1] - my)).sum::<f64>()
        / all.iter().map(|p| (p[0] - mx).powi(2)).sum::<f64>();
    let pulled = |x: f64| [x, my + slope * (x - mx)];
    let right = |x: f64| [x, 96.0 - 0.12 * x];
    figure(
        [320.0, 116.0],
        "Ten points along a line and three far from it. The least-squares line through all of \
         them is tilted towards the three; the robust line passes through the ten.",
        "Three wrong edges tilt the least-squares line. RANSAC excludes them.",
        |d| {
            d.dashed(&[pulled(12.0), pulled(308.0)], Bad)
                .path(&[right(12.0), right(308.0)], Good);
            for p in points.drain(..) {
                d.disc(p, 3.0, Line, true);
            }
            for p in wrong {
                d.disc(p, 3.0, Bad, false);
            }
            d.left([14.0, 112.0], "RANSAC", Good)
                .left([14.0, pulled(14.0)[1] + 18.0], "", Bad)
                .left([150.0, 40.0], "Least squares", Bad);
        },
    )
}

/// The height of a bell at `x`.
fn bell(x: f64, at: f64, width: f64) -> f64 {
    (-((x - at) / width).powi(2) / 2.0).exp()
}

fn histogram() -> Option<Figure> {
    let hills = |x: f64| 62.0 * bell(x, 95.0, 20.0) + 78.0 * bell(x, 225.0, 24.0);
    let level = 158.0;
    let side = |from: f64, to: f64| {
        let mut all = curve(from, to, 104.0, hills);
        all.extend([[to, 104.0], [from, 104.0]]);
        all
    };
    figure(
        [320.0, 132.0],
        "A histogram with two separate peaks, for the object and the background. The threshold \
         lies in the valley between them.",
        "A suitable level lies in the valley between the two peaks. Without a valley, no level is \
         suitable.",
        |d| {
            d.fill(&side(30.0, level), Second)
                .fill(&side(level, 300.0), Accent)
                .path(&[[30.0, 104.0], [300.0, 104.0]], Faint)
                .dashed(&[[level, 8.0], [level, 110.0]], Line)
                .text([level, 126.0], "Threshold", Line)
                .text([95.0, 34.0], "Object", Second)
                .text([225.0, 16.0], "Background", Accent)
                .left([30.0, 126.0], "Dark", Faint)
                .aligned([300.0, 126.0], "Bright", Faint, FigureAlign::End);
        },
    )
}

type Grid = Vec<Vec<bool>>;

/// The smallest (`all`) or the largest value of the 3 × 3 neighbourhood.
fn around(grid: &Grid, all: bool) -> Grid {
    let (h, w) = (grid.len() as i32, grid[0].len() as i32);
    let get =
        |x: i32, y: i32| (0..w).contains(&x) && (0..h).contains(&y) && grid[y as usize][x as usize];
    let at = |x: i32, y: i32| {
        let mut near = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
        if all {
            near.all(|(x, y)| get(x, y))
        } else {
            near.any(|(x, y)| get(x, y))
        }
    };
    (0..h).map(|y| (0..w).map(|x| at(x, y)).collect()).collect()
}

fn shades(grid: &Grid) -> Vec<Vec<u8>> {
    let shade = |on: &bool| if *on { 235 } else { 40 };
    let row = |r: &Vec<bool>| r.iter().map(shade).collect();
    grid.iter().map(row).collect()
}

fn grid(rows: &[&str]) -> Grid {
    let row = |r: &&str| r.bytes().map(|b| b == b'#').collect();
    rows.iter().map(row).collect()
}

fn morphology() -> Option<Figure> {
    let mask = grid(&[
        "...........",
        ".#.........",
        "....#####..",
        "...#######.",
        "...#######.",
        "...#######.",
        "...#######.",
        "....#####..",
        ".........#.",
        ".##........",
        "...........",
    ]);
    let eroded = around(&mask, true);
    let opened = around(&eroded, false);
    figure(
        [320.0, 112.0],
        "Three pixel grids: a region with three small specks, the same after an erosion, where the \
         specks are gone and the region is smaller, and after the following dilation, where the \
         region has about its former size.",
        "Opening with a 3 × 3 kernel: erosion removes the specks, dilation restores the region.",
        |d| {
            let steps = [
                (&mask, "Mask"),
                (&eroded, "Eroded"),
                (&opened, "Then dilated"),
            ];
            for (i, (grid, name)) in (0..).zip(steps) {
                let x = 8.0 + 108.0 * f64::from(i);
                d.pixels([x, 4.0], 8.0, shades(grid))
                    .text([x + 44.0, 107.0], name, Line);
            }
        },
    )
}

fn blob() -> Option<Figure> {
    let mask = grid(&[
        "............",
        "..###.......",
        ".#####......",
        ".#####......",
        "..####......",
        "......##....",
        ".......##...",
        "............",
    ]);
    figure(
        [320.0, 124.0],
        "A pixel grid with a large region and a small one that touch only at a corner, the \
         bounding box and centroid of the large one, and the number of regions: one with \
         eight-connectivity, two with four-connectivity.",
        "The two regions touch at a corner only: one blob with connectivity eight, two with four.",
        |d| {
            d.pixels([10.0, 10.0], 13.0, shades(&mask))
                .rect([55.5, 49.0], [65.0, 52.0], 0.0, Accent, false)
                .disc([56.9, 47.6], 3.0, Accent, true)
                .left([182.0, 30.0], "Bounding box and centroid", Accent)
                .left([182.0, 62.0], "Connectivity eight: 1 blob", Line)
                .left([182.0, 80.0], "Connectivity four: 2 blobs", Line);
        },
    )
}

/// Points given around (0, 0), turned and moved.
fn placed(points: &[At], at: At, degrees: f64) -> Vec<At> {
    let (s, c) = degrees.to_radians().sin_cos();
    let turn = |p: &At| [at[0] + p[0] * c - p[1] * s, at[1] + p[0] * s + p[1] * c];
    points.iter().map(turn).collect()
}

const BRACKET: [At; 6] = [
    [-34.0, -24.0],
    [34.0, -24.0],
    [34.0, -4.0],
    [-14.0, -4.0],
    [-14.0, 26.0],
    [-34.0, 26.0],
];

fn fixture() -> Option<Figure> {
    figure(
        [320.0, 138.0],
        "Two images of the same bracket, in the second shifted and rotated. The axes of the part \
         and the region on it have moved with it.",
        "The region is defined once, relative to the part. The fixture places it in each image.",
        |d| {
            let poses = [([72.0, 60.0], 0.0, 8.0), ([246.0, 68.0], 24.0, 166.0)];
            for (at, angle, x) in poses {
                d.rect([x + 73.0, 62.0], [146.0, 112.0], 0.0, Faint, false)
                    .fill(&placed(&BRACKET, at, angle), Part);
                let region = placed(&[[14.0, -14.0]], at, angle)[0];
                d.rect(region, [30.0, 14.0], angle, Accent, false);
                let axis = |p: At| placed(&[p], at, angle)[0];
                let corner = axis([-34.0, -24.0]);
                d.arrow(corner, axis([52.0, -24.0]), Second).arrow(
                    corner,
                    axis([-34.0, 44.0]),
                    Second,
                );
            }
            d.text([81.0, 134.0], "Reference image", Line)
                .text([239.0, 134.0], "Next image", Line);
        },
    )
}

fn frames() -> Option<Figure> {
    figure(
        [320.0, 158.0],
        "An image with its axes from the upper left corner, and a rotated part with axes of its \
         own. One hole has a position in each of them.",
        "One hole, two positions: (212, 92) in the image and (52, 18) in the frame of the part.",
        |d| {
            let at = [152.0, 58.0];
            let on = |p: At| placed(&[p], at, 14.8)[0];
            let part = [[0.0, 0.0], [92.0, 0.0], [92.0, 44.0], [0.0, 44.0]];
            d.rect([168.0, 82.0], [280.0, 136.0], 0.0, Faint, false)
                .fill(&placed(&part, at, 14.8), Part)
                .arrow([28.0, 14.0], [88.0, 14.0], Accent)
                .arrow([28.0, 14.0], [28.0, 74.0], Accent)
                .left([92.0, 18.0], "x, image", Accent)
                .left([34.0, 78.0], "y, image", Accent)
                .arrow(at, on([116.0, 0.0]), Second)
                .arrow(at, on([0.0, 66.0]), Second)
                .left(
                    [on([116.0, 0.0])[0] - 8.0, on([116.0, 0.0])[1] + 16.0],
                    "x, part",
                    Second,
                )
                .left(
                    [on([0.0, 66.0])[0] - 48.0, on([0.0, 66.0])[1] + 4.0],
                    "y, part",
                    Second,
                )
                .disc(on([52.0, 18.0]), 6.0, Line, false);
        },
    )
}

fn pattern() -> Option<Figure> {
    figure(
        [320.0, 128.0],
        "A trained bracket on the left. On the right an image with the bracket found rotated, a \
         partly covered one with a lower score, and a disc that is not found.",
        "The score is the share of matching edges. Covered edges lower it.",
        |d| {
            d.fill(&placed(&BRACKET, [52.0, 52.0], 0.0), Part)
                .line(
                    closed(&placed(&BRACKET, [52.0, 52.0], 0.0)),
                    Accent,
                    false,
                    false,
                )
                .text([52.0, 110.0], "Pattern", Line)
                .rect([214.0, 60.0], [196.0, 108.0], 0.0, Faint, false);
            let found = placed(&BRACKET, [160.0, 52.0], 32.0);
            let hidden = placed(&BRACKET, [240.0, 48.0], -18.0);
            d.fill(&found, Part)
                .line(closed(&found), Good, false, false)
                .fill(&hidden, Part)
                .line(closed(&hidden), Second, true, false)
                .rect([268.0, 38.0], [34.0, 50.0], 0.0, Faint, true)
                .disc([292.0, 94.0], 13.0, Part, true)
                .text([158.0, 106.0], "0.97", Good)
                .text([232.0, 96.0], "0.64", Second);
        },
    )
}

fn closed(points: &[At]) -> Vec<At> {
    points.iter().chain(points.first()).copied().collect()
}

fn height() -> Option<Figure> {
    figure(
        [320.0, 172.0],
        "A camera above a calibrated plane. The same length on top of a part, closer to the \
         camera, covers a larger angle and therefore appears longer.",
        "Two equal lengths. The upper one is closer to the camera and covers more pixels, so the \
         calibration of the lower plane gives too large a value.",
        |d| {
            let eye = [160.0, 22.0];
            d.rect([160.0, 13.0], [34.0, 18.0], 0.0, Part, true)
                .left([184.0, 18.0], "Camera", Line)
                .path(&[[30.0, 150.0], [290.0, 150.0]], Line)
                .left([226.0, 166.0], "Calibrated plane", Line)
                .rect([160.0, 130.0], [110.0, 40.0], 0.0, Part, true);
            for (y, tone) in [(150.0, Accent), (110.0, Second)] {
                d.dashed(&[eye, [125.0, y]], tone)
                    .dashed(&[eye, [195.0, y]], tone)
                    .path(&[[125.0, y], [195.0, y]], tone);
            }
            d.left([222.0, 114.0], "Top of the part", Second);
        },
    )
}

fn distortion() -> Option<Figure> {
    // x' = x (1 + k r²) around the middle, with r = 1 at the corner.
    let lines = |d: &mut Draw, cx: f64, k: f64, tone: FigureTone| {
        let bent = |u: f64, v: f64| {
            let f = 1.0 + k * (u * u + v * v) / 2.0;
            [cx + 60.0 * u * f, 60.0 + 46.0 * v * f]
        };
        for i in -2..=2 {
            let a = f64::from(i) / 2.0;
            let along = |j: i32| f64::from(j) / 10.0;
            d.path(
                &(-10..=10).map(|j| bent(along(j), a)).collect::<Vec<_>>(),
                tone,
            );
            d.path(
                &(-10..=10).map(|j| bent(a, along(j))).collect::<Vec<_>>(),
                tone,
            );
        }
    };
    figure(
        [320.0, 132.0],
        "A regular grid, and the same grid seen through a lens with barrel distortion: lines \
         bulge outwards and the corners move towards the centre.",
        "Barrel distortion. The displacement is zero in the centre and greatest in the corners.",
        |d| {
            lines(d, 80.0, 0.0, Faint);
            lines(d, 240.0, 0.0, Faint);
            lines(d, 240.0, -0.17, Accent);
            d.text([80.0, 126.0], "Scene", Line)
                .text([240.0, 126.0], "Image", Line);
        },
    )
}

fn reprojection() -> Option<Figure> {
    let off: [At; 12] = [
        [2.0, 1.0],
        [-1.0, 2.5],
        [1.5, -2.0],
        [-2.0, -1.0],
        [0.5, 2.0],
        [2.5, 0.5],
        [-1.5, 1.5],
        [1.0, -1.0],
        [-2.5, 2.0],
        [2.0, -2.5],
        [1.0, 1.0],
        [7.0, 5.5],
    ];
    figure(
        [320.0, 128.0],
        "Twelve target points as observed and as predicted, with exaggerated distances between \
         them. One in the corner deviates more than the others.",
        "Deviations enlarged. A larger deviation near a corner often indicates lens distortion \
         that the model does not describe.",
        |d| {
            for (i, o) in (0..).zip(off) {
                let (column, row) = (i % 4, i / 4);
                let at = [
                    40.0 + 48.0 * f64::from(column),
                    22.0 + 38.0 * f64::from(row),
                ];
                let seen = [at[0] + 2.0 * o[0], at[1] + 2.0 * o[1]];
                let tone = if i == 11 { Bad } else { Second };
                d.path(&[[at[0] - 5.0, at[1]], [at[0] + 5.0, at[1]]], Line)
                    .path(&[[at[0], at[1] - 5.0], [at[0], at[1] + 5.0]], Line)
                    .path(&[at, seen], tone)
                    .disc(seen, 3.5, tone, false);
            }
            d.path(&[[232.0, 40.0], [242.0, 40.0]], Line)
                .path(&[[237.0, 35.0], [237.0, 45.0]], Line)
                .left([250.0, 44.0], "Predicted", Line)
                .disc([237.0, 64.0], 3.5, Second, false)
                .left([250.0, 68.0], "Observed", Second);
        },
    )
}

fn uncertainty() -> Option<Figure> {
    let (low, high) = (80.0, 240.0);
    figure(
        [320.0, 138.0],
        "Four measured values with their uncertainty intervals against a lower and an upper \
         limit. One lies completely inside, one completely outside, and two intervals contain a \
         limit.",
        "Only an interval completely inside or outside the limits allows a decision.",
        |d| {
            d.rect([160.0, 58.0], [high - low, 100.0], 0.0, Part, true)
                .dashed(&[[low, 4.0], [low, 114.0]], Line)
                .dashed(&[[high, 4.0], [high, 114.0]], Line)
                .text([low, 130.0], "Lower limit", Line)
                .text([high, 130.0], "Upper limit", Line);
            let values = [
                (150.0, "Conforms", Good),
                (228.0, "Indeterminate", Second),
                (250.0, "Indeterminate", Second),
                (284.0, "Does not conform", Bad),
            ];
            for (i, (x, name, tone)) in (0..).zip(values) {
                let y = 20.0 + 25.0 * f64::from(i);
                d.path(&[[x - 22.0, y], [x + 22.0, y]], tone)
                    .path(&[[x - 22.0, y - 4.0], [x - 22.0, y + 4.0]], tone)
                    .path(&[[x + 22.0, y - 4.0], [x + 22.0, y + 4.0]], tone)
                    .disc([x, y], 3.5, tone, true)
                    .aligned([x - 28.0, y + 4.0], name, tone, FigureAlign::End);
            }
        },
    )
}

fn targets() -> Option<Figure> {
    let hits: [At; 6] = [
        [-1.0, -0.6],
        [0.9, -0.9],
        [1.1, 0.5],
        [-0.4, 1.0],
        [-1.1, 0.4],
        [0.3, -0.1],
    ];
    figure(
        [320.0, 122.0],
        "Three targets. In the first the hits lie close together around the centre, in the second \
         close together but off the centre, in the third scattered around the centre.",
        "Repeated measurements of one part. A gauge study reveals scatter, not bias.",
        |d| {
            let kinds = [
                ("Repeatable, unbiased", 5.0, [0.0, 0.0], Good),
                ("Repeatable, biased", 5.0, [17.0, -14.0], Bad),
                ("Not repeatable", 24.0, [0.0, 0.0], Bad),
            ];
            for (i, (name, spread, shift, tone)) in (0..).zip(kinds) {
                let at = [56.0 + 104.0 * f64::from(i), 50.0];
                for r in [42.0, 26.0, 10.0] {
                    d.disc(at, r, Faint, false);
                }
                for h in hits {
                    let x = at[0] + shift[0] + spread * h[0];
                    d.disc([x, at[1] + shift[1] + spread * h[1]], 2.8, tone, true);
                }
                d.text([at[0], 114.0], name, Line);
            }
        },
    )
}

fn errors() -> Option<Figure> {
    let good = |x: f64| 78.0 * bell(x, 110.0, 30.0);
    let bad = |x: f64| 58.0 * bell(x, 222.0, 36.0);
    let limit = 168.0;
    let area = |from: f64, to: f64, f: &dyn Fn(f64) -> f64| {
        let mut all = curve(from, to, 106.0, f);
        all.extend([[to, 106.0], [from, 106.0]]);
        all
    };
    figure(
        [320.0, 134.0],
        "The distribution of a score for good and for defective parts. They overlap. The limit \
         between them leaves some defective parts on the accepted side and some good ones on the \
         rejected side.",
        "Moving the limit reduces one error and increases the other. Only better separation \
         reduces both.",
        |d| {
            d.fill(&area(limit, 230.0, &good), Second)
                .fill(&area(80.0, limit, &bad), Bad)
                .path(&curve(20.0, 300.0, 106.0, good), Good)
                .path(&curve(60.0, 316.0, 106.0, bad), Bad)
                .path(&[[12.0, 106.0], [316.0, 106.0]], Faint)
                .dashed(&[[limit, 8.0], [limit, 112.0]], Line)
                .text([62.0, 40.0], "Good parts", Good)
                .text([272.0, 48.0], "Defective parts", Bad)
                .aligned([limit - 6.0, 126.0], "Accepted", Line, FigureAlign::End)
                .left([limit + 6.0, 126.0], "Rejected", Line);
        },
    )
}

fn counts() -> Option<Figure> {
    figure(
        [320.0, 146.0],
        "Twelve parts, of which eight were reported as defective. Six of these are defective and \
         two are good. Two defective parts were not reported.",
        "Precision 6 of 8 = 0.75: reported parts that are defective. Recall 6 of 8 = 0.75: \
         defective parts that were reported.",
        |d| {
            d.rect([92.0, 62.0], [156.0, 108.0], 0.0, Accent, false)
                .text([92.0, 136.0], "Reported", Accent)
                .text([242.0, 136.0], "Not reported", Line);
            for i in 0..8 {
                let at = [
                    38.0 + 36.0 * f64::from(i % 4),
                    40.0 + 44.0 * f64::from(i / 4),
                ];
                d.disc(at, 10.0, if i < 6 { Bad } else { Good }, true);
            }
            for i in 0..4 {
                let at = [
                    224.0 + 36.0 * f64::from(i % 2),
                    40.0 + 44.0 * f64::from(i / 2),
                ];
                d.disc(at, 10.0, if i < 2 { Bad } else { Good }, true);
            }
            d.left([286.0, 44.0], "Missed", Bad);
        },
    )
}

fn overfitting() -> Option<Figure> {
    let training = |x: f64| 12.0 + 76.0 * (-(x - 40.0) / 60.0).exp();
    let validation =
        |x: f64| 24.0 + 64.0 * (-(x - 40.0) / 48.0).exp() + 0.0011 * (x - 40.0).powi(2);
    figure(
        [320.0, 138.0],
        "The error during training. On the training data it keeps falling. On the validation data \
         it falls at first and then rises again.",
        "From the dashed line on, the model adapts to peculiarities of the training data.",
        |d| {
            let least = (40..300)
                .map(f64::from)
                .min_by(|a, b| validation(*a).total_cmp(&validation(*b)))
                .unwrap_or(150.0);
            d.path(&[[40.0, 8.0], [40.0, 112.0], [304.0, 112.0]], Faint)
                .path(&curve(40.0, 260.0, 112.0, training), Accent)
                .path(&curve(40.0, 260.0, 112.0, validation), Second)
                .dashed(&[[least, 20.0], [least, 112.0]], Line)
                .left([264.0, 104.0], "Training", Accent)
                .left([262.0, 34.0], "Validation", Second)
                .left([44.0, 14.0], "Error", Line)
                .aligned([304.0, 128.0], "Training time", Line, FigureAlign::End);
        },
    )
}

fn overlap() -> Option<Figure> {
    figure(
        [320.0, 122.0],
        "Two overlapping boxes, the annotated and the detected one, with their common area \
         highlighted, and next to them the same two boxes with the whole area covered by both.",
        "Intersection over union: the common area divided by the total area, here 0.47.",
        |d| {
            let (a, b) = ([60.0, 48.0], [76.0, 64.0]);
            let both = [68.0, 56.0];
            d.rect(both, [64.0, 64.0], 0.0, Accent, true)
                .rect(a, [80.0, 80.0], 0.0, Good, false)
                .rect(b, [80.0, 80.0], 0.0, Second, false)
                .text([60.0, 118.0], "Intersection", Accent);
            let x = 168.0;
            d.rect([a[0] + x, a[1]], [80.0, 80.0], 0.0, Part, true)
                .rect([b[0] + x, b[1]], [80.0, 80.0], 0.0, Part, true)
                .rect([a[0] + x, a[1]], [80.0, 80.0], 0.0, Good, false)
                .rect([b[0] + x, b[1]], [80.0, 80.0], 0.0, Second, false)
                .text([228.0, 118.0], "Union", Line)
                .text([156.0, 64.0], "÷", Line);
        },
    )
}

fn radial() -> Option<Figure> {
    let (at, r) = ([104.0, 76.0], 48.0);
    figure(
        [320.0, 152.0],
        "A disc with twelve calipers placed radially on the expected circle. Eleven find the edge \
         of the disc. One finds a burr outside, which is excluded from the fit.",
        "Every caliper returns one edge. The edge on the burr does not fit and is excluded.",
        |d| {
            d.disc(at, r, Part, true)
                .disc([at[0] + 49.0, at[1] - 25.0], 9.0, Part, true)
                .disc(at, r, Good, false);
            for i in 0..12 {
                let angle = f64::from(i) * TAU / 12.0;
                let (s, c) = angle.sin_cos();
                let on = |r: f64| [at[0] + r * c, at[1] + r * s];
                let burr = i == 11;
                d.rect(on(r), [32.0, 7.0], angle * 180.0 / PI, Accent, false)
                    .disc(
                        on(if burr { r + 14.0 } else { r }),
                        3.0,
                        if burr { Bad } else { Line },
                        !burr,
                    );
            }
            d.rect([196.0, 40.0], [20.0, 7.0], 0.0, Accent, false)
                .left([212.0, 44.0], "Caliper", Accent)
                .disc([196.0, 64.0], 3.0, Line, true)
                .left([212.0, 68.0], "Edge, inlier", Line)
                .disc([196.0, 88.0], 3.0, Bad, false)
                .left([212.0, 92.0], "Edge, excluded", Bad)
                .path(&[[188.0, 112.0], [204.0, 112.0]], Good)
                .left([212.0, 116.0], "Fitted circle", Good);
        },
    )
}

fn background() -> Option<Figure> {
    let light = |x: f64| 88.0 - 0.17 * (x - 20.0);
    let wave = |x: f64| 1.6 * (x * 0.9).sin() + 1.1 * (x * 0.37).cos();
    let value =
        |x: f64| light(x) + wave(x) - 34.0 * bell(x, 110.0, 4.0) + 26.0 * bell(x, 220.0, 3.0);
    figure(
        [320.0, 138.0],
        "Gray values along a line across a surface whose brightness decreases. A band follows the \
         local mean. A dark and a bright spot leave the band.",
        "Pixels outside the band around the local mean are reported. A fixed threshold would fail \
         because the brightness decreases.",
        |d| {
            let edge = |by: f64| curve(20.0, 300.0, 122.0, move |x| light(x) + by);
            let mut band = edge(14.0);
            band.extend(edge(-14.0).into_iter().rev());
            let n = 280;
            let fine = (0..=n).map(|i| {
                let x = 20.0 + f64::from(i);
                [x, 122.0 - value(x)]
            });
            d.fill(&band, Part)
                .dashed(&edge(0.0), Faint)
                .path(&fine.collect::<Vec<_>>(), Line)
                .text([110.0, 104.0], "Dark spot", Bad)
                .text([220.0, 28.0], "Bright spot", Bad)
                .path(&[[20.0, 122.0], [300.0, 122.0]], Faint)
                .left([20.0, 135.0], "Position", Faint)
                .aligned([300.0, 92.0], "± Tolerance", Line, FigureAlign::End);
        },
    )
}

fn bead() -> Option<Figure> {
    let on = |x: f64| 62.0 - 26.0 * ((x - 20.0) / 280.0 * TAU).sin();
    let slope = |x: f64| -26.0 * TAU / 280.0 * ((x - 20.0) / 280.0 * TAU).cos();
    let piece = |from: f64, to: f64, w: f64| {
        let points = |by: f64| curve(from, to, 0.0, move |x| -(on(x) + by));
        let mut all = points(w);
        all.extend(points(-w).into_iter().rev());
        all
    };
    figure(
        [320.0, 132.0],
        "A curved bead with an interruption. Calipers stand across its path at equal distances; \
         two of them find no bead.",
        "Calipers at equal distances along the path. Two positions without a bead form one missing \
         segment.",
        |d| {
            d.fill(&piece(20.0, 178.0, 8.0), Part)
                .fill(&piece(226.0, 300.0, 8.0), Part)
                .dashed(&curve(20.0, 300.0, 0.0, |x| -on(x)), Faint);
            for i in 0..12 {
                let x = 32.0 + 23.6 * f64::from(i);
                let missing = (178.0..226.0).contains(&x);
                let angle = slope(x).atan().to_degrees();
                let tone = if missing { Bad } else { Accent };
                d.rect([x, on(x)], [6.0, 38.0], angle, tone, false);
            }
            d.text([202.0, 126.0], "Missing", Bad);
        },
    )
}
