use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::OnceLock};

const WIDTH: f32 = 7200.;
const HEIGHT: f32 = 3606.;
const FLIGHT: f32 = 1.1;

type Position = [f32; 2];

struct Ring {
    vertices: Vec<Position>,
    bounds: [f32; 4],
}

struct Geography {
    shapes: HashMap<String, Vec<Ring>>,
    places: HashMap<String, [f32; 4]>,
}

fn read_shapes(input: &str) -> Vec<Ring> {
    static COORDINATE: OnceLock<regex::Regex> = OnceLock::new();
    let coordinate = COORDINATE.get_or_init(|| regex::Regex::new(r"-?\d+").unwrap());
    input
        .split('M')
        .skip(1)
        .filter_map(|ring| {
            let coords: Vec<_> = coordinate
                .find_iter(ring)
                .map(|m| m.as_str().parse::<f32>().expect("integer map coordinate"))
                .collect();
            let mut pairs = coords.as_chunks::<2>().0.iter();
            let first = pairs.next()?;
            let mut at = [first[0], first[1]];
            let mut vertices = vec![at];
            let mut bounds = [at[0], at[1], at[0], at[1]];
            for offset in pairs {
                at = [at[0] + offset[0], at[1] + offset[1]];
                vertices.push(at);
                bounds = [
                    bounds[0].min(at[0]),
                    bounds[1].min(at[1]),
                    bounds[2].max(at[0]),
                    bounds[3].max(at[1]),
                ];
            }
            (vertices.len() >= 3).then_some(Ring { vertices, bounds })
        })
        .collect()
}

fn geography() -> &'static Geography {
    static DATA: OnceLock<Geography> = OnceLock::new();
    DATA.get_or_init(|| {
        #[derive(serde::Deserialize)]
        struct Raw {
            shapes: HashMap<String, String>,
            places: HashMap<String, [f32; 4]>,
        }
        let raw: Raw = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/map.json")))
            .expect("generated Natural Earth map");
        Geography {
            shapes: raw
                .shapes
                .into_iter()
                .map(|(key, shape)| (key, read_shapes(&shape)))
                .collect(),
            places: raw.places,
        }
    })
}

#[derive(Clone, Copy, PartialEq)]
struct Camera {
    x: f32,
    y: f32,
    zoom: f32,
}

impl Camera {
    fn target(place: Option<[f32; 4]>, width: f32, height: f32, cover: f32, flyout: bool) -> Self {
        let Some([x, y, rx, ry]) = place else {
            return Self {
                x: WIDTH / 2.,
                y: HEIGHT * 0.44,
                zoom: 1.,
            };
        };
        let fit = if flyout { 0.5 } else { 0.4 };
        let zoom = if rx == 0. || ry == 0. {
            if rx == 0. { 11. } else { 1.15 }
        } else {
            ((fit * width / (2. * rx)).min(fit * height / (2. * ry)) / cover).clamp(1.15, 11.)
        };
        Self { x, y, zoom }
    }

    fn interpolate(self, to: Self, elapsed: f32) -> Self {
        let k = (elapsed / FLIGHT).clamp(0., 1.);
        let t = if k < 0.5 {
            4. * k * k * k
        } else {
            1. - (-2. * k + 2.).powi(3) / 2.
        };
        let distance = (to.x - self.x).hypot(to.y - self.y) / WIDTH;
        let dip = (distance * 2.).min(0.75);
        Self {
            x: self.x + (to.x - self.x) * t,
            y: self.y + (to.y - self.y) * t,
            zoom: (self.zoom
                * (to.zoom / self.zoom).powf(t)
                * (1. - dip * (std::f32::consts::PI * t).sin()))
            .max(1.),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    main: Rc<RefCell<Viewport>>,
    flyout: Rc<RefCell<Viewport>>,
}

#[derive(Default)]
struct Viewport {
    key: String,
    current: Option<Camera>,
    flight: Option<(Instant, Camera)>,
    world: Option<(Projection, Path, Option<Path>)>,
    exit: Option<(Projection, String, Tunnel, Path)>,
}

impl Viewport {
    fn move_to(&mut self, key: &str, target: Camera, animate: bool) -> (Camera, bool) {
        let now = Instant::now();
        if self.key != key {
            self.key = key.to_owned();
            self.flight = self
                .current
                .filter(|from| animate && *from != target)
                .map(|from| (now, from));
        }

        let (camera, flying) = match self.flight {
            Some((start, from)) if animate && now.duration_since(start).as_secs_f32() < FLIGHT => (
                from.interpolate(target, now.duration_since(start).as_secs_f32()),
                true,
            ),
            _ => {
                self.flight = None;
                (target, false)
            }
        };
        self.current = Some(camera);
        (camera, flying)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Projection {
    bounds: Bounds<Pixels>,
    scale: f32,
    tx: f32,
    ty: f32,
}

impl Projection {
    fn new(bounds: Bounds<Pixels>, cam: Camera, cover: f32, flyout: bool) -> Self {
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let scale = cover * cam.zoom;
        let tx = (width * (if flyout { 0.64 } else { 0.5 }) - cam.x * scale)
            .max(width - WIDTH * scale)
            .min(0.);
        let ty = (height * 0.5 - cam.y * scale)
            .max(height - HEIGHT * scale)
            .min(0.);
        Self {
            bounds,
            scale,
            tx,
            ty,
        }
    }

    fn xy(self, [x, y]: Position) -> Position {
        [x * self.scale + self.tx, y * self.scale + self.ty]
    }

    fn point(self, [x, y]: Position) -> Point<Pixels> {
        self.bounds.origin + point(px(x), px(y))
    }

    fn contains_ring(self, ring: &Ring) -> bool {
        let [left, top] = self.xy([ring.bounds[0], ring.bounds[1]]);
        let [right, bottom] = self.xy([ring.bounds[2], ring.bounds[3]]);
        right >= -2.
            && bottom >= -2.
            && left <= f32::from(self.bounds.size.width) + 2.
            && top <= f32::from(self.bounds.size.height) + 2.
    }
}

fn paint_rings<'a>(
    rings: impl Iterator<Item = &'a Ring>,
    p: Projection,
    stroke: Option<f32>,
) -> Option<Path> {
    let mut builder = if let Some(width) = stroke {
        PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width,
            line_join: LineJoin::Round,
            ..Default::default()
        }))
    } else {
        PathBuilder::fill()
    };
    let mut any = false;
    for ring in rings.filter(|ring| p.contains_ring(ring)) {
        let Some((first, rest)) = ring.vertices.split_first() else {
            continue;
        };
        any = true;
        builder.move_to(p.point(p.xy(*first)));
        for &vertex in rest {
            builder.line_to(p.point(p.xy(vertex)));
        }
        builder.close();
    }
    any.then(|| builder.build().ok()).flatten()
}

