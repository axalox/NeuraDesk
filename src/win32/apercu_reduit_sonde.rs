//! SONDE — que reste-t-il à montrer d'une fenêtre RÉDUITE ? Trois sources
//! interrogées sur une fenêtre de test à nous : Windows.Graphics.Capture,
//! `DwmQueryThumbnailSourceSize`, et une vraie capture d'écran d'une miniature
//! DWM. `#[cfg(test)]`, et `#[ignore]` : elle ouvre des fenêtres à l'écran.
//!
//! `cargo test --bin neuradesk -- --ignored --nocapture --test-threads=1 apercu_reduit`
//!
//! Rien n'y prend le focus (`SW_SHOWNOACTIVATE`, `SW_SHOWMINNOACTIVE`), et
//! aucune fenêtre de l'utilisateur n'est touchée.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject, EndPaint,
    FillRect, GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, PAINTSTRUCT,
    SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetWindowPlacement, IsIconic,
    PeekMessageW, RegisterClassExW, ShowWindow, TranslateMessage, MSG, PM_REMOVE, SHOW_WINDOW_CMD, SW_SHOWMINNOACTIVE,
    SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WM_ERASEBKGND, WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP,
};

use crate::gfx::GfxDevice;
use crate::win32::wgc::CaptureSession;

/// Magenta (source) et gris sombre (destination), en 0x00BBGGRR.
const MAGENTA: u32 = 0x00FF_00FF;
const GRIS: u32 = 0x0020_2020;

unsafe extern "system" fn proc_magenta(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    peindre(hwnd, msg, wparam, lparam, MAGENTA)
}

unsafe extern "system" fn proc_grise(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    peindre(hwnd, msg, wparam, lparam, GRIS)
}

unsafe fn peindre(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, couleur: u32) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let brosse = CreateSolidBrush(COLORREF(couleur));
            FillRect(dc, &client, brosse);
            let _ = DeleteObject(brosse.into());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Le dossier des captures : `NEURADESK_SONDE_DOSSIER`, sinon le temporaire.
pub(super) fn dossier() -> PathBuf {
    std::env::var_os("NEURADESK_SONDE_DOSSIER").map_or_else(std::env::temp_dir, PathBuf::from)
}

pub(super) fn preparer() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
}

/// Une fenêtre ordinaire magenta, à nous, montrée (ou née réduite) sans focus.
pub(super) fn fenetre_source(rect: [i32; 4], commande: SHOW_WINDOW_CMD) -> HWND {
    unsafe {
        let instance = GetModuleHandleW(None).expect("module").into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_magenta),
            hInstance: instance,
            lpszClassName: w!("NeuraDeskSondeReduiteSrc"),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("NeuraDeskSondeReduiteSrc"),
            w!("NeuraDesk - sonde (reduite)"),
            WS_OVERLAPPEDWINDOW,
            rect[0],
            rect[1],
            rect[2],
            rect[3],
            None,
            None,
            Some(instance),
            None,
        )
        .expect("fenetre source");
        let _ = ShowWindow(hwnd, commande);
        hwnd
    }
}

fn fenetre_destination(rect: [i32; 4]) -> HWND {
    unsafe {
        let instance = GetModuleHandleW(None).expect("module").into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_grise),
            hInstance: instance,
            lpszClassName: w!("NeuraDeskSondeReduiteDst"),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("NeuraDeskSondeReduiteDst"),
            w!("NeuraDesk - sonde (destination)"),
            WS_POPUP,
            rect[0],
            rect[1],
            rect[2],
            rect[3],
            None,
            None,
            Some(instance),
            None,
        )
        .expect("fenetre destination");
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        hwnd
    }
}

