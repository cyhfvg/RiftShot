//! Windows `FastStone`-style multi-image stitcher controller and persistent native Win32 Stitcher window.

use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaImage;
use riftshot_core::stitch::{StitchConfig, StitchPlan, StitchQueue};

/// Portable controller wrapping [`StitchQueue`], [`StitchConfig`], and display labels for the Windows Stitcher window.
#[derive(Debug, Default)]
pub struct WinStitchController {
    queue: StitchQueue,
    labels: Vec<String>,
    config: StitchConfig,
}

impl WinStitchController {
    /// Creates an empty [`WinStitchController`] with default vertical centered settings.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`WinStitchController`] - Initialized stitcher state.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let ctrl = WinStitchController::new();
    /// assert!(ctrl.queue().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrows the underlying [`StitchQueue`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `&StitchQueue` - Queue reference.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// assert_eq!(WinStitchController::new().queue().len(), 0);
    /// ```
    #[must_use]
    pub const fn queue(&self) -> &StitchQueue {
        &self.queue
    }

    /// Mutably borrows the underlying [`StitchQueue`] for direct add/reorder/remove/clear operations.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `&mut StitchQueue` - Mutable queue reference.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.queue().len(), 1);
    /// ```
    pub fn queue_mut(&mut self) -> &mut StitchQueue {
        &mut self.queue
    }

    /// Borrows the active [`StitchConfig`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `&StitchConfig` - Active stitch configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// assert_eq!(WinStitchController::new().config().gap, 0);
    /// ```
    #[must_use]
    pub const fn config(&self) -> &StitchConfig {
        &self.config
    }

    /// Mutably borrows the active [`StitchConfig`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `&mut StitchConfig` - Mutable stitch configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.config_mut().gap = 12;
    /// ```
    pub fn config_mut(&mut self) -> &mut StitchConfig {
        &mut self.config
    }

    /// Synchronizes internal label metadata length with `self.queue.len()`.
    ///
    /// Ensures callers that mutate [`Self::queue_mut`] directly still see well-formed labels.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - Adjusts `self.labels` length in place.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible sync.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.sync_labels();
    /// ```
    fn sync_labels(&mut self) {
        let qlen = self.queue.len();
        if self.labels.len() > qlen {
            self.labels.truncate(qlen);
        }
        while self.labels.len() < qlen {
            let idx = self.labels.len() + 1;
            self.labels.push(format!("Capture #{idx}"));
        }
    }

    /// Appends an image with an optional display label to the stitch queue.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `image` - RGBA8 image to enqueue.
    /// * `label` - Optional entry name (defaults to `"Capture #N"`).
    ///
    /// # Returns
    /// * `usize` - Zero-based index of the inserted entry.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible append.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// let idx = ctrl.push_labeled(RgbaImage::filled(100, 50, RgbaColor::white()).unwrap(), None);
    /// assert_eq!(idx, 0);
    /// assert_eq!(ctrl.entries_summary(), vec!["1. Capture #1  (100×50)"]);
    /// ```
    pub fn push_labeled(&mut self, image: RgbaImage, label: Option<String>) -> usize {
        self.sync_labels();
        let idx = self.queue.push(image);
        let name = label.unwrap_or_else(|| format!("Capture #{}", idx + 1));
        self.labels.push(name);
        idx
    }

    /// Moves the queued entry at `index` up one slot while keeping its label synchronized.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `index` - Zero-based index to move upward.
    ///
    /// # Returns
    /// * `bool` - `true` when the item moved.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds or index `0` returns `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), Some("A".into()));
    /// ctrl.push_labeled(RgbaImage::filled(20, 20, RgbaColor::black()).unwrap(), Some("B".into()));
    /// assert!(ctrl.move_up(1));
    /// assert_eq!(ctrl.entries_summary()[0], "1. B  (20×20)");
    /// ```
    pub fn move_up(&mut self, index: usize) -> bool {
        self.sync_labels();
        if self.queue.move_up(index) {
            self.labels.swap(index, index - 1);
            true
        } else {
            false
        }
    }

    /// Moves the queued entry at `index` down one slot while keeping its label synchronized.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `index` - Zero-based index to move downward.
    ///
    /// # Returns
    /// * `bool` - `true` when the item moved.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds or last index returns `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), Some("A".into()));
    /// ctrl.push_labeled(RgbaImage::filled(20, 20, RgbaColor::black()).unwrap(), Some("B".into()));
    /// assert!(ctrl.move_down(0));
    /// assert_eq!(ctrl.entries_summary()[0], "1. B  (20×20)");
    /// ```
    pub fn move_down(&mut self, index: usize) -> bool {
        self.sync_labels();
        if self.queue.move_down(index) {
            self.labels.swap(index, index + 1);
            true
        } else {
            false
        }
    }

    /// Removes the queued entry at `index` and its associated label.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `index` - Zero-based index to remove.
    ///
    /// # Returns
    /// * `bool` - `true` if an entry was removed.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds returns `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), None);
    /// assert!(ctrl.remove_at(0));
    /// assert!(ctrl.queue().is_empty());
    /// ```
    pub fn remove_at(&mut self, index: usize) -> bool {
        self.sync_labels();
        if self.queue.remove(index).is_some() {
            if index < self.labels.len() {
                self.labels.remove(index);
            }
            true
        } else {
            false
        }
    }

    /// Clears all queued images and their labels.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - Empties the queue and labels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible clear.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.clear();
    /// assert!(ctrl.queue().is_empty());
    /// ```
    pub fn clear(&mut self) {
        self.queue.clear();
        self.labels.clear();
    }

    /// Formats human-readable queue rows (`"1. Capture #1  (800×600)"`) for UI list rendering.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Vec<String>` - Ordered list of formatted display lines matching the stitch queue.
    ///
    /// # Errors / Exceptions
    /// * None. Synthesizes fallback labels if any entry lacks an explicit label.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(320, 240, RgbaColor::white()).unwrap(), Some("shot.png".into()));
    /// assert_eq!(ctrl.entries_summary(), vec!["1. shot.png  (320×240)"]);
    /// ```
    #[must_use]
    pub fn entries_summary(&self) -> Vec<String> {
        self.queue
            .dimensions()
            .into_iter()
            .enumerate()
            .map(|(idx, (w, h))| {
                let fallback = format!("Capture #{}", idx + 1);
                let label = self
                    .labels
                    .get(idx)
                    .map_or(fallback.as_str(), String::as_str);
                format!("{}. {}  ({}×{})", idx + 1, label, w, h)
            })
            .collect()
    }

    /// Estimates output dimensions and checks memory safety limits before rendering.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `CoreResult<StitchPlan>` - Validated stitch layout plan.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptyStitchInput`] or
    ///   [`riftshot_core::error::CoreError::StitchMemoryLimitExceeded`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(100, 40, RgbaColor::white()).unwrap());
    /// let plan = ctrl.estimate().unwrap();
    /// assert_eq!((plan.output_width, plan.output_height), (100, 40));
    /// ```
    pub fn estimate(&self) -> CoreResult<StitchPlan> {
        self.queue.estimate(&self.config)
    }

    /// Renders all queued images into one stitched [`RgbaImage`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Stitched output image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptyStitchInput`] or
    ///   [`riftshot_core::error::CoreError::StitchMemoryLimitExceeded`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(20, 10, RgbaColor::white()).unwrap());
    /// ctrl.queue_mut().push(RgbaImage::filled(20, 15, RgbaColor::black()).unwrap());
    /// let out = ctrl.render().unwrap();
    /// assert_eq!(out.height(), 25);
    /// ```
    pub fn render(&self) -> CoreResult<RgbaImage> {
        self.queue.render(&self.config)
    }
}

