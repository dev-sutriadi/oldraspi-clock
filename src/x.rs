//! Windows and pixel output over the X11 connection.

use crate::draw::{Canvas, FACE};
use x11rb::{
    connection::{Connection, RequestConnection},
    properties::{WmSizeHints, WmSizeHintsSpecification},
    protocol::xproto::*,
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        UTF8_STRING,
        WM_DELETE_WINDOW,
        WM_PROTOCOLS,
        _NET_ACTIVE_WINDOW,
        _NET_WM_ICON,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _RUZTPI_CLOCK,
    }
}

#[derive(Clone, Copy)]
struct OutputFormat {
    depth: u8,
    bpp: u8,
    pad: u8,
    masks: [u32; 3],
    msb_first: bool,
}

impl OutputFormat {
    fn detect(conn: &impl Connection, screen: &Screen) -> Self {
        let setup = conn.setup();
        let depth = screen.root_depth;
        let (bpp, pad) = setup
            .pixmap_formats
            .iter()
            .find(|f| f.depth == depth)
            .map_or((32, 32), |f| (f.bits_per_pixel, f.scanline_pad));
        let masks = screen
            .allowed_depths
            .iter()
            .flat_map(|d| d.visuals.iter())
            .find(|v| v.visual_id == screen.root_visual)
            .map_or([0xff0000, 0xff00, 0xff], |v| {
                [v.red_mask, v.green_mask, v.blue_mask]
            });
        Self {
            depth,
            bpp,
            pad,
            masks,
            msb_first: setup.image_byte_order == ImageOrder::MSB_FIRST,
        }
    }

    fn pixel(&self, rgb: u32) -> u32 {
        let pack = |channel: u32, mask: u32| {
            if mask == 0 {
                return 0;
            }
            ((channel >> (8 - mask.count_ones().min(8))) << mask.trailing_zeros()) & mask
        };
        pack(rgb >> 16 & 255, self.masks[0])
            | pack(rgb >> 8 & 255, self.masks[1])
            | pack(rgb & 255, self.masks[2])
    }

    fn row_bytes(&self, width: usize) -> usize {
        let pad = (self.pad as usize).max(8);
        (width * self.bpp as usize).div_ceil(pad) * pad / 8
    }

    fn convert_row(&self, src: &[u32], out: &mut Vec<u8>) {
        let start = out.len();
        let bytes = (self.bpp as usize / 8).clamp(1, 4);
        for &rgb in src {
            let value = self.pixel(rgb);
            if self.msb_first {
                out.extend_from_slice(&value.to_be_bytes()[4 - bytes..]);
            } else {
                out.extend_from_slice(&value.to_le_bytes()[..bytes]);
            }
        }
        out.resize(start + self.row_bytes(src.len()), 0);
    }
}

/// A window and what the server already shows of it.
pub struct Surface {
    pub win: Window,
    pub canvas: Canvas,
    shown: Option<Canvas>,
}

impl Surface {
    /// The server lost the contents, for example because another window covered them.
    pub fn expose(&mut self) {
        self.shown = None;
    }
}

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    pub screen: (i32, i32),
    pub a: Atoms,
    gc: Gcontext,
    format: OutputFormat,
    max_request: usize,
    first_key: u8,
    /// Plain and shifted symbol of every key.
    keys: Vec<[u32; 2]>,
}