fn hatch(rings: &[Ring], p: Projection) -> Option<Path> {
    // Intersect diagonal stripes with polygon edges in screen coordinates.
    // Even/odd intervals preserve lakes and holes, including in multipolygons.
    let mut builder = PathBuilder::stroke(px(1.54));
    let width = f32::from(p.bounds.size.width);
    let height = f32::from(p.bounds.size.height);
    let mut intersections = vec![Vec::<f32>::new(); ((width + height) / 7.).ceil() as usize + 1];
    let last = intersections.len() as i32 - 1;
    for ring in rings.iter().filter(|r| p.contains_ring(r)) {
        let Some(&first) = ring.vertices.first() else {
            continue;
        };
        let mut a = p.xy(first);
        for b in ring
            .vertices
            .iter()
            .skip(1)
            .chain(std::iter::once(&first))
            .map(|&v| p.xy(v))
        {
            let from = a[0] + a[1];
            let to = b[0] + b[1];
            let low = ((from.min(to) / 7.).ceil() as i32).max(0);
            let high = ((from.max(to) / 7.).ceil() as i32 - 1).min(last);
            for stripe in low..=high {
                let t = (stripe as f32 * 7. - from) / (to - from);
                intersections[stripe as usize].push(a[0] + (b[0] - a[0]) * t);
            }
            a = b;
        }
    }
    let mut any = false;
    for (stripe, xs) in intersections.iter_mut().enumerate() {
        xs.sort_by(f32::total_cmp);
        let diagonal = stripe as f32 * 7.;
        for ends in xs.as_chunks::<2>().0 {
            let a = ends[0].max(0.).max(diagonal - height);
            let b = ends[1].min(width).min(diagonal);
            if a < b {
                any = true;
                builder.move_to(p.point([a, diagonal - a]));
                builder.line_to(p.point([b, diagonal - b]));
            }
        }
    }
    any.then(|| builder.build().ok()).flatten()
}

fn pin(win: &mut Window, at: Point<Pixels>, color: Hsla, bg: Hsla) {
    for (radius, tone) in [(7., color), (5., bg)] {
        let mut builder = PathBuilder::fill();
        for index in 0..24 {
            let theta = index as f32 * std::f32::consts::TAU / 24.;
            let vertex = at + point(px(theta.cos() * radius), px(theta.sin() * radius));
            if index == 0 {
                builder.move_to(vertex);
            } else {
                builder.line_to(vertex);
            }
        }
        builder.close();
        if let Ok(path) = builder.build() {
            win.paint_path(path, tone);
        }
    }
}

