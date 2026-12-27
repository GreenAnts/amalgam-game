use quick_xml::events::Event;
use quick_xml::Reader;
use std::{env, fs, path::PathBuf};

#[derive(Clone, Copy, Debug)]
struct Mat {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}
impl Mat {
    const ID: Mat = Mat {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };
    fn mul(self, o: Mat) -> Mat {
        Mat {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }
    fn point(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }
}

fn parse_transform(s: &str) -> Mat {
    let mut out = Mat::ID;
    let mut rest = s.trim();
    while !rest.is_empty() {
        let p = rest.find('(').unwrap_or(rest.len());
        let name = rest[..p].trim();
        if p == rest.len() {
            break;
        }
        let q = rest[p + 1..]
            .find(')')
            .map(|i| p + 1 + i)
            .unwrap_or(rest.len() - 1);
        let nums: Vec<f32> = rest[p + 1..q]
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|x| !x.is_empty())
            .filter_map(|x| x.parse().ok())
            .collect();
        let m = match name {
            "matrix" if nums.len() >= 6 => Mat {
                a: nums[0],
                b: nums[1],
                c: nums[2],
                d: nums[3],
                e: nums[4],
                f: nums[5],
            },
            "translate" => Mat {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: nums.first().copied().unwrap_or(0.0),
                f: nums.get(1).copied().unwrap_or(0.0),
            },
            "scale" => {
                let x = nums.first().copied().unwrap_or(1.0);
                let y = nums.get(1).copied().unwrap_or(x);
                Mat {
                    a: x,
                    b: 0.0,
                    c: 0.0,
                    d: y,
                    e: 0.0,
                    f: 0.0,
                }
            }
            "rotate" if !nums.is_empty() => {
                let r = nums[0].to_radians();
                let (s, c) = r.sin_cos();
                let rmat = Mat {
                    a: c,
                    b: s,
                    c: -s,
                    d: c,
                    e: 0.0,
                    f: 0.0,
                };
                if nums.len() >= 3 {
                    let cx = nums[1];
                    let cy = nums[2];
                    Mat::from_translate(cx, cy)
                        .mul(rmat)
                        .mul(Mat::from_translate(-cx, -cy))
                } else {
                    rmat
                }
            }
            _ => Mat::ID,
        };
        out = out.mul(m);
        rest = rest[q + 1..].trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    }
    out
}
impl Mat {
    fn from_translate(x: f32, y: f32) -> Mat {
        Mat {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: x,
            f: y,
        }
    }
}

fn attr(e: &quick_xml::events::BytesStart<'_>, key: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == key)
        .and_then(|a| String::from_utf8(a.value.into_owned()).ok())
}

fn main() {
    println!("cargo:rerun-if-changed=assets/Board.svg");
    println!("cargo:rerun-if-changed=assets/Board.png");
    println!("cargo:rerun-if-changed=../amalgam-engine/src/board.rs");
    let svg = fs::read_to_string("assets/Board.svg").expect("read Board.svg");
    let mut reader = Reader::from_str(&svg);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut stack: Vec<Mat> = vec![Mat::ID];
    let mut anchors: Vec<(i32, i32, f32, f32)> = Vec::new();
    let mut width = 1200.0f32;
    let mut height = 1200.0f32;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let n = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                if n == "svg" {
                    if let Some(v) = attr(&e, b"viewBox") {
                        let a: Vec<f32> = v
                            .split(|c: char| c.is_whitespace() || c == ',')
                            .filter(|x| !x.is_empty())
                            .filter_map(|x| x.parse().ok())
                            .collect();
                        if a.len() == 4 {
                            width = a[2];
                            height = a[3];
                        }
                    }
                }
                let parent = *stack.last().unwrap();
                let local = attr(&e, b"transform")
                    .map(|s| parse_transform(&s))
                    .unwrap_or(Mat::ID);
                stack.push(parent.mul(local));
            }
            Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                if name == "svg" {
                    if let Some(v) = attr(&e, b"viewBox") {
                        let a: Vec<f32> = v
                            .split_whitespace()
                            .filter_map(|x| x.parse().ok())
                            .collect();
                        if a.len() == 4 {
                            width = a[2];
                            height = a[3];
                        }
                    }
                }
                if let Some(coord) = attr(&e, b"amalgam:coord") {
                    let mut it = coord.split(',');
                    let x: i32 = it.next().unwrap().parse().expect("coord x");
                    let y: i32 = it.next().unwrap().parse().expect("coord y");
                    let cx: f32 = attr(&e, b"cx").unwrap().parse().unwrap();
                    let cy: f32 = attr(&e, b"cy").unwrap().parse().unwrap();
                    let p = stack.last().unwrap().point(cx, cy);
                    anchors.push((x, y, p.0, p.1));
                }
                if name == "svg" {
                    if let Some(v) = attr(&e, b"viewBox") {
                        let a: Vec<f32> = v
                            .split_whitespace()
                            .filter_map(|x| x.parse().ok())
                            .collect();
                        if a.len() == 4 {
                            width = a[2];
                            height = a[3];
                        }
                    }
                }
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => panic!("SVG parse error: {e}"),
            _ => {}
        }
        buf.clear();
    }
    if anchors.len() != 457 {
        panic!("expected 457 coordinate anchors, found {}", anchors.len());
    }
    anchors.sort_by_key(|(x, y, _, _)| (*x, *y));
    let origin = anchors
        .iter()
        .find(|(x, y, _, _)| *x == 0 && *y == 0)
        .expect("missing origin anchor");
    let x1 = anchors
        .iter()
        .find(|(x, y, _, _)| *x == 1 && *y == 0)
        .expect("missing (1,0) anchor");
    let y1 = anchors
        .iter()
        .find(|(x, y, _, _)| *x == 0 && *y == 1)
        .expect("missing (0,1) anchor");
    let dx = ((x1.2 - origin.2).powi(2) + (x1.3 - origin.3).powi(2)).sqrt();
    let dy = ((y1.2 - origin.2).powi(2) + (y1.3 - origin.3).powi(2)).sqrt();
    let spacing = (dx + dy) / 2.0;
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut code = String::new();
    code.push_str("use amalgam_engine::Coord;\n");
    code.push_str(&format!("pub const BOARD_SOURCE_WIDTH:f32={width}f32;\npub const BOARD_SOURCE_HEIGHT:f32={height}f32;\npub const BOARD_COORD_SPACING:f32={spacing:.6}f32;\npub const PIECE_ARTBOARD_PX:u32={};\npub const INTERSECTION_RADIUS:f32={:.6}f32;\n", spacing.round().max(1.0) as u32, 4.05f32 * spacing / 45.0));
    code.push_str(
        "pub fn coord_to_source(coord: Coord) -> Option<(f32,f32)> { match (coord.x, coord.y) {\n",
    );
    for (x, y, sx, sy) in &anchors {
        code.push_str(&format!("({x}, {y}) => Some(({sx:.6}f32, {sy:.6}f32)),\n"));
    }
    code.push_str("_ => None, } }\n");
    code.push_str("pub const ALL_SOURCE_COORDS: &[(i32,i32,f32,f32)] = &[\n");
    for (x, y, sx, sy) in &anchors {
        code.push_str(&format!("({x},{y},{sx:.6}f32,{sy:.6}f32),\n"));
    }
    code.push_str("];\n");
    fs::write(out_dir.join("board_visual.rs"), code).unwrap();
}