impl X {
    pub fn open() -> Res<Self> {
        let (conn, n) = RustConnection::connect(None)
            .map_err(|e| format!("Tidak bisa tersambung ke X11 (DISPLAY): {e}"))?;
        let screen = &conn.setup().roots[n];
        let root = screen.root;
        let size = (
            i32::from(screen.width_in_pixels),
            i32::from(screen.height_in_pixels),
        );
        let format = OutputFormat::detect(&conn, screen);
        let a = Atoms::new(&conn)?.reply()?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, root, &CreateGCAux::new().graphics_exposures(0))?;
        let max_request = conn.maximum_request_bytes().min(1 << 18);
        let mut x = X {
            conn,
            root,
            screen: size,
            a,
            gc,
            format,
            max_request,
            first_key: 0,
            keys: Vec::new(),
        };
        x.load_keys()?;
        Ok(x)
    }

    pub fn load_keys(&mut self) -> Res<()> {
        let (min, max) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let map = self.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        self.first_key = min;
        self.keys = map
            .keysyms
            .chunks(usize::from(map.keysyms_per_keycode).max(1))
            .map(|c| [c[0], c.get(1).copied().filter(|&s| s != 0).unwrap_or(c[0])])
            .collect();
        Ok(())
    }

    /// Key symbol of a key press. Keypad keys become their ordinary counterparts.
    pub fn symbol(&self, e: &KeyPressEvent) -> u32 {
        let has = |m: ModMask| u16::from(e.state) & u16::from(m) != 0;
        let index = usize::from(e.detail.saturating_sub(self.first_key));
        let [plain, shifted] = self.keys.get(index).copied().unwrap_or([0, 0]);
        let keypad = (0xff80..=0xffbf).contains(&plain);
        let shift = has(ModMask::SHIFT) != (keypad && has(ModMask::M2));
        let caps = has(ModMask::LOCK) && (0x61..=0x7a).contains(&plain);
        let symbol = if caps && !shift {
            plain - 0x20
        } else if shift {
            shifted
        } else {
            plain
        };
        match symbol {
            0xff8d => 0xff0d,
            0xff96..=0xff99 => symbol - 0xff96 + 0xff51,
            0xffaa..=0xffb9 => symbol - 0xff80,
            _ => symbol,
        }
    }

    /// Creates a fixed-size window in the middle of the screen; `map` shows it.
    pub fn window(&self, w: i32, h: i32, title: &str, parent: Option<Window>) -> Res<Surface> {
        let win = self.conn.generate_id()?;
        let (px, py) = (((self.screen.0 - w) / 2).max(0), ((self.screen.1 - h) / 2).max(0));
        let hints = WmSizeHints {
            position: Some((WmSizeHintsSpecification::ProgramSpecified, px, py)),
            min_size: Some((w, h)),
            max_size: Some((w, h)),
            ..Default::default()
        };
        self.conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            win,
            self.root,
            px as i16,
            py as i16,
            w as u16,
            h as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .background_pixel(self.format.pixel(FACE))
                .event_mask(
                    EventMask::EXPOSURE
                        | EventMask::KEY_PRESS
                        | EventMask::BUTTON_PRESS
                        | EventMask::BUTTON_RELEASE,
                ),
        )?;
        let (c, a) = (&self.conn, &self.a);
        let set32 = |p: Atom, t: AtomEnum, v: &[u32]| c.change_property32(PropMode::REPLACE, win, p, t, v);
        c.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"rclock\0Rclock\0",
        )?;
        set32(a.WM_PROTOCOLS, AtomEnum::ATOM, &[a.WM_DELETE_WINDOW])?;
        set32(a._NET_WM_ICON, AtomEnum::CARDINAL, &crate::icons::net_wm_icon())?;
        if let Some(p) = parent {
            set32(AtomEnum::WM_TRANSIENT_FOR.into(), AtomEnum::WINDOW, &[p])?;
            set32(
                a._NET_WM_WINDOW_TYPE,
                AtomEnum::ATOM,
                &[a._NET_WM_WINDOW_TYPE_DIALOG],
            )?;
        }
        hints.set_normal_hints(c, win)?;
        self.set_title(win, title)?;
        Ok(Surface {
            win,
            canvas: Canvas::new(w, h),
            shown: None,
        })
    }

    pub fn set_title(&self, win: Window, title: &str) -> Res<()> {
        let c = &self.conn;
        let text = title.as_bytes();
        c.change_property8(
            PropMode::REPLACE,
            win,
            self.a._NET_WM_NAME,
            self.a.UTF8_STRING,
            text,
        )?;
        c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, text)?;
        Ok(())
    }

    /// Shows a window and brings it to the front.
    pub fn map(&self, win: Window) -> Res<()> {
        self.conn.map_window(win)?;
        self.conn
            .configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
        // Source 2: asked for by the user.
        self.to_root(win, self.a._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0])
    }

    /// Hides a top-level window, telling the window manager (ICCCM 4.1.4).
    pub fn withdraw(&self, win: Window) -> Res<()> {
        self.conn.unmap_window(win)?;
        let event = UnmapNotifyEvent {
            response_type: UNMAP_NOTIFY_EVENT,
            sequence: 0,
            event: self.root,
            window: win,
            from_configure: false,
        };
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn.send_event(false, self.root, mask, event)?;
        Ok(())
    }

    pub fn to_root(&self, win: Window, kind: Atom, data: [u32; 5]) -> Res<()> {
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn.send_event(
            false,
            self.root,
            mask,
            ClientMessageEvent::new(32, win, kind, data),
        )?;
        Ok(())
    }

    /// Sends the part of the drawing that the server does not show yet.
    pub fn present(&self, s: &mut Surface) -> Res<()> {
        let changed = match &s.shown {
            Some(old) => s.canvas.changed(old),
            None => Some(crate::draw::Rect::new(0, 0, s.canvas.w, s.canvas.h)),
        };
        let Some(r) = changed else { return Ok(()) };
        let row_bytes = self.format.row_bytes(r.w as usize);
        let max_rows = ((self.max_request - 64) / row_bytes).max(1) as i32;
        let mut data = Vec::with_capacity(row_bytes * max_rows.min(r.h) as usize);
        let mut y = r.y;
        while y < r.y + r.h {
            let rows = max_rows.min(r.y + r.h - y);
            data.clear();
            for j in y..y + rows {
                let i = (j * s.canvas.w + r.x) as usize;
                self.format
                    .convert_row(&s.canvas.px[i..i + r.w as usize], &mut data);
            }
            self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                s.win,
                self.gc,
                r.w as u16,
                rows as u16,
                r.x as i16,
                y as i16,
                0,
                self.format.depth,
                &data,
            )?;
            y += rows;
        }
        s.shown = Some(s.canvas.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_16_bit_rows_with_padding() {
        let format = OutputFormat {
            depth: 16,
            bpp: 16,
            pad: 32,
            masks: [0xf800, 0x07e0, 0x001f],
            msb_first: false,
        };
        let mut out = Vec::new();
        format.convert_row(&[0xff0000, 0x00ff00, 0x0000ff], &mut out);
        assert_eq!(out, [0x00, 0xf8, 0xe0, 0x07, 0x1f, 0x00, 0, 0]);
    }
}