/// Native Win32 persistent Multi-Image Stitcher panel window with live preview, queue management, and OOM guard.
#[cfg(windows)]
pub mod win32 {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Result, anyhow};
    use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    use riftshot_core::stitch::{ResizeStrategy, StitchAlignment, StitchDirection};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleBitmap,
        CreateCompatibleDC, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint,
        HALFTONE, HBRUSH, HFONT, InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkColor,
        SetBkMode, SetBrushOrgEx, SetStretchBltMode, SetTextColor, StretchDIBits, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BN_CLICKED, BS_OWNERDRAW, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
        CBN_SELCHANGE, CBS_DROPDOWNLIST, CBS_HASSTRINGS, CreateWindowExW, DefWindowProcW,
        DestroyWindow, EN_CHANGE, ES_AUTOHSCROLL, ES_NUMBER, GetClientRect, IDC_ARROW, IsIconic,
        IsWindow, IsWindowVisible, LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, LB_SETCURSEL,
        LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, LoadCursorW, MINMAXINFO, MoveWindow, RegisterClassW,
        SW_HIDE, SW_RESTORE, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowTextW,
        ShowWindow, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM,
        WM_ERASEBKGND, WM_GETMINMAXINFO, WM_PAINT, WM_SIZE, WNDCLASSW, WS_BORDER, WS_CHILD,
        WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP,
        WS_VISIBLE, WS_VSCROLL,
    };

    /// Standard Win32 `STATIC` control style preventing `&` mnemonic parsing.
    const SS_NOPREFIX_STYLE: u32 = 0x0080;
    /// Standard Win32 `STATIC` control style truncating overflowing text with an ellipsis.
    const SS_ENDELLIPSIS_STYLE: u32 = 0x4000;

    use super::WinStitchController;
    use crate::screen::{
        rgba_to_bgra, to_wide_null,
        win32::{copy_image_to_clipboard, open_images_dialog, save_image_dialog},
    };
    use crate::ui::gdi::{
        apply_control_font, center_window_on_cursor_monitor, choose_color_dialog, create_ui_font,
        draw_centered_label, draw_checkerboard, draw_color_swatch_button, draw_modern_button,
        fill_solid_rect, get_window_dpi, read_window_text, show_error_box,
    };
    use crate::ui::{StitcherLayout, UiRect, fit_aspect_rect, rgb_to_colorref, scale_for_dpi};

    const ID_QUEUE_LIST: u16 = 2001;
    const ID_BTN_CAPTURE: u16 = 2002;
    const ID_BTN_IMPORT: u16 = 2003;
    const ID_BTN_CLEAR: u16 = 2004;
    const ID_BTN_UP: u16 = 2005;
    const ID_BTN_DOWN: u16 = 2006;
    const ID_BTN_REMOVE: u16 = 2007;
    const ID_CMB_DIRECTION: u16 = 2010;
    const ID_CMB_ALIGNMENT: u16 = 2011;
    const ID_CMB_RESIZE: u16 = 2012;
    const ID_EDIT_GAP: u16 = 2013;
    const ID_EDIT_PADDING: u16 = 2014;
    const ID_CMB_BG: u16 = 2015;
    const ID_BTN_BG_COLOR: u16 = 2016;
    const ID_LBL_SUMMARY: u16 = 2020;
    const ID_BTN_REFRESH: u16 = 2030;
    const ID_BTN_COPY: u16 = 2031;
    const ID_BTN_EDIT: u16 = 2032;
    const ID_BTN_SAVE: u16 = 2033;

    const PANEL_BG: RgbaColor = RgbaColor::rgb(245, 247, 250);

    /// Child control handles belonging to the persistent Multi-Image Stitcher window.
    #[derive(Clone, Copy)]
    struct StitchControls {
        hwnd: HWND,
        lbl_queue: HWND,
        list_box: HWND,
        btn_capture: HWND,
        btn_import: HWND,
        btn_clear: HWND,
        btn_up: HWND,
        btn_down: HWND,
        btn_remove: HWND,
        lbl_dir: HWND,
        cmb_dir: HWND,
        lbl_align: HWND,
        cmb_align: HWND,
        lbl_resize: HWND,
        cmb_resize: HWND,
        lbl_gap: HWND,
        edit_gap: HWND,
        lbl_pad: HWND,
        edit_pad: HWND,
        lbl_bg: HWND,
        cmb_bg: HWND,
        btn_bg_color: HWND,
        lbl_summary: HWND,
        preview_hwnd: HWND,
        btn_refresh: HWND,
        btn_copy: HWND,
        btn_edit: HWND,
        btn_save: HWND,
    }

    /// Persistent stitcher state shared between the tray menu, overlay, editor, and stitcher panel.
    struct StitcherRuntime {
        ctrl: WinStitchController,
        custom_bg: RgbaColor,
        controls: Option<StitchControls>,
        ui_font: HFONT,
        bold_font: HFONT,
        mono_font: HFONT,
        panel_brush: HBRUSH,
        dpi: u32,
        syncing_controls: bool,
        summary_is_error: bool,
        last_rendered: Option<RgbaImage>,
        preview_bgra: Option<(u32, u32, Vec<u8>)>,
    }

    impl StitcherRuntime {
        /// Creates a fresh runtime with macOS-matching initial gap (`8px`) and padding (`12px`).
        ///
        /// # Arguments
        /// * None.
        ///
        /// # Returns
        /// * [`StitcherRuntime`] - Uninitialized window runtime ready for lazy creation.
        ///
        /// # Errors / Exceptions
        /// * None. Infallible constructor.
        ///
        /// # Examples
        /// ```ignore
        /// let rt = StitcherRuntime::new();
        /// ```
        fn new() -> Self {
            let mut ctrl = WinStitchController::new();
            ctrl.config_mut().gap = 8;
            ctrl.config_mut().padding = 12;
            Self {
                ctrl,
                custom_bg: RgbaColor::white(),
                controls: None,
                ui_font: ptr::null_mut(),
                bold_font: ptr::null_mut(),
                mono_font: ptr::null_mut(),
                panel_brush: ptr::null_mut(),
                dpi: 96,
                syncing_controls: false,
                summary_is_error: false,
                last_rendered: None,
                preview_bgra: None,
            }
        }
    }

    thread_local! {
        static STITCHER: RefCell<StitcherRuntime> = RefCell::new(StitcherRuntime::new());
    }

    /// Returns the number of images currently queued in the Windows Stitcher.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `usize` - Number of queued images.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```ignore
    /// let count = stitch_queue_len();
    /// ```
    #[must_use]
    pub fn stitch_queue_len() -> usize {
        STITCHER.with(|slot| slot.borrow().ctrl.queue().len())
    }

    /// Clears all images from the Windows Stitcher queue and refreshes the window if open.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Clears queue and updates UI.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// clear_stitch_queue();
    /// ```
    pub fn clear_stitch_queue() {
        STITCHER.with(|slot| {
            slot.borrow_mut().ctrl.clear();
        });
        sync_queue_listbox(None);
        refresh_estimate_and_preview();
    }

    /// Appends `image` to the stitch queue, refreshes the live preview, and opens/focuses the Stitcher window.
    ///
    /// # Arguments
    /// * `image` - Cropped or annotated RGBA8 image to append.
    /// * `label` - Optional display name shown in the queue list (defaults to `"Capture #N"`).
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` when the Stitcher window is visible and refreshed.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if Win32 window creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// append_image_and_show(img, Some("Annotated".into()))?;
    /// ```
    pub fn append_image_and_show(image: RgbaImage, label: Option<String>) -> Result<()> {
        let new_idx = STITCHER.with(|slot| slot.borrow_mut().ctrl.push_labeled(image, label));
        show_stitcher_window()?;
        sync_queue_listbox(Some(new_idx));
        refresh_estimate_and_preview();
        Ok(())
    }

    /// Renders and exports the current stitch queue immediately (copy to clipboard + Save dialog).
    ///
    /// # Arguments
    /// * `owner` - Owner window handle for dialogs.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` on export or user cancellation.
    ///
    /// # Safety
    /// * `owner` must be null or a valid live Win32 `HWND`.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if the queue is empty, exceeds OOM limits, or file save fails.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is a live tray window handle.
    /// unsafe { export_stitch_queue_direct(hwnd)? };
    /// ```
    pub unsafe fn export_stitch_queue_direct(owner: HWND) -> Result<()> {
        let rendered = STITCHER.with(|slot| slot.borrow().ctrl.render())?;
        // SAFETY: Caller guarantees `owner` is valid.
        let _ = unsafe { copy_image_to_clipboard(owner, &rendered) };
        // SAFETY: Caller guarantees `owner` is valid.
        let _ = unsafe { save_image_dialog(owner, &rendered, "RiftShot-Stitched.png")? };
        Ok(())
    }

    /// Opens or brings to front the persistent Multi-Image Stitcher window.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` when the window is active.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if Win32 window class registration or creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// show_stitcher_window()?;
    /// ```
    pub fn show_stitcher_window() -> Result<()> {
        let existing = STITCHER.with(|slot| slot.borrow().controls.map(|c| c.hwnd));
        if let Some(hwnd) = existing {
            // SAFETY: Validating handle before showing/restoring.
            if unsafe { IsWindow(hwnd) } != 0 {
                sync_queue_listbox(None);
                refresh_estimate_and_preview();
                // SAFETY: Restoring if minimized and bringing existing stitcher window to foreground.
                unsafe {
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    } else {
                        ShowWindow(hwnd, SW_SHOW);
                    }
                    SetForegroundWindow(hwnd);
                }
                return Ok(());
            }
        }

        create_stitcher_window()?;
        sync_queue_listbox(None);
        refresh_estimate_and_preview();
        if let Some(hwnd) = STITCHER.with(|slot| slot.borrow().controls.map(|c| c.hwnd)) {
            // SAFETY: Presenting newly created Stitcher window.
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
            }
        }
        Ok(())
    }

    /// Temporarily hides the Stitcher window if currently visible so `Capture+` does not capture it.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `bool` - `true` if the Stitcher window was visible and hidden.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let was_visible = hide_stitcher_for_capture();
    /// ```
    pub fn hide_stitcher_for_capture() -> bool {
        let hwnd = STITCHER.with(|slot| slot.borrow().controls.map(|c| c.hwnd));
        if let Some(h) = hwnd {
            // SAFETY: Checking visibility and hiding live window handle.
            unsafe {
                if IsWindow(h) != 0 && IsWindowVisible(h) != 0 {
                    ShowWindow(h, SW_HIDE);
                    return true;
                }
            }
        }
        false
    }

    /// Destroys the persistent Stitcher window and frees its GDI resources during application shutdown.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Cleans up HWND and GDI objects.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// destroy_stitcher_window();
    /// ```
    pub fn destroy_stitcher_window() {
        let hwnd = STITCHER.with(|slot| slot.borrow().controls.map(|c| c.hwnd));
        if let Some(h) = hwnd {
            // SAFETY: Destroying live Stitcher window during shutdown.
            unsafe {
                if IsWindow(h) != 0 {
                    DestroyWindow(h);
                }
            }
        }
        cleanup_stitcher_gdi();
    }

    /// Releases GDI fonts and brushes held by the Stitcher runtime.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Deletes any non-null GDI handles.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// cleanup_stitcher_gdi();
    /// ```
    fn cleanup_stitcher_gdi() {
        let handles = STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            let res = (rt.ui_font, rt.bold_font, rt.mono_font, rt.panel_brush);
            rt.ui_font = ptr::null_mut();
            rt.bold_font = ptr::null_mut();
            rt.mono_font = ptr::null_mut();
            rt.panel_brush = ptr::null_mut();
            rt.controls = None;
            res
        });
        // SAFETY: Deleting previously created GDI objects after window destruction.
        unsafe {
            if !handles.0.is_null() {
                DeleteObject(handles.0);
            }
            if !handles.1.is_null() {
                DeleteObject(handles.1);
            }
            if !handles.2.is_null() {
                DeleteObject(handles.2);
            }
            if !handles.3.is_null() {
                DeleteObject(handles.3);
            }
        }
    }

    /// Creates the top-level Stitcher window and all sidebar/preview/export child controls.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` on successful creation.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if `CreateWindowExW` fails.
    ///
    /// # Examples
    /// ```ignore
    /// create_stitcher_window()?;
    /// ```
    fn create_stitcher_window() -> Result<()> {
        // SAFETY: Null returns current executable module handle.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let main_cls = to_wide_null("RiftShotStitcherWindowClass");
        let preview_cls = to_wide_null("RiftShotStitchPreviewClass");

        // SAFETY: `CreateSolidBrush` creates the background brush owned by `StitcherRuntime`.
        let panel_brush = unsafe { CreateSolidBrush(rgb_to_colorref(PANEL_BG)) };

        let wc_main = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(stitcher_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            // SAFETY: Standard Win32 arrow cursor.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            hbrBackground: panel_brush,
            lpszMenuName: ptr::null(),
            lpszClassName: main_cls.as_ptr(),
        };
        let wc_preview = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(stitch_preview_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            // SAFETY: Standard Win32 arrow cursor.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: preview_cls.as_ptr(),
        };
        // SAFETY: Both window class descriptors are fully initialized with static window procedures.
        unsafe {
            RegisterClassW(&wc_main);
            RegisterClassW(&wc_preview);
        }

        let title = to_wide_null("RiftShot Multi-Image Stitcher");
        // SAFETY: Creating main resizable Stitcher window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                main_cls.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                100,
                100,
                980,
                640,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            if !panel_brush.is_null() {
                // SAFETY: Releasing unused brush on creation failure.
                unsafe { DeleteObject(panel_brush) };
            }
            return Err(anyhow!("CreateWindowExW failed for Multi-Image Stitcher"));
        }

        // SAFETY: `hwnd` is a newly created live window handle.
        let dpi = unsafe { get_window_dpi(hwnd) };
        let win_w = scale_for_dpi(980, dpi);
        let win_h = scale_for_dpi(640, dpi);
        // SAFETY: Sizing, clamping to monitor work area, and centering on active cursor monitor.
        unsafe {
            center_window_on_cursor_monitor(hwnd, win_w, win_h);
        }

        let ui_font = create_ui_font(scale_for_dpi(14, dpi), false, false);
        let bold_font = create_ui_font(scale_for_dpi(14, dpi), true, false);
        let mono_font = create_ui_font(scale_for_dpi(14, dpi), true, true);

        let static_cls = to_wide_null("STATIC");
        let list_cls = to_wide_null("LISTBOX");
        let btn_cls = to_wide_null("BUTTON");
        let combo_cls = to_wide_null("COMBOBOX");
        let edit_cls = to_wide_null("EDIT");
        let empty = to_wide_null("");

        // Helper closure to create child controls cleanly
        let make_static = |text: &str, id: u16, extra_style: u32| -> HWND {
            let wtext = to_wide_null(text);
            // SAFETY: Creating child STATIC control inside `hwnd`.
            unsafe {
                CreateWindowExW(
                    0,
                    static_cls.as_ptr(),
                    wtext.as_ptr(),
                    WS_CHILD | WS_VISIBLE | SS_NOPREFIX_STYLE | extra_style,
                    0,
                    0,
                    10,
                    10,
                    hwnd,
                    usize::from(id) as *mut c_void,
                    hinstance,
                    ptr::null(),
                )
            }
        };
        let make_btn = |text: &str, id: u16, owner_draw: bool| -> HWND {
            let wtext = to_wide_null(text);
            let style = if owner_draw {
                BS_OWNERDRAW as u32
            } else {
                BS_PUSHBUTTON as u32
            };
            // SAFETY: Creating child BUTTON control inside `hwnd`.
            unsafe {
                CreateWindowExW(
                    0,
                    btn_cls.as_ptr(),
                    wtext.as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                    0,
                    0,
                    10,
                    10,
                    hwnd,
                    usize::from(id) as *mut c_void,
                    hinstance,
                    ptr::null(),
                )
            }
        };
        let make_combo = |id: u16, items: &[&str], selected: usize| -> HWND {
            // SAFETY: Creating child COMBOBOX control inside `hwnd`.
            let h = unsafe {
                CreateWindowExW(
                    0,
                    combo_cls.as_ptr(),
                    empty.as_ptr(),
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_TABSTOP
                        | WS_VSCROLL
                        | (CBS_DROPDOWNLIST | CBS_HASSTRINGS) as u32,
                    0,
                    0,
                    10,
                    scale_for_dpi(160, dpi),
                    hwnd,
                    usize::from(id) as *mut c_void,
                    hinstance,
                    ptr::null(),
                )
            };
            for item in items {
                let wi = to_wide_null(item);
                // SAFETY: Appending UTF-16 choice to ComboBox.
                unsafe { SendMessageW(h, CB_ADDSTRING, 0, wi.as_ptr() as LPARAM) };
            }
            // SAFETY: Selecting initial ComboBox item.
            unsafe { SendMessageW(h, CB_SETCURSEL, selected, 0) };
            h
        };
        let make_num_edit = |id: u16, initial: &str| -> HWND {
            let wi = to_wide_null(initial);
            // SAFETY: Creating numeric EDIT control inside `hwnd`.
            unsafe {
                CreateWindowExW(
                    WS_EX_CLIENTEDGE,
                    edit_cls.as_ptr(),
                    wi.as_ptr(),
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_TABSTOP
                        | WS_BORDER
                        | (ES_AUTOHSCROLL | ES_NUMBER) as u32,
                    0,
                    0,
                    10,
                    10,
                    hwnd,
                    usize::from(id) as *mut c_void,
                    hinstance,
                    ptr::null(),
                )
            }
        };

        let (init_gap, init_pad, init_dir, init_align, init_resize) = STITCHER.with(|slot| {
            let cfg = *slot.borrow().ctrl.config();
            let dir_idx = match cfg.direction {
                StitchDirection::Vertical => 0,
                StitchDirection::Horizontal => 1,
            };
            let align_idx = match cfg.alignment {
                StitchAlignment::Start => 0,
                StitchAlignment::Center => 1,
                StitchAlignment::End => 2,
            };
            let resize_idx = match cfg.resize_strategy {
                ResizeStrategy::MatchMax => 1,
                ResizeStrategy::MatchMin => 2,
                ResizeStrategy::MatchFirst => 3,
                ResizeStrategy::None | ResizeStrategy::FixedCrossAxis(_) => 0,
            };
            (
                cfg.gap.to_string(),
                cfg.padding.to_string(),
                dir_idx,
                align_idx,
                resize_idx,
            )
        });

        STITCHER.with(|slot| slot.borrow_mut().syncing_controls = true);

        let lbl_queue = make_static("Image Queue (select row + Up/Down)", 0, 0);
        // SAFETY: Creating child LISTBOX control inside `hwnd`.
        let list_box = unsafe {
            CreateWindowExW(
                WS_EX_CLIENTEDGE,
                list_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | WS_BORDER
                    | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
                0,
                0,
                10,
                10,
                hwnd,
                usize::from(ID_QUEUE_LIST) as *mut c_void,
                hinstance,
                ptr::null(),
            )
        };
        let btn_capture = make_btn("Capture+", ID_BTN_CAPTURE, true);
        let btn_import = make_btn("Import...", ID_BTN_IMPORT, true);
        let btn_clear = make_btn("Clear", ID_BTN_CLEAR, true);
        let btn_up = make_btn("Up", ID_BTN_UP, true);
        let btn_down = make_btn("Down", ID_BTN_DOWN, true);
        let btn_remove = make_btn("Remove", ID_BTN_REMOVE, true);

        let lbl_dir = make_static("Direction:", 0, 0);
        let cmb_dir = make_combo(ID_CMB_DIRECTION, &["Vertical", "Horizontal"], init_dir);
        let lbl_align = make_static("Alignment:", 0, 0);
        let cmb_align = make_combo(
            ID_CMB_ALIGNMENT,
            &["Start (Left/Top)", "Center", "End (Right/Bottom)"],
            init_align,
        );
        let lbl_resize = make_static("Resize:", 0, 0);
        let cmb_resize = make_combo(
            ID_CMB_RESIZE,
            &["Original Size", "Match Max", "Match Min", "Match First"],
            init_resize,
        );
        let lbl_gap = make_static("Gap (px):", 0, 0);
        let edit_gap = make_num_edit(ID_EDIT_GAP, &init_gap);
        let lbl_pad = make_static("Padding (px):", 0, 0);
        let edit_pad = make_num_edit(ID_EDIT_PADDING, &init_pad);
        let lbl_bg = make_static("Background:", 0, 0);
        let cmb_bg = make_combo(
            ID_CMB_BG,
            &["White", "Dark Gray", "Transparent", "Custom"],
            0,
        );
        let btn_bg_color = make_btn("", ID_BTN_BG_COLOR, true);

        let lbl_summary = make_static(
            "Queue is empty. Add captures or import images.",
            ID_LBL_SUMMARY,
            SS_ENDELLIPSIS_STYLE,
        );
        // SAFETY: Creating custom preview canvas child window inside `hwnd`.
        let preview_hwnd = unsafe {
            CreateWindowExW(
                0,
                preview_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                10,
                10,
                hwnd,
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        let btn_refresh = make_btn("Refresh Preview", ID_BTN_REFRESH, true);
        let btn_copy = make_btn("Copy", ID_BTN_COPY, true);
        let btn_edit = make_btn("Open in Editor", ID_BTN_EDIT, true);
        let btn_save = make_btn("Save...", ID_BTN_SAVE, true);

        let controls = StitchControls {
            hwnd,
            lbl_queue,
            list_box,
            btn_capture,
            btn_import,
            btn_clear,
            btn_up,
            btn_down,
            btn_remove,
            lbl_dir,
            cmb_dir,
            lbl_align,
            cmb_align,
            lbl_resize,
            cmb_resize,
            lbl_gap,
            edit_gap,
            lbl_pad,
            edit_pad,
            lbl_bg,
            cmb_bg,
            btn_bg_color,
            lbl_summary,
            preview_hwnd,
            btn_refresh,
            btn_copy,
            btn_edit,
            btn_save,
        };

        // Apply clear UI fonts across every child control
        // SAFETY: All child handles and fonts are freshly created on this thread.
        unsafe {
            apply_control_font(lbl_queue, bold_font);
            for h in [
                list_box,
                btn_capture,
                btn_import,
                btn_clear,
                btn_up,
                btn_down,
                btn_remove,
                lbl_dir,
                cmb_dir,
                lbl_align,
                cmb_align,
                lbl_resize,
                cmb_resize,
                lbl_gap,
                edit_gap,
                lbl_pad,
                edit_pad,
                lbl_bg,
                cmb_bg,
                btn_bg_color,
                btn_refresh,
                btn_copy,
                btn_edit,
                btn_save,
            ] {
                apply_control_font(h, ui_font);
            }
            apply_control_font(lbl_summary, mono_font);
        }

        STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            rt.controls = Some(controls);
            rt.ui_font = ui_font;
            rt.bold_font = bold_font;
            rt.mono_font = mono_font;
            rt.panel_brush = panel_brush;
            rt.dpi = dpi;
            rt.syncing_controls = false;
        });

        layout_stitcher_controls(hwnd);
        Ok(())
    }

    /// Repositions every child control inside the Stitcher window for its current client area and DPI.
    ///
    /// # Arguments
    /// * `hwnd` - Stitcher top-level window handle.
    ///
    /// # Returns
    /// * `()` - Moves all child windows cleanly.
    ///
    /// # Errors / Exceptions
    /// * None. No-op if controls are not initialized.
    ///
    /// # Examples
    /// ```ignore
    /// layout_stitcher_controls(hwnd);
    /// ```
    fn layout_stitcher_controls(hwnd: HWND) {
        let Some((c, dpi)) = STITCHER.with(|slot| {
            let rt = slot.borrow();
            rt.controls.map(|ctrl| (ctrl, rt.dpi))
        }) else {
            return;
        };

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: `hwnd` is a live top-level window handle.
        unsafe { GetClientRect(hwnd, &mut rc) };
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);

        let layout = StitcherLayout::compute(w, h, dpi);
        let pad = scale_for_dpi(10, dpi);
        let gap = scale_for_dpi(6, dpi);
        let inner_x = layout.sidebar.x + pad;
        let inner_w = (layout.sidebar.width - pad * 2).max(120);

        let title_h = scale_for_dpi(20, dpi);
        let btn_h = scale_for_dpi(28, dpi);
        let row_h = scale_for_dpi(24, dpi);
        let row_step = scale_for_dpi(30, dpi);
        let drop_h = scale_for_dpi(180, dpi);

        // Reserve space at bottom of sidebar for the 2 button rows + 6 parameter rows
        let controls_block_h = btn_h * 2 + gap * 3 + row_step * 6 + pad;
        let list_y = pad + title_h + gap;
        let list_h =
            (layout.sidebar.height - list_y - controls_block_h).max(scale_for_dpi(120, dpi));

        let mv = |child: HWND, x: i32, y: i32, cw: i32, ch: i32| {
            if !child.is_null() {
                // SAFETY: Moving child control inside live Stitcher window.
                unsafe { MoveWindow(child, x, y, cw.max(1), ch.max(1), 1) };
            }
        };

        mv(c.lbl_queue, inner_x, pad, inner_w, title_h);
        mv(c.list_box, inner_x, list_y, inner_w, list_h);

        let mut y = list_y + list_h + gap;
        let third_w = (inner_w - gap * 2) / 3;
        mv(c.btn_capture, inner_x, y, third_w, btn_h);
        mv(c.btn_import, inner_x + third_w + gap, y, third_w, btn_h);
        mv(
            c.btn_clear,
            inner_x + (third_w + gap) * 2,
            y,
            inner_w - (third_w + gap) * 2,
            btn_h,
        );

        y += btn_h + gap;
        mv(c.btn_up, inner_x, y, third_w, btn_h);
        mv(c.btn_down, inner_x + third_w + gap, y, third_w, btn_h);
        mv(
            c.btn_remove,
            inner_x + (third_w + gap) * 2,
            y,
            inner_w - (third_w + gap) * 2,
            btn_h,
        );

        y += btn_h + gap * 2;
        let lbl_w = scale_for_dpi(94, dpi);
        let field_x = inner_x + lbl_w + gap;
        let field_w = (inner_w - lbl_w - gap).max(80);
        let lbl_y_off = scale_for_dpi(3, dpi);

        mv(c.lbl_dir, inner_x, y + lbl_y_off, lbl_w, row_h);
        mv(c.cmb_dir, field_x, y, field_w, drop_h);
        y += row_step;

        mv(c.lbl_align, inner_x, y + lbl_y_off, lbl_w, row_h);
        mv(c.cmb_align, field_x, y, field_w, drop_h);
        y += row_step;

        mv(c.lbl_resize, inner_x, y + lbl_y_off, lbl_w, row_h);
        mv(c.cmb_resize, field_x, y, field_w, drop_h);
        y += row_step;

        mv(c.lbl_gap, inner_x, y + lbl_y_off, lbl_w, row_h);
        mv(c.edit_gap, field_x, y, field_w, row_h);
        y += row_step;

        mv(c.lbl_pad, inner_x, y + lbl_y_off, lbl_w, row_h);
        mv(c.edit_pad, field_x, y, field_w, row_h);
        y += row_step;

        let swatch_w = scale_for_dpi(38, dpi);
        let bg_combo_w = (field_w - swatch_w - gap).max(60);
        mv(c.lbl_bg, inner_x, y + lbl_y_off, lbl_w, row_h);
        mv(c.cmb_bg, field_x, y, bg_combo_w, drop_h);
        mv(
            c.btn_bg_color,
            field_x + bg_combo_w + gap,
            y,
            swatch_w,
            row_h,
        );

        // Right pane: summary banner, live preview canvas, export bar
        mv(
            c.lbl_summary,
            layout.summary.x,
            layout.summary.y,
            layout.summary.width,
            layout.summary.height,
        );
        mv(
            c.preview_hwnd,
            layout.preview.x,
            layout.preview.y,
            layout.preview.width,
            layout.preview.height,
        );

        let exp_y = layout.export_bar.y + (layout.export_bar.height - btn_h) / 2;
        let ref_w = scale_for_dpi(124, dpi);
        let copy_w = scale_for_dpi(76, dpi);
        let edit_w = scale_for_dpi(118, dpi);
        let save_w = scale_for_dpi(84, dpi);

        mv(c.btn_refresh, layout.export_bar.x, exp_y, ref_w, btn_h);

        let mut rx = layout.export_bar.right() - save_w;
        mv(c.btn_save, rx, exp_y, save_w, btn_h);
        rx -= gap + edit_w;
        mv(c.btn_edit, rx, exp_y, edit_w, btn_h);
        rx -= gap + copy_w;
        mv(c.btn_copy, rx, exp_y, copy_w, btn_h);
    }

    /// Rebuilds the queue `LISTBOX` items from `STITCHER` and optionally selects `select_idx`.
    ///
    /// # Arguments
    /// * `select_idx` - Optional zero-based row index to highlight after refresh.
    ///
    /// # Returns
    /// * `()` - Updates the `LISTBOX` entries.
    ///
    /// # Errors / Exceptions
    /// * None. No-op when window is not created.
    ///
    /// # Examples
    /// ```ignore
    /// sync_queue_listbox(Some(0));
    /// ```
    fn sync_queue_listbox(select_idx: Option<usize>) {
        let Some((list_hwnd, rows)) = STITCHER.with(|slot| {
            let rt = slot.borrow();
            rt.controls.map(|c| (c.list_box, rt.ctrl.entries_summary()))
        }) else {
            return;
        };

        // SAFETY: `list_hwnd` is the live Stitcher `LISTBOX`; no `RefCell` is borrowed here.
        unsafe {
            SendMessageW(list_hwnd, LB_RESETCONTENT, 0, 0);
            for row in &rows {
                let w = to_wide_null(row);
                SendMessageW(list_hwnd, LB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            }
            if !rows.is_empty()
                && let Some(idx) = select_idx
            {
                let clamped = idx.min(rows.len() - 1);
                SendMessageW(list_hwnd, LB_SETCURSEL, clamped, 0);
            }
        }
    }

    /// Reads current UI parameter controls (direction, alignment, resize, gap, padding, background)
    /// into `WinStitchController::config_mut()`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Updates active stitch configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Invalid/empty numeric boxes default cleanly to `0`.
    ///
    /// # Examples
    /// ```ignore
    /// sync_config_from_controls();
    /// ```
    fn sync_config_from_controls() {
        let Some((c, custom_bg)) = STITCHER.with(|slot| {
            let rt = slot.borrow();
            if rt.syncing_controls {
                return None;
            }
            rt.controls.map(|ctrl| (ctrl, rt.custom_bg))
        }) else {
            return;
        };

        // SAFETY: All handles belong to the live Stitcher window; no `RefCell` borrow is held.
        let (dir_sel, align_sel, resize_sel, bg_sel, gap_txt, pad_txt) = unsafe {
            (
                SendMessageW(c.cmb_dir, CB_GETCURSEL, 0, 0),
                SendMessageW(c.cmb_align, CB_GETCURSEL, 0, 0),
                SendMessageW(c.cmb_resize, CB_GETCURSEL, 0, 0),
                SendMessageW(c.cmb_bg, CB_GETCURSEL, 0, 0),
                read_window_text(c.edit_gap),
                read_window_text(c.edit_pad),
            )
        };

        let direction = if dir_sel == 1 {
            StitchDirection::Horizontal
        } else {
            StitchDirection::Vertical
        };
        let alignment = match align_sel {
            0 => StitchAlignment::Start,
            2 => StitchAlignment::End,
            _ => StitchAlignment::Center,
        };
        let resize_strategy = match resize_sel {
            1 => ResizeStrategy::MatchMax,
            2 => ResizeStrategy::MatchMin,
            3 => ResizeStrategy::MatchFirst,
            _ => ResizeStrategy::None,
        };
        let gap = gap_txt.trim().parse::<u32>().unwrap_or(0).min(4096);
        let padding = pad_txt.trim().parse::<u32>().unwrap_or(0).min(4096);
        let background = match bg_sel {
            1 => RgbaColor::rgb(32, 34, 37),
            2 => RgbaColor::transparent(),
            3 => custom_bg,
            _ => RgbaColor::white(),
        };

        STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            let cfg = rt.ctrl.config_mut();
            cfg.direction = direction;
            cfg.alignment = alignment;
            cfg.resize_strategy = resize_strategy;
            cfg.gap = gap;
            cfg.padding = padding;
            cfg.background = background;
        });
    }

    /// Recomputes layout dimensions, enforces OOM limits, re-renders live stitched preview, and updates the UI.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Updates summary banner text and repaints preview canvas.
    ///
    /// # Errors / Exceptions
    /// * None. OOM and layout errors are displayed inline in red on the summary banner.
    ///
    /// # Examples
    /// ```ignore
    /// refresh_estimate_and_preview();
    /// ```
    fn refresh_estimate_and_preview() {
        sync_config_from_controls();

        let (summary_text, is_error, rendered, preview_bgra, handles) = STITCHER.with(|slot| {
            let rt = slot.borrow();
            let handles = rt
                .controls
                .map(|c| (c.lbl_summary, c.preview_hwnd, c.btn_bg_color));
            let count = rt.ctrl.queue().len();
            if count == 0 {
                return (
                    "Queue is empty. Click Capture+ or Import... to add images.".to_string(),
                    false,
                    None,
                    None,
                    handles,
                );
            }
            match rt.ctrl.estimate() {
                Ok(plan) => match rt.ctrl.render() {
                    Ok(img) => {
                        let mb = (plan.estimated_bytes as f64) / (1024.0 * 1024.0);
                        let bgra = rgba_to_bgra(&img);
                        let dims = (img.width(), img.height(), bgra);
                        (
                            format!(
                                "Output: {} × {} px (~{:.2} MiB, {} images)",
                                plan.output_width, plan.output_height, mb, count
                            ),
                            false,
                            Some(img),
                            Some(dims),
                            handles,
                        )
                    }
                    Err(err) => (
                        format!("Blocked by safety limit: {err}"),
                        true,
                        None,
                        None,
                        handles,
                    ),
                },
                Err(err) => (
                    format!("Blocked by safety limit: {err}"),
                    true,
                    None,
                    None,
                    handles,
                ),
            }
        });

        STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            rt.summary_is_error = is_error;
            rt.last_rendered = rendered;
            rt.preview_bgra = preview_bgra;
        });

        if let Some((lbl_summary, preview_hwnd, btn_bg_color)) = handles {
            let wide = to_wide_null(&summary_text);
            // SAFETY: Updating label text and invalidating preview canvas with no `RefCell` borrowed.
            unsafe {
                SetWindowTextW(lbl_summary, wide.as_ptr());
                InvalidateRect(lbl_summary, ptr::null(), 1);
                InvalidateRect(preview_hwnd, ptr::null(), 0);
                InvalidateRect(btn_bg_color, ptr::null(), 0);
            }
        }
    }

    /// Updates the summary banner with a brief status message (e.g. after copying or saving).
    ///
    /// # Arguments
    /// * `msg` - Status text to show.
    ///
    /// # Returns
    /// * `()` - Sets summary text and clears error styling.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// set_status_banner("Copied stitched image to clipboard");
    /// ```
    fn set_status_banner(msg: &str) {
        let lbl = STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            rt.summary_is_error = false;
            rt.controls.map(|c| c.lbl_summary)
        });
        if let Some(h) = lbl {
            let wide = to_wide_null(msg);
            // SAFETY: Updating live label handle.
            unsafe {
                SetWindowTextW(h, wide.as_ptr());
                InvalidateRect(h, ptr::null(), 1);
            }
        }
    }

    /// Reads the currently selected zero-based row index from the queue `LISTBOX`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Option<usize>` - Selected row index, or `None` if nothing is selected.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// if let Some(row) = selected_queue_row() { ... }
    /// ```
    fn selected_queue_row() -> Option<usize> {
        let list_hwnd = STITCHER.with(|slot| slot.borrow().controls.map(|c| c.list_box))?;
        // SAFETY: Querying live `LISTBOX` selection with no `RefCell` borrowed.
        let sel = unsafe { SendMessageW(list_hwnd, LB_GETCURSEL, 0, 0) };
        if sel >= 0 { Some(sel as usize) } else { None }
    }

    /// Main Win32 window procedure for the persistent Multi-Image Stitcher panel.
    ///
    /// # Arguments
    /// * `hwnd` - Stitcher window handle.
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch on the UI thread.
    ///
    /// # Errors / Exceptions
    /// * None. Runtime errors are reported via native `MessageBoxW`.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `RiftShotStitcherWindowClass`.
    /// ```
    unsafe extern "system" fn stitcher_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_SIZE => {
                layout_stitcher_controls(hwnd);
                0
            }
            WM_GETMINMAXINFO => {
                if lparam != 0 {
                    let dpi = STITCHER.with(|slot| slot.borrow().dpi);
                    // SAFETY: `lparam` points to a valid writable `MINMAXINFO` supplied by Win32.
                    let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                    mmi.ptMinTrackSize.x = scale_for_dpi(760, dpi);
                    mmi.ptMinTrackSize.y = scale_for_dpi(520, dpi);
                }
                0
            }
            WM_CTLCOLORSTATIC => {
                let target_hwnd = lparam as HWND;
                let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
                let (is_summary, is_err, brush) = STITCHER.with(|slot| {
                    let rt = slot.borrow();
                    let is_sum = rt.controls.is_some_and(|c| c.lbl_summary == target_hwnd);
                    (is_sum, rt.summary_is_error, rt.panel_brush)
                });
                // SAFETY: `hdc` is provided by Win32 `WM_CTLCOLORSTATIC`.
                unsafe {
                    SetBkMode(hdc, TRANSPARENT as i32);
                    SetBkColor(hdc, rgb_to_colorref(PANEL_BG));
                    if is_summary && is_err {
                        SetTextColor(hdc, rgb_to_colorref(RgbaColor::rgb(210, 32, 32)));
                    } else {
                        SetTextColor(hdc, rgb_to_colorref(RgbaColor::rgb(25, 32, 44)));
                    }
                }
                brush as LRESULT
            }
            WM_DRAWITEM => {
                if lparam != 0 {
                    // SAFETY: `lparam` points to a valid `DRAWITEMSTRUCT` supplied by Win32.
                    let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                    let id = dis.CtlID as u16;
                    let pressed = (dis.itemState & ODS_SELECTED) != 0;
                    let rect = UiRect::new(
                        dis.rcItem.left,
                        dis.rcItem.top,
                        dis.rcItem.right - dis.rcItem.left,
                        dis.rcItem.bottom - dis.rcItem.top,
                    );
                    let (font, custom_bg, active_bg) = STITCHER.with(|slot| {
                        let rt = slot.borrow();
                        (rt.ui_font, rt.custom_bg, rt.ctrl.config().background)
                    });
                    if id == ID_BTN_BG_COLOR {
                        let swatch = if active_bg.a == 0 {
                            custom_bg
                        } else {
                            active_bg
                        };
                        // SAFETY: `dis.hDC` and `font` are valid paint handles.
                        unsafe {
                            draw_color_swatch_button(
                                dis.hDC, rect, swatch, "", font, pressed, PANEL_BG,
                            );
                        }
                        return 1;
                    }
                    let (label, primary, destructive) = match id {
                        ID_BTN_CAPTURE => ("Capture+", true, false),
                        ID_BTN_IMPORT => ("Import...", false, false),
                        ID_BTN_CLEAR => ("Clear", false, true),
                        ID_BTN_UP => ("Up", false, false),
                        ID_BTN_DOWN => ("Down", false, false),
                        ID_BTN_REMOVE => ("Remove", false, true),
                        ID_BTN_REFRESH => ("Refresh Preview", false, false),
                        ID_BTN_COPY => ("Copy", false, false),
                        ID_BTN_EDIT => ("Open in Editor", false, false),
                        ID_BTN_SAVE => ("Save...", true, false),
                        _ => ("", false, false),
                    };
                    if !label.is_empty() {
                        // SAFETY: `dis.hDC` and `font` are valid paint handles.
                        unsafe {
                            draw_modern_button(
                                dis.hDC,
                                rect,
                                label,
                                font,
                                primary,
                                pressed,
                                false,
                                destructive,
                                PANEL_BG,
                            );
                        }
                        return 1;
                    }
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as u16;
                let code = ((wparam >> 16) & 0xFFFF) as u16;

                match id {
                    ID_CMB_DIRECTION | ID_CMB_ALIGNMENT | ID_CMB_RESIZE | ID_CMB_BG
                        if code == CBN_SELCHANGE as u16 =>
                    {
                        refresh_estimate_and_preview();
                    }
                    ID_EDIT_GAP | ID_EDIT_PADDING if code == EN_CHANGE as u16 => {
                        let syncing = STITCHER.with(|slot| slot.borrow().syncing_controls);
                        if !syncing {
                            refresh_estimate_and_preview();
                        }
                    }
                    ID_BTN_BG_COLOR if code == BN_CLICKED as u16 => {
                        let initial = STITCHER.with(|slot| slot.borrow().custom_bg);
                        // SAFETY: `hwnd` is the live Stitcher window; no `RefCell` borrow held.
                        if let Some(chosen) = unsafe { choose_color_dialog(hwnd, initial) } {
                            let cmb_bg = STITCHER.with(|slot| {
                                let mut rt = slot.borrow_mut();
                                rt.custom_bg = chosen;
                                rt.controls.map(|c| c.cmb_bg)
                            });
                            if let Some(cb) = cmb_bg {
                                // Switch Background ComboBox to "Custom" (index 3)
                                // SAFETY: Selecting "Custom" item in live ComboBox.
                                unsafe { SendMessageW(cb, CB_SETCURSEL, 3, 0) };
                            }
                            refresh_estimate_and_preview();
                        }
                    }
                    ID_BTN_CAPTURE if code == BN_CLICKED as u16 => {
                        crate::tray::win32::start_capture_from_stitcher();
                    }
                    ID_BTN_IMPORT if code == BN_CLICKED as u16 => {
                        // SAFETY: `hwnd` is the live Stitcher window.
                        match unsafe { open_images_dialog(hwnd, true) } {
                            Ok(imgs) if !imgs.is_empty() => {
                                let last_idx = STITCHER.with(|slot| {
                                    let mut rt = slot.borrow_mut();
                                    let mut last = 0;
                                    for (name, img) in imgs {
                                        last = rt.ctrl.push_labeled(img, Some(name));
                                    }
                                    last
                                });
                                sync_queue_listbox(Some(last_idx));
                                refresh_estimate_and_preview();
                            }
                            Ok(_) => {}
                            Err(err) => {
                                // SAFETY: `hwnd` is the live Stitcher window.
                                unsafe { show_error_box(hwnd, &err.to_string()) };
                            }
                        }
                    }
                    ID_BTN_CLEAR if code == BN_CLICKED as u16 => {
                        clear_stitch_queue();
                    }
                    ID_BTN_UP if code == BN_CLICKED as u16 => {
                        if let Some(row) = selected_queue_row() {
                            let moved = STITCHER.with(|slot| slot.borrow_mut().ctrl.move_up(row));
                            if moved {
                                sync_queue_listbox(Some(row - 1));
                                refresh_estimate_and_preview();
                            }
                        }
                    }
                    ID_BTN_DOWN if code == BN_CLICKED as u16 => {
                        if let Some(row) = selected_queue_row() {
                            let moved = STITCHER.with(|slot| slot.borrow_mut().ctrl.move_down(row));
                            if moved {
                                sync_queue_listbox(Some(row + 1));
                                refresh_estimate_and_preview();
                            }
                        }
                    }
                    ID_BTN_REMOVE if code == BN_CLICKED as u16 => {
                        if let Some(row) = selected_queue_row() {
                            let (removed, remaining) = STITCHER.with(|slot| {
                                let mut rt = slot.borrow_mut();
                                let ok = rt.ctrl.remove_at(row);
                                (ok, rt.ctrl.queue().len())
                            });
                            if removed {
                                let next_sel = if remaining == 0 {
                                    None
                                } else {
                                    Some(row.min(remaining - 1))
                                };
                                sync_queue_listbox(next_sel);
                                refresh_estimate_and_preview();
                            }
                        }
                    }
                    ID_BTN_REFRESH if code == BN_CLICKED as u16 => {
                        refresh_estimate_and_preview();
                    }
                    ID_BTN_COPY if code == BN_CLICKED as u16 => {
                        let rendered = STITCHER.with(|slot| slot.borrow().last_rendered.clone());
                        if let Some(img) = rendered {
                            // SAFETY: `hwnd` is the live Stitcher window.
                            match unsafe { copy_image_to_clipboard(hwnd, &img) } {
                                Ok(()) => set_status_banner(&format!(
                                    "Copied stitched image ({} × {} px) to clipboard",
                                    img.width(),
                                    img.height()
                                )),
                                Err(err) => {
                                    // SAFETY: `hwnd` is the live Stitcher window.
                                    unsafe { show_error_box(hwnd, &err.to_string()) };
                                }
                            }
                        }
                    }
                    ID_BTN_EDIT if code == BN_CLICKED as u16 => {
                        let rendered = STITCHER.with(|slot| slot.borrow().last_rendered.clone());
                        if let Some(img) = rendered {
                            crate::tray::win32::open_editor_from_coordinator(img);
                        }
                    }
                    ID_BTN_SAVE if code == BN_CLICKED as u16 => {
                        let rendered = STITCHER.with(|slot| slot.borrow().last_rendered.clone());
                        if let Some(img) = rendered {
                            // SAFETY: `hwnd` is the live Stitcher window.
                            match unsafe { save_image_dialog(hwnd, &img, "RiftShot-Stitched.png") }
                            {
                                Ok(Some(path)) => {
                                    let name =
                                        path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                                    set_status_banner(&format!("Saved stitched image to {name}"));
                                }
                                Ok(None) => {}
                                Err(err) => {
                                    // SAFETY: `hwnd` is the live Stitcher window.
                                    unsafe { show_error_box(hwnd, &err.to_string()) };
                                }
                            }
                        }
                    }
                    _ => {}
                }
                0
            }
            WM_PAINT => {
                // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
                let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
                // SAFETY: Paired with `EndPaint` below.
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                // SAFETY: Querying live Stitcher client area.
                unsafe { GetClientRect(hwnd, &mut rc) };
                let dpi = STITCHER.with(|slot| slot.borrow().dpi);
                let layout = StitcherLayout::compute(
                    (rc.right - rc.left).max(1),
                    (rc.bottom - rc.top).max(1),
                    dpi,
                );
                // SAFETY: Drawing subtle vertical divider separating left sidebar and right preview pane.
                unsafe {
                    fill_solid_rect(
                        hdc,
                        UiRect::new(layout.sidebar.right(), 0, 1, layout.sidebar.height),
                        RgbaColor::rgb(214, 222, 232),
                    );
                    EndPaint(hwnd, &ps);
                }
                0
            }
            WM_CLOSE => {
                // Hide instead of destroying so queued captures and parameters stay preserved.
                // SAFETY: `hwnd` is the live Stitcher window.
                unsafe { ShowWindow(hwnd, SW_HIDE) };
                0
            }
            WM_DESTROY => {
                STITCHER.with(|slot| slot.borrow_mut().controls = None);
                0
            }
            _ => {
                // SAFETY: Default Win32 message forwarding.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    /// Double-buffered Win32 window procedure for the live stitched image preview child canvas.
    ///
    /// # Arguments
    /// * `hwnd` - Preview canvas child handle.
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch on the UI thread.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `RiftShotStitchPreviewClass`.
    /// ```
    unsafe extern "system" fn stitch_preview_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
                let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
                // SAFETY: Paired with `EndPaint` below.
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };

                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                // SAFETY: Querying live canvas bounds.
                unsafe { GetClientRect(hwnd, &mut rc) };
                let cw = (rc.right - rc.left).max(1);
                let ch = (rc.bottom - rc.top).max(1);

                let (preview_opt, transparent_bg, font, dpi) = STITCHER.with(|slot| {
                    let rt = slot.borrow();
                    (
                        rt.preview_bgra.clone(),
                        rt.ctrl.config().background.a < 255,
                        rt.ui_font,
                        rt.dpi,
                    )
                });

                // SAFETY: Double-buffered offscreen DC paint with deterministic cleanup.
                unsafe {
                    let mem_dc = CreateCompatibleDC(hdc);
                    let mem_bmp = CreateCompatibleBitmap(hdc, cw, ch);
                    let old_bmp = SelectObject(mem_dc, mem_bmp);

                    let canvas_rect = UiRect::new(0, 0, cw, ch);
                    fill_solid_rect(mem_dc, canvas_rect, RgbaColor::rgb(34, 37, 42));

                    if let Some((iw, ih, bgra)) = preview_opt {
                        let dst = fit_aspect_rect(canvas_rect, iw, ih, scale_for_dpi(12, dpi));
                        if dst.width > 0 && dst.height > 0 {
                            if transparent_bg {
                                draw_checkerboard(mem_dc, dst, scale_for_dpi(10, dpi));
                            }
                            let mut bmi: BITMAPINFO = std::mem::zeroed();
                            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                            bmi.bmiHeader.biWidth = iw as i32;
                            bmi.bmiHeader.biHeight = -(ih as i32);
                            bmi.bmiHeader.biPlanes = 1;
                            bmi.bmiHeader.biBitCount = 32;
                            bmi.bmiHeader.biCompression = BI_RGB;

                            SetStretchBltMode(mem_dc, HALFTONE);
                            SetBrushOrgEx(mem_dc, 0, 0, ptr::null_mut());
                            StretchDIBits(
                                mem_dc,
                                dst.x,
                                dst.y,
                                dst.width,
                                dst.height,
                                0,
                                0,
                                iw as i32,
                                ih as i32,
                                bgra.as_ptr().cast(),
                                &bmi,
                                DIB_RGB_COLORS,
                                SRCCOPY,
                            );
                        }
                    } else {
                        draw_centered_label(
                            mem_dc,
                            canvas_rect,
                            "Live Stitched Preview — Add captures (Capture+) or Import images",
                            font,
                            RgbaColor::rgb(156, 163, 175),
                        );
                    }

                    BitBlt(hdc, 0, 0, cw, ch, mem_dc, 0, 0, SRCCOPY);
                    SelectObject(mem_dc, old_bmp);
                    DeleteObject(mem_bmp);
                    DeleteDC(mem_dc);
                    EndPaint(hwnd, &ps);
                }
                0
            }
            _ => {
                // SAFETY: Default Win32 message forwarding.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use riftshot_core::image_buf::RgbaColor;

    #[test]
    fn labeled_stitch_queue_supports_reorder_remove_and_fallback_labels() {
        let mut ctrl = WinStitchController::new();
        ctrl.push_labeled(
            RgbaImage::filled(100, 50, RgbaColor::white()).expect("img"),
            Some("First.png".to_string()),
        );
        ctrl.push_labeled(
            RgbaImage::filled(200, 80, RgbaColor::black()).expect("img"),
            None,
        );
        assert_eq!(
            ctrl.entries_summary(),
            vec!["1. First.png  (100×50)", "2. Capture #2  (200×80)"]
        );
        assert!(ctrl.move_up(1));
        assert_eq!(
            ctrl.entries_summary(),
            vec!["1. Capture #2  (200×80)", "2. First.png  (100×50)"]
        );
        assert!(ctrl.move_down(0));
        assert!(ctrl.remove_at(0));
        assert_eq!(ctrl.entries_summary(), vec!["1. Capture #2  (200×80)"]);
    }
}
