//! Rebuild the requested image exclusively from pre-existing redirected
//! windows. Naming never redirects another client's window. Names are valid
//! for one frame only, since a resize or remap replaces the backing storage.

use std::time::{Duration, Instant};

use tiny_skia::IntRect;
use x11rb::protocol::{
    composite::ConnectionExt as _,
    render::{self, ConnectionExt as _, PictOp, PictType, Pictformat, PictureWrapper},
    shape::{ConnectionExt as _, SK},
    xproto::{
        Atom, ClipOrdering, CreateGCAux, GcontextWrapper, GetGeometryReply, MapState, Pixmap,
        PixmapWrapper, Rectangle, Visualid, WindowClass,
    },
};

use super::*;

pub(super) struct CompositeCapture {
    screen: usize,
    manager: Atom,
    opacity: Atom,
    root_format: Pictformat,
    argb: Vec<(Visualid, Pictformat)>,
    /// Opaque visuals with the same pixels as the root. Windows drawn with OpenGL often have one.
    opaque: Vec<Visualid>,
    scratch: Option<Scratch>,
    /// Where the pill was in the last pictures. The screen can show it there a moment longer.
    recent: Vec<(IntRect, Instant)>,
}

/// How long the compositor may still show a window at its old place.
const LINGER: Duration = Duration::from_millis(250);

#[derive(PartialEq)]
struct Plan {
    owner: Window,
    desktop: IntRect,
    layers: Vec<Layer>, // top to bottom
}

#[derive(PartialEq)]
struct Layer {
    window: Window,
    area: IntRect,
    shape: Vec<IntRect>,
    depth: u8,
    argb: Option<Pictformat>,
}

impl Layer {
    fn name<'a>(
        &self,
        c: &'a RustConnection,
        root: Window,
    ) -> XResult<PixmapWrapper<&'a RustConnection>> {
        let pixmap = c.generate_id()?;
        c.composite_name_window_pixmap(self.window, pixmap)?
            .check()?;
        let resource = PixmapWrapper::for_pixmap(c, pixmap);
        let g = c.get_geometry(pixmap)?.reply()?;
        if g.root != root
            || g.depth != self.depth
            || u32::from(g.width) != self.area.width()
            || u32::from(g.height) != self.area.height()
        {
            return Err("redirected window changed size".into());
        }
        Ok(resource)
    }
}

impl CompositeCapture {
    pub(super) fn new(c: &RustConnection, screen: usize) -> XResult<Self> {
        let version = c.composite_query_version(0, 4)?.reply()?;
        if (version.major_version, version.minor_version) < (0, 2) {
            return Err("Composite 0.2".into());
        }
        c.render_query_version(0, 11)?.reply()?;
        c.shape_query_version()?.reply()?;
        let root = &c.setup().roots[screen];
        let formats = c.render_query_pict_formats()?.reply()?;
        let mut root_format = None;
        let mut argb = Vec::new();
        let mut plain = Vec::new();
        for v in formats.screens[screen]
            .depths
            .iter()
            .flat_map(|d| &d.visuals)
        {
            let Some(f) = formats
                .formats
                .iter()
                .find(|f| f.id == v.format && f.type_ == PictType::DIRECT)
            else {
                continue;
            };
            let d = f.direct;
            if f.depth == root.root_depth && d.alpha_mask == 0 {
                let places = [d.red_shift, d.green_shift, d.blue_shift];
                plain.push((v.visual, (places, [d.red_mask, d.green_mask, d.blue_mask])));
            }
            if v.visual == root.root_visual && f.depth == root.root_depth && d.alpha_mask == 0 {
                root_format = Some(f.id);
            } else if f.depth == 32
                && (d.red_shift, d.green_shift, d.blue_shift, d.alpha_shift) == (16, 8, 0, 24)
                && (d.red_mask, d.green_mask, d.blue_mask, d.alpha_mask) == (255, 255, 255, 255)
            {
                argb.push((v.visual, f.id));
            }
        }
        let like = plain.iter().find(|(v, _)| *v == root.root_visual).map(|(_, d)| *d);
        let opaque = plain.iter().filter(|(_, d)| Some(*d) == like).map(|(v, _)| *v).collect();
        let atom = |name: &[u8]| -> XResult<Atom> { Ok(c.intern_atom(false, name)?.reply()?.atom) };
        Ok(Self {
            screen,
            manager: atom(format!("_NET_WM_CM_S{screen}").as_bytes())?,
            opacity: atom(b"_NET_WM_WINDOW_OPACITY")?,
            root_format: root_format.ok_or("opaque XRender root visual")?,
            argb,
            opaque,
            scratch: None,
            recent: Vec::new(),
        })
    }