/// Pompe les messages pendant `ms` millisecondes.
pub(super) fn attendre(ms: u64) {
    let fin = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < fin {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Vraie capture d'ÉCRAN (`[x, y, l, h]`), donc avec ce que DWM compose.
pub(super) fn ecran(rect: [i32; 4], nom: &str) -> image::RgbaImage {
    let [x, y, l, h] = rect;
    let mut octets = vec![0u8; (l * h * 4) as usize];
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
        let dc = GetDC(None);
        let memoire = CreateCompatibleDC(Some(dc));
        let image = CreateCompatibleBitmap(dc, l, h);
        let ancien = SelectObject(memoire, image.into());
        BitBlt(memoire, 0, 0, l, h, Some(dc), x, y, SRCCOPY).expect("BitBlt");
        SelectObject(memoire, ancien);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: l,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        GetDIBits(memoire, image, 0, h as u32, Some(octets.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(image.into());
        let _ = DeleteDC(memoire);
        ReleaseDC(None, dc);
    }
    for pixel in octets.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let capture = image::RgbaImage::from_raw(l as u32, h as u32, octets).expect("taille");
    capture.save(dossier().join(format!("{nom}.png"))).expect("png");
    capture
}

/// Part de pixels magenta, de 0 à 1.
pub(super) fn part_magenta(image: &image::RgbaImage) -> f32 {
    let magenta = image.pixels().filter(|p| p[0] > 200 && p[1] < 60 && p[2] > 200).count();
    magenta as f32 / (image.width() * image.height()) as f32
}

fn etat(hwnd: HWND) -> String {
    let mut placement = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe {
        let _ = GetWindowPlacement(hwnd, &mut placement);
        let r = placement.rcNormalPosition;
        format!("iconique={} normal={}x{} flags={:?}", IsIconic(hwnd).as_bool(), r.right - r.left, r.bottom - r.top, placement.flags)
    }
}

/// Une session NEUVE sur `hwnd` : images reçues en une seconde, et tailles.
fn wgc_neuve(gfx: &GfxDevice, hwnd: HWND) -> String {
    let Some(mut session) = CaptureSession::start(&gfx.device, hwnd) else { return "WGC : start = None".into() };
    let depart = session.size();
    let mut images = 0;
    for _ in 0..60 {
        attendre(16);
        images += usize::from(session.poll(&gfx.device));
    }
    format!("WGC : start = Some, taille {depart:?} -> {:?}, {images} image(s) en 1 s", session.size())
}

/// Une miniature DWM étirée sur la destination, photographiée à l'écran.
fn dwm(hwnd: HWND, nom: &str) -> String {
    const DEST: [i32; 4] = [700, 200, 480, 300];
    let destination = fenetre_destination(DEST);
    attendre(200);
    let temoin = part_magenta(&ecran(DEST, &format!("{nom}_temoin")));
    let resultat = unsafe {
        match DwmRegisterThumbnail(destination, hwnd) {
            Err(e) => format!("DWM : enregistrement refuse {e:?}"),
            Ok(miniature) => {
                let taille = DwmQueryThumbnailSourceSize(miniature);
                let _ = DwmUpdateThumbnailProperties(
                    miniature,
                    &DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                        rcDestination: RECT { left: 0, top: 0, right: DEST[2], bottom: DEST[3] },
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    },
                );
                attendre(300);
                let part = part_magenta(&ecran(DEST, nom));
                let _ = DwmUnregisterThumbnail(miniature);
                format!("DWM : taille source {taille:?}, magenta a l'ecran {:.1} % (temoin {:.1} %)", part * 100.0, temoin * 100.0)
            }
        }
    };
    unsafe {
        let _ = DestroyWindow(destination);
    }
    resultat
}

#[test]
#[ignore = "ouvre des fenetres de test a l'ecran"]
fn sonde_apercu_reduit_des_trois_sources() {
    preparer();
    let gfx = GfxDevice::new().expect("device");
    let rect = [120, 200, 520, 360];

    let ouverte = fenetre_source(rect, SW_SHOWNOACTIVATE);
    attendre(500);
    println!("== TEMOIN ouverte : {} | {} | {}", etat(ouverte), wgc_neuve(&gfx, ouverte), dwm(ouverte, "sonde_ouverte"));

    // Réduite PENDANT une session.
    let mut session = CaptureSession::start(&gfx.device, ouverte).expect("session");
    let sonder = |session: &mut CaptureSession, tours: usize| {
        (0..tours).filter(|_| { attendre(16); session.poll(&gfx.device) }).count()
    };
    let avant = sonder(&mut session, 30);
    unsafe {
        let _ = ShowWindow(ouverte, SW_SHOWMINNOACTIVE);
    }
    let taille_avant = session.size();
    let pendant = sonder(&mut session, 90);
    println!("== REDUITE PENDANT : {avant} image(s) avant, {pendant} apres, taille {taille_avant:?} -> {:?}", session.size());
    unsafe {
        let _ = ShowWindow(ouverte, SW_SHOWNOACTIVATE);
    }
    let apres = sonder(&mut session, 60);
    println!("== RESTAUREE (meme session) : {apres} image(s), taille {:?}", session.size());
    drop(session);

    unsafe {
        let _ = ShowWindow(ouverte, SW_SHOWMINNOACTIVE);
    }
    attendre(800);
    println!("== DEJA REDUITE : {} | {} | {}", etat(ouverte), wgc_neuve(&gfx, ouverte), dwm(ouverte, "sonde_reduite"));

    let nee = fenetre_source(rect, SW_SHOWMINNOACTIVE);
    attendre(800);
    println!("== NEE REDUITE : {} | {} | {}", etat(nee), wgc_neuve(&gfx, nee), dwm(nee, "sonde_nee_reduite"));
    unsafe {
        let _ = DestroyWindow(ouverte);
        let _ = DestroyWindow(nee);
    }
}