impl Shell {
    pub(super) fn map(&self, code: Option<&str>, color: Hsla) -> Div {
        let key = code.unwrap_or_default().to_ascii_uppercase();
        let data = geography();
        let place = data.places.get(&key).copied();
        let paint = if self.flyout_mode {
            self.map_state.flyout.clone()
        } else {
            self.map_state.main.clone()
        };
        let flyout = self.flyout_mode;
        let tunnel = self.status.as_ref().map_or(Tunnel::Off, |s| s.tunnel);
        let bg = self.p.bg;
        let land = Hsla {
            a: 0.17,
            ..self.p.ink
        };
        let rtl = self.status.as_ref().is_some_and(|s| s.lang == Lang::Fa);
        let base = Rgba::from(bg);
        let tone = Rgba::from(color);
        let tile = Hsla::from(Rgba {
            r: base.r * 0.91 + tone.r * 0.09,
            g: base.g * 0.91 + tone.g * 0.09,
            b: base.b * 0.91 + tone.b * 0.09,
            a: 1.,
        });
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, win, cx| {
                        let width = f32::from(bounds.size.width);
                        let height = f32::from(bounds.size.height);
                        if width <= 0. || height <= 0. {
                            return;
                        }
                        let mut viewport = paint.borrow_mut();
                        let fit = (width / WIDTH).max(height / HEIGHT);
                        let target = Camera::target(place, width, height, fit, flyout);
                        // При открытии плашки свежий статус сразу ставит камеру на страну.
                        let animate = !flyout && !cx.reduce_motion();
                        let (camera, flying) = viewport.move_to(&key, target, animate);
                        let projection = Projection::new(bounds, camera, fit, flyout);
                        if !viewport
                            .world
                            .as_ref()
                            .is_some_and(|(cached, _, _)| *cached == projection)
                        {
                            viewport.world =
                                paint_rings(data.shapes.values().flatten(), projection, None).map(
                                    |path| {
                                        let edges = paint_rings(
                                            data.shapes.values().flatten(),
                                            projection,
                                            Some(0.9),
                                        );
                                        (projection, path, edges)
                                    },
                                );
                        }
                        if let Some((_, path, edges)) = &viewport.world {
                            win.paint_path(path.clone(), land);
                            if let Some(edges) = edges {
                                win.paint_path(edges.clone(), bg.opacity(0.85));
                            }
                        }
                        if let Some(rings) = data.shapes.get(&key) {
                            if !viewport
                                .exit
                                .as_ref()
                                .is_some_and(|(cached, code, state, _)| {
                                    *cached == projection && *code == key && *state == tunnel
                                })
                            {
                                let path = match tunnel {
                                    Tunnel::Off => paint_rings(rings.iter(), projection, Some(1.2)),
                                    Tunnel::Up => paint_rings(rings.iter(), projection, None),
                                    Tunnel::Connecting | Tunnel::Down => hatch(rings, projection),
                                };
                                viewport.exit =
                                    path.map(|path| (projection, key.clone(), tunnel, path));
                            }
                            if let Some((_, _, _, path)) = &viewport.exit {
                                win.paint_path(path.clone(), color);
                            }
                        }
                        if let Some([x, y, _, _]) = place {
                            pin(win, projection.point(projection.xy([x, y])), color, bg);
                        }
                        if flying {
                            win.request_animation_frame();
                        }
                    },
                )
                .size_full(),
            )
            .when(!flyout, |d| {
                d.child(div().absolute().inset_0().bg(linear_gradient(
                    if rtl { 270. } else { 90. },
                    linear_color_stop(tile, 0.),
                    linear_color_stop(tile.opacity(0.), 0.55),
                )))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Camera, HEIGHT, Viewport, WIDTH, geography, read_shapes};

    #[test]
    fn parses_absolute_starts_relative_lines_and_islands() {
        let rings = read_shapes("M10 15l4-3l-5 2zM101 42l2 8l-1 0z");
        assert_eq!(rings.len(), 2);
        assert_eq!(rings[0].vertices, vec![[10., 15.], [14., 12.], [9., 14.]]);
        assert_eq!(rings[0].bounds, [9., 12., 14., 15.]);
        assert_eq!(rings[1].vertices[0], [101., 42.]);
    }

    #[test]
    fn generated_map_contains_geometry_and_markers_for_exit_countries() {
        let world = geography();
        for code in ["FI", "NL", "US", "JP"] {
            let [x, y, rx, ry] = world.places[code];
            assert!((0. ..=WIDTH).contains(&x) && (0. ..=HEIGHT).contains(&y));
            assert!(rx > 0. && ry > 0.);
            assert!(!world.shapes[code].is_empty());
        }
    }

    #[test]
    fn camera_resize_snaps_without_scheduling_frames() {
        let mut viewport = Viewport::default();
        let initial = Camera::target(
            Some([3800., 800., 120., 160.]),
            200.,
            100.,
            200. / WIDTH,
            false,
        );
        let resized = Camera::target(
            Some([3800., 800., 120., 160.]),
            750.,
            150.,
            750. / WIDTH,
            false,
        );
        assert!(viewport.move_to("FI", initial, true) == (initial, false));
        assert!(viewport.move_to("FI", resized, true) == (resized, false));
        assert!(viewport.move_to("NL", initial, true).1);
        assert!(viewport.move_to("FI", resized, false) == (resized, false));
    }
}