    pub(super) fn capture(
        &mut self,
        c: &Arc<RustConnection>,
        readback: &mut Readback,
        huds: &[HudWindows],
        bounds: Rect,
    ) -> XResult<RgbaImage> {
        let region = IntRect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height)
            .ok_or("capture bounds")?;
        self.rebuild(c, readback, huds, bounds, region, None)
    }

    /// Cinnamon and others draw the wallpaper and the panel themselves, so no window holds them and
    /// the whole screen cannot be rebuilt. The screen as it is shown has them. Only the place of the
    /// pill is rebuilt, from the windows below it, so that the pill never has to blink.
    pub(super) fn patched(
        &mut self,
        c: &Arc<RustConnection>,
        readback: &mut Readback,
        huds: &[HudWindows],
        bounds: Rect,
    ) -> XResult<RgbaImage> {
        let region = IntRect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height)
            .ok_or("capture bounds")?;
        let places = Self::places(c, huds)?;
        let now = Instant::now();
        self.recent.retain(|(place, at)| now - *at < LINGER && !places.contains(place));
        let root = c.setup().roots[self.screen].root;
        let mut image = readback.read_drawable(c, root, bounds)?;
        let holes: Vec<_> = places.iter().chain(self.recent.iter().map(|(place, _)| place))
            .filter_map(|place| place.intersect(&region))
            .collect();
        for hole in holes {
            let (x, y) = ((hole.x() - region.x()) as u32, (hole.y() - region.y()) as u32);
            // Nothing but wallpaper may be there. The colour next to it stands in for that.
            let near = if x > 0 { x - 1 } else { (x + hole.width()).min(bounds.width - 1) };
            let [r, g, b, _] = image.get_pixel(near, y).0;
            let area = Rect { x: hole.x(), y: hole.y(), width: hole.width(), height: hole.height() };
            let part = self.rebuild(c, readback, huds, area, hole, Some([r, g, b]))?;
            image::imageops::replace(&mut image, &part, x.into(), y.into());
        }
        if Self::places(c, huds)? != places {
            return Err("the pill moved during capture".into());
        }
        self.recent.extend(places.into_iter().map(|place| (place, now)));
        Ok(image)
    }

    fn places(c: &RustConnection, huds: &[HudWindows]) -> XResult<Vec<IntRect>> {
        let mut places = Vec::new();
        for window in huds.iter().flat_map(HudWindows::surfaces) {
            if c.get_window_attributes(window)?.reply()?.map_state == MapState::VIEWABLE {
                places.push(window_area(&c.get_geometry(window)?.reply()?)?);
            }
        }
        Ok(places)
    }

    /// Without `base` every pixel must be proven. With it, that colour fills what no window covers.
    fn rebuild(
        &mut self,
        c: &Arc<RustConnection>,
        readback: &mut Readback,
        huds: &[HudWindows],
        bounds: Rect,
        region: IntRect,
        base: Option<[u8; 3]>,
    ) -> XResult<RgbaImage> {
        let plan = self.scan(c, huds, region, base.is_none())?;
        let root = &c.setup().roots[self.screen];
        let image = if let [layer] = plan.layers.as_slice()
            && layer.argb.is_none()
            && base.is_none()
        {
            let named = layer.name(c, root.root)?;
            let local = Rect {
                x: bounds.x - layer.area.x(),
                y: bounds.y - layer.area.y(),
                ..bounds
            };
            readback.read_drawable(c, named.pixmap(), local)?
        } else {
            if self
                .scratch
                .as_ref()
                .is_none_or(|s| s.size != region.size())
            {
                self.scratch = Some(Scratch::new(c, root, self.root_format, region)?);
            }
            let scratch = self.scratch.as_ref().unwrap();
            if let Some(color) = base {
                scratch.fill(c, region, color)?;
            }
            for layer in plan.layers.iter().rev() {
                let named = layer.name(c, root.root)?;
                scratch.paint(c, region, layer, named.pixmap())?;
            }
            readback.read_drawable(
                c,
                scratch.pixmap.pixmap(),
                Rect {
                    x: 0,
                    y: 0,
                    ..bounds
                },
            )?
        };
        // A retained name can outlive its original window. Recheck the
        // contributing stack and owner without grabbing/freezing the server.
        if self.scan(c, huds, region, base.is_none())? != plan {
            return Err("composited desktop changed during capture".into());
        }
        Ok(image)
    }

    fn scan(&self, c: &RustConnection, huds: &[HudWindows], region: IntRect, whole: bool) -> XResult<Plan> {
        let root = &c.setup().roots[self.screen];
        let owner = c.get_selection_owner(self.manager)?;
        let geometry = c.get_geometry(root.root)?;
        let tree = c.query_tree(root.root)?;
        let owner = owner.reply()?.owner;
        if owner == x11rb::NONE {
            return Err("compositor disappeared".into());
        }
        let g = geometry.reply()?;
        let desktop =
            IntRect::from_xywh(0, 0, g.width.into(), g.height.into()).ok_or("root size")?;
        if !desktop.contains(&region) {
            return Err("root resized".into());
        }
        // QueryTree includes unmapped children. Removing the registered XIDs
        // before testing visibility also covers a panel opening mid-scan.
        let mut children = tree.reply()?.children;
        for window in huds.iter().flat_map(HudWindows::surfaces) {
            let index = children
                .iter()
                .rposition(|&w| w == window)
                .ok_or("HUD left the root stack")?;
            children.remove(index);
        }

        let layers = self.visible_layers(c, region, children, whole)?;
        Ok(Plan {
            owner,
            desktop,
            layers,
        })
    }

    fn visible_layers(
        &self,
        c: &RustConnection,
        region: IntRect,
        children: Vec<Window>,
        whole: bool,
    ) -> XResult<Vec<Layer>> {
        let root = &c.setup().roots[self.screen];
        // Pipeline attributes and geometry, including override-redirect popups.
        let mut pending = Vec::new();
        for w in children.into_iter().rev() {
            pending.push((w, c.get_window_attributes(w)?, c.get_geometry(w)?));
        }
        let mut layers = Vec::new();
        let mut gaps = vec![region];
        for (window, attrs, geometry) in pending {
            let attrs = attrs.reply()?;
            if attrs.class != WindowClass::INPUT_OUTPUT || attrs.map_state != MapState::VIEWABLE {
                continue;
            }
            let g = geometry.reply()?;

            let area = window_area(&g)?;
            if !gaps.iter().any(|gap| gap.intersect(&area).is_some()) {
                continue;
            }
            let shape = self.contributing_shape(c, window, &g, area, region, &gaps)?;
            if shape.is_empty() {
                continue;
            }
            let argb = if self.opaque.contains(&attrs.visual) && g.depth == root.root_depth {
                for rect in &shape {
                    subtract(&mut gaps, *rect);
                }
                None
            } else if g.depth == 32 {
                let format = self
                    .argb
                    .iter()
                    .find(|(v, _)| *v == attrs.visual)
                    .ok_or("unknown alpha visual")?;
                Some(format.1)
            } else {
                return Err("unsupported X11 visual".into());
            };
            layers.push(Layer {
                window,
                area,
                shape,
                depth: g.depth,
                argb,
            });
            if gaps.is_empty() {
                return Ok(layers);
            }
        }

        if !whole {
            return Ok(layers);
        }
        // Advertised wallpaper pixmaps do not prove what the root displays.
        Err("incomplete opaque client coverage".into())
    }

    fn contributing_shape(
        &self,
        c: &RustConnection,
        window: Window,
        g: &GetGeometryReply,
        area: IntRect,
        region: IntRect,
        gaps: &[IntRect],
    ) -> XResult<Vec<IntRect>> {
        let rectangles = c.shape_get_rectangles(window, SK::BOUNDING)?;
        let opacity = c.get_property(false, window, self.opacity, AtomEnum::ANY, 0, 1)?;
        let shape: Vec<_> = rectangles
            .reply()?
            .rectangles
            .into_iter()
            .filter_map(|r| {
                // Shape coordinates are relative to the inside of the border.
                let rect = IntRect::from_xywh(
                    area.x() + i32::from(g.border_width) + i32::from(r.x),
                    area.y() + i32::from(g.border_width) + i32::from(r.y),
                    r.width.into(),
                    r.height.into(),
                )?
                .intersect(&area)?
                .intersect(&region)?;
                gaps.iter()
                    .any(|gap| gap.intersect(&rect).is_some())
                    .then_some(rect)
            })
            .collect();

        if shape.is_empty() {
            return Ok(shape);
        }
        let opacity = opacity.reply()?;
        if opacity.type_ != x11rb::NONE && property_id(&opacity, AtomEnum::CARDINAL)? != u32::MAX {
            return Err("non-opaque window property".into());
        }

        Ok(shape)
    }
}

