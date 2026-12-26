//! Reads a program's own icon out of its file on this PC. Nothing is downloaded.
use windows::Win32::{Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HBITMAP, ReleaseDC}, UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW}};

pub const SIZE: usize = 64;

/// RGBA pixels, `SIZE` x `SIZE`; none if the file is gone or has no icon.
pub fn load(exe: &str) -> Option<Vec<u8>> {
    let mut path = [0u16; 260];
    let wide: Vec<u16> = exe.encode_utf16().collect();
    path.get_mut(..wide.len()).filter(|_| wide.len() < 260)?.copy_from_slice(&wide);
    let mut icon = [HICON::default()];
    // SAFETY: the path is null-terminated; every handle Windows returns here is released once below.
    unsafe {
        PrivateExtractIconsW(&path, 0, SIZE as i32, SIZE as i32, Some(&mut icon), None, 0);
        if icon[0].is_invalid() { return None; }
        let mut info = ICONINFO::default();
        let got = GetIconInfo(icon[0], &mut info);
        let _ = DestroyIcon(icon[0]);
        got.ok()?;
        let (color, mask) = (pixels(info.hbmColor), pixels(info.hbmMask));
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        let (mut px, mask) = (color?, mask?);
        let old_style = px.chunks_exact(4).all(|p| p[3] == 0); // no transparency stored: use the mask, black = visible
        for (p, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
            p.swap(0, 2);
            if old_style { p[3] = if m[0] == 0 { 255 } else { 0 }; }
        }
        Some(px)
    }
}
/// # Safety
/// `b` must be a live bitmap or null.
unsafe fn pixels(b: HBITMAP) -> Option<Vec<u8>> {
    if b.is_invalid() { return None; }
    let mut px = vec![0u8; SIZE * SIZE * 4];
    let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIZE as i32, biHeight: -(SIZE as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    // SAFETY: the buffer holds exactly SIZE rows of SIZE 32-bit pixels, as the header says.
    unsafe {
        let dc = GetDC(None);
        let rows = GetDIBits(dc, b, 0, SIZE as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (rows > 0).then_some(px)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_real_icon_and_survives_a_missing_file() {
        let px = super::load(&format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap())).unwrap();
        assert!(px.chunks_exact(4).any(|p| p[3] == 255) && px.chunks_exact(4).any(|p| p[3] == 0));
        assert_eq!(super::load(r"C:\nope\gone.exe"), None);
        assert_eq!(super::load(&"x".repeat(400)), None);
    }
}
