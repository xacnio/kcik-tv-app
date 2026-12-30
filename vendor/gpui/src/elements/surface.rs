use crate::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId,
    ObjectFit, Pixels, Style, StyleRefinement, Styled, Window,
};
#[cfg(target_os = "macos")]
use core_video::pixel_buffer::CVPixelBuffer;
use refineable::Refineable;

/// A source of a surface's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurfaceSource {
    /// A macOS image buffer from CoreVideo
    #[cfg(target_os = "macos")]
    Surface(CVPixelBuffer),
    /// A BGRA texture shared from another Direct3D 11 device (Windows), or a picture in memory found by its id
    Shared(SharedTexture),
}

/// A `DXGI_FORMAT_B8G8R8A8_UNORM` texture created on another device with
/// `D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX`.
/// The producer holds key 0 while it writes; the renderer takes key 0 to sample.
/// `id` must change whenever the handle is closed, since handle values are reused.
/// Elsewhere than Windows the handle is unused and `id` names a `kciktv_frames::Frame`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SharedTexture {
    /// The NT handle, valid in this process
    pub handle: isize,
    /// Unique for the life of the handle
    pub id: u64,
    /// Width in pixels
    pub width: u32,
    /// Height in pixels
    pub height: u32,
}

impl From<SharedTexture> for SurfaceSource {
    fn from(value: SharedTexture) -> Self {
        SurfaceSource::Shared(value)
    }
}

#[cfg(target_os = "macos")]
impl From<CVPixelBuffer> for SurfaceSource {
    fn from(value: CVPixelBuffer) -> Self {
        SurfaceSource::Surface(value)
    }
}

/// A surface element.
pub struct Surface {
    source: SurfaceSource,
    object_fit: ObjectFit,
    opacity: f32,
    visible: Option<Bounds<Pixels>>,
    style: StyleRefinement,
}

/// Create a new surface element.
pub fn surface(source: impl Into<SurfaceSource>) -> Surface {
    Surface {
        source: source.into(),
        object_fit: ObjectFit::Contain,
        opacity: 1.0,
        visible: None,
        style: Default::default(),
    }
}

impl Surface {
    /// Set the object fit for the image.
    pub fn object_fit(mut self, object_fit: ObjectFit) -> Self {
        self.object_fit = object_fit;
        self
    }

    /// Set the opacity of the surface's content.
    pub fn surface_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// Draw only the part of the picture inside `visible`, given from the element's own top left corner.
    /// The part is drawn with the element's corner radii, so a picture moved past a rounded edge keeps
    /// round corners where a plain clip would cut them square.
    pub fn visible_part(mut self, visible: Bounds<Pixels>) -> Self {
        self.visible = Some(visible);
        self
    }
}

impl Element for Surface {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.style);
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        match &self.source {
            #[cfg(target_os = "macos")]
            SurfaceSource::Surface(surface) => {
                let size = crate::size(surface.get_width().into(), surface.get_height().into());
                let new_bounds = self.object_fit.get_bounds(bounds, size);
                // TODO: Add support for corner_radii
                window.paint_surface(new_bounds, surface.clone());
            }
            SurfaceSource::Shared(texture) => {
                let size = crate::size(
                    crate::DevicePixels(texture.width as i32),
                    crate::DevicePixels(texture.height as i32),
                );
                let mut new_bounds = self.object_fit.get_bounds(bounds, size);
                let mut source = None;
                // KCIKTV: a covering picture is cut to the element's own box (and keeps its rounded
                // corners there), not left to spill over its edges.
                let visible = self.visible.or_else(|| {
                    matches!(self.object_fit, ObjectFit::Cover)
                        .then(|| Bounds { origin: crate::point(Pixels::ZERO, Pixels::ZERO), size: bounds.size })
                });
                if let Some(visible) = visible {
                    let clip = Bounds { origin: bounds.origin + visible.origin, size: visible.size };
                    let shown = new_bounds.intersect(&clip);
                    if shown.size.width <= Pixels::ZERO || shown.size.height <= Pixels::ZERO {
                        return;
                    }
                    let (full_w, full_h) = (f32::from(new_bounds.size.width), f32::from(new_bounds.size.height));
                    let (sx, sy) = (texture.width as f32 / full_w.max(1.), texture.height as f32 / full_h.max(1.));
                    let x = f32::from(shown.origin.x - new_bounds.origin.x) * sx;
                    let y = f32::from(shown.origin.y - new_bounds.origin.y) * sy;
                    let w = f32::from(shown.size.width) * sx;
                    let h = f32::from(shown.size.height) * sy;
                    source = Some(Bounds {
                        origin: crate::point(crate::DevicePixels(x.round() as i32), crate::DevicePixels(y.round() as i32)),
                        size: crate::size(
                            crate::DevicePixels((w.round() as i32).max(1)),
                            crate::DevicePixels((h.round() as i32).max(1)),
                        ),
                    });
                    new_bounds = shown;
                }
                let mut style = Style::default();
                style.refine(&self.style);
                let corner_radii = style
                    .corner_radii
                    .to_pixels(window.rem_size())
                    .clamp_radii_for_quad_size(new_bounds.size);
                window.paint_shared_texture(new_bounds, corner_radii, self.opacity, *texture, source);
            }
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
}

impl IntoElement for Surface {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Styled for Surface {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