fn window_area(g: &GetGeometryReply) -> XResult<IntRect> {
    let border = u32::from(g.border_width);
    let area = IntRect::from_xywh(
        g.x.into(),
        g.y.into(),
        u32::from(g.width) + 2 * border,
        u32::from(g.height) + 2 * border,
    )
    .ok_or("window bounds")?;

    Ok(area)
}

fn property_id(property: &xproto::GetPropertyReply, kind: AtomEnum) -> XResult<u32> {
    if property.type_ != u32::from(kind) || property.format != 32 || property.bytes_after != 0 {
        return Err("invalid X11 property".into());
    }
    Ok(u32::from_ne_bytes(property.value.as_slice().try_into()?))
}

/// Remove only proven opaque pixels. The four remaining strips never overlap.
fn subtract(gaps: &mut Vec<IntRect>, opaque: IntRect) {
    for i in (0..gaps.len()).rev() {
        let gap = gaps[i];
        if let Some(r) = gap.intersect(&opaque) {
            gaps.swap_remove(i);
            gaps.extend(
                [
                    IntRect::from_ltrb(gap.left(), gap.top(), gap.right(), r.top()),
                    IntRect::from_ltrb(gap.left(), r.bottom(), gap.right(), gap.bottom()),
                    IntRect::from_ltrb(gap.left(), r.top(), r.left(), r.bottom()),
                    IntRect::from_ltrb(r.right(), r.top(), gap.right(), r.bottom()),
                ]
                .into_iter()
                .flatten(),
            );
        }
    }
}

struct Scratch {
    size: tiny_skia::IntSize,
    pixmap: PixmapWrapper<Arc<RustConnection>>,
    gc: GcontextWrapper<Arc<RustConnection>>,
    picture: PictureWrapper<Arc<RustConnection>>,
}

fn local(rect: IntRect, origin: IntRect) -> XResult<Rectangle> {
    Ok(Rectangle {
        x: (rect.x() - origin.x()).try_into()?,
        y: (rect.y() - origin.y()).try_into()?,
        width: rect.width().try_into()?,
        height: rect.height().try_into()?,
    })
}

impl Scratch {
    fn new(
        c: &Arc<RustConnection>,
        screen: &xproto::Screen,
        format: Pictformat,
        region: IntRect,
    ) -> XResult<Self> {
        let id = c.generate_id()?;
        c.create_pixmap(
            screen.root_depth,
            id,
            screen.root,
            region.width().try_into()?,
            region.height().try_into()?,
        )?
        .check()?;
        let pixmap = PixmapWrapper::for_pixmap(c.clone(), id);
        let gc = c.generate_id()?;
        c.create_gc(gc, id, &CreateGCAux::new().graphics_exposures(0))?
            .check()?;
        let gc = GcontextWrapper::for_gcontext(c.clone(), gc);
        let picture = c.generate_id()?;
        c.render_create_picture(picture, id, format, &render::CreatePictureAux::new())?
            .check()?;
        let picture = PictureWrapper::for_picture(c.clone(), picture);
        Ok(Self {
            size: region.size(),
            pixmap,
            gc,
            picture,
        })
    }

    fn fill(&self, c: &RustConnection, region: IntRect, color: [u8; 3]) -> XResult<()> {
        let target = self.picture.picture();
        let all = local(region, region)?;
        let [red, green, blue] = color.map(|v| u16::from(v) * 257);
        c.render_set_picture_clip_rectangles(target, 0, 0, &[all])?.check()?;
        let color = render::Color { red, green, blue, alpha: u16::MAX };
        c.render_fill_rectangles(PictOp::SRC, target, color, &[all])?.check()?;
        Ok(())
    }

    fn paint(
        &self,
        c: &RustConnection,
        region: IntRect,
        layer: &Layer,
        pixmap: Pixmap,
    ) -> XResult<()> {
        let rect = region.intersect(&layer.area).ok_or("missing layer")?;
        let src = local(rect, layer.area)?;
        let dst = local(rect, region)?;
        let clip = layer
            .shape
            .iter()
            .map(|r| local(*r, region))
            .collect::<XResult<Vec<_>>>()?;
        if let Some(format) = layer.argb {
            let (picture, created) = PictureWrapper::create_picture_and_get_cookie(
                c,
                pixmap,
                format,
                &render::CreatePictureAux::new(),
            )?;
            created.check()?;
            let target = self.picture.picture();
            c.render_set_picture_clip_rectangles(target, 0, 0, &clip)?
                .check()?;
            c.render_composite(
                PictOp::OVER,
                picture.picture(),
                x11rb::NONE,
                target,
                src.x,
                src.y,
                0,
                0,
                dst.x,
                dst.y,
                dst.width,
                dst.height,
            )?
            .check()?;
        } else {
            let gc = self.gc.gcontext();
            c.set_clip_rectangles(ClipOrdering::UNSORTED, gc, 0, 0, &clip)?
                .check()?;
            c.copy_area(
                pixmap,
                self.pixmap.pixmap(),
                gc,
                src.x,
                src.y,
                dst.x,
                dst.y,
                dst.width,
                dst.height,
            )?
            .check()?;
        }
        Ok(())
    }
}
